mod report;
use drive_sim as sim;
use drive_wheel::{calibrate, device, garage, usb};
#[cfg(feature = "visual")]
mod circuit_art;
#[cfg(feature = "visual")]
mod drive_settings;
#[cfg(feature = "visual")]
mod instruments;
#[cfg(feature = "visual")]
mod visual;
use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand, ValueEnum};
use device::*;
use serde::{Deserialize, Serialize};
use sim::*;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
#[derive(Parser)]
#[command(version, about = "Native Linux driving and wheel test bench")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Write one wheelbase tuning setting and verify its readback.
    Tune {
        event: PathBuf,
        name: String,
        value: i32,
    },
    Plot {
        run: PathBuf,
        output: PathBuf,
        #[arg(long)]
        distance: bool,
    },
    Calibrate {
        event: PathBuf,
        profile: PathBuf,
    },
    Garage {
        event: PathBuf,
    },
    VerifyUsb {
        file: PathBuf,
        #[arg(long)]
        device: PathBuf,
        #[arg(long, value_delimiter = ',', default_value = "0,1,2,1,0")]
        expected: Vec<u8>,
    },
    Devices,
    Play(Options),
    Run(Options),
    Replay {
        file: PathBuf,
        #[command(flatten)]
        options: Options,
    },
    Compare {
        baseline: PathBuf,
        candidate: PathBuf,
    },
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, ValueEnum)]
enum Scenario {
    Lap,
    RegressionSuite,
    ConditionGain,
    CoefficientScaling,
    Signs,
    Stationary,
    Mix,
    Lifecycle,
    SpringGain,
    SignedBoundaries,
}
#[derive(Args, Clone)]
struct Options {
    #[arg(long, value_enum, default_value = "circuit", alias = "course")]
    track: Track,
    #[arg(long, value_enum, default_value = "lap")]
    scenario: Scenario,
    #[arg(long)]
    headless: bool,
    /// Open the graphical garage when the game starts.
    #[arg(long, conflicts_with = "headless")]
    garage: bool,
    #[arg(long)]
    pilot: bool,
    #[arg(long)]
    ticks: Option<u32>,
    #[arg(long, value_enum, default_value = "trace")]
    backend: Backend,
    #[arg(long)]
    device: Option<PathBuf>,
    #[arg(long)]
    arm_hardware: bool,
    #[arg(long)]
    signed_hardware: bool,
    #[arg(long)]
    wheel: Option<PathBuf>,
    #[arg(long)]
    calibration: Option<PathBuf>,
    /// Per-wheel garage binding profile.
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u8).range(1..=3))]
    profile: u8,
    #[arg(long, value_delimiter = ',')]
    paddles: Vec<u16>,
    #[arg(long,default_value_t=100,value_parser=clap::value_parser!(u8).range(0..=100))]
    gain: u8,
    #[arg(long,value_parser=clap::value_parser!(u8).range(1..=11))]
    solo: Option<u8>,
    #[arg(long)]
    rpm_leds: bool,
    #[arg(long)]
    gear_display: bool,
    #[arg(long, value_delimiter = ',', default_value = "0,1,2")]
    axes: Vec<u16>,
    #[arg(long, value_delimiter = ',', default_value = "false,true,true")]
    invert: Vec<bool>,
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long)]
    record: Option<PathBuf>,
    #[arg(long)]
    ghost: Option<PathBuf>,
    #[arg(long)]
    telemetry: bool,
    /// Select individual signals for the JSONL log (default: complete frames).
    #[arg(long, value_enum, value_delimiter = ',')]
    channels: Option<Vec<report::Channel>>,
    /// Optional pre-authorized monitor path for garage capture.
    #[arg(long)]
    monitor_source: Option<PathBuf>,
    #[arg(long,requires_all=["out","arm_hardware","device"])]
    usbmon: Option<PathBuf>,
    #[arg(long, value_delimiter = ',', requires = "usbmon")]
    expected_usb: Vec<u8>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Tape {
    #[serde(default)]
    damping_changes: std::collections::BTreeMap<u64, [u8; 2]>,
    #[serde(default)]
    changes: std::collections::BTreeMap<u64, (u8, Option<u8>)>,
    gain: u8,
    solo: Option<u8>,
    version: u32,
    hz: u32,
    track: Track,
    scenario: Scenario,
    inputs: Vec<Input>,
}
// Samples on either side of the first and central rounding transitions in 4- and 8-bit mode.
const BOUNDARIES: [i16; 12] = [
    0, 64, 65, 1092, 1093, 16383, 16384, -64, -1093, -16384, 32767, -32768,
];
#[derive(Serialize)]
struct BenchPhase {
    index: u64,
    effect: Effect,
    playback: Playback,
    stop: bool,
}
fn bench_phase(scenario: Scenario, tick: u64) -> BenchPhase {
    let mut effect = Effect {
        kind: 9,
        coeff: 3277,
        level: 0,
        period: 0,
        gain: 100,
    };
    let (index, blocks, repeats, stop) = match scenario {
        Scenario::Lifecycle => {
            // 200 ms each: issue two iterations, update, erase, then reuse the same slot for three.
            let i = tick / 30;
            let phase = i % 8;
            (
                i,
                [[1638 + 200 * phase as i16, 3100], [500, 900]],
                if phase < 4 { 2 } else { 3 },
                matches!(phase, 2 | 3 | 6 | 7),
            )
        }
        Scenario::SpringGain => {
            let i = tick / 90;
            effect.kind = 8;
            effect.gain = [0, 50, 50, 100, 50, 0][(i % 6) as usize];
            (i, [[3277, 1638], [8192, 4096]], 1, false)
        }
        Scenario::SignedBoundaries => {
            let i = tick / 90;
            let n = i as usize % BOUNDARIES.len();
            effect.kind = 9 + ((i as usize / BOUNDARIES.len()) % 3) as u8;
            let v = BOUNDARIES[n];
            let w = BOUNDARIES[BOUNDARIES.len() - 1 - n];
            (i, [[v, w], [w, v]], 1, false)
        }
        _ => unreachable!(),
    };
    BenchPhase {
        index,
        effect,
        playback: Playback {
            blocks: Some(blocks),
            repeats,
        },
        stop,
    }
}
struct Session {
    damping: [u8; 2],
    dead_degrees: u16,
    lock_degrees: u16,
    physical_degrees: u16,
    car: Car,
    opts: Options,
    tape: Tape,
    replay: Option<Vec<Input>>,
    ghost: Option<(Car, Vec<Input>)>,
    output: Output,
    resistance: Vec<Output>,
    wheel: Option<Wheel>,
    calibration: Option<calibrate::Calibration>,
    paddle_down: [bool; 2],
    aux: Option<garage::Aux>,
    hash: blake3::Hasher,
    stream: Option<fs::File>,
    calls: u64,
    prev: Effect,
    armed: bool,
    done: bool,
    pilot: bool,
    last_send: Option<Instant>,
    last_phase: Option<u64>,
    cancel: Arc<AtomicBool>,
    limit: u64,
    input: Input,
    previous: Car,
    laps: Vec<u64>,
    sectors: Vec<u64>,
    detail: String,
    capture: Option<usb::Capture>,
    captured_files: Vec<PathBuf>,
    skipped: std::collections::BTreeSet<u8>,
}
fn load(p: &Path) -> Result<Tape> {
    let t: Tape = serde_json::from_slice(&fs::read(p)?)?;
    ensure!(
        t.version == 1
            && t.hz == HZ
            && !t.inputs.is_empty()
            && t.gain <= 100
            && t.damping_changes
                .iter()
                .all(|(tick, values)| *tick < t.inputs.len() as u64
                    && values.iter().all(|n| *n <= 100))
            && t.changes
                .iter()
                .all(|(tick, (gain, solo))| *tick < t.inputs.len() as u64
                    && *gain <= 100
                    && solo.is_none_or(|k| matches!(k, 1 | 3..=11)))
            && t.inputs.iter().all(|i| (-1.0..=1.).contains(&i.steer)
                && (0.0..=1.).contains(&i.gas)
                && (0.0..=1.).contains(&i.brake)
                && (-1..=1).contains(&i.shift)),
        "incompatible or invalid recording"
    );
    Ok(t)
}
impl Session {
    fn new(mut opts: Options, replay: Option<Tape>, auto: bool) -> Result<Self> {
        if let Some(t) = &replay {
            opts.track = t.track;
            opts.gain = t.gain;
            opts.solo = t.solo;
            opts.scenario = t.scenario
        }
        ensure!(
            opts.axes.len() == 3 && opts.invert.len() == 3,
            "specify three axes and inversions"
        );
        ensure!(
            opts.paddles.is_empty() || opts.paddles.len() == 2,
            "provide downshift,upshift key codes"
        );
        let calibration = opts
            .calibration
            .as_ref()
            .map(|p| -> Result<_> {
                let c: calibrate::Calibration = serde_json::from_slice(&fs::read(p)?)?;
                c.validate()?;
                Ok(c)
            })
            .transpose()?;
        let wheel = opts.wheel.as_ref().map(DeviceOpen::wheel).transpose()?;
        let aux = if opts.rpm_leds || opts.gear_display {
            Some(garage::Aux::open(
                opts.wheel
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("select --wheel for auxiliary output"))?,
                opts.rpm_leds,
                opts.gear_display,
            )?)
        } else {
            None
        };
        ensure!(
            !matches!(opts.scenario, Scenario::Signs | Scenario::SignedBoundaries)
                || opts.backend == Backend::Trace
                || opts.signed_hardware,
            "signed hardware scenario requires --signed-hardware"
        );
        ensure!(
            opts.solo.is_none_or(|k| matches!(k, 1 | 3..=11)),
            "unknown effect type"
        );
        let mut output = Output::open(opts.backend, opts.device.as_deref(), opts.arm_hardware)?;
        let resistance = if opts.scenario == Scenario::Mix {
            let mut second = Output::open(opts.backend, opts.device.as_deref(), opts.arm_hardware)?;
            second.second_damper();
            vec![second]
        } else if opts.scenario == Scenario::Lap {
            (0..3)
                .map(|_| Output::open(opts.backend, opts.device.as_deref(), opts.arm_hardware))
                .collect::<Result<Vec<_>>>()?
        } else {
            vec![]
        };
        let limit = replay.as_ref().map(|t| t.inputs.len() as u64).unwrap_or(
            opts.ticks.map(u64::from).unwrap_or(match opts.scenario {
                Scenario::Lap => {
                    if auto {
                        18000
                    } else {
                        u64::MAX
                    }
                }
                Scenario::RegressionSuite => 3600,
                Scenario::Lifecycle => 480,
                Scenario::SpringGain => 540,
                Scenario::SignedBoundaries => 90 * BOUNDARIES.len() as u64 * 3,
                Scenario::ConditionGain
                | Scenario::CoefficientScaling
                | Scenario::Signs
                | Scenario::Stationary
                | Scenario::Mix => 1080,
            }),
        );
        ensure!(limit > 0, "empty run");
        let stream = if let Some(p) = &opts.out {
            fs::create_dir_all(p)?;
            if opts.telemetry {
                Some(fs::File::create(p.join("telemetry.jsonl"))?)
            } else {
                None
            }
        } else {
            None
        };
        let capture = if let Some(source) = &opts.usbmon {
            ensure!(
                opts.backend != Backend::Trace
                    && !opts.expected_usb.is_empty()
                    && matches!(
                        opts.scenario,
                        Scenario::ConditionGain | Scenario::CoefficientScaling
                    ),
                "USB qualification needs a resistance scenario, hardware backend and --expected-usb"
            );
            Some(usb::Capture::start(
                source,
                &opts.out.as_ref().unwrap().join("wheel.usbmon"),
                opts.device.as_ref().unwrap(),
            )?)
        } else {
            None
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        ctrlc::set_handler(move || c.store(true, Ordering::Relaxed))?;
        let gain = opts.gain;
        let solo = opts.solo;
        let track = opts.track;
        let scenario = opts.scenario;
        let armed = opts.backend != Backend::Trace;
        let pilot = auto || opts.pilot;
        let ghost = opts
            .ghost
            .as_deref()
            .map(load)
            .transpose()?
            .map(|t| (Car::new(t.track), t.inputs));
        ensure!(
            ghost.as_ref().is_none_or(|(c, _)| c.track == track),
            "ghost track mismatch"
        );
        output.begin()?;
        Ok(Self {
            damping: [100; 2],
            dead_degrees: 0,
            lock_degrees: 0,
            physical_degrees: 900,
            car: Car::new(track),
            opts,
            tape: Tape {
                damping_changes: replay
                    .as_ref()
                    .map(|t| t.damping_changes.clone())
                    .unwrap_or_default(),
                changes: replay
                    .as_ref()
                    .map(|t| t.changes.clone())
                    .unwrap_or_default(),
                gain,
                solo,
                version: 1,
                hz: HZ,
                track,
                scenario,
                inputs: vec![],
            },
            replay: replay.map(|t| t.inputs),
            ghost,
            output,
            resistance,
            wheel,
            calibration,
            paddle_down: [false; 2],
            aux,
            hash: blake3::Hasher::new(),
            stream,
            calls: 0,
            prev: bench(0),
            armed,
            done: false,
            pilot,
            last_send: None,
            last_phase: None,
            cancel,
            limit,
            input: Input::default(),
            previous: Car::new(track),
            laps: vec![],
            sectors: vec![],
            detail: String::new(),
            capture,
            captured_files: vec![],
            skipped: Default::default(),
        })
    }
    fn disarm(&mut self) -> Result<()> {
        self.armed = false;
        let mut result = self.output.stop();
        for output in &mut self.resistance {
            let stopped = output.stop();
            if result.is_ok() {
                result = stopped;
            }
        }
        result
    }
    fn step(&mut self, keys: Input) -> Result<()> {
        if self.done {
            return Ok(());
        }
        if self.cancel.load(Ordering::Relaxed) {
            self.disarm()?;
            self.done = true;
            self.detail = "interrupted".into();
            return Ok(());
        }
        let tick = self.car.tick;
        if let Some(v) = self.tape.damping_changes.get(&tick) {
            self.damping = *v;
        }
        if let Some(&(gain, solo)) = self.tape.changes.get(&tick) {
            self.opts.gain = gain;
            self.opts.solo = solo;
        }
        self.input = if let Some(t) = &self.replay {
            t[tick as usize]
        } else if self.pilot {
            self.car.pilot()
        } else if let Some(w) = &self.wheel {
            w.read(
                self.opts.axes[..].try_into()?,
                self.opts.invert[..].try_into()?,
                self.calibration.as_ref(),
            )?
        } else {
            keys
        };
        if (self.dead_degrees != 0 || self.lock_degrees != 0)
            && self.wheel.is_some()
            && !self.pilot
            && self.replay.is_none()
        {
            let lock = if self.lock_degrees == 0 {
                self.physical_degrees
            } else {
                self.lock_degrees
            };
            let half = f64::from(lock) / 2.;
            let dead = f64::from(self.dead_degrees);
            let degrees = self.input.steer.abs() * f64::from(self.physical_degrees) / 2.;
            self.input.steer =
                self.input.steer.signum() * ((degrees - dead) / (half - dead)).clamp(0., 1.);
        }
        if !self.pilot && self.replay.is_none() {
            if let Some(w) = &self.wheel {
                if self.opts.paddles.len() == 2 {
                    let keys = w.0.get_key_state()?;
                    for n in 0..2 {
                        let down = keys.contains(evdev::KeyCode(self.opts.paddles[n]));
                        if down && !self.paddle_down[n] {
                            self.input.shift = if n == 0 { -1 } else { 1 }
                        }
                        self.paddle_down[n] = down
                    }
                }
            }
        }
        if self.opts.scenario == Scenario::Stationary {
            self.input.gas = 0.;
            self.input.brake = 1.;
        }
        if self.opts.record.is_some() {
            self.tape.inputs.push(self.input)
        }
        self.previous = self.car.clone();
        let last = self.car.s;
        let road = self.car.step(self.input);
        let mut e = match self.opts.scenario {
            Scenario::Lap => road,
            Scenario::Lifecycle | Scenario::SpringGain | Scenario::SignedBoundaries => {
                bench_phase(self.opts.scenario, tick).effect
            }
            Scenario::Signs => Effect {
                kind: 8 + (tick / 240 % 4) as u8,
                coeff: 3277,
                level: 0,
                period: 0,
                gain: 100,
            },
            Scenario::Mix => Effect {
                kind: 9,
                coeff: 3277,
                level: 0,
                period: 0,
                gain: 50,
            },
            Scenario::Stationary => Effect {
                kind: self.opts.solo.unwrap_or(9),
                coeff: 3277,
                level: 180,
                period: 80,
                gain: 100,
            },
            Scenario::CoefficientScaling => Effect {
                kind: 9 + (tick / 360 % 3) as u8,
                coeff: [0, 1638, 3277, 8192][(tick / 90 % 4) as usize],
                level: 0,
                period: 0,
                gain: 100,
            },
            _ => bench(tick),
        };
        e.gain = (u16::from(e.gain) * u16::from(self.opts.gain) / 100) as u8;
        if self.opts.solo.is_some_and(|k| k != e.kind) {
            e.gain = 0;
        }
        if self.car.track.segment(last) != self.car.track.segment(self.car.s)
            || (self.car.track.open_lane() && last < LENGTH && self.car.s >= LENGTH)
        {
            self.sectors.push(self.car.tick)
        }
        if (last / LENGTH).floor() != (self.car.s / LENGTH).floor() {
            self.laps.push(self.car.tick)
        }
        if let Some((g, inputs)) = &mut self.ghost {
            if let Some(i) = inputs.get(tick as usize) {
                g.step(*i);
            }
        }
        let sign_pair = if self.opts.scenario == Scenario::Signs {
            [(tick / 60) % 2 != 0, (tick / 120) % 2 != 0]
        } else {
            [false; 2]
        };
        let conditions: Vec<_> = if self.opts.scenario == Scenario::Mix {
            vec![Effect {
                kind: 9,
                coeff: 1638,
                level: 0,
                period: 0,
                gain: if tick % 240 < 120 { self.opts.gain } else { 0 },
            }]
        } else if self.opts.scenario == Scenario::Lap {
            [9, 10, 11]
                .into_iter()
                .map(|kind| {
                    let ice = self.car.contacts.contains(&Surface::Ice);
                    let coeff = match kind {
                        9 => {
                            (1638. * (f64::from(self.damping[0]) / 100.)
                                + self.car.speed * 70. * (f64::from(self.damping[1]) / 100.))
                                as i16
                        }
                        10 => 1638,
                        _ => {
                            if ice {
                                300
                            } else {
                                3277
                            }
                        }
                    };
                    Effect {
                        kind,
                        coeff,
                        level: 0,
                        period: 0,
                        gain: if self.opts.solo.is_none_or(|k| k == kind) {
                            self.opts.gain
                        } else {
                            0
                        },
                    }
                })
                .collect()
        } else {
            vec![]
        };
        self.hash.update(&serde_json::to_vec(&(
            &self.car,
            &e,
            &conditions,
            &sign_pair,
        ))?);
        let phase = matches!(
            self.opts.scenario,
            Scenario::Lifecycle | Scenario::SpringGain | Scenario::SignedBoundaries
        )
        .then(|| bench_phase(self.opts.scenario, tick));
        if let Some(cmd) = &phase {
            self.hash.update(&serde_json::to_vec(cmd)?);
        }
        self.prev = e;
        if self.armed && tick % 6 == 0 {
            let now = Instant::now();
            if self
                .last_send
                .is_some_and(|s| now.duration_since(s) > Duration::from_millis(300))
            {
                self.disarm()?;
                anyhow::bail!("hardware command deadline missed")
            }
            if self
                .last_send
                .is_none_or(|s| now.duration_since(s) >= Duration::from_millis(35))
            {
                let unsupported =
                    self.opts.backend == Backend::HidPid && matches!(e.kind, 3 | 5..=7);
                if unsupported && self.opts.scenario == Scenario::RegressionSuite {
                    self.output.stop()?;
                    self.skipped.insert(e.kind);
                } else if let Some(cmd) = &phase {
                    if self.opts.scenario != Scenario::Lifecycle
                        || self.last_phase != Some(cmd.index)
                    {
                        if cmd.stop {
                            self.output.stop()?
                        } else {
                            self.output.play(e, sign_pair, cmd.playback)?;
                        }
                        self.calls += 1;
                        self.last_phase = Some(cmd.index);
                    }
                } else {
                    self.output.apply(e, sign_pair)?;
                    self.calls += 1;
                }
                for (out, condition) in self.resistance.iter_mut().zip(&conditions) {
                    out.apply(*condition, [false; 2])?;
                    self.calls += 1;
                }
                self.last_send = Some(now)
            }
        }
        if self.car.tick % 12 == 0 {
            if let Some(a) = &mut self.aux {
                a.update(self.car.gear, self.car.speed)?
            }
        }
        if let Some(f) = self.stream.as_mut().filter(|_| self.opts.telemetry) {
            let frame = if let Some(channels) = &self.opts.channels {
                let values: std::collections::BTreeMap<_, _> = channels
                    .iter()
                    .map(|c| (c.key(), c.value(&self.car, self.input, e)))
                    .collect();
                serde_json::json!({"tick":self.car.tick,"distance_m":self.car.metres,"channels":values})
            } else {
                serde_json::json!({"state":self.car,"input":self.input,"request":e,"conditions":conditions,"bench":phase,"coefficient_signs":sign_pair,"accepted_batches":self.calls,"alignment_clipped":self.car.alignment_clipped})
            };
            serde_json::to_writer(&mut *f, &frame)?;
            writeln!(f)?
        }
        self.done = (self.opts.track.open_lane()
            && self.opts.scenario == Scenario::Lap
            && self.replay.is_none()
            && !self.laps.is_empty())
            || self.car.tick >= self.limit
            || (self.pilot
                && self.replay.is_none()
                && self.opts.ticks.is_none()
                && self.opts.scenario == Scenario::Lap
                && !self.laps.is_empty());
        if self.done {
            if self.pilot
                && self.opts.scenario == Scenario::Lap
                && self.opts.ticks.is_none()
                && self.laps.is_empty()
            {
                self.detail = "lap deadline exceeded".into();
            }
            self.disarm()?
        }
        Ok(())
    }
    #[cfg(feature = "visual")]
    fn toggle_capture(&mut self) -> Result<String> {
        ensure!(
            self.opts.usbmon.is_none(),
            "CLI qualification capture runs until session end"
        );
        if let Some(mut cap) = self.capture.take() {
            cap.finish()?;
            return Ok(format!("Saved {}", cap.path.display()));
        }
        let dir = self
            .opts
            .out
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Start with --out to save USB captures"))?;
        let device = self
            .opts
            .device
            .as_deref()
            .or(self.opts.wheel.as_deref())
            .ok_or_else(|| anyhow::anyhow!("Select --wheel or --device"))?;
        let (bus, _) = usb::address(device)?;
        let source = self
            .opts
            .monitor_source
            .clone()
            .unwrap_or_else(|| format!("/sys/kernel/debug/usb/usbmon/{bus}u").into());
        let path = dir.join(format!(
            "wheel-{}-{}.usbmon",
            self.car.tick,
            self.captured_files.len()
        ));
        let cap = usb::Capture::record(&source, &path, device)?;
        self.capture = Some(cap);
        self.captured_files.push(path);
        Ok(format!("Recording wheel traffic on USB bus {bus}"))
    }
    fn finish(&mut self) -> Result<()> {
        if let Err(e) = self.disarm() {
            if self.detail.is_empty() {
                self.detail = format!("stop failed: {e}");
            }
        }
        if let Some(mut a) = self.aux.take() {
            if let Err(e) = a.restore() {
                self.detail += &format!("; accessory restoration failed: {e}");
            }
        }
        if let Some(p) = &self.opts.record {
            let samples = self.tape.inputs.len() as u64;
            self.tape.changes.retain(|tick, _| *tick < samples);
            self.tape.damping_changes.retain(|tick, _| *tick < samples);
            fs::write(p, serde_json::to_vec(&self.tape)?)?
        }
        let mut usb_evidence = serde_json::json!("unmeasured");
        if let Some(mut cap) = self.capture.take() {
            std::thread::sleep(Duration::from_millis(80));
            let result = cap.finish().and_then(|_| {
                if self.opts.usbmon.is_some() {
                    Ok(serde_json::to_value(usb::verify(
                        &cap.path,
                        cap.bus,
                        cap.device,
                        &self.opts.expected_usb,
                    )?)?)
                } else {
                    Ok(serde_json::json!({"capture":cap.path}))
                }
            });
            match result {
                Ok(data) => usb_evidence = data,
                Err(e) => {
                    usb_evidence = serde_json::json!({"error":e.to_string()});
                    self.detail = format!("USB verification failed: {e}");
                }
            }
        }
        let summary = serde_json::json!({"version":1,"ticks":self.car.tick,"track":self.car.track,"scenario":self.opts.scenario,"hash":self.hash.finalize().to_hex().as_str(),"backend":self.opts.backend,"accepted_batches":self.calls,"lap_ticks":self.laps,"sector_ticks":self.sectors,"distance_m":self.car.metres,"device":self.opts.device,"wheel":self.opts.wheel,"gain":self.opts.gain,"solo":self.opts.solo,"unsupported_pid_types":self.skipped,"device_snapshot":self.opts.wheel.as_ref().and_then(|p|inspect(p).ok()).or_else(||{let addr=usb::address(self.opts.device.as_deref()?).ok()?;nodes().iter().find(|p|usb::address(p).ok()==Some(addr)).and_then(|p|inspect(p).ok())}),"driver_srcversion":fs::read_to_string("/sys/module/hid_fanatec/srcversion").ok().map(|v|v.trim().to_owned()),"status":if self.detail.is_empty(){"completed"}else{&self.detail},"capture_files":self.captured_files,"usb":usb_evidence,"torque":"unmeasured"});
        let json = serde_json::to_string_pretty(&summary)?;
        if let Some(p) = &self.opts.out {
            fs::write(p.join("summary.json"), &json)?
        }
        println!("{json}");
        ensure!(self.detail.is_empty(), "{}", self.detail);
        Ok(())
    }
}
struct DeviceOpen;
impl DeviceOpen {
    fn wheel(p: &PathBuf) -> Result<Wheel> {
        let d = evdev::Device::open(p)?;
        ensure!(d.input_id().vendor() == 0xeb7, "expected Fanatec input");
        Ok(Wheel(d))
    }
}
fn main() -> std::process::ExitCode {
    match execute() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            let unavailable = e
                .chain()
                .filter_map(|c| c.downcast_ref::<std::io::Error>())
                .any(|x| {
                    matches!(
                        x.kind(),
                        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied
                    )
                });
            std::process::ExitCode::from(if e.to_string() == "interrupted" {
                130
            } else if unavailable {
                3
            } else {
                1
            })
        }
    }
}
fn execute() -> Result<()> {
    let (o, t, auto) = match Cli::parse().command {
        Command::Plot {
            run,
            output,
            distance,
        } => return report::plot(&run, distance, &output),
        Command::Garage { event } => {
            println!("{}", serde_json::to_string_pretty(&inspect(&event)?)?);
            return Ok(());
        }
        Command::VerifyUsb {
            file,
            device,
            expected,
        } => {
            let (b, d) = usb::address(&device)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&usb::verify(&file, b, d, &expected)?)?
            );
            return Ok(());
        }
        Command::Tune { event, name, value } => {
            println!("{}", garage::tune(&event, &name, value)?);
            return Ok(());
        }
        Command::Calibrate { event, profile } => {
            let w = DeviceOpen::wheel(&event)?;
            let c = calibrate::Calibration::capture(&w.0)?;
            fs::write(profile, serde_json::to_vec_pretty(&c)?)?;
            return Ok(());
        }
        Command::Devices => {
            for p in nodes() {
                println!("{}", serde_json::to_string_pretty(&inspect(&p)?)?)
            }
            return Ok(());
        }
        Command::Compare {
            baseline,
            candidate,
        } => {
            let read = |p: PathBuf| -> Result<serde_json::Value> {
                Ok(serde_json::from_slice(&fs::read(p.join("summary.json"))?)?)
            };
            let (a, b) = (read(baseline)?, read(candidate)?);
            ensure!(
                a["version"] == 1
                    && a["hash"].as_str().is_some_and(|s| s.len() == 64)
                    && a["ticks"].as_u64().is_some_and(|t| t > 0),
                "invalid baseline summary"
            );
            for key in [
                "version",
                "scenario",
                "track",
                "ticks",
                "hash",
                "lap_ticks",
                "status",
            ] {
                ensure!(a[key] == b[key], "{key} differs")
            }
            ensure!(a["status"] == "completed", "incomplete run");
            println!("Simulation and requested effects match");
            return Ok(());
        }
        Command::Run(o) => (o, None, true),
        Command::Play(o) => (o, None, false),
        Command::Replay { file, options } => (options, Some(load(&file)?), false),
    };
    let head = o.headless;
    let mut s = Session::new(o, t, auto)?;
    if head {
        ensure!(
            s.pilot || s.replay.is_some(),
            "headless requires scripted input"
        );
        let start = Instant::now();
        while !s.done {
            if s.armed {
                std::thread::sleep(
                    (start + Duration::from_secs_f64(s.car.tick as f64 * DT))
                        .saturating_duration_since(Instant::now()),
                )
            }
            if let Err(e) = s.step(Input::default()) {
                s.detail = e.to_string();
                break;
            }
        }
        s.finish()
    } else {
        #[cfg(feature = "visual")]
        {
            visual::run(s)
        }
        #[cfg(not(feature = "visual"))]
        {
            anyhow::bail!("use --headless or build with visual support")
        }
    }
}

