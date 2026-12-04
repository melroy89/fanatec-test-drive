//! Handwheel mixer at the simulation sample rate. Positive lateral tyre force
//! is driver-left; the resulting restoring wheel command is driver-right.
use drive_sim::{Car, DT, Surface};
use serde::Serialize;
use std::f64::consts::TAU;

mod grip;
pub const REVISION: u8 = 8;
const STEERING_RATIO: f64 = 16.;
const ASSIST: f64 = 0.25;
const REFERENCE_NM: f64 = 8.;
const SLEW: f64 = 6.;
const STEERING_HZ: f64 = 12.;
const DETAIL_HZ: [f64; 2] = [8., 35.];
pub fn settings(revision: u8, revision2_rack: bool) -> serde_json::Value {
    if revision >= 3 {
        return serde_json::json!({"assist":ASSIST,"reference_nm":REFERENCE_NM,"ratio":STEERING_RATIO,"rack_hz":if revision2_rack {[12,12]} else {[12,20]},"rack_slew_per_second":if revision2_rack {[6,6]} else {[6,14]},"cue_order":["rack","braking_moment","rear_catch","contact","brake_scrub","lateral_scrub","road"],"texture_limit":0.25});
    }
    serde_json::json!({"assist":ASSIST,"reference_nm":REFERENCE_NM,"ratio":STEERING_RATIO,"steering_hz":STEERING_HZ,"slew_per_second":SLEW,"texture_band_hz":DETAIL_HZ,"texture_limit":if revision==1 {0.1}else{0.25}})
}

#[derive(Default, Debug, Serialize)]
pub struct Mixer {
    pub revision: u8,
    pub shift_strength: u8,
    pub revision2_rack: bool,
    pub v3: grip::Grip,
    previous_load: [Option<f64>; 2],
    pub demand: [f64; 2],
    pub moments_nm: [f64; 2],
    pub shaft_nm: f64,
    pub steering: f64,
    pub texture: f64,
    pub pre_clamp: f64,
    pub steering_limited: bool,
    pub normalized: f64,
    pub delta: f64,
    pub rate: f64,
    pub max_step: f64,
    pub cobble_amplitude: f64,
    pub period_ms: u16,
    low: f64,
    band: f64,
    phase: f64,
}

