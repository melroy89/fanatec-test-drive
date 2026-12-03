//! Offline telemetry plot. Horizontal position is either travelled distance or simulation time.
use anyhow::{Context, Result, ensure};
use drive_sim::{Car, Effect, Input};
use serde::Deserialize;
use std::{
    fmt::Write,
    fs,
    io::{BufRead, BufReader},
    path::Path,
};
#[derive(Deserialize)]
struct Sample {
    state: Car,
    input: Input,
    request: Effect,
}
pub fn plot(dir: &Path, by_distance: bool, file: &Path) -> Result<()> {
    let mut points = vec![];
    for line in BufReader::new(fs::File::open(dir.join("telemetry.jsonl"))?).lines() {
        let r: Sample = serde_json::from_str(&line?)?;
        let x = if by_distance {
            r.state.metres
        } else {
            r.state.tick as f64 / 120.
        };
        points.push((
            x,
            [
                r.input.steer,
                r.input.gas,
                r.input.brake,
                r.state.speed * 3.6,
                r.state.rate,
                r.state.slip[0],
                r.request.level as f64,
                r.request.gain as f64,
            ],
        ));
    }
    let end = points.last().context("empty telemetry")?.0;
    ensure!(end > 0., "zero length; use time for a stationary run");
    let mut svg = String::from(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1000" height="660" viewBox="0 0 1000 660"><rect width="100%" height="100%" fill="#132328"/><g fill="#e1ece8" font-family="sans-serif" font-size="16">"##,
    );
    for (n, name) in [
        "Steering",
        "Throttle",
        "Brake",
        "Speed (km/h)",
        "Yaw (rad/s)",
        "Front slip (rad)",
        "Effect level",
        "Effect gain (%)",
    ]
    .into_iter()
    .enumerate()
    {
        let top = 20. + n as f64 * 76.;
        let lo = points.iter().map(|p| p.1[n]).fold(0., f64::min);
        let hi = points.iter().map(|p| p.1[n]).fold(0., f64::max);
        write!(
            svg,
            r##"<text x="14" y="{}">{name}</text><text x="14" y="{}" fill="#9bb6af">{lo:.2} … {hi:.2}</text><polyline fill="none" stroke="#77ddc0" stroke-width="2" points=""##,
            top + 18.,
            top + 42.
        )?;
        for (x, v) in &points {
            write!(
                svg,
                "{:.1},{:.1} ",
                165. + x / end * 813.,
                top + 55. - (v[n] - lo) / (hi - lo).max(0.00001) * 54.
            )?
        }
        svg.push_str("\"/>");
    }
    write!(
        svg,
        "<text x=\"165\" y=\"643\">0</text><text x=\"850\" y=\"643\">{end:.2} {}</text></g></svg>",
        if by_distance { "metres" } else { "seconds" }
    )?;
    fs::write(file, svg)?;
    Ok(())
}
