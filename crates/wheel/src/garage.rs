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
    prev: Option<(String, usize)>,
    feedback: crate::device::FeedbackState,
}
fn rev_leds(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut numbered: Vec<_> = paths
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.rsplit(':').next()?;
            let index = name.strip_prefix("RPM")?.parse::<u32>().ok()?;
            Some((index, path))
        })
        .collect();
    numbered.sort();
    numbered.into_iter().map(|(_, path)| path).collect()
}
pub fn output_capabilities(event: &Path) -> Result<(bool, bool)> {
    let garage = snapshot(&root(event)?);
    Ok((!rev_leds(garage.leds).is_empty(), garage.display))
}
impl Aux {
    pub fn open(event: &Path, leds: bool, display: bool) -> Result<Self> {
        let root = root(event)?;
        let mut lights = vec![];
        if leds {
            for p in rev_leds(snapshot(&root).leds) {
                let b = p.join("brightness");
                let max = fs::read_to_string(p.join("max_brightness"))?
                    .trim()
                    .parse()?;
                lights.push((b.clone(), fs::read_to_string(b)?, max))
            }
            ensure!(!lights.is_empty(), "no RPM LEDs");
        }
        let display = display.then(|| root.join("display"));
        ensure!(
            display.as_ref().is_none_or(|p| p.exists()),
            "no gear display"
        );
        Ok(Self {
            leds: lights,
            display,
            prev: None,
            feedback: crate::device::FeedbackState::new(),
        })
    }
    pub fn counters(&self) -> crate::device::FeedbackCounters {
        self.feedback.counters
    }
    pub fn update(&mut self, gear: u8, speed: f64) -> Result<()> {
        let ratio = if gear == 0 {
            0.
        } else {
            speed / (f64::from(gear) * 7.)
        };
        let bounded = if ratio.is_finite() {
            ratio.clamp(0., 1.)
        } else {
            0.
        };
        self.update_values(
            if gear == 0 {
                "N".into()
            } else {
                gear.to_string()
            },
            (bounded * self.leds.len() as f64).round() as usize,
            ratio != bounded,
        )
    }
    pub fn update_rpm(&mut self, gear: i8, rpm: f64) -> Result<()> {
        let ratio = rpm / 7000.;
        let bounded = if ratio.is_finite() {
            ratio.clamp(0., 1.)
        } else {
            0.
        };
        self.update_values(
            match gear {
                -1 => "R".into(),
                0 => "N".into(),
                g => g.to_string(),
            },
            (bounded * self.leds.len() as f64).round() as usize,
            ratio != bounded,
        )
    }
    fn update_values(&mut self, gear: String, lit: usize, clipped: bool) -> Result<()> {
        self.feedback.counters.requested += 1;
        if self.feedback.paused || !self.feedback.armed {
            return Ok(());
        }
        self.feedback.counters.limited += 1;
        if clipped {
            self.feedback.counters.clipped += 1;
        }
        if self
            .prev
            .as_ref()
            .is_some_and(|(g, l)| *g == gear && *l == lit)
        {
            return Ok(());
        }
        self.feedback.counters.submitted += 1;
        let mut errors = vec![];
        for (i, (path, _, max)) in self.leds.iter().enumerate() {
            if let Err(e) = fs::write(path, if i < lit { *max } else { 0 }.to_string()) {
                errors.push(e.to_string());
            }
        }
        if let Some(path) = &self.display {
            if let Err(e) = fs::write(path, &gear) {
                errors.push(e.to_string());
            }
        }
        ensure!(errors.is_empty(), "auxiliary update: {}", errors.join("; "));
        self.feedback.counters.accepted += 1;
        self.prev = Some((gear, lit));
        Ok(())
    }
    /// Clear active driving indicators, preserving original values for final restoration.
    pub fn stop(&mut self) -> Result<()> {
        self.feedback.counters.stops += 1;
        self.prev = None;
        let mut errors = vec![];
        for (path, _, _) in &self.leds {
            if let Err(e) = fs::write(path, b"0") {
                errors.push(e.to_string());
            }
        }
        if let Some(path) = &self.display {
            if let Err(e) = fs::write(path, b" ") {
                errors.push(e.to_string());
            }
        }
        ensure!(errors.is_empty(), "auxiliary stop: {}", errors.join("; "));
        Ok(())
    }
    pub fn pause(&mut self) -> Result<()> {
        if self.feedback.pause() {
            if let Err(e) = self.stop() {
                self.feedback.disarm();
                return Err(e);
            }
        }
        Ok(())
    }
    pub fn resume(&mut self) {
        self.feedback.resume();
    }
    pub fn disarm(&mut self) -> Result<()> {
        self.feedback.disarm();
        self.stop()
    }
    pub fn rearm(&mut self) -> Result<()> {
        ensure!(!self.feedback.paused, "cannot arm paused auxiliaries");
        self.feedback.armed = true;
        Ok(())
    }
    pub fn restore(&mut self) -> Result<()> {
        self.prev = None;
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

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    #[test]
    fn rpm_sequence_excludes_flags_and_sorts_by_number() {
        let paths = [
            "rim:RPM10",
            "rim:LFLAG1",
            "rim:RPM2",
            "rim:RFLAG3",
            "rim:RPM1",
        ]
        .map(PathBuf::from);
        assert_eq!(
            rev_leds(paths.to_vec()),
            ["rim:RPM1", "rim:RPM2", "rim:RPM10"].map(PathBuf::from)
        );
    }
    struct FixturePath(PathBuf);
    impl std::ops::Deref for FixturePath {
        type Target = std::path::Path;
        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }
    impl Drop for FixturePath {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn fixture() -> (Aux, FixturePath) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = loop {
            let path = std::env::temp_dir().join(format!(
                "ftd-aux-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => break FixturePath(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("aux fixture: {e}"),
            }
        };
        fs::write(path.join("led"), "3").unwrap();
        fs::write(path.join("gear"), " ").unwrap();
        (
            Aux {
                leds: vec![(path.join("led"), "3".into(), 10)],
                display: Some(path.join("gear")),
                prev: None,
                feedback: crate::device::FeedbackState::new(),
            },
            path,
        )
    }
    #[test]
    fn concurrent_fixtures_are_isolated() {
        let first = fixture();
        let other = fixture();
        assert_ne!(first.1.0, other.1.0);
        drop(first);
        assert!(other.1.join("gear").exists());
    }
    #[test]
    fn neutral_pause_resume_disarm_and_final_restore() {
        let (mut aux, path) = fixture();
        aux.update(0, 20.).unwrap();
        assert_eq!(fs::read_to_string(path.join("led")).unwrap(), "0");
        assert_eq!(fs::read_to_string(path.join("gear")).unwrap(), "N");
        aux.update_rpm(1, 7000.).unwrap();
        assert_eq!(fs::read_to_string(path.join("led")).unwrap(), "10");
        aux.pause().unwrap();
        aux.update_rpm(2, 7000.).unwrap();
        assert_eq!(fs::read_to_string(path.join("led")).unwrap(), "0");
        aux.resume();
        assert_eq!(fs::read_to_string(path.join("led")).unwrap(), "0");
        aux.update_rpm(2, 7000.).unwrap();
        aux.disarm().unwrap();
        aux.resume();
        aux.update_rpm(3, 7000.).unwrap();
        assert_eq!(fs::read_to_string(path.join("led")).unwrap(), "0");
        let c = aux.counters();
        assert_eq!(
            (c.requested, c.limited, c.submitted, c.accepted),
            (5, 3, 3, 3)
        );
        aux.restore().unwrap();
        assert_eq!(fs::read_to_string(path.join("led")).unwrap(), "3");
        drop(aux);
        drop(path);
    }
}
