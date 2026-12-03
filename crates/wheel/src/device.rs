use anyhow::{Context, Result, ensure};
use drive_sim::{Effect, Input};
use evdev::{Device, EventType, FFEffectCode, InputEvent};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};
pub fn nodes() -> Vec<PathBuf> {
    let mut out = vec![];
    for e in fs::read_dir("/sys/class/input")
        .into_iter()
        .flatten()
        .flatten()
    {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with("event")
            && fs::read_to_string(p.join("device/id/vendor"))
                .unwrap_or_default()
                .trim()
                == "0eb7"
        {
            out.push(Path::new("/dev/input").join(e.file_name()))
        }
    }
    out.sort();
    out
}
pub fn inspect(p: &Path) -> Result<serde_json::Value> {
    let d = Device::open(p)?;
    Ok(
        serde_json::json!({"path":p,"name":d.name(),"product":d.input_id().product(),"garage":crate::garage::root(p).ok().map(|r|crate::garage::snapshot(&r)),"buttons":format!("{:?}",d.supported_keys()),"axes":d.get_absinfo()?.map(|(c,a)|(c.0,a.minimum(),a.maximum(),a.value())).collect::<Vec<_>>(),"ff":format!("{:?}",d.supported_ff()),"module":fs::read_to_string("/sys/module/hid_fanatec/srcversion").ok().map(|s|s.trim().to_owned())}),
    )
}
pub struct Wheel(pub Device);
impl Wheel {
    pub fn read(
        &self,
        axes: [u16; 3],
        invert: [bool; 3],
        cal: Option<&crate::calibrate::Calibration>,
    ) -> Result<Input> {
        let mut v = [0.; 3];
        let axes = cal.map_or(axes, |c| c.axes);
        for (n, code) in axes.into_iter().enumerate() {
            let (_, a) = self
                .0
                .get_absinfo()?
                .find(|(c, _)| c.0 == code)
                .context("configured axis missing")?;
            if let Some(c) = cal {
                v[n] = c.value(n, a.value());
                if n == 0 {
                    v[n] = (v[n] + 1.) / 2.;
                }
                continue;
            }
            ensure!(a.maximum() > a.minimum(), "invalid axis range");
            let x = ((a.value() - a.minimum()) as f64 / (a.maximum() - a.minimum()) as f64)
                .clamp(0., 1.);
            v[n] = if invert[n] { 1. - x } else { x }
        }
        Ok(Input {
            steer: v[0] * 2. - 1.,
            gas: v[1],
            brake: v[2],
            shift: 0,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, serde::Serialize)]
pub enum Backend {
    Trace,
    Evdev,
    HidPid,
}
pub enum Output {
    Trace,
    Ev(Device, i16, u8),
    Pid(File, u8, u8),
}
fn send(f: &mut File, b: &[u8]) -> Result<()> {
    ensure!(f.write(b)? == b.len(), "short HID write");
    Ok(())
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Playback {
    /// Positive and negative coefficients for the X and Y condition blocks.
    pub blocks: Option<[[i16; 2]; 2]>,
    pub repeats: u8,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            blocks: None,
            repeats: 1,
        }
    }
}
impl Output {
    pub fn open(mode: Backend, path: Option<&Path>, arm: bool) -> Result<Self> {
        if mode == Backend::Trace {
            return Ok(Self::Trace);
        }
        ensure!(arm, "physical output requires --arm-hardware");
        let p = path.context("select --device explicitly")?.canonicalize()?;
        let name = p.file_name().context("missing device")?;
        match mode {
            Backend::Evdev => {
                let d = Device::open(&p)?;
                ensure!(
                    d.input_id().vendor() == 0xeb7 && d.supported_ff().is_some(),
                    "expected Fanatec FF evdev interface"
                );
                Ok(Self::Ev(d, -1, 0))
            }
            Backend::HidPid => {
                let sys = Path::new("/sys/class/hidraw").join(name).join("device");
                let id = fs::read_to_string(sys.join("uevent"))?;
                ensure!(
                    id.lines().any(|l| l == "HID_ID=0003:00000EB7:00000020")
                        && sys.join("driver").canonicalize()?.ends_with("fanatec"),
                    "expected CSL DD virtual PID device"
                );
                let desc = fs::read(sys.join("report_descriptor"))?;
                for report in [17, 19, 20, 21, 26] {
                    ensure!(
                        desc.windows(2).any(|p| p == [0x85, report]),
                        "missing PID report {report}"
                    )
                }
                let f = OpenOptions::new().read(true).write(true).open(p)?;
                Ok(Self::Pid(f, 0, 0))
            }
            _ => unreachable!(),
        }
    }
    pub fn second_damper(&mut self) {
        if let Self::Pid(_, _, bias) = self {
            *bias = 3;
        }
    }
    pub fn begin(&mut self) -> Result<()> {
        if let Self::Pid(f, _, _) = self {
            ensure!(
                unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
                "another simulator owns this wheel"
            );
            send(f, &[16, 8])?;
        }
        Ok(())
    }
    pub fn stop(&mut self) -> Result<()> {
        match self {
            Self::Trace => {}
            Self::Pid(f, k, bias) if *k != 0 => {
                send(f, &[26, *k + *bias, 3, 0])?;
                *k = 0
            }
            Self::Ev(d, id, _) if *id >= 0 => {
                d.send_events(&[InputEvent::new(EventType::FORCEFEEDBACK.0, *id as u16, 0)])?;
                let r = unsafe {
                    libc::ioctl(
                        d.as_raw_fd(),
                        linux_raw_sys::ioctl::EVIOCRMFF as _,
                        i32::from(*id),
                    )
                };
                if r < 0 {
                    return Err(std::io::Error::last_os_error().into());
                }
                *id = -1
            }
            _ => {}
        }
        Ok(())
    }
    pub fn apply(&mut self, e: Effect, signs: [bool; 2]) -> Result<()> {
        self.play(e, signs, Playback::default())
    }
    pub fn play(&mut self, e: Effect, signs: [bool; 2], playback: Playback) -> Result<()> {
        if matches!(self,Self::Ev(_,id,k) if *id>=0 && *k!=e.kind)
            | matches!(self,Self::Pid(_,k,_) if *k!=0 && *k!=e.kind)
        {
            self.stop()?
        }
        match self {
            Self::Trace => {}
            Self::Pid(f, k, bias) => {
                let id = e.kind + *bias;
                ensure!(
                    matches!(e.kind, 1 | 4 | 8..=11),
                    "installed HID PID handler implements sine only for periodic effects; use evdev for this waveform"
                );
                *k = e.kind;
                let mut set = [0u8; 19];
                set[..5].copy_from_slice(&[17, id, e.kind, 200, 0]);
                set[11] = e.gain;
                set[13] = 1;
                let signed = [
                    if signs[0] { -e.coeff } else { e.coeff },
                    if signs[1] { -e.coeff } else { e.coeff },
                ];
                let blocks = playback.blocks.unwrap_or([signed, [0, 0]]);
                let mut params = vec![];
                let mut second = vec![];
                match e.kind {
                    8..=11 => {
                        for axis in 0..if playback.blocks.is_some() { 2 } else { 1 } {
                            let buf = if axis == 0 { &mut params } else { &mut second };
                            buf.extend([19, id, axis as u8, 0, 0]);
                            for value in [blocks[axis][0], blocks[axis][1], 768, 768, 0] {
                                buf.extend(value.to_le_bytes());
                            }
                        }
                    }
                    1 => {
                        params.extend([20, id]);
                        params.extend(e.level.to_le_bytes())
                    }
                    _ => {
                        params.extend([21, id]);
                        params.extend(e.level.max(1).to_le_bytes());
                        params.extend([0, 0, 0]);
                        params.extend(e.period.to_le_bytes())
                    }
                }
                if e.kind >= 8 && (e.gain == 50 || e.coeff == 1638) {
                    send(f, &set)?;
                    send(f, &params)?;
                    if !second.is_empty() {
                        send(f, &second)?;
                    }
                } else {
                    send(f, &params)?;
                    if !second.is_empty() {
                        send(f, &second)?;
                    }
                    send(f, &set)?;
                }
                if matches!(e.kind, 1 | 4) {
                    send(f, &[18, id, 0, 0, 0, 0, 12, 0, 12, 0])?;
                }
                send(f, &[26, id, 1, playback.repeats])?
            }
            Self::Ev(d, id, k) => {
                let (kind, wave) = match e.kind {
                    1 => (0x52, 0),
                    3..=7 => (0x51, [0x58, 0x5a, 0x59, 0x5b, 0x5c][(e.kind - 3) as usize]),
                    8 => (0x53, 0),
                    9 => (0x55, 0),
                    10 => (0x56, 0),
                    11 => (0x54, 0),
                    _ => anyhow::bail!("unknown effect"),
                };
                let caps = d.supported_ff().context("no FF")?;
                ensure!(
                    caps.contains(FFEffectCode(kind))
                        && (wave == 0 || caps.contains(FFEffectCode(wave))),
                    "unsupported effect"
                );
                let mut ff: libc::ff_effect = unsafe { std::mem::zeroed() };
                ff.id = *id;
                ff.type_ = kind;
                ff.direction = 0x4000;
                ff.replay.length = 200;
                let coeff = (i32::from(e.coeff) * i32::from(e.gain) / 100) as i16;
                let level = (i32::from(e.level) * i32::from(e.gain) / 100) as i16;
                // Linux ff_effect exposes its native union as aligned storage in libc.
                unsafe {
                    let u = ff.u.as_mut_ptr();
                    if kind == 0x51 {
                        let p = &mut *u.cast::<libc::ff_periodic_effect>();
                        p.waveform = wave;
                        p.period = e.period;
                        p.envelope.attack_length = 12;
                        p.envelope.fade_length = 12;
                        p.magnitude = level
                    } else if kind == 0x52 {
                        let p = &mut *u.cast::<libc::ff_constant_effect>();
                        p.envelope.attack_length = 12;
                        p.envelope.fade_length = 12;
                        p.level = level
                    } else {
                        let blocks = std::slice::from_raw_parts_mut(
                            u.cast::<libc::ff_condition_effect>(),
                            2,
                        );
                        if let Some(raw) = playback.blocks {
                            for (c, pair) in blocks.iter_mut().zip(raw) {
                                let scale =
                                    |v: i16| (i32::from(v) * i32::from(e.gain) / 100) as i16;
                                c.right_coeff = scale(pair[0]);
                                c.left_coeff = scale(pair[1]);
                                c.right_saturation = 768;
                                c.left_saturation = 768;
                            }
                        } else {
                            let c = &mut blocks[0];
                            c.right_coeff = if signs[0] { -coeff } else { coeff };
                            c.left_coeff = if signs[1] { -coeff } else { coeff };
                            c.right_saturation = 768;
                            c.left_saturation = 768;
                        }
                    }
                    if libc::ioctl(d.as_raw_fd(), linux_raw_sys::ioctl::EVIOCSFF as _, &mut ff) < 0
                    {
                        return Err(std::io::Error::last_os_error().into());
                    }
                }
                *id = ff.id;
                *k = e.kind;
                d.send_events(&[InputEvent::new(
                    EventType::FORCEFEEDBACK.0,
                    *id as u16,
                    i32::from(playback.repeats),
                )])?;
            }
        }
        Ok(())
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}
