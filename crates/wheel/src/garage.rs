use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
pub fn root(event: &Path) -> Result<PathBuf> {
    let dev = event.canonicalize()?;
    let p = Path::new("/sys/class/input")
        .join(dev.file_name().context("event path")?)
        .join("device")
        .canonicalize()?;
    p.ancestors()
        .find(|p| {
            p.join("rim_id").is_file()
                && p.join("driver")
                    .canonicalize()
                    .is_ok_and(|d| d.ends_with("fanatec"))
        })
        .map(Path::to_owned)
        .context("no Fanatec wheelbase")
}
#[derive(Serialize)]
pub struct Garage {
    attributes: BTreeMap<String, String>,
    pub tuning: BTreeMap<String, String>,
    leds: Vec<PathBuf>,
    display: bool,
    rumble: bool,
}
pub fn snapshot(root: &Path) -> Garage {
    let read = |p: &Path, names: &[&str]| {
        names
            .iter()
            .filter_map(|n| {
                fs::read_to_string(p.join(n))
                    .ok()
                    .map(|s| (n.to_string(), s.trim().to_owned()))
            })
            .collect()
    };
    let name = root.file_name().unwrap();
    let tuning = root.join("ftec_tuning").join(name);
    let leds = fs::read_dir("/sys/class/leds")
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().canonicalize().is_ok_and(|p| p.starts_with(root)))
        .map(|e| e.path())
        .collect();
    Garage {
        attributes: read(
            root,
            &[
                "wheel_type",
                "fw_version",
                "rim_id",
                "fw_version_rim",
                "range",
            ],
        ),
        tuning: read(
            &tuning,
            &[
                "advanced_mode",
                "SLOT",
                "SEN",
                "FF",
                "FEI",
                "FOR",
                "SPR",
                "DPR",
                "ACP",
                "brF",
                "DRI",
                "BLI",
                "SHO",
                "NDP",
                "NFR",
                "NIN",
                "INT",
                "FFS",
                "FUL",
            ],
        ),
        display: root.join("display").exists(),
        rumble: root.join("rumble").exists(),
        leds,
    }
}
pub struct Aux {
    leds: Vec<(PathBuf, String, u32)>,
    display: Option<PathBuf>,
    prev: Option<(u8, usize)>,
}
impl Aux {
    pub fn open(event: &Path, leds: bool, display: bool) -> Result<Self> {
        let root = root(event)?;
        let mut lights = vec![];
        if leds {
            for p in snapshot(&root).leds {
                if !p.file_name().unwrap().to_string_lossy().contains("RPM") {
                    continue;
                }
                let b = p.join("brightness");
                let max = fs::read_to_string(p.join("max_brightness"))?
                    .trim()
                    .parse()?;
                lights.push((b.clone(), fs::read_to_string(b)?, max))
            }
            ensure!(!lights.is_empty(), "no RPM LEDs");
            lights.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let display = display.then(|| root.join("display"));
        Ok(Self {
            leds: lights,
            display,
            prev: None,
        })
    }
    pub fn update(&mut self, gear: u8, speed: f64) -> Result<()> {
        let lit = (((speed / (gear as f64 * 7.)).clamp(0., 1.)) * self.leds.len() as f64).round()
            as usize;
        if self.prev == Some((gear, lit)) {
            return Ok(());
        }
        for (i, (p, _, max)) in self.leds.iter().enumerate() {
            fs::write(p, if i < lit { *max } else { 0 }.to_string())?
        }
        if let Some(p) = &self.display {
            fs::write(p, gear.to_string())?
        }
        self.prev = Some((gear, lit));
        Ok(())
    }
    pub fn restore(&mut self) -> Result<()> {
        let mut errors = vec![];
        for (p, v, _) in &self.leds {
            if let Err(e) = fs::write(p, v) {
                errors.push(e.to_string())
            }
        }
        if let Some(p) = &self.display {
            if let Err(e) = fs::write(p, b" ") {
                errors.push(e.to_string())
            }
        }
        ensure!(errors.is_empty(), "auxiliary cleanup: {errors:?}");
        Ok(())
    }
}
impl Drop for Aux {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Change a named tuning-menu setting on an explicitly selected base.
pub fn tune(event: &Path, name: &str, value: i32) -> Result<String> {
    let base = root(event)?;
    let path = base.join("ftec_tuning").join(base.file_name().unwrap());
    let (min, max, step) = bounds(name).context("unknown tuning setting")?;
    ensure!(
        (min..=max).contains(&value) && value % step == 0,
        "expected {min}..{max} in steps of {step}"
    );
    let attr = path.join(name);
    let prior = fs::read_to_string(&attr)?;
    fs::write(&attr, value.to_string())?;
    for _ in 0..10 {
        let observed = fs::read_to_string(&attr)?;
        if observed.trim().parse::<i32>().ok() == Some(value) {
            return Ok(format!("{name}: {} -> {value}", prior.trim()));
        }
        std::thread::sleep(std::time::Duration::from_millis(20))
    }
    anyhow::bail!(
        "driver accepted the write but readback differs; previous value was {}",
        prior.trim()
    )
}

pub fn bounds(name: &str) -> Option<(i32, i32, i32)> {
    Some(match name {
        "SEN" => (90, 2530, 1),
        "SLOT" => (1, 5, 1),
        "FF" | "NDP" | "NFR" | "NIN" | "FUL" => (0, 100, 1),
        "SHO" | "FEI" | "brF" => (0, 100, 10),
        "BLI" => (0, 101, 1),
        "FFS" | "advanced_mode" => (0, 1, 1),
        "DRI" => (-5, 3, 1),
        "FOR" | "SPR" | "DPR" => (0, 120, 10),
        "INT" => (0, 20, 1),
        "ACP" => (1, 4, 1),
        _ => return None,
    })
}
