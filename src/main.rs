mod report;
mod steering_feedback;
mod telemetry;
use drive_sim as sim;
use drive_wheel::{calibrate, device, garage, usb};
#[cfg(feature = "visual")]
mod circuit_art;
mod drive_settings;
#[cfg(feature = "visual")]
mod engine_audio;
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
    #[command(mut_arg("gain", |arg| arg.default_value("75")))]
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
#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ValueEnum)]
enum ConditionMode {
    #[default]
    Damper,
    Friction,
    // Original comparison strengths remain available to recorded drives.
    #[value(hide = true)]
    FrictionHigh,
    /// Driver-tuned medium friction: 15% allowance before game gain.
    #[value(hide = true)]
    FrictionMedium,
    Inertia,
}
impl ConditionMode {
    fn kind(self) -> Option<u8> {
        match self {
            Self::Damper => None,
            Self::Friction | Self::FrictionHigh | Self::FrictionMedium => Some(11),
            Self::Inertia => Some(10),
        }
    }
    fn coeff(self) -> i16 {
        match self {
            Self::Damper => 0,
            Self::Friction => 819,
            Self::FrictionHigh => 2457,
            Self::FrictionMedium => 4914,
            Self::Inertia => 491,
        }
    }
}
#[derive(Args, Clone)]
struct Options {
    /// Replay version 1 physics for comparisons with older recordings.
    #[arg(long)]
    legacy_physics: bool,
    #[arg(long, value_enum, default_value = "sport")]
    vehicle: physics::Vehicle,
    #[arg(long, value_enum, default_value = "open")]
    differential: physics::Differential,
    #[arg(long, value_enum, default_value = "dry")]
    road_condition: physics::RoadCondition,
    #[arg(long)]
    lead_car: bool,
    /// Optional raw ABS codes, calibrated using the reported full range.
    #[arg(long)]
    clutch_axis: Option<u16>,
    #[arg(long)]
    handbrake_axis: Option<u16>,
    #[arg(long, value_enum, default_value = "circuit", alias = "course")]
    track: Track,
    #[arg(long, value_enum, default_value = "lap")]
    scenario: Scenario,
    #[arg(long)]
    headless: bool,
    /// Open the graphical garage when the game starts.
    #[arg(long, conflicts_with = "headless")]
    garage: bool,
    /// Start a manual drive immediately, bypassing the title screen.
    #[arg(long)]
    skip_title: bool,
    #[arg(long)]
    pilot: bool,
    #[arg(long)]
    ticks: Option<u32>,
    /// Output backend. Manual driving automatically enables evdev on an FFB wheel.
    #[arg(long, value_enum)]
    backend: Option<Backend>,
    #[arg(long)]
    device: Option<PathBuf>,
    #[arg(long)]
    arm_hardware: bool,
    #[arg(long)]
    signed_hardware: bool,
    #[arg(long)]
    wheel: Option<PathBuf>,
    /// Use keyboard input even when a wheel is connected.
    #[arg(long, conflicts_with = "wheel")]
    keyboard: bool,
    #[arg(long)]
    calibration: Option<PathBuf>,
    /// Per-wheel garage binding profile.
    #[arg(long, default_value_t=1, value_parser=clap::value_parser!(u8).range(1..=3))]
    profile: u8,
    #[arg(long, value_delimiter = ',')]
    paddles: Vec<u16>,
    /// Game gain in percent (75 for driving).
    #[arg(long, default_value_t=100, default_value_if("scenario", "lap", "75"), value_parser=clap::value_parser!(u8).range(0..=100))]
    gain: u8,
    #[arg(long,value_parser=clap::value_parser!(u8).range(1..=11))]
    solo: Option<u8>,
    #[arg(long, default_value_t=steering_feedback::REVISION, value_parser=clap::value_parser!(u8).range(1..=8))]
    ffb_revision: u8,
    #[arg(long, default_value_t=100, value_parser=clap::value_parser!(u8).range(0..=100))]
    shift_feel: u8,
    #[arg(long)]
    rack_only: bool,
    #[arg(long, help = "Use revision 2 steering weight with revision 3 cues")]
    revision2_rack: bool,
    /// Use the original revision 3 rack release curve.
    #[arg(long, conflicts_with = "revision2_rack")]
    adaptive_rack: bool,
    /// Soften mid-pedal throttle while retaining full throttle at full travel.
    #[arg(long)]
    gentler_throttle: bool,
    #[arg(long, value_enum, default_value = "damper")]
    condition_mode: ConditionMode,
    /// Compare a dedicated sine slot for cobbles in current-physics evdev laps.
    #[arg(long)]
    periodic_texture: bool,
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    rpm_leds: Option<bool>,
    #[arg(long, num_args = 0..=1, require_equals = true, default_missing_value = "true")]
    gear_display: Option<bool>,
    /// Steering, throttle and brake ABS codes (Profile 1 defaults to 0,2,5).
    #[arg(long, value_delimiter = ',')]
    axes: Vec<u16>,
    /// Invert steering, throttle and brake (default: false,true,true).
    #[arg(long, value_delimiter = ',')]
    invert: Vec<bool>,
    #[arg(long)]
    out: Option<PathBuf>,
    #[arg(long)]
    record: Option<PathBuf>,
    #[arg(long)]
    ghost: Option<PathBuf>,
    #[arg(long)]
    telemetry: bool,
    /// Show performance statistics while driving.
    #[arg(long)]
    performance_panel: bool,
    /// Include frame pacing and simulation details in the visible panel.
    #[arg(long)]
    performance_details: bool,
    /// Omit performance samples from graphical telemetry recordings.
    #[arg(long)]
    no_performance_telemetry: bool,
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
    shift_feel_changes: std::collections::BTreeMap<u64, u8>,
    #[serde(default)]
    rack_only: bool,
    #[serde(default)]
    revision2_rack: bool,
    #[serde(default)]
    condition_mode: ConditionMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ffb_revision: Option<u8>,
    #[serde(default)]
    mixer_resets: std::collections::BTreeSet<u64>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    recoveries: std::collections::BTreeSet<u64>,
    #[serde(default)]
    periodic_texture: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    physics: Option<physics::Config>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    geometry_version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parameter_version: Option<u32>,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrivingState {
    Driving,
    GaragePaused,
}
#[derive(Default)]
struct GarageSample {
    mapped: Input,
    calibrated: [f64; 2],
    peaks: [f64; 4],
    input_peaks: [f64; 2],
    axes: Vec<(u16, i32, i32, i32)>,
    buttons: Vec<u16>,
    last_transition: String,
}
#[derive(Default)]
struct TimingProgress {
    furthest: f64,
    valid_from: f64,
}
impl TimingProgress {
    // Two timing gates in one 120 Hz tick indicate a discontinuous projection.
    fn skipped_gate(before: f64, after: f64) -> bool {
        let spacing = LENGTH / 8.;
        ((after / spacing).floor() - (before / spacing).floor()).abs() > 1.
    }
    fn advance(&mut self, before: f64, after: f64, recovered: bool) -> Option<(f64, f64)> {
        if recovered {
            self.furthest = after;
            self.valid_from = (after / LENGTH).ceil() * LENGTH;
            return None;
        }
        let start = before.max(self.furthest);
        self.furthest = self.furthest.max(after);
        (after > start).then_some((start, after))
    }
}
#[derive(Clone, Copy, Serialize, Deserialize)]
struct PedalRange {
    release: u8,
    full: u8,
}
impl Default for PedalRange {
    fn default() -> Self {
        Self {
            release: 0,
            full: 100,
        }
    }
}
impl PedalRange {
    fn apply(self, travel: f64) -> f64 {
        let span = self.full.saturating_sub(self.release).max(1);
        ((travel * 100. - f64::from(self.release)) / f64::from(span)).clamp(0., 1.)
    }
}
struct Session {
    backend: Backend,
    mixer: steering_feedback::Mixer,
    worker: Option<continuous::Worker>,
    last_transport: continuous::Stats,
    driver_identity: serde_json::Value,
    driving: DrivingState,
    resume_armed: bool,
    garage_sample: GarageSample,
    simulation: Option<physics::Simulator>,
    ghost_simulation: Option<physics::Simulator>,
    ghost_recoveries: std::collections::BTreeSet<u64>,
    damping: [u8; 2],
    dead_degrees: u16,
    pedal_ranges: [PedalRange; 2],
    lock_degrees: u16,
    physical_degrees: u16,
    car: Car,
    opts: Options,
    explicit_mapping: bool,
    explicit_clutch: bool,
    explicit_handbrake: bool,
    handbrake_inverted: bool,
    clutch_inverted: bool,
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
    stream: Option<telemetry::Recorder>,
    #[cfg(feature = "visual")]
    performance_sample: Option<serde_json::Value>,
    calls: u64,
    submissions: u64,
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
    timing: TimingProgress,
    recovered: bool,
    sectors: Vec<u64>,
    detail: String,
    capture: Option<usb::Capture>,
    captured_files: Vec<PathBuf>,
    skipped: std::collections::BTreeSet<u8>,
}
fn load(p: &Path) -> Result<Tape> {
    let t: Tape = serde_json::from_slice(&fs::read(p)?)?;
    ensure!(
        t.ffb_revision
            .is_none_or(|v| (1..=steering_feedback::REVISION).contains(&v))
            && (t.version == 1
                || (t.version == physics::PHYSICS_VERSION
                    && matches!(t.geometry_version, Some(2..=physics::GEOMETRY_VERSION))
                    && t.parameter_version == t.physics.map(physics::Config::parameter_version)
                    && t.physics.is_some_and(|c| [240, 480].contains(&c.chassis_hz)
                        && [4, 8].contains(&c.rotational_steps))))
            && t.hz == HZ
            && !t.inputs.is_empty()
            && t.gain <= 100
            && t.shift_feel_changes
                .iter()
                .all(|(tick, v)| *tick < t.inputs.len() as u64 && *v <= 100)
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
                && (-1..=1).contains(&i.shift)
                && (0.0..=1.).contains(&i.clutch)
                && (0.0..=1.).contains(&i.handbrake)),
        "incompatible or invalid recording"
    );
    Ok(t)
}
impl Session {
    fn new(mut opts: Options, replay: Option<Tape>, auto: bool) -> Result<Self> {
        opts.revision2_rack = opts.ffb_revision >= 3 && !opts.adaptive_rack;
        if let Some(t) = &replay {
            opts.periodic_texture = t.periodic_texture;
            opts.revision2_rack = t.revision2_rack;
            opts.rack_only = t.rack_only;
            opts.condition_mode = t.condition_mode;
            opts.track = t.track;
            opts.gain = t.gain;
            opts.solo = t.solo;
            opts.scenario = t.scenario
        } else if matches!(
            opts.condition_mode,
            ConditionMode::Friction | ConditionMode::FrictionHigh
        ) {
            opts.condition_mode = ConditionMode::FrictionMedium;
        }
        let explicit_mapping = !opts.axes.is_empty() || !opts.invert.is_empty();
        let explicit_handbrake = opts.handbrake_axis.is_some();
        let explicit_clutch = opts.clutch_axis.is_some();
        let clutch_inverted = !explicit_clutch;
        if opts.axes.is_empty() {
            opts.axes = match opts.profile {
                2 => vec![0, 1, 5],
                _ => vec![0, 2, 5],
            };
        }
        if opts.invert.is_empty() {
            opts.invert = vec![false, true, true];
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
        let wheel = if let Some(path) = &opts.wheel {
            Some(DeviceOpen::wheel(path)?)
        } else if !(auto || opts.headless || opts.pilot || opts.keyboard || replay.is_some()) {
            let steering = calibration.as_ref().map_or(opts.axes[0], |c| c.axes[0]);
            nodes().into_iter().find_map(|path| {
                let wheel = DeviceOpen::wheel(&path).ok()?;
                let axes = wheel.0.supported_absolute_axes()?;
                if !axes.contains(evdev::AbsoluteAxisCode(steering)) {
                    return None;
                }
                // A wheelbase exposes force feedback or a dedicated steering axis.
                if wheel.0.supported_ff().is_none()
                    && !axes.contains(evdev::AbsoluteAxisCode::ABS_WHEEL)
                {
                    return None;
                }
                opts.wheel = Some(path);
                Some(wheel)
            })
        } else {
            None
        };
        let default_wheel_ffb = opts.backend.is_none()
            && !auto
            && !opts.headless
            && !opts.pilot
            && replay.is_none()
            && opts.scenario == Scenario::Lap
            && opts.device.is_none()
            && wheel
                .as_ref()
                .is_some_and(|wheel| wheel.0.supported_ff().is_some());
        let backend = if default_wheel_ffb {
            opts.device.clone_from(&opts.wheel);
            opts.arm_hardware = true;
            Backend::Evdev
        } else {
            opts.backend.unwrap_or(Backend::Trace)
        };
        let supported = if !opts.headless
            && replay.is_none()
            && (opts.rpm_leds.is_none() || opts.gear_display.is_none())
        {
            opts.wheel
                .as_deref()
                .and_then(|path| garage::output_capabilities(path).ok())
                .unwrap_or_default()
        } else {
            (false, false)
        };
        let leds = opts.rpm_leds.unwrap_or(supported.0);
        let display = opts.gear_display.unwrap_or(supported.1);
        let aux = if leds || display {
            Some(garage::Aux::open(
                opts.wheel
                    .as_deref()
                    .ok_or_else(|| anyhow::anyhow!("select --wheel for auxiliary output"))?,
                leds,
                display,
            )?)
        } else {
            None
        };
        ensure!(
            !matches!(opts.scenario, Scenario::Signs | Scenario::SignedBoundaries)
                || backend == Backend::Trace
                || opts.signed_hardware,
            "signed hardware scenario requires --signed-hardware"
        );
        ensure!(
            opts.solo.is_none_or(|k| matches!(k, 1 | 3..=11)),
            "unknown effect type"
        );
        let mut output = Output::open(backend, opts.device.as_deref(), opts.arm_hardware)?;
        let resistance = if opts.scenario == Scenario::Mix {
            let mut second = Output::open(backend, opts.device.as_deref(), opts.arm_hardware)?;
            second.second_damper();
            vec![second]
        } else if opts.scenario == Scenario::Lap {
            (0..3)
                .map(|_| Output::open(backend, opts.device.as_deref(), opts.arm_hardware))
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
                Some(telemetry::Recorder::new(fs::File::create(
                    p.join("telemetry.jsonl"),
                )?)?)
            } else {
                None
            }
        } else {
            None
        };
        let capture = if let Some(source) = &opts.usbmon {
            ensure!(
                backend != Backend::Trace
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
        static CANCEL: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        let cancel = CANCEL
            .get_or_init(|| Arc::new(AtomicBool::new(false)))
            .clone();
        static HANDLER: std::sync::OnceLock<std::result::Result<(), String>> =
            std::sync::OnceLock::new();
        let c = cancel.clone();
        if let Err(e) = HANDLER.get_or_init(|| {
            ctrlc::set_handler(move || c.store(true, Ordering::Relaxed)).map_err(|e| e.to_string())
        }) {
            anyhow::bail!("{e}");
        }
        let gain = opts.gain;
        let solo = opts.solo;
        let track = opts.track;
        let scenario = opts.scenario;
        let armed = backend != Backend::Trace;
        let pilot = auto || opts.pilot;
        let mut ghost_simulation = None;
        let mut ghost_recoveries = Default::default();
        let ghost = opts.ghost.as_deref().map(load).transpose()?.map(|t| {
            let mut car = Car::new(t.track);
            if let Some(config) = t.physics.filter(|_| t.version == physics::PHYSICS_VERSION) {
                let sim =
                    physics::Simulator::with_geometry(t.track, config, t.geometry_version.unwrap());
                car.dynamics = Some(sim.state.clone());
                ghost_simulation = Some(sim);
            }
            ghost_recoveries = t.recoveries;
            (car, t.inputs)
        });
        ensure!(
            ghost.as_ref().is_none_or(|(c, _)| c.track == track),
            "ghost track mismatch"
        );
        let config = if let Some(t) = &replay {
            t.physics.filter(|_| t.version == physics::PHYSICS_VERSION)
        } else if opts.legacy_physics {
            None
        } else {
            Some(physics::Config {
                vehicle: opts.vehicle,
                differential: opts.differential,
                road: opts.road_condition,
                lead_car: opts.lead_car,
                ..Default::default()
            })
        };
        let geometry_version = replay
            .as_ref()
            .and_then(|t| t.geometry_version)
            .unwrap_or(physics::GEOMETRY_VERSION);
        let simulation =
            config.map(|c| physics::Simulator::with_geometry(track, c, geometry_version));
        let mut car = Car::new(track);
        if let Some(sim) = &simulation {
            car.dynamics = Some(sim.state.clone());
        }
        let previous = car.clone();
        let paused = opts.garage;
        output.begin()?;
        let current_ffb = config.is_some()
            && scenario == Scenario::Lap
            && backend != Backend::HidPid
            && replay.as_ref().is_none_or(|t| t.ffb_revision.is_some());
        let revision = opts.ffb_revision;
        let revision2_rack = opts.revision2_rack;
        let shift_feel = opts.shift_feel;
        let rack_only = opts.rack_only;
        let condition_mode = opts.condition_mode;
        let periodic_texture = opts.periodic_texture;
        let driver_identity =
            device::driver_identity(opts.device.as_deref().or(opts.wheel.as_deref()));
        let mut session = Self {
            mixer: Default::default(),
            worker: None,
            last_transport: Default::default(),
            driver_identity,
            driving: DrivingState::Driving,
            resume_armed: false,
            garage_sample: GarageSample::default(),
            simulation,
            ghost_simulation,
            ghost_recoveries,
            damping: [100; 2],
            dead_degrees: 0,
            pedal_ranges: Default::default(),
            lock_degrees: 0,
            physical_degrees: 900,
            car,
            backend,
            opts,
            explicit_mapping,
            explicit_clutch,
            explicit_handbrake,
            handbrake_inverted: false,
            clutch_inverted,
            tape: Tape {
                shift_feel_changes: replay.as_ref().map_or_else(
                    || [(0, shift_feel)].into(),
                    |t| t.shift_feel_changes.clone(),
                ),
                rack_only,
                revision2_rack,
                condition_mode,
                ffb_revision: current_ffb.then(|| {
                    replay
                        .as_ref()
                        .and_then(|t| t.ffb_revision)
                        .unwrap_or(revision)
                }),
                recoveries: replay
                    .as_ref()
                    .map(|t| t.recoveries.clone())
                    .unwrap_or_default(),
                mixer_resets: replay
                    .as_ref()
                    .map(|t| t.mixer_resets.clone())
                    .unwrap_or_default(),
                periodic_texture,
                physics: config,
                geometry_version: config.map(|_| geometry_version),
                parameter_version: config.map(physics::Config::parameter_version),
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
                version: if config.is_some() {
                    physics::PHYSICS_VERSION
                } else {
                    1
                },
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
            #[cfg(feature = "visual")]
            performance_sample: None,
            calls: 0,
            submissions: 0,
            prev: bench(0),
            armed,
            done: false,
            pilot,
            last_send: None,
            last_phase: None,
            cancel,
            limit,
            input: Input::default(),
            previous,
            laps: vec![],
            timing: Default::default(),
            recovered: false,
            sectors: vec![],
            detail: String::new(),
            capture,
            captured_files: vec![],
            skipped: Default::default(),
        };
        drive_settings::load(&mut session)?;
        if paused {
            session.pause()?;
        }
        Ok(session)
    }
    fn stop_continuous(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            worker.stop();
            self.last_transport = worker.stats();
            self.calls += self.last_transport.uploads;
            self.submissions += self.last_transport.submitted;
        }
        self.mixer = Default::default();
        if self.tape.ffb_revision.is_some() && self.opts.record.is_some() {
            self.tape.mixer_resets.insert(self.car.tick);
        }
    }
    fn disarm(&mut self) -> Result<()> {
        self.resume_armed = false;
        self.armed = false;
        self.shutdown_outputs(false)
    }
    fn shutdown_outputs(&mut self, pause: bool) -> Result<()> {
        self.stop_continuous();
        let mut errors = vec![];
        for (n, output) in std::iter::once(&mut self.output)
            .chain(self.resistance.iter_mut())
            .enumerate()
        {
            let result = if pause {
                output.pause()
            } else {
                output.disarm()
            };
            if let Err(e) = result {
                errors.push(format!("force slot {n}: {e}"));
            }
        }
        if let Some(aux) = &mut self.aux {
            if let Err(e) = if pause { aux.pause() } else { aux.disarm() } {
                errors.push(format!("aux: {e}"));
            }
        }
        if !errors.is_empty() && pause {
            for output in std::iter::once(&mut self.output).chain(self.resistance.iter_mut()) {
                let _ = output.disarm();
            }
            if let Some(aux) = &mut self.aux {
                let _ = aux.disarm();
            }
        }
        ensure!(errors.is_empty(), "output shutdown: {}", errors.join("; "));
        Ok(())
    }
    #[cfg_attr(not(feature = "visual"), allow(dead_code))]
    fn rearm(&mut self) -> Result<()> {
        ensure!(
            self.driving == DrivingState::Driving,
            "cannot arm garage output"
        );
        self.output.rearm()?;
        for output in &mut self.resistance {
            output.rearm()?;
        }
        if let Some(aux) = &mut self.aux {
            aux.rearm()?;
        }
        self.last_send = None;
        self.armed = true;
        Ok(())
    }
    #[cfg_attr(not(feature = "visual"), allow(dead_code))]
    fn clear_forces_for_reset(&mut self) -> Result<()> {
        self.stop_continuous();

        self.last_send = None;
        self.last_phase = None;
        for output in std::iter::once(&mut self.output).chain(self.resistance.iter_mut()) {
            if let Err(error) = output.stop() {
                let _ = self.disarm();
                return Err(error);
            }
        }
        Ok(())
    }
    fn pause(&mut self) -> Result<()> {
        if self.driving == DrivingState::GaragePaused {
            return Ok(());
        }
        self.driving = DrivingState::GaragePaused;
        self.previous = self.car.clone();
        self.resume_armed = self.armed;
        self.armed = false;
        self.last_send = None;
        self.last_phase = None;
        if let Err(e) = self.shutdown_outputs(true) {
            self.resume_armed = false;
            return Err(e);
        }
        Ok(())
    }
    #[cfg_attr(not(feature = "visual"), allow(dead_code))]
    fn resume(&mut self) -> Result<()> {
        if self.driving == DrivingState::Driving {
            return Ok(());
        }
        self.poll_garage(Input::default())?;
        for n in 0..2 {
            self.paddle_down[n] = self
                .opts
                .paddles
                .get(n)
                .is_some_and(|k| self.garage_sample.buttons.contains(k));
        }
        self.previous = self.car.clone();
        self.last_send = None;
        self.last_phase = None;
        self.output.resume();
        for output in &mut self.resistance {
            output.resume();
        }
        if let Some(aux) = &mut self.aux {
            aux.resume();
        }
        self.armed = self.resume_armed;
        self.driving = DrivingState::Driving;
        Ok(())
    }
    fn mapped_input(&self, keys: Input) -> Result<(Input, [f64; 2])> {
        let mut i = if let Some(w) = &self.wheel {
            w.read(
                self.opts.axes[..].try_into()?,
                self.opts.invert[..].try_into()?,
                self.calibration.as_ref(),
            )?
        } else {
            keys
        };
        let calibrated = [i.gas, i.brake];
        if self.wheel.is_some() {
            i.gas = self.pedal_ranges[0].apply(i.gas);
            i.brake = self.pedal_ranges[1].apply(i.brake);
            if self.dead_degrees != 0 || self.lock_degrees != 0 {
                let lock = if self.lock_degrees == 0 {
                    self.physical_degrees
                } else {
                    self.lock_degrees
                };
                let half = f64::from(lock) / 2.;
                let dead = f64::from(self.dead_degrees);
                let degrees = i.steer.abs() * f64::from(self.physical_degrees) / 2.;
                i.steer =
                    i.steer.signum() * ((degrees - dead) / (half - dead).max(1.)).clamp(0., 1.);
            }
            for (axis, inverted, dest) in [
                (self.opts.clutch_axis, self.clutch_inverted, &mut i.clutch),
                (
                    self.opts.handbrake_axis,
                    self.handbrake_inverted,
                    &mut i.handbrake,
                ),
            ] {
                if let Some(code) = axis {
                    let (_, a) = self
                        .wheel
                        .as_ref()
                        .unwrap()
                        .0
                        .get_absinfo()?
                        .find(|(k, _)| k.0 == code)
                        .ok_or_else(|| anyhow::anyhow!("optional axis {code} missing"))?;
                    ensure!(a.maximum() > a.minimum(), "invalid optional axis range");
                    let value = ((f64::from(a.value()) - f64::from(a.minimum()))
                        / (f64::from(a.maximum()) - f64::from(a.minimum())))
                    .clamp(0., 1.);
                    *dest = if inverted { 1. - value } else { value };
                }
            }
        }
        Ok((i, calibrated))
    }
    fn poll_garage(&mut self, keys: Input) -> Result<()> {
        let (mapped, calibrated) = self.mapped_input(keys)?;
        let sample = &mut self.garage_sample;
        sample.mapped = mapped;
        sample.calibrated = calibrated;
        for (peak, current) in sample.input_peaks.iter_mut().zip(calibrated) {
            *peak = peak.max(current);
        }
        for (peak, current) in
            sample
                .peaks
                .iter_mut()
                .zip([mapped.gas, mapped.brake, mapped.clutch, mapped.handbrake])
        {
            *peak = peak.max(current);
        }
        if let Some(w) = &self.wheel {
            self.garage_sample.axes =
                w.0.get_absinfo()?
                    .map(|(k, a)| (k.0, a.minimum(), a.maximum(), a.value()))
                    .collect();
            let held: Vec<_> = w.0.get_key_state()?.iter().map(|k| k.0).collect();
            for id in held
                .iter()
                .filter(|id| !self.garage_sample.buttons.contains(id))
            {
                self.garage_sample.last_transition = format!("{id} pressed");
            }
            for id in self
                .garage_sample
                .buttons
                .iter()
                .filter(|id| !held.contains(id))
            {
                self.garage_sample.last_transition = format!("{id} released");
            }
            self.garage_sample.buttons = held;
        }
        Ok(())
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
        if self.driving == DrivingState::GaragePaused {
            if let Err(e) = self.poll_garage(keys) {
                let _ = self.disarm();
                self.done = true;
                return Err(e);
            }
            return Ok(());
        }
        let tick = self.car.tick;
        if let Some(v) = self.tape.shift_feel_changes.get(&tick) {
            self.opts.shift_feel = *v;
        }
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
        } else {
            self.mapped_input(keys)?.0
        };
        if !self.pilot && self.replay.is_none() {
            if self.opts.gentler_throttle {
                self.input.gas *= 0.6 + 0.4 * self.input.gas;
            }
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
        if self.tape.recoveries.contains(&tick) {
            self.clear_forces_for_reset()?;
            if let Some(sim) = &mut self.simulation {
                sim.recover(last);
            }
        }
        self.recovered = self
            .simulation
            .as_ref()
            .is_some_and(|s| s.recovery_pending());
        let road = if let Some(sim) = &mut self.simulation {
            sim.tick(&mut self.car, self.input)
        } else {
            self.car.step(self.input)
        };
        self.recovered |= TimingProgress::skipped_gate(last, self.car.s);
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
        let mixed = self.tape.ffb_revision.is_some();
        if mixed {
            if self.tape.mixer_resets.contains(&tick) {
                self.mixer = Default::default();
            }
            self.mixer.revision = self.tape.ffb_revision.unwrap();
            self.mixer.revision2_rack = self.tape.revision2_rack;
            if self.mixer.revision >= 3 {
                let mode = self.opts.condition_mode;
                self.mixer.v3.prepare(
                    &self.car,
                    self.input.brake,
                    self.simulation.as_ref().unwrap().parameters.mass,
                    self.damping,
                    mode,
                    self.opts.rack_only,
                );
            }
            self.mixer.shift_strength = self.opts.shift_feel;
            self.mixer.sample(
                &self.car,
                self.simulation.as_ref().unwrap().parameters.trail,
            );
            e.level = self.mixer.level(self.opts.periodic_texture);
        }
        e.gain = (u16::from(e.gain) * u16::from(self.opts.gain) / 100) as u8;
        if self.opts.solo.is_some_and(|k| k != e.kind) {
            e.gain = 0;
        }
        if let Some((start, end)) = self.timing.advance(last, self.car.s, self.recovered) {
            let finish = (end / LENGTH).floor() * LENGTH;
            let crossed = start < finish && finish >= self.timing.valid_from + LENGTH;
            if self.car.track.segment(start) != self.car.track.segment(end)
                || (self.car.track.open_lane() && crossed)
            {
                self.sectors.push(self.car.tick);
            }
            if crossed {
                self.laps.push(self.car.tick);
            }
        }
        if let Some((g, inputs)) = &mut self.ghost {
            if let Some(i) = inputs.get(tick as usize) {
                if let Some(sim) = &mut self.ghost_simulation {
                    if self.ghost_recoveries.contains(&tick) {
                        sim.recover(g.s);
                    }
                    sim.tick(g, *i);
                } else {
                    g.step(*i);
                }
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
                .filter(|kind| {
                    !mixed
                        || *kind == 9
                        || (self.mixer.revision >= 3
                            && Some(*kind) == self.opts.condition_mode.kind())
                })
                .map(|kind| {
                    let ice = self.car.contacts.contains(&Surface::Ice);
                    let coeff = if mixed && self.mixer.revision >= 3 {
                        if kind == 9 {
                            self.mixer.v3.damper
                        } else {
                            self.opts.condition_mode.coeff()
                        }
                    } else {
                        match kind {
                            9 => {
                                (1638. * (f64::from(self.damping[0]) / 100.)
                                    + (if mixed {
                                        self.car.speed.abs()
                                    } else {
                                        self.car.speed
                                    }) * 70.
                                        * (f64::from(self.damping[1]) / 100.))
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
        let cobbles = (mixed && self.opts.periodic_texture).then_some(Effect {
            kind: 4,
            coeff: 0,
            level: (self.mixer.cobble_amplitude * 32767.).round() as i16,
            period: self.mixer.period_ms,
            gain: e.gain,
        });
        if let Some(effect) = cobbles {
            self.hash.update(&serde_json::to_vec(&effect)?);
        }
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
        if mixed && self.armed {
            if self.worker.is_none() {
                self.worker = Some(continuous::Worker::new(
                    self.opts.device.as_deref().unwrap(),
                    self.opts.periodic_texture,
                )?);
            }
            let frame = continuous::Frame {
                tick,
                rack: e,
                mixed_level: self.mixer.level(false),
                damper: conditions[0],
                extra: conditions.get(1).copied(),
                cobbles,
            };
            if let Err(err) = self.worker.as_ref().unwrap().publish(frame) {
                eprintln!("Wheel output disarmed: {err}. Press F1 to rearm.");
                self.disarm()?;
                if self.last_transport.watchdog_stops == 0 || self.opts.headless {
                    return Err(err);
                }
            }
        } else if self.armed && tick % 6 == 0 {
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
                let unsupported = self.backend == Backend::HidPid && matches!(e.kind, 3 | 5..=7);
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
                            self.submissions += 1;
                            self.output.play(e, sign_pair, cmd.playback)?;
                        }
                        self.calls += 1;
                        self.last_phase = Some(cmd.index);
                    }
                } else {
                    self.submissions += 1;
                    self.output.apply(e, sign_pair)?;
                    self.calls += 1;
                }
                for (out, condition) in self.resistance.iter_mut().zip(&conditions) {
                    self.submissions += 1;
                    out.apply(*condition, [false; 2])?;
                    self.calls += 1;
                }
                self.last_send = Some(now)
            }
        }
        if self.car.tick % 12 == 0 {
            if let Some(a) = &mut self.aux {
                if let Some(d) = &self.car.dynamics {
                    a.update_rpm(d.gear, d.engine_omega * 60. / std::f64::consts::TAU)?;
                } else {
                    a.update(self.car.gear, self.car.speed)?;
                }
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
                let transport = self.worker.as_ref().map(|w| w.stats());
                let submitted = self.submissions + transport.as_ref().map_or(0, |t| t.submitted);
                let accepted = self.calls + transport.as_ref().map_or(0, |t| t.uploads);
                serde_json::json!({"mixer":mixed.then_some(&self.mixer),"periodic_request":cobbles,"transport":transport,"state":self.car,"input":self.input,"request":e,"conditions":conditions,"bench":phase,"coefficient_signs":sign_pair,"submitted_batches":submitted,"accepted_batches":accepted,"usb_observed":null,"output_stages":self.output.counters(),"condition_stages":self.resistance.iter().map(Output::counters).collect::<Vec<_>>(),"aux_stages":self.aux.as_ref().map(garage::Aux::counters),"alignment_clipped":if mixed {self.mixer.steering_limited} else {self.car.alignment_clipped}})
            };
            #[cfg(feature = "visual")]
            let frame = {
                let mut frame = frame;
                if let Some(sample) = self.performance_sample.take() {
                    frame["performance"] = sample;
                }
                frame
            };
            f.record(&frame)?;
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
        if let Some(stream) = self.stream.take()
            && let Err(e) = stream.finish()
        {
            self.detail += &format!("; telemetry failed: {e}");
        }
        if let Some(p) = &self.opts.record {
            let samples = self.tape.inputs.len() as u64;
            self.tape
                .shift_feel_changes
                .retain(|tick, _| *tick < samples);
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
        let summary = serde_json::json!({"driver":self.driver_identity,"ffb_settings":self.tape.ffb_revision.map(|r|steering_feedback::settings(r,self.tape.revision2_rack)),"ffb_revision":self.tape.ffb_revision,"physics_version":self.tape.version,"periodic_texture":self.opts.periodic_texture,"last_continuous_session":self.last_transport,"version":1,"ticks":self.car.tick,"track":self.car.track,"scenario":self.opts.scenario,"hash":self.hash.finalize().to_hex().as_str(),"backend":self.backend,"accepted_batches":self.calls,"lap_ticks":self.laps,"sector_ticks":self.sectors,"distance_m":self.car.metres,"device":self.opts.device,"wheel":self.opts.wheel,"gain":self.opts.gain,"solo":self.opts.solo,"unsupported_pid_types":self.skipped,"device_snapshot":self.opts.wheel.as_ref().and_then(|p|inspect(p).ok()).or_else(||{let addr=usb::address(self.opts.device.as_deref()?).ok()?;nodes().iter().find(|p|usb::address(p).ok()==Some(addr)).and_then(|p|inspect(p).ok())}),"driver_srcversion":fs::read_to_string("/sys/module/hid_fanatec/srcversion").ok().map(|v|v.trim().to_owned()),"status":if self.detail.is_empty(){"completed"}else{&self.detail},"capture_files":self.captured_files,"usb":usb_evidence,"torque":"unmeasured"});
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
        let mut output = Output::from_pid_transport(fd.into());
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

#[cfg(test)]
mod session_tests;
