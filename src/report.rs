//! Telemetry channels can change during a recording. Missing samples break the plotted line.
use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use drive_sim::{Car, Effect, Input};
use serde::Deserialize;
use std::{
    fmt::Write,
    fs,
    io::{BufRead, BufReader},
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, serde::Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Channel {
    Steering,
    Throttle,
    Brake,
    Speed,
    Yaw,
    Slip,
    Level,
    Gain,
}
pub const CHANNELS: [Channel; 8] = [
    Channel::Steering,
    Channel::Throttle,
    Channel::Brake,
    Channel::Speed,
    Channel::Yaw,
    Channel::Slip,
    Channel::Level,
    Channel::Gain,
];
impl Channel {
    pub fn key(self) -> &'static str {
        [
            "steering", "throttle", "brake", "speed", "yaw", "slip", "level", "gain",
        ][self as usize]
    }
    fn label(self) -> &'static str {
        match self {
            Self::Steering => "Steering",
            Self::Throttle => "Throttle",
            Self::Brake => "Brake",
            Self::Speed => "Speed (km/h)",
            Self::Yaw => "Yaw (rad/s)",
            Self::Slip => "Front left slip (rad)",
            Self::Level => "Requested level",
            Self::Gain => "Effect gain (%)",
        }
    }
    pub fn value(self, car: &Car, i: Input, e: Effect) -> f64 {
        match self {
            Self::Steering => i.steer,
            Self::Throttle => i.gas,
            Self::Brake => i.brake,
            Self::Speed => car.speed * 3.6,
            Self::Yaw => car.rate,
            Self::Slip => car.slip[0],
            Self::Level => e.level as f64,
            Self::Gain => e.gain as f64,
        }
    }
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Sample {
    Full {
        state: Car,
        input: Input,
        request: Effect,
    },
    Selected {
        tick: u64,
        distance_m: f64,
        channels: std::collections::BTreeMap<String, f64>,
    },
}
pub fn plot(dir: &Path, by_distance: bool, file: &Path) -> Result<()> {
    let mut points = vec![];
    for line in BufReader::new(fs::File::open(dir.join("telemetry.jsonl"))?).lines() {
        let (tick, m, values) = match serde_json::from_str::<Sample>(&line?)? {
            Sample::Full {
                state,
                input,
                request,
            } => (
                state.tick,
                state.metres,
                CHANNELS.map(|c| Some(c.value(&state, input, request))),
            ),
            Sample::Selected {
                tick,
                distance_m,
                channels,
            } => (
                tick,
                distance_m,
                CHANNELS.map(|c| channels.get(c.key()).copied()),
            ),
        };
        points.push((
            tick,
            if by_distance { m } else { tick as f64 / 120. },
            values,
        ));
    }
    let end = points.last().context("empty telemetry")?.1;
    ensure!(end > 0., "zero length; use time for a stationary run");
    let available: Vec<_> = (0..8)
        .filter(|n| points.iter().any(|p| p.2[*n].is_some()))
        .collect();
    ensure!(!available.is_empty(), "no selected channels were logged");
    let height = 55 + available.len() * 76;
    let mut svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="{height}"><rect width="100%" height="100%" fill="#132328"/><g fill="#e1ece8" font-family="sans-serif" font-size="16">"##
    );
    for (row, n) in available.into_iter().enumerate() {
        let name = CHANNELS[n].label();
        let top = 20. + row as f64 * 76.;
        let vals = points.iter().filter_map(|p| p.2[n]);
        let lo = vals.clone().fold(0., f64::min);
        let hi = vals.fold(0., f64::max);
        write!(
            svg,
            r##"<text x="14" y="{}">{name}</text><text x="14" y="{}">{lo:.2} … {hi:.2}</text><path fill="none" stroke="#77ddc0" stroke-width="2" d=""##,
            top + 18.,
            top + 42.
        )?;
        let mut previous = None;
        for &(tick, x, values) in &points {
            if let Some(v) = values[n] {
                let cmd = if previous == tick.checked_sub(1) {
                    'L'
                } else {
                    'M'
                };
                write!(
                    svg,
                    "{cmd}{:.1},{:.1} ",
                    165. + x / end * 813.,
                    top + 55. - (v - lo) / (hi - lo).max(0.00001) * 54.
                )?;
                previous = Some(tick);
            }
        }
        svg.push_str("\"/>");
    }
    write!(
        svg,
        "<text x=\"850\" y=\"{}\">{end:.2} {}</text></g></svg>",
        height - 10,
        if by_distance { "metres" } else { "seconds" }
    )?;
    fs::write(file, svg)?;
    Ok(())
}
