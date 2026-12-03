//! Garage selections for the next drive and per-wheel control profiles.
use super::*;
use std::process::Command;

#[derive(Clone, PartialEq)]
enum Controls {
    Keyboard,
    Wheel(PathBuf, bool),
}
pub struct Settings {
    track: Track,
    controls: Controls,
    pilot: bool,
    slot: u8,
}
#[derive(Default, Serialize, Deserialize)]
struct Bindings {
    #[serde(default)]
    damping: Option<[u8; 2]>,
    #[serde(default)]
    dead_degrees: u16,
    #[serde(default)]
    lock_degrees: u16,
    calibration: Option<calibrate::Calibration>,
    paddles: Vec<u16>,
}
fn profile(device: &evdev::Device, slot: u8) -> Result<PathBuf> {
    let root = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")))
        .ok_or_else(|| anyhow::anyhow!("No configuration directory"))?;
    let id = device.input_id();
    Ok(root.join("fanatec-test-drive").join(format!(
        "{:04x}-{:04x}-{slot}.json",
        id.vendor(),
        id.product()
    )))
}
pub fn save(s: &Session) -> Result<()> {
    let device = &s
        .wheel
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Select wheel input"))?
        .0;
    let path = profile(device, s.opts.profile)?;
    let data = Bindings {
        damping: Some(s.damping),
        dead_degrees: s.dead_degrees,
        lock_degrees: s.lock_degrees,
        calibration: s.calibration.clone(),
        paddles: s.opts.paddles.clone(),
    };
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, serde_json::to_vec_pretty(&data)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}
pub fn load(s: &mut Session) -> Result<()> {
    let Some(w) = &s.wheel else { return Ok(()) };
    if let Some(range) = s
        .opts
        .wheel
        .as_deref()
        .and_then(|p| garage::root(p).ok())
        .and_then(|p| fs::read_to_string(p.join("range")).ok())
        .and_then(|v| v.trim().parse::<u16>().ok())
        .filter(|n| *n >= 90)
    {
        s.physical_degrees = range;
    }
    let path = profile(&w.0, s.opts.profile)?;
    let bytes = match fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        result => result?,
    };
    let data: Bindings = serde_json::from_slice(&bytes)?;
    ensure!(
        data.dead_degrees <= 20
            && (data.lock_degrees == 0 || (90..=2520).contains(&data.lock_degrees)),
        "invalid steering response"
    );
    if s.replay.is_none()
        && let Some(v) = data.damping
    {
        ensure!(v.iter().all(|n| *n <= 100), "invalid damping");
        s.damping = v;
        s.tape.damping_changes.insert(0, v);
    }
    s.dead_degrees = data.dead_degrees;
    s.lock_degrees = data.lock_degrees;
    if let Some(cal) = data.calibration {
        cal.validate()?;
        if s.calibration.is_none()
            && s.opts.axes == [0, 1, 2]
            && s.opts.invert == [false, true, true]
        {
            s.calibration = Some(cal);
        }
    }
    ensure!(
        data.paddles.is_empty() || data.paddles.len() == 2,
        "Invalid paddle profile"
    );
    if s.opts.paddles.is_empty() {
        s.opts.paddles = data.paddles;
    }
    Ok(())
}
pub fn recording_directory() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")))
        .ok_or_else(|| anyhow::anyhow!("No session storage directory"))?
        .join("fanatec-test-drive");
    fs::create_dir_all(&base)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let dir = base.join(format!("drive-{stamp}"));
    fs::create_dir(&dir)?;
    Ok(dir)
}
impl Settings {
    pub fn new(s: &Session) -> Self {
        Self {
            track: s.opts.track,
            pilot: s.pilot,
            slot: s.opts.profile,
            controls: s.opts.wheel.clone().map_or(Controls::Keyboard, |p| {
                Controls::Wheel(p, s.opts.backend != Backend::Trace)
            }),
        }
    }
    pub fn course(&mut self) {
        self.track = match self.track {
            Track::Circuit => Track::Handling,
            Track::Handling => Track::Proving,
            Track::Proving => Track::Classic,
            Track::Classic => Track::Circuit,
        };
    }
    pub fn mode(&mut self) {
        self.pilot = !self.pilot;
    }
    pub fn slot(&mut self) {
        self.slot = self.slot % 3 + 1;
    }
    pub fn controls(&mut self) {
        let mut choices = vec![Controls::Keyboard];
        for p in nodes() {
            let Ok(d) = evdev::Device::open(&p) else {
                continue;
            };
            if d.supported_absolute_axes().is_none() {
                continue;
            }
            choices.push(Controls::Wheel(p.clone(), false));
            if d.supported_ff().is_some() {
                choices.push(Controls::Wheel(p, true));
            }
        }
        let current = match &self.controls {
            Controls::Wheel(p, ff) => {
                Controls::Wheel(p.canonicalize().unwrap_or_else(|_| p.clone()), *ff)
            }
            other => other.clone(),
        };
        let index = choices
            .iter()
            .position(|v| *v == current)
            .unwrap_or(choices.len() - 1);
        self.controls = choices[(index + 1) % choices.len()].clone();
    }
    pub fn value(&self, key: bevy::prelude::KeyCode) -> String {
        use bevy::prelude::KeyCode;
        match key {
            KeyCode::F2 => match self.track {
                Track::Circuit => "Alpine circuit",
                Track::Handling => "Handling course",
                Track::Proving => "Proving straight",
                Track::Classic => "Classic circuit",
            }
            .into(),
            KeyCode::F3 => match &self.controls {
                Controls::Keyboard => "Keyboard".into(),
                Controls::Wheel(p, ff) => format!(
                    "Fanatec {} · FFB {}",
                    p.file_name().unwrap_or_default().to_string_lossy(),
                    if *ff { "on" } else { "off" }
                ),
            },
            KeyCode::F4 => if self.pilot { "Autopilot" } else { "Manual" }.into(),
            _ => format!("Profile {}", self.slot),
        }
    }
    pub fn command(&self, s: &Session) -> Result<Command> {
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.args([
            "play",
            "--track",
            self.track.to_possible_value().unwrap().get_name(),
            "--gain",
            &s.opts.gain.to_string(),
            "--profile",
            &self.slot.to_string(),
        ]);
        if s.opts.legacy_physics {
            cmd.arg("--legacy-physics");
        }
        cmd.arg("--vehicle")
            .arg(s.opts.vehicle.to_possible_value().unwrap().get_name());
        cmd.arg("--differential")
            .arg(s.opts.differential.to_possible_value().unwrap().get_name());
        cmd.arg("--road-condition").arg(
            s.opts
                .road_condition
                .to_possible_value()
                .unwrap()
                .get_name(),
        );
        if s.opts.lead_car {
            cmd.arg("--lead-car");
        }
        for (flag, value) in [
            ("--clutch-axis", s.opts.clutch_axis),
            ("--handbrake-axis", s.opts.handbrake_axis),
        ] {
            if let Some(value) = value {
                cmd.arg(flag).arg(value.to_string());
            }
        }
        if self.pilot {
            cmd.arg("--pilot");
        }
        if let Controls::Wheel(path, ff) = &self.controls {
            let dev = evdev::Device::open(path)?;
            if *ff {
                ensure!(dev.supported_ff().is_some(), "Wheel lacks force feedback");
                cmd.arg("--backend")
                    .arg("evdev")
                    .arg("--device")
                    .arg(path)
                    .arg("--arm-hardware");
            }
            cmd.arg("--wheel").arg(path);
            let same = s.opts.wheel.as_ref().and_then(|p| p.canonicalize().ok())
                == Some(path.canonicalize()?);
            if same && self.slot == s.opts.profile {
                // A learned profile supplies ranges and inversions on the next launch.
                if s.calibration.is_none() || !profile(&dev, self.slot)?.exists() {
                    if let Some(p) = &s.opts.calibration {
                        cmd.arg("--calibration").arg(p);
                    }
                    cmd.arg("--axes").arg(
                        s.opts
                            .axes
                            .iter()
                            .map(u16::to_string)
                            .collect::<Vec<_>>()
                            .join(","),
                    );
                    cmd.arg("--invert").arg(
                        s.opts
                            .invert
                            .iter()
                            .map(bool::to_string)
                            .collect::<Vec<_>>()
                            .join(","),
                    );
                }
                if !s.opts.paddles.is_empty() {
                    cmd.arg("--paddles").arg(
                        s.opts
                            .paddles
                            .iter()
                            .map(u16::to_string)
                            .collect::<Vec<_>>()
                            .join(","),
                    );
                }
            }
        }
        if s.opts.out.is_some() || s.opts.record.is_some() {
            let base = s
                .opts
                .out
                .as_deref()
                .or(s.opts.record.as_deref())
                .and_then(Path::parent)
                .unwrap_or(Path::new("."));
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos();
            let dir = base.join(format!("drive-{stamp}"));
            fs::create_dir(&dir)?;
            cmd.arg("--out").arg(&dir);
            if s.opts.record.is_some() {
                cmd.arg("--record").arg(dir.join("lap.ftd"));
            }
            if s.opts.telemetry {
                cmd.arg("--telemetry");
            }
            if let Some(ch) = &s.opts.channels {
                if !ch.is_empty() {
                    cmd.arg("--channels")
                        .arg(ch.iter().map(|c| c.key()).collect::<Vec<_>>().join(","));
                }
            }
        }
        Ok(cmd)
    }
}
