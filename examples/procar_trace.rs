//! Replay an Alpine Circuit telemetry excerpt to recover post-assist engine torque.
use anyhow::{Context, Result, ensure};
use drive_sim::{Car, HZ, Input, Track, physics};
use serde::Deserialize;
use std::io::{self, BufRead};

#[derive(Deserialize)]
struct DriveFrame {
    input: Input,
    state: Car,
}

fn main() -> Result<()> {
    let mut car = Car::new(Track::Circuit);
    let mut simulator = physics::Simulator::new(car.track, physics::Config::default());
    println!("seconds,rpm,engine_nm,clutch_nm,gear,shift_seconds");
    for line in io::stdin().lock().lines().take(30 * HZ as usize) {
        let frame: DriveFrame = serde_json::from_str(&line?)?;
        let recorded = frame.state.dynamics.context("modern drivetrain required")?;
        simulator.tick(&mut car, frame.input);
        let state = &simulator.state;
        ensure!(
            frame.state.track == car.track
                && car.tick == frame.state.tick
                && (state.engine_omega - recorded.engine_omega).abs() < 0.00001
                && state.gear == recorded.gear,
            "drive diverged at tick {}",
            car.tick
        );
        println!(
            "{},{},{},{},{},{}",
            car.tick as f64 / HZ as f64,
            state.engine_omega * 60. / std::f64::consts::TAU,
            state.engine_drive_torque_nm,
            state.clutch_torque,
            state.gear,
            state.shift_seconds
        );
    }
    Ok(())
}