impl Mixer {
    pub fn sample(&mut self, car: &Car, trail: f64) {
        let wheels = &car.dynamics.as_ref().expect("current physics").wheels;
        let speed = car.speed.abs();
        let gate = ((speed - 0.2) / 1.8).clamp(0., 1.);
        let adaptive_rack = self.revision >= 3 && !self.revision2_rack;
        let mut bump = 0.;
        let mut cobbles = 0.;
        let mut limit = 0.1;
        for (i, w) in wheels[..2].iter().enumerate() {
            self.demand[i] = w.grip_demand;
            self.moments_nm[i] = 0.;
            let old_load = self.previous_load[i];
            self.previous_load[i] = w.contact.then_some(w.load);
            if !w.contact || w.load <= 0. {
                continue;
            }
            let x = if adaptive_rack {
                ((w.grip_demand - 0.78) / 0.40).clamp(0., 1.)
            } else {
                ((w.grip_demand - 0.82) / 0.58).clamp(0., 1.)
            };
            let pneumatic = 0.085 * (1. - x * x * (3. - 2. * x));
            self.moments_nm[i] = w.force[1] * (trail + pneumatic);
            let side = if i == 0 { 1. } else { -1. };
            bump += side * w.vertical_speed * 0.1;
            if self.revision != 1 && matches!(w.material, Some(Surface::Kerb | Surface::Cobbles)) {
                limit = 0.25;
                if let Some(old) = old_load {
                    bump += side * ((w.load - old) / 3500.).clamp(-1., 1.) * 0.65;
                }
            }
            if w.material == Some(Surface::Cobbles) {
                cobbles += if self.revision == 1 { 0.04 } else { 0.095 };
            }
            if w.material == Some(Surface::Grass) {
                bump += 0.025 * (car.metres * 4. + i as f64).sin();
            }
        }
        self.shaft_nm = self.moments_nm.iter().sum::<f64>() * ASSIST / STEERING_RATIO;
        let alpha = |hz: f64| 1. - (-TAU * hz * DT).exp();
        if !adaptive_rack {
            self.steering += ((self.shaft_nm / REFERENCE_NM * gate - self.steering)
                * alpha(STEERING_HZ))
            .clamp(-SLEW * DT, SLEW * DT);
        }
        self.low += alpha(DETAIL_HZ[0]) * (bump - self.low);
        self.band += alpha(DETAIL_HZ[1]) * (bump - self.low - self.band);
        let hz = (speed / 0.6).min(35.);
        self.phase = (self.phase + hz * DT).fract();
        self.period_ms = (1000. / hz.max(1.)).round() as u16;
        self.cobble_amplitude = cobbles * gate * (hz / 8.).min(1.);
        self.texture = if wheels[..2].iter().any(|w| w.contact && w.load > 0.) {
            self.band.clamp(
                -limit + self.cobble_amplitude,
                limit - self.cobble_amplitude,
            ) * gate
        } else {
            self.band = 0.;
            self.low = 0.;
            0.
        };
        self.steering_limited = self.steering.abs() > 0.9;
        self.pre_clamp =
            self.steering + self.texture + self.cobble_amplitude * (TAU * self.phase).sin();
        let next = if self.revision >= 3 {
            self.grip_sample(car, self.band.clamp(-limit, limit) * gate)
        } else {
            (self.steering.clamp(-0.9, 0.9)
                + self.texture
                + self.cobble_amplitude * (TAU * self.phase).sin())
            .clamp(-1., 1.)
        };
        self.delta = next - self.normalized;
        self.rate = self.delta / DT;
        self.max_step = self.max_step.max(self.delta.abs());
        self.normalized = next;
    }
    pub fn level(&self, separate: bool) -> i16 {
        let value = if separate && self.revision >= 3 {
            self.v3.separate
        } else if separate {
            (self.steering.clamp(-0.9, 0.9) + self.texture)
                .clamp(-1. + self.cobble_amplitude, 1. - self.cobble_amplitude)
        } else {
            self.normalized
        };
        (value.clamp(-1., 1.) * 32767.).round() as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drive_sim::{Track, physics::VehicleState};
    fn corner(force: f64, demand: f64, surface: Surface) -> Car {
        let mut car = Car::new(Track::Proving);
        car.speed = 12.;
        let mut d = VehicleState::default();
        for w in &mut d.wheels[..2] {
            w.contact = true;
            w.material = Some(surface);
            w.load = 3500.;
            w.force[1] = force;
            w.grip_demand = demand;
        }
        car.dynamics = Some(d);
        car
    }
    fn settle(c: &Car) -> Mixer {
        let mut m = Mixer::default();
        for _ in 0..120 {
            m.sample(c, 0.035);
        }
        m
    }
    #[test]
    fn simulated_front_axle_releases_as_slip_exceeds_peak_grip() {
        use drive_sim::{
            Input,
            physics::{R, Simulator},
        };
        let mut points = Vec::new();
        for steer in [-1., -0.6, -0.3, -0.14, 0.14, 0.3, 0.6, 1.] {
            let track = Track::Proving;
            let mut sim = Simulator::new(track, Default::default());
            let mut car = Car::new(track);
            for _ in 0..180 {
                sim.tick(
                    &mut car,
                    Input {
                        brake: 1.,
                        clutch: 1.,
                        ..Default::default()
                    },
                );
            }
            sim.bodies[sim.chassis].set_linvel([0., 0., 15.].into(), true);
            for w in &mut sim.state.wheels {
                w.omega = 15. / R;
            }
            let mut mixer = Mixer::default();
            let mut mean = 0.;
            for n in 0..32 {
                sim.tick(
                    &mut car,
                    Input {
                        steer,
                        clutch: 1.,
                        ..Default::default()
                    },
                );
                mixer.sample(&car, sim.parameters.trail);
                if n >= 16 {
                    mean += mixer.normalized / 16.;
                }
            }
            eprintln!(
                "steer {steer}: command {mean:.4}, demand {:?}",
                mixer.demand
            );
            assert!(mean * steer < 0.);
            points.push(mean.abs());
        }
        assert!(points[0] < points[1..4].iter().copied().fold(0., f64::max));
        assert!(points[7] < points[4..7].iter().copied().fold(0., f64::max));
    }
    #[test]
    fn steering_is_signed_steady_and_releases_at_saturation() {
        let right = settle(&corner(-950., 0.9, Surface::Asphalt));
        let left = settle(&corner(950., 0.9, Surface::Asphalt));
        let sliding = settle(&corner(1000., 1.5, Surface::Asphalt));
        assert!(left.normalized > 0.35 && left.delta.abs() < 1e-8);
        assert!((left.normalized + right.normalized).abs() < 1e-8);
        assert!(sliding.normalized < left.normalized * 0.6);
        assert!(settle(&corner(130., 1.1, Surface::Ice)).normalized < sliding.normalized);
    }
    #[test]
    fn kerb_bypasses_steering_slew_with_peak_headroom() {
        let mut car = corner(4000., 0.9, Surface::Asphalt);
        let mut m = Mixer::default();
        car.dynamics.as_mut().unwrap().wheels[0].vertical_speed = 4.;
        m.sample(&car, 0.035);
        assert!(m.steering <= 6. * DT && m.delta > 6. * DT);
        let mut m = settle(&corner(4000., 0.9, Surface::Asphalt));
        m.sample(&car, 0.035);
        assert!(m.normalized > 0.95 && m.normalized <= 1.);
        let wheels = &mut car.dynamics.as_mut().unwrap().wheels;
        wheels[0].vertical_speed = 0.;
        wheels[1].vertical_speed = 4.;
        assert!(settle(&corner(0., 0., Surface::Asphalt)).texture.abs() < 1e-8);
        let mut opposite = Mixer::default();
        opposite.sample(&car, 0.035);
        assert!(opposite.texture < 0.);
    }
    #[test]
    fn cobbles_follow_speed_and_require_contact() {
        let mut car = corner(0., 0., Surface::Cobbles);
        let fast = settle(&car);
        car.speed *= 0.5;
        let slow = settle(&car);
        assert!(fast.cobble_amplitude > 0. && fast.period_ms * 2 == slow.period_ms);
        car.speed = 0.;
        assert_eq!(settle(&car).cobble_amplitude, 0.);
        car.speed = 12.;
        for w in &mut car.dynamics.as_mut().unwrap().wheels {
            w.contact = false;
        }
        assert_eq!(settle(&car).level(false), 0);
    }
}
