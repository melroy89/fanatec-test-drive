use super::*;
use crate::ConditionMode;
use drive_sim::physics::{ANCHORS, WheelState};

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn alpha(seconds: f64) -> f64 {
    1. - (-DT / seconds).exp()
}
fn filter(y: &mut f64, x: f64, hz: f64, slew: f64) {
    *y += ((x - *y) * alpha(1. / (TAU * hz))).clamp(-slew * DT, slew * DT);
}
fn supplement(desired: f64, rack: f64) -> f64 {
    desired.signum() * (desired.abs() - (desired.signum() * rack).max(0.)).max(0.)
}
fn driver_right_catch_error(car: &Car, wheels: &[WheelState; 4]) -> f64 {
    // Body yaw and road-wheel steering are positive left. Mixer angles are positive right.
    let target_angle = (car.lateral - ANCHORS[0][0] * car.rate).atan2(car.speed.max(3.));
    let actual_angle = -(wheels[0].steer + wheels[1].steer) / 2.;
    target_angle - actual_angle
}
#[derive(Default)]
struct Axle {
    load: f64,
    demand: f64,
    slip: f64,
    slide: f64,
    vx: f64,
    lock: f64,
}
impl Axle {
    fn from(wheels: &[WheelState]) -> Self {
        let mut a = Self::default();
        for w in wheels.iter().filter(|w| w.contact && w.load > 0.) {
            a.load += w.load;
            a.demand += w.load * w.grip_demand;
            a.slip += w.load * w.slip_angle.abs();
            a.slide += w.load * w.contact_vx.abs().max(0.1) * w.slip_angle.tan().abs();
            a.vx += w.load * w.contact_vx.abs();
            a.lock += w.load * (-w.longitudinal_slip).max(0.);
        }
        if a.load > 0. {
            for v in [
                &mut a.demand,
                &mut a.slip,
                &mut a.slide,
                &mut a.vx,
                &mut a.lock,
            ] {
                *v /= a.load;
            }
        }
        a
    }
}
#[derive(Default, Debug, Serialize)]
struct ShiftPulse {
    minimum: f64,
    maximum: f64,
    previous_gear: Option<i8>,
    previous_load: f64,
    pending_peak: Option<f64>,
    peak: f64,
    samples_left: u8,
    requested: f64,
    delivered: f64,
}
impl ShiftPulse {
    fn sample(&mut self, gear: i8, delay: f64, torque: f64, strength: u8, room: f64) -> f64 {
        if self
            .previous_gear
            .replace(gear)
            .is_some_and(|old| old != gear)
        {
            self.pending_peak = (gear != 0).then_some(
                self.minimum + (self.maximum - self.minimum) * (self.previous_load / 270.).min(1.),
            );
            self.samples_left = 0;
        }
        self.previous_load = torque.abs();
        if delay <= 0. && self.previous_load > 1. {
            if let Some(peak) = self.pending_peak.take() {
                self.peak = peak;
                self.samples_left = 12;
            }
        }
        self.requested = 0.;
        if self.samples_left > 0 {
            let phase = (12.5 - f64::from(self.samples_left)) / 12.;
            // Peak of the windowed sine at these twelve sample midpoints.
            self.requested = self.peak * f64::from(strength) / 100.
                * (TAU * phase).sin()
                * (TAU * phase / 2.).sin().powi(2)
                / 0.6079629131445341;
            self.samples_left -= 1;
        }
        self.delivered = self.requested.clamp(-room, room);
        self.delivered
    }
}
#[derive(Default, Debug, Serialize)]
pub struct Grip {
    shift: ShiftPulse,
    previous_slip: f64,
    releasing: bool,
    rotation: f64,
    desired_catch: f64,
    brake_centering: f64,
    brake_centering_delivered: f64,
    load_gate: f64,
    asphalt_fraction: f64,
    pub damper: i16,
    condition_budget: f64,
    brake_input: f64,
    rack_only: bool,
    scrub_env: f64,
    brake_env: f64,
    scrub_phase: f64,
    brake_phase: f64,
    lock_phase: f64,
    lock_env: f64,
    contact_vx: [f64; 4],
    longitudinal_slip: [f64; 4],
    /// Rack, braking moment, rear catch, contact strike, brake scrub, lateral scrub, road.
    requested: [f64; 7],
    delivered: [f64; 7],
    suppressed_ticks: [u64; 7],
    suppression_run: [u64; 7],
    longest_run: [u64; 7],
    max_loss: [f64; 7],
    scales: [f64; 3],
    initialized: bool,
    pub separate: f64,
}
impl Grip {
    pub fn prepare(
        &mut self,
        car: &Car,
        brake: f64,
        mass: f64,
        damping: [u8; 2],
        mode: ConditionMode,
        rack_only: bool,
    ) {
        let front = Axle::from(&car.dynamics.as_ref().unwrap().wheels[..2]);
        let static_load = mass * 9.81 * (-ANCHORS[2][0]) / (ANCHORS[0][0] - ANCHORS[2][0]);
        self.load_gate += alpha(1. / (TAU * 6.))
            * (smooth(0.05, 0.30, front.load / static_load - 1.) - self.load_gate);
        self.damper =
            ((1638. * f64::from(damping[0]) + car.speed.abs() * 70. * f64::from(damping[1])) / 100.
                * (1. + 0.2 * self.load_gate * brake)) as i16;
        self.condition_budget = (f64::from(self.damper) + f64::from(mode.coeff())) / 32767.;
        self.brake_input = brake;
        self.rack_only = rack_only;
    }
    fn scale(&mut self, i: usize, peak: f64, budget: f64) -> f64 {
        let target = if peak > budget { budget / peak } else { 1. };
        self.scales[i] = target.min(self.scales[i] + alpha(0.020) * (target - self.scales[i]));
        self.scales[i]
    }
}
impl Mixer {
    pub(super) fn grip_sample(&mut self, car: &Car, strike: f64) -> f64 {
        let wheels = &car.dynamics.as_ref().unwrap().wheels;
        let f = Axle::from(&wheels[..2]);
        let rear = Axle::from(&wheels[2..]);
        let g = &mut self.v3;
        g.contact_vx = wheels.map(|w| w.contact_vx);
        g.longitudinal_slip = wheels.map(|w| w.longitudinal_slip);
        if !self.revision2_rack {
            let target = self.shaft_nm / REFERENCE_NM * smooth(0., 2., car.speed.abs());
            let falling = target * self.steering > 0. && target.abs() < self.steering.abs();
            g.releasing = falling && f.demand >= 0.85 && (g.releasing || f.slip > g.previous_slip);
            g.previous_slip = f.slip;
            let release = if g.releasing {
                smooth(0.85, 1.12, f.demand)
            } else {
                0.
            };
            filter(
                &mut self.steering,
                target,
                12. + 8. * release,
                6. + 8. * release,
            );
        }
        let catch_error = driver_right_catch_error(car, wheels);
        let desired = if f.load * rear.load > 0. {
            0.1 * smooth(2., 7., (rear.slip - f.slip).to_degrees())
                * smooth(0.85, 1.15, rear.demand)
                * smooth(5., 12., car.speed)
                * (catch_error / 8_f64.to_radians()).tanh()
        } else {
            0.
        };
        g.desired_catch = desired;
        let mut rack = self.steering;
        if self.revision >= 4 {
            rack *= 0.94;
            let steer_left = (wheels[0].steer + wheels[1].steer) * 0.5;
            let gripping = 1. - smooth(0.85, 1.18, f.demand) * smooth(2., 6., f.slip.to_degrees());
            let (strength, limit, grip_scale) = if self.revision >= 5 {
                (0.75, 0.22, 0.45 + 0.55 * gripping)
            } else {
                (0.35, 0.13, gripping)
            };
            let centering = if !g.rack_only && f.load > 0. && steer_left * rack > 0. {
                (strength * rack).clamp(-limit, limit)
                    * smooth(0., 0.35, g.brake_input)
                    * smooth(0., 2., steer_left.to_degrees().abs())
                    * smooth(1., 5., car.speed)
                    * grip_scale
            } else {
                0.
            };
            filter(&mut g.brake_centering, centering, 8., 2.);
            rack += g
                .brake_centering
                .clamp(centering.min(0.), centering.max(0.));
        }
        let catch = supplement(desired, rack);
        filter(&mut g.rotation, catch, 8., 2.);
        let catch = g.rotation.clamp(catch.min(0.), catch.max(0.));
        let braking = car.speed > 0. && g.brake_input > 0. && f.load > 0.;
        let moment = if braking {
            ((wheels[0].force[0] - wheels[1].force[0]) * 0.010 * ASSIST
                / STEERING_RATIO
                / REFERENCE_NM)
                .clamp(-0.1, 0.1)
        } else {
            0.
        };
        let scrub = 0.08
            * smooth(0.95, 1.18, f.demand)
            * smooth(2., 6., f.slip.to_degrees())
            * smooth(3., 10., f.vx);
        g.scrub_env +=
            alpha(if scrub > g.scrub_env { 0.025 } else { 0.070 }) * (scrub - g.scrub_env);
        g.scrub_phase = (g.scrub_phase + DT * (18. + 12. * smooth(0., 4., f.slide))).fract();
        let lock = smooth(0.22, 0.65, f.lock);
        let brake = if braking {
            0.04 * smooth(0.08, 0.18, f.lock) * (1. - lock)
        } else {
            0.
        };
        g.brake_env = brake.max(g.brake_env + alpha(0.070) * (brake - g.brake_env));
        let sliding = if braking { 0.08 * lock } else { 0. };
        g.lock_env = sliding.max(g.lock_env + alpha(0.070) * (sliding - g.lock_env));
        g.brake_phase = (g.brake_phase + DT * 24.).fract();
        g.lock_phase = (g.lock_phase + DT * 15.).fract();
        let sum = g.brake_env + g.lock_env;
        let brake_wave = if sum > 0. {
            (g.brake_env * (TAU * g.brake_phase).sin() + g.lock_env * (TAU * g.lock_phase).sin())
                / sum
        } else {
            0.
        };
        let brake_peak = sum.min(0.08) * smooth(2., 7., car.speed);
        let asphalt = wheels[..2]
            .iter()
            .filter(|w| w.contact && w.material == Some(Surface::Asphalt))
            .map(|w| w.load)
            .sum::<f64>()
            / f.load.max(1.);
        g.asphalt_fraction += alpha(0.025) * (asphalt - g.asphalt_fraction);
        let mut road = 0.;
        let mut road_peak = 0.;
        for wave in [0.85, 1.37] {
            let hz = car.speed / wave;
            let peak = 0.009
                * g.asphalt_fraction
                * smooth(3., 12., car.speed)
                * smooth(6., 8., hz)
                * (1. - smooth(26., 30., hz));
            road += peak * (TAU * car.metres / wave).sin();
            road_peak += peak;
        }
        let cobble = self.cobble_amplitude;
        let road_peak = road_peak + cobble;
        let mut req = [
            rack,
            moment,
            catch,
            strike,
            brake_peak,
            g.scrub_env,
            road_peak,
        ];
        if g.rack_only {
            req[1..].fill(0.);
        }
        let total = (1. - g.condition_budget).max(0.);
        let envelope = total.min(0.90);
        let sum = req[0] + req[1];
        let k = if sum.abs() > envelope {
            envelope / sum.abs()
        } else {
            1.
        };
        g.brake_centering_delivered = if self.revision >= 4 {
            (rack - 0.94 * self.steering) * k
        } else {
            0.
        };
        let physical = sum * k;
        let rotation = req[2].clamp(-envelope - physical, envelope - physical);
        let dir = physical + rotation;
        let budget = 0.25_f64.min((total - dir.abs()).max(0.));
        if !g.initialized {
            g.scales = [1.; 3];
            g.initialized = true;
        }
        let contact = req[3] * g.scale(0, req[3].abs(), budget);
        let remaining = (budget - contact.abs()).max(0.);
        let slip = g.scale(1, req[4] + req[5], remaining);
        let road_scale = g.scale(2, req[6], (remaining - slip * (req[4] + req[5])).max(0.));
        g.requested = req;
        g.delivered = [
            req[0] * k,
            req[1] * k,
            rotation,
            contact,
            req[4] * slip,
            req[5] * slip,
            req[6] * road_scale,
        ];
        for i in 0..7 {
            let loss = (req[i] - g.delivered[i]).abs();
            g.max_loss[i] = g.max_loss[i].max(loss);
            if loss > 1e-8 {
                g.suppressed_ticks[i] += 1;
                g.suppression_run[i] += 1;
            } else {
                g.suppression_run[i] = 0;
            }
            g.longest_run[i] = g.longest_run[i].max(g.suppression_run[i]);
        }
        self.texture =
            contact + g.delivered[4] * brake_wave + g.delivered[5] * (TAU * g.scrub_phase).sin();
        self.cobble_amplitude = 0.;
        if !g.rack_only {
            self.texture += road * road_scale;
            self.cobble_amplitude = cobble * road_scale;
        }
        if self.revision >= 6 && !g.rack_only {
            let dynamics = car.dynamics.as_ref().unwrap();
            let room = (remaining - slip * (req[4] + req[5]) - req[6] * road_scale).max(0.);
            (g.shift.minimum, g.shift.maximum) = match self.revision {
                6 => (0.02, 0.08),
                7 => (0.065, 0.08),
                _ => (0.14, 0.22),
            };
            self.texture += g.shift.sample(
                dynamics.gear,
                dynamics.shift_seconds,
                dynamics.clutch_torque,
                self.shift_strength,
                room,
            );
        }
        g.separate = dir + self.texture;
        self.steering_limited = k < 1.;
        self.pre_clamp = g.separate + self.cobble_amplitude * (TAU * self.phase).sin();
        self.pre_clamp
    }
}

#[cfg(test)]
#[path = "grip_tests.rs"]
mod qualification;