#[cfg(test)]
mod bench_tests {
    use super::*;
    use std::{os::fd::OwnedFd, os::unix::net::UnixDatagram};
    #[test]
    fn pid_reports_cover_order_gain_two_axes_repeats_and_reuse() -> Result<()> {
        let (sender, peer) = UnixDatagram::pair()?;
        let fd: OwnedFd = sender.into();
        let mut output = Output::Pid(fd.into(), 0, 0);
        let read = || -> Result<Vec<u8>> {
            let mut b = [0u8; 32];
            let n = peer.recv(&mut b)?;
            Ok(b[..n].to_vec())
        };
        peer.set_read_timeout(Some(Duration::from_secs(1)))?;
        for scenario in [
            Scenario::Lifecycle,
            Scenario::SpringGain,
            Scenario::SignedBoundaries,
        ] {
            let (step, count) = match scenario {
                Scenario::Lifecycle => (30, 16),
                Scenario::SpringGain => (90, 6),
                _ => (90, 36),
            };
            let mut active = None;
            for i in 0..count {
                let cmd = bench_phase(scenario, i * step);
                if cmd.stop {
                    output.stop()?;
                    if let Some(id) = active.take() {
                        assert_eq!(read()?, [26, id, 3, 0]);
                    }
                    continue;
                }
                let id = cmd.effect.kind;
                output.play(cmd.effect, [false; 2], cmd.playback)?;
                if active.is_some_and(|k| k != id) {
                    assert_eq!(read()?, [26, active.unwrap(), 3, 0]);
                }
                active = Some(id);
                let mut reports = vec![read()?, read()?, read()?];
                let idx = if cmd.effect.gain == 50 { 0 } else { 2 };
                let set = reports.remove(idx);
                assert_eq!(&set[..5], &[17, id, id, 200, 0]);
                assert_eq!(set[11], cmd.effect.gain);
                for (axis, report) in reports.iter().enumerate() {
                    assert_eq!(&report[..5], &[19, id, axis as u8, 0, 0]);
                    let decode = |i: usize| i16::from_le_bytes([report[i], report[i + 1]]);
                    let expected = match scenario {
                        Scenario::Lifecycle => [[1638 + 200 * (i % 8) as i16, 3100], [500, 900]],
                        Scenario::SpringGain => [[3277, 1638], [8192, 4096]],
                        _ => {
                            let samples = [
                                0, 64, 65, 1092, 1093, 16383, 16384, -64, -1093, -16384, 32767,
                                -32768,
                            ];
                            let a = samples[i as usize % 12];
                            let b = samples[11 - i as usize % 12];
                            [[a, b], [b, a]]
                        }
                    };
                    assert_eq!([decode(5), decode(7)], expected[axis]);
                    assert_eq!([decode(9), decode(11), decode(13)], [768, 768, 0]);
                }
                assert_eq!(read()?, [26, id, 1, cmd.playback.repeats]);
            }
            output.stop()?;
            if let Some(id) = active {
                assert_eq!(read()?, [26, id, 3, 0]);
            }
        }
        Ok(())
    }
}
