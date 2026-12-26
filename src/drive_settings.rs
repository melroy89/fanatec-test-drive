//! Garage selections for the next drive and per-wheel control profiles.
use super::*;
#[cfg(feature = "visual")]
use std::process::Command;

#[cfg(feature = "visual")]
#[derive(Clone, PartialEq)]
enum Controls {
    Keyboard,
    Wheel(PathBuf, bool),
}
#[cfg(feature = "visual")]
impl Controls {
    fn label(&self) -> String {
        match self {
            Self::Keyboard => "Keyboard".into(),
            Self::Wheel(path, ff) => {
                let resolved = path.canonicalize().ok();
                let node = resolved
                    .as_deref()
                    .unwrap_or(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .filter(|n| {
                        n.strip_prefix("event")
                            .is_some_and(|id| id.parse::<u32>().is_ok())
                    });
                let feedback = if *ff { "on" } else { "off" };
                match node {
                    Some(node) => format!("Fanatec {node} · FFB {feedback}"),
                    None => format!("Fanatec wheel · FFB {feedback}"),
                }
            }
        }
    }
}
#[cfg(feature = "visual")]
pub struct Settings {
    pub track: Track,
    pub road: physics::RoadCondition,
    controls: Controls,
    controller_label: String,
    pilot: bool,
    slot: u8,
    pub has_rpm_leds: bool,
    pub has_display: bool,
    pub rpm_leds: bool,
    pub gear_display: bool,
}
#[derive(Serialize, Deserialize)]
struct AuxAxisBinding {
    axis: Option<u16>,
    inverted: bool,
}
#[derive(Default, Serialize, Deserialize)]
struct Bindings {
    #[serde(default)]
    pedal_axes: Option<[u16; 2]>,
    #[serde(default)]
    clutch: Option<AuxAxisBinding>,
    #[serde(default)]
    handbrake: Option<AuxAxisBinding>,
    #[serde(default)]
    pedal_inversion: Option<[bool; 2]>,
    #[serde(default)]
    pedal_ranges: [PedalRange; 2],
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
#[cfg(feature = "visual")]
pub fn save(s: &Session) -> Result<()> {
    let device = &s
        .wheel
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("Select wheel input"))?
        .0;
    let path = profile(device, s.opts.profile)?;
    let data = Bindings {
        pedal_axes: Some([pedal_setting(s, 1).0, pedal_setting(s, 2).0]),
        handbrake: Some(AuxAxisBinding {
            axis: s.opts.handbrake_axis,
            inverted: s.handbrake_inverted,
        }),
        clutch: Some(AuxAxisBinding {
            axis: s.opts.clutch_axis,
            inverted: s.clutch_inverted,
        }),
        pedal_ranges: s.pedal_ranges,
        pedal_inversion: Some([s.opts.invert[1], s.opts.invert[2]]),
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
    let data: Bindings = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Bindings::default(),
        Err(e) => return Err(e.into()),
    };
    if !s.explicit_mapping
        && let Some(axes) = data.pedal_axes
    {
        s.opts.axes[1..3].copy_from_slice(&axes);
    }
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
    ensure!(
        data.pedal_ranges
            .iter()
            .all(|p| p.release <= 20 && (25..=100).contains(&p.full)),
        "invalid pedal range"
    );
    s.pedal_ranges = data.pedal_ranges;
    s.dead_degrees = data.dead_degrees;
    s.lock_degrees = data.lock_degrees;
    if !s.explicit_mapping
        && let Some(inverted) = data.pedal_inversion
    {
        s.opts.invert[1..3].copy_from_slice(&inverted);
    }
    if let Some(cal) = data.calibration {
        cal.validate()?;
        if s.calibration.is_none() && !s.explicit_mapping {
            s.calibration = Some(cal);
        }
    }
    let used = s
        .calibration
        .as_ref()
        .map_or(s.opts.axes.as_slice(), |c| c.axes.as_slice());
    if let Some(binding) = data.handbrake {
        if !s.explicit_handbrake {
            if let Some(axis) = binding
                .axis
                .filter(|axis| !used.contains(axis) && Some(*axis) != s.opts.clutch_axis)
                && w.0
                    .get_absinfo()?
                    .any(|(code, info)| code.0 == axis && info.maximum() > info.minimum())
            {
                s.opts.handbrake_axis = Some(axis);
            }
        }
        if s.opts.handbrake_axis == binding.axis {
            s.handbrake_inverted = binding.inverted;
        }
    }
    ensure!(
        !s.opts
            .handbrake_axis
            .is_some_and(|axis| used.contains(&axis)),
        "Handbrake axis already assigned"
    );
    let free = |code| !used.contains(&code) && s.opts.handbrake_axis != Some(code);
    if s.explicit_clutch {
        if let Some(axis) = s.opts.clutch_axis {
            ensure!(free(axis), "Clutch axis ABS {axis} is already assigned");
        }
    } else {
        let candidate = match data.clutch {
            Some(clutch) => {
                s.clutch_inverted = clutch.inverted;
                clutch.axis
            }
            None if !s.explicit_mapping && s.calibration.is_none() => match s.opts.profile {
                2 => Some(2),
                3 => Some(1),
                _ => None,
            },
            None => None,
        };
        if let Some(axis) = candidate.filter(|axis| free(*axis))
            && w.0
                .get_absinfo()?
                .any(|(code, info)| code.0 == axis && info.maximum() > info.minimum())
        {
            s.opts.clutch_axis = Some(axis);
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
#[cfg(feature = "visual")]
pub fn pedal_setting(s: &Session, pedal: usize) -> (u16, bool) {
    s.calibration
        .as_ref()
        .map_or((s.opts.axes[pedal], s.opts.invert[pedal]), |c| {
            (c.axes[pedal], c.inverted[pedal])
        })
}

#[cfg(feature = "visual")]
pub fn cycle_axis(s: &mut Session, pedal: usize) -> Result<()> {
    let axes: [u16; 3] = s
        .calibration
        .as_ref()
        .map_or_else(|| s.opts.axes[..].try_into().unwrap(), |c| c.axes);
    let current = if pedal == 4 {
        s.opts.handbrake_axis
    } else if pedal == 3 {
        s.opts.clutch_axis
    } else {
        Some(axes[pedal])
    };
    let mut choices = Vec::new();
    if pedal >= 3 {
        choices.push(None);
    }
    for &(code, low, high, _) in &s.garage_sample.axes {
        if low < high
            && !axes
                .iter()
                .enumerate()
                .any(|(i, a)| i != pedal && *a == code)
            && (pedal == 3 || Some(code) != s.opts.clutch_axis)
            && (pedal == 4 || Some(code) != s.opts.handbrake_axis)
        {
            choices.push(Some(code));
        }
    }
    ensure!(!choices.is_empty(), "No available pedal axes");
    let next = choices
        .iter()
        .position(|a| *a == current)
        .map_or(0, |i| (i + 1) % choices.len());
    let selected = choices[next];
    let previous = (
        s.opts.axes.clone(),
        s.calibration.clone(),
        s.opts.clutch_axis,
        s.opts.handbrake_axis,
    );
    if pedal == 4 {
        s.opts.handbrake_axis = selected;
    } else if pedal == 3 {
        s.opts.clutch_axis = selected;
    } else if let Some(code) = selected {
        s.opts.axes[pedal] = code;
        if let Some(c) = &mut s.calibration {
            let &(_, low, high, _) = s.garage_sample.axes.iter().find(|a| a.0 == code).unwrap();
            c.axes[pedal] = code;
            c.low[pedal] = low;
            c.high[pedal] = high;
        }
    }
    if let Err(e) = save(s) {
        (
            s.opts.axes,
            s.calibration,
            s.opts.clutch_axis,
            s.opts.handbrake_axis,
        ) = previous;
        return Err(e);
    }
    Ok(())
}
#[cfg(feature = "visual")]
pub fn toggle_pedal(s: &mut Session, pedal: usize) -> Result<()> {
    let inverted = if let Some(c) = &mut s.calibration {
        &mut c.inverted[pedal]
    } else {
        &mut s.opts.invert[pedal]
    };
    *inverted = !*inverted;
    if let Err(e) = save(s) {
        if let Some(c) = &mut s.calibration {
            c.inverted[pedal] = !c.inverted[pedal];
        } else {
            s.opts.invert[pedal] = !s.opts.invert[pedal];
        }
        return Err(e);
    }
    Ok(())
}
#[cfg(feature = "visual")]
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
#[cfg(feature = "visual")]
impl Settings {
    pub fn new(s: &Session) -> Self {
        let (has_rpm_leds, has_display) = s
            .opts
            .wheel
            .as_deref()
            .and_then(|p| garage::output_capabilities(p).ok())
            .unwrap_or_default();
        let controls = s.opts.wheel.clone().map_or(Controls::Keyboard, |p| {
            Controls::Wheel(p, s.backend != Backend::Trace)
        });
        Self {
            has_rpm_leds,
            has_display,
            track: s.opts.track,
            road: s
                .simulation
                .as_ref()
                .map_or(s.opts.road_condition, |sim| sim.config.road),
            pilot: s.pilot,
            slot: s.opts.profile,
            rpm_leds: s.opts.rpm_leds.unwrap_or(true),
            gear_display: s.opts.gear_display.unwrap_or(true),
            controller_label: controls.label(),
            controls,
        }
    }
    pub fn course(&mut self) {
        self.track = match self.track {
            Track::Circuit => Track::Handling,
            Track::Handling => Track::Proving,
            Track::Proving => Track::Classic,
            Track::Classic => Track::ClubOval,
            Track::ClubOval => Track::Circuit,
        };
    }
    pub fn mode(&mut self) {
        self.pilot = !self.pilot;
    }
    pub fn next_surface(&mut self) {
        use physics::RoadCondition::*;
        self.road = match self.road {
            Dry => Wet,
            Wet => Gravel,
            Gravel => Snow,
            Snow => Ice,
            Ice => Dry,
        };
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
        self.controller_label = self.controls.label();
        (self.has_rpm_leds, self.has_display) = match &self.controls {
            Controls::Keyboard => (false, false),
            Controls::Wheel(path, _) => garage::output_capabilities(path).unwrap_or_default(),
        };
    }
    pub fn value(&self, key: bevy::prelude::KeyCode) -> String {
        use bevy::prelude::KeyCode;
        match key {
            KeyCode::KeyO if !self.has_rpm_leds => "Unavailable".into(),
            KeyCode::KeyY if !self.has_display => "Unavailable".into(),
            KeyCode::KeyO => if self.rpm_leds { "On" } else { "Off" }.into(),
            KeyCode::KeyY => if self.gear_display { "On" } else { "Off" }.into(),
            KeyCode::F2 => instruments::course_name(self.track).to_string(),
            KeyCode::KeyR => instruments::road_name(self.road).into(),
            KeyCode::F3 => self.controller_label.clone(),
            KeyCode::F4 => if self.pilot { "Autopilot" } else { "Manual" }.into(),
            _ => match self.slot {
                1 => "Profile 1 · CSL DD · Two pedals".into(),
                2 => "Profile 2 · Three pedals".into(),
                _ => "Profile 3 · DD+ GT3 / V3".into(),
            },
        }
    }
    pub fn command(&self, s: &Session) -> Result<Command> {
        let mut cmd = Command::new(std::env::current_exe()?);
        cmd.args([
            "play",
            "--skip-title",
            "--track",
            self.track.to_possible_value().unwrap().get_name(),
            "--gain",
            &s.opts.gain.to_string(),
            "--profile",
            &self.slot.to_string(),
        ]);
        cmd.arg("--shift-feel").arg(s.opts.shift_feel.to_string());
        cmd.arg("--ffb-revision")
            .arg(s.opts.ffb_revision.to_string());
        cmd.arg("--condition-mode").arg(
            s.opts
                .condition_mode
                .to_possible_value()
                .unwrap()
                .get_name(),
        );
        if s.opts.gentler_throttle {
            cmd.arg("--gentler-throttle");
        }
        if s.opts.adaptive_rack {
            cmd.arg("--adaptive-rack");
        } else if s.opts.revision2_rack {
            cmd.arg("--revision2-rack");
        }
        if s.opts.rack_only {
            cmd.arg("--rack-only");
        }
        if s.opts.periodic_texture {
            cmd.arg("--periodic-texture");
        }
        if s.opts.legacy_physics {
            cmd.arg("--legacy-physics");
        }
        cmd.arg("--vehicle")
            .arg(s.opts.vehicle.to_possible_value().unwrap().get_name());
        cmd.arg("--differential")
            .arg(s.opts.differential.to_possible_value().unwrap().get_name());
        cmd.arg("--road-condition")
            .arg(self.road.to_possible_value().unwrap().get_name());
        if s.opts.lead_car {
            cmd.arg("--lead-car");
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
            } else {
                cmd.args(["--backend", "trace"]);
            }
            cmd.arg("--wheel").arg(path);
            if self.has_rpm_leds {
                cmd.arg(if self.rpm_leds {
                    "--rpm-leds"
                } else {
                    "--rpm-leds=false"
                });
            }
            if self.has_display {
                cmd.arg(if self.gear_display {
                    "--gear-display"
                } else {
                    "--gear-display=false"
                });
            }
            let same = s.opts.wheel.as_ref().and_then(|p| p.canonicalize().ok())
                == Some(path.canonicalize()?);
            if same && self.slot == s.opts.profile {
                if s.explicit_handbrake
                    && let Some(axis) = s.opts.handbrake_axis
                {
                    cmd.arg("--handbrake-axis").arg(axis.to_string());
                }
                if s.explicit_clutch
                    && let Some(axis) = s.opts.clutch_axis
                {
                    cmd.arg("--clutch-axis").arg(axis.to_string());
                }
                // A learned profile supplies ranges and inversions on the next launch.
                if (s.explicit_mapping || s.opts.calibration.is_some())
                    && (s.calibration.is_none() || !profile(&dev, self.slot)?.exists())
                {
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
        } else {
            cmd.arg("--keyboard");
        }
        for (enabled, flag) in [
            (s.opts.performance_panel, "--performance-panel"),
            (s.opts.performance_details, "--performance-details"),
            (
                s.opts.no_performance_telemetry,
                "--no-performance-telemetry",
            ),
        ] {
            if enabled {
                cmd.arg(flag);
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

#[cfg(all(test, feature = "visual"))]
mod tests {
    use super::*;

    #[test]
    fn surface_selection_applies_to_the_next_drive_only() {
        let mut s = crate::session_tests::session(true, false);
        s.opts.record = None;
        s.opts.out = None;
        let mut setup = Settings::new(&s);
        for road in ["wet", "gravel", "snow", "ice", "dry"] {
            setup.next_surface();
            let command = setup.command(&s).unwrap();
            let args: Vec<_> = command.get_args().collect();
            assert!(
                args.windows(2)
                    .any(|p| p[0] == "--road-condition" && p[1] == road)
            );
            assert_eq!(s.road(), physics::RoadCondition::Dry);
        }
    }
}
