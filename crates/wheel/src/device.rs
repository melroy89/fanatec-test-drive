use anyhow::{Context, Result, ensure};
use drive_sim::{Effect, Input};
use evdev::{Device, EventType, FFEffectCode, InputEvent};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
};
pub fn driver_identity(path: Option<&Path>) -> serde_json::Value {
    let module = path.and_then(|p| p.canonicalize().ok()).and_then(|p| {
        let name = p.file_name()?;
        Path::new("/sys/class/input")
            .join(name)
            .join("device/device/driver/module")
            .canonicalize()
            .ok()
    });
    let attr = |name: &str| {
        module
            .as_ref()
            .and_then(|p| fs::read_to_string(p.join(name)).ok())
            .map(|s| s.trim().to_owned())
    };
    serde_json::json!({"module":module.as_ref().and_then(|p|p.file_name()).and_then(|s|s.to_str()),"version":attr("version"),"srcversion":attr("srcversion"),"commit":null,"kernel":fs::read_to_string("/proc/sys/kernel/osrelease").ok().map(|s|s.trim().to_owned())})
}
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
        if let Some(c) = cal {
            c.validate()?;
        }
        let absinfo: Vec<_> = self.0.get_absinfo()?.collect();
        let axes = cal.map_or(axes, |c| c.axes);
        for (n, code) in axes.into_iter().enumerate() {
            let (_, a) = absinfo
                .iter()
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
            let x = ((f64::from(a.value()) - f64::from(a.minimum()))
                / (f64::from(a.maximum()) - f64::from(a.minimum())))
            .clamp(0., 1.);
            v[n] = if invert[n] { 1. - x } else { x }
        }
        Ok(Input {
            steer: v[0] * 2. - 1.,
            gas: v[1],
            brake: v[2],
            shift: 0,
            ..Default::default()
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum, serde::Serialize)]
pub enum Backend {
    Trace,
    Evdev,
    HidPid,
}
enum OutputBackend {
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
impl OutputBackend {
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
                let stopped =
                    d.send_events(&[InputEvent::new(EventType::FORCEFEEDBACK.0, *id as u16, 0)]);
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
                *id = -1;
                stopped?;
            }
            _ => {}
        }
        Ok(())
    }
    pub fn play(&mut self, e: Effect, signs: [bool; 2], playback: Playback) -> Result<()> {
        self.write_effect(e, signs, playback, None)
    }
    fn write_effect(
        &mut self,
        e: Effect,
        signs: [bool; 2],
        playback: Playback,
        continuous_start: Option<bool>,
    ) -> Result<()> {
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
                    if signs[0] {
                        e.coeff.saturating_neg()
                    } else {
                        e.coeff
                    },
                    if signs[1] {
                        e.coeff.saturating_neg()
                    } else {
                        e.coeff
                    },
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
                ff.replay.length = if continuous_start.is_some() {
                    continuous::LEASE_MS
                } else {
                    200
                };
                let envelope = if continuous_start.is_some() { 0 } else { 12 };
                let coeff = (i32::from(e.coeff) * i32::from(e.gain) / 100) as i16;
                let level = (i32::from(e.level) * i32::from(e.gain) / 100) as i16;
                // Linux ff_effect exposes its native union as aligned storage in libc.
                unsafe {
                    let u = ff.u.as_mut_ptr();
                    if kind == 0x51 {
                        let p = &mut *u.cast::<libc::ff_periodic_effect>();
                        p.waveform = wave;
                        p.period = e.period;
                        p.envelope.attack_length = envelope;
                        p.envelope.fade_length = envelope;
                        p.magnitude = level
                    } else if kind == 0x52 {
                        let p = &mut *u.cast::<libc::ff_constant_effect>();
                        p.envelope.attack_length = envelope;
                        p.envelope.fade_length = envelope;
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
                                c.right_saturation = if continuous_start.is_some() {
                                    coeff.unsigned_abs()
                                } else {
                                    768
                                };
                                c.left_saturation = c.right_saturation;
                            }
                        } else {
                            let c = &mut blocks[0];
                            c.right_coeff = if signs[0] {
                                coeff.saturating_neg()
                            } else {
                                coeff
                            };
                            c.left_coeff = if signs[1] {
                                coeff.saturating_neg()
                            } else {
                                coeff
                            };
                            c.right_saturation = if continuous_start.is_some() {
                                coeff.unsigned_abs()
                            } else {
                                768
                            };
                            c.left_saturation = c.right_saturation;
                        }
                    }
                    if libc::ioctl(d.as_raw_fd(), linux_raw_sys::ioctl::EVIOCSFF as _, &mut ff) < 0
                    {
                        return Err(std::io::Error::last_os_error().into());
                    }
                    *id = ff.id;
                }
                *k = e.kind;
                if continuous_start == Some(false) {
                    return Ok(());
                }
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
impl Drop for OutputBackend {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Counts driving commands at each boundary, not measured wheel torque or USB traffic.
/// `limited` counts requests processed by the limiter, including unchanged requests.
/// `clipped` counts changed requests. Lifecycle stops are counted separately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct FeedbackCounters {
    pub requested: u64,
    pub limited: u64,
    pub clipped: u64,
    pub submitted: u64,
    pub accepted: u64,
    pub stops: u64,
}
pub(crate) struct FeedbackState {
    pub counters: FeedbackCounters,
    pub armed: bool,
    pub paused: bool,
    pub resume_armed: bool,
}
impl FeedbackState {
    pub fn new() -> Self {
        Self {
            counters: FeedbackCounters::default(),
            armed: true,
            paused: false,
            resume_armed: false,
        }
    }
    pub fn pause(&mut self) -> bool {
        if self.paused {
            return false;
        }
        self.paused = true;
        self.resume_armed = self.armed;
        self.armed = false;
        true
    }
    pub fn resume(&mut self) {
        if self.paused {
            self.paused = false;
            self.armed = self.resume_armed;
            self.resume_armed = false;
        }
    }
    pub fn disarm(&mut self) {
        self.armed = false;
        self.resume_armed = false;
    }
}
pub struct Output {
    backend: OutputBackend,
    state: FeedbackState,
}
impl Output {
    pub fn open(mode: Backend, path: Option<&Path>, arm: bool) -> Result<Self> {
        Ok(Self {
            backend: OutputBackend::open(mode, path, arm)?,
            state: FeedbackState::new(),
        })
    }
    /// A caller-owned PID transport, useful for protocol fixtures and custom transports.
    /// Selecting a physical device through `open` retains its explicit opt-in checks.
    pub fn from_pid_transport(file: File) -> Self {
        Self {
            backend: OutputBackend::Pid(file, 0, 0),
            state: FeedbackState::new(),
        }
    }
    pub fn counters(&self) -> FeedbackCounters {
        self.state.counters
    }
    pub fn second_damper(&mut self) {
        self.backend.second_damper();
    }
    pub fn begin(&mut self) -> Result<()> {
        self.backend.begin()
    }
    pub fn stop(&mut self) -> Result<()> {
        self.state.counters.stops += 1;
        self.backend.stop()
    }
    pub fn pause(&mut self) -> Result<()> {
        if self.state.pause() {
            if let Err(e) = self.stop() {
                self.state.disarm();
                return Err(e);
            }
        }
        Ok(())
    }
    /// Restore the previous arming state without replaying an obsolete force request.
    pub fn resume(&mut self) {
        self.state.resume();
    }
    pub fn disarm(&mut self) -> Result<()> {
        self.state.disarm();
        self.stop()
    }
    /// Explicit deliberate rearming; paused output cannot be armed.
    pub fn rearm(&mut self) -> Result<()> {
        ensure!(!self.state.paused, "cannot arm paused output");
        self.state.armed = true;
        Ok(())
    }
    pub fn apply(&mut self, e: Effect, signs: [bool; 2]) -> Result<()> {
        self.play(e, signs, Playback::default())
    }
    pub fn play(&mut self, mut e: Effect, signs: [bool; 2], playback: Playback) -> Result<()> {
        self.state.counters.requested += 1;
        if self.state.paused || !self.state.armed {
            return Ok(());
        }
        self.state.counters.limited += 1;
        if e.gain > 100 {
            self.state.counters.clipped += 1;
            e.gain = 100;
        }
        if matches!(self.backend, OutputBackend::Trace) {
            return Ok(());
        }
        self.state.counters.submitted += 1;
        self.backend.play(e, signs, playback)?;
        self.state.counters.accepted += 1;
        Ok(())
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use std::{os::unix::net::UnixDatagram, time::Duration};
    fn effect() -> Effect {
        Effect {
            kind: 9,
            coeff: 3277,
            level: 0,
            period: 0,
            gain: 100,
        }
    }
    #[test]
    fn pause_resume_and_sticky_disarm_do_not_replay_stale_requests() {
        let (transport, reader) = UnixDatagram::pair().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let mut output = Output::from_pid_transport(std::os::fd::OwnedFd::from(transport).into());
        let read = || {
            let mut b = [0; 64];
            let n = reader.recv(&mut b).unwrap();
            b[..n].to_vec()
        };
        let empty = || {
            let mut b = [0; 64];
            assert!(reader.recv(&mut b).is_err());
        };
        output.apply(effect(), [false; 2]).unwrap();
        for _ in 0..3 {
            read();
        }
        output.pause().unwrap();
        assert_eq!(read(), [26, 9, 3, 0]);
        output.apply(effect(), [false; 2]).unwrap();
        output.pause().unwrap();
        empty();
        output.resume();
        empty(); // Resume never resends the force last seen before pause.
        output.apply(effect(), [false; 2]).unwrap();
        for _ in 0..3 {
            read();
        }
        output.disarm().unwrap();
        assert_eq!(read(), [26, 9, 3, 0]);
        output.apply(effect(), [false; 2]).unwrap();
        output.resume();
        output.apply(effect(), [false; 2]).unwrap();
        empty();
        output.rearm().unwrap();
        output
            .apply(
                Effect {
                    gain: 255,
                    ..effect()
                },
                [false; 2],
            )
            .unwrap();
        for _ in 0..3 {
            read();
        }
        assert_eq!(
            output.counters(),
            FeedbackCounters {
                requested: 6,
                limited: 3,
                clipped: 1,
                submitted: 3,
                accepted: 3,
                stops: 2
            }
        );
    }
    #[test]
    fn failed_writes_are_submitted_but_not_accepted_and_failed_pause_stays_disarmed() {
        let transport = OpenOptions::new().write(true).open("/dev/full").unwrap();
        let mut output = Output::from_pid_transport(transport);
        assert!(output.apply(effect(), [false; 2]).is_err());
        assert!(output.pause().is_err());
        output.resume();
        output.apply(effect(), [false; 2]).unwrap();
        let c = output.counters();
        assert_eq!(
            (c.requested, c.limited, c.submitted, c.accepted),
            (2, 1, 1, 0)
        );
    }
    #[test]
    fn trace_requests_are_not_reported_as_hardware_submission_or_acceptance() {
        let mut output = Output::open(Backend::Trace, None, false).unwrap();
        output.apply(effect(), [false; 2]).unwrap();
        let c = output.counters();
        assert_eq!(
            (c.requested, c.limited, c.submitted, c.accepted),
            (1, 1, 0, 0)
        );
    }
}

pub mod continuous;
