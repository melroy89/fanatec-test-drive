use super::*;
mod tests {
    use super::*;
    use drive_sim::{Track, physics::VehicleState};

    fn fixture(speed: f64) -> Car {
        let mut car = Car::new(Track::Proving);
        car.speed = speed;
        let mut state = VehicleState::default();
        for w in &mut state.wheels {
            w.contact = true;
            w.load = 3500.;
            w.contact_vx = speed;
            w.material = Some(Surface::Asphalt);
        }
        car.dynamics = Some(state);
        car
    }
    fn mixer() -> Mixer {
        Mixer {
            revision: 3,
            ..Default::default()
        }
    }
    fn sample(m: &mut Mixer, c: &Car, brake: f64) {
        m.v3.prepare(c, brake, 1200., [100; 2], ConditionMode::Damper, false);
        m.sample(c, 0.035);
    }
    #[test]
    fn held_corner_builds_braking_weight_until_front_grip_releases() {
        for sign in [-1., 1.] {
            let mut car = fixture(15.);
            for w in &mut car.dynamics.as_mut().unwrap().wheels[..2] {
                w.force[1] = 1000. * sign;
                w.steer = 0.1 * sign;
                w.grip_demand = 0.7;
                w.slip_angle = 0.04;
            }
            let mut m = Mixer {
                revision: 4,
                revision2_rack: true,
                ..Default::default()
            };
            for _ in 0..120 {
                sample(&mut m, &car, 0.);
            }
            let baseline = m.v3.delivered[0];
            assert!((baseline - 0.94 * m.steering).abs() < 1e-10);
            for _ in 0..120 {
                sample(&mut m, &car, 0.35);
            }
            assert!((m.v3.delivered[0] - baseline) * sign > 0.1);
            for w in &mut car.dynamics.as_mut().unwrap().wheels[..2] {
                w.grip_demand = 1.3;
                w.slip_angle = 0.15;
            }
            sample(&mut m, &car, 0.35);
            assert_eq!(m.v3.brake_centering_delivered, 0.);
        }
    }
    #[test]
    fn release_latches_on_plateau_and_reversal_uses_normal_slew() {
        for sign in [-1., 1.] {
            let mut c = fixture(15.);
            for w in &mut c.dynamics.as_mut().unwrap().wheels[..2] {
                w.force[1] = sign * 0.2 * REFERENCE_NM * STEERING_RATIO / (2. * ASSIST * 0.035);
                w.grip_demand = 1.2;
                w.slip_angle = 0.15;
            }
            let mut m = mixer();
            m.steering = 0.6 * sign;
            for expected in [0.116667, 0.116667, 0.10818] {
                let old = m.steering;
                sample(&mut m, &c, 0.);
                assert!(((old - m.steering) * sign - expected).abs() < 0.001);
                assert!(m.steering * sign >= 0.2 - 1e-12 && m.v3.releasing);
            }
            for w in &mut c.dynamics.as_mut().unwrap().wheels[..2] {
                w.force[1] *= -1.;
            }
            let old = m.steering;
            sample(&mut m, &c, 0.);
            assert!(!m.v3.releasing && (m.steering - old).abs() <= 6. * DT + 1e-12);
        }
    }
    #[test]
    fn rack_assistance_has_a_signed_budget() {
        for sign in [-1., 1.] {
            for (rack, expected) in [(0.12, 0.), (0.03, 0.05), (-0.03, 0.08)] {
                assert!((supplement(0.08 * sign, rack * sign) - expected * sign).abs() < 1e-12);
            }
        }
    }
    #[test]
    fn trail_braking_kerb_reserves_every_peak_in_both_directions() {
        for sign in [-1., 1.] {
            let mut c = fixture(20.);
            c.lateral = -3. * sign;
            let mut m = mixer();
            for tick in 0..180 {
                for (i, w) in c.dynamics.as_mut().unwrap().wheels.iter_mut().enumerate() {
                    w.slip_angle = if i < 2 { 0.12 } else { 0.40 };
                    w.grip_demand = 1.3;
                    w.longitudinal_slip = -0.7;
                    if i < 2 {
                        w.force = [-1400., sign * 7600., 3500.];
                    }
                    if i == 0 && tick >= 60 {
                        w.material = Some(Surface::Kerb);
                        w.vertical_speed = if tick % 2 == 0 { 8. } else { -8. };
                    }
                    if i == 1 {
                        w.material = Some(Surface::Cobbles);
                    }
                }
                sample(&mut m, &c, 0.8);
                let d = m.v3.delivered;
                let bound = (d[0] + d[1] + d[2]).abs()
                    + d[3].abs()
                    + d[4]
                    + d[5]
                    + d[6]
                    + m.v3.condition_budget;
                assert!(bound <= 1. + 1e-12 && m.normalized.abs() <= 1.);
                if tick > 60 {
                    assert!(
                        m.v3.requested[2] * sign < 0.
                            && m.v3.requested[4] > 0.
                            && m.v3.requested[5] > 0.
                    );
                    assert_eq!(d[1], 0.);
                }
            }
            assert!(m.v3.suppressed_ticks[6] > 0);
            eprintln!(
                "trail-braking kerb sign {sign}: longest ticks {:?}, maximum attenuation {:?}",
                m.v3.longest_run, m.v3.max_loss
            );
        }
    }
    #[test]
    fn stale_rotation_cannot_push_through_reversal_or_inactive_gates() {
        let mut c = fixture(18.);
        c.lateral = 3.;
        for w in &mut c.dynamics.as_mut().unwrap().wheels[2..] {
            w.grip_demand = 1.2;
            w.slip_angle = 0.25;
        }
        let mut m = mixer();
        for _ in 0..15 {
            sample(&mut m, &c, 0.);
        }
        assert!(m.v3.delivered[2] > 0.);
        c.lateral *= -1.;
        sample(&mut m, &c, 0.);
        assert!(m.v3.delivered[2] <= 0.);
        let corner = c.clone();
        for mode in 0..4 {
            c = corner.clone();
            let wheels = &mut c.dynamics.as_mut().unwrap().wheels;
            match mode {
                0 => c.speed = -18.,
                1 => {
                    for w in &mut wheels[..2] {
                        w.contact = false;
                    }
                }
                2 => {
                    for w in &mut wheels[..2] {
                        w.slip_angle = 0.4;
                    }
                }
                _ => {
                    for w in wheels {
                        w.slip_angle = 0.12;
                    }
                }
            }
            sample(&mut m, &c, 0.);
            assert_eq!(m.v3.delivered[2], 0.);
        }
    }

    #[test]
    fn braking_bias_lock_fade_and_split_grip_direction() {
        let mut c = fixture(10.);
        let mut m = mixer();
        for w in &mut c.dynamics.as_mut().unwrap().wheels[..2] {
            w.force[0] = -3500.;
            w.longitudinal_slip = -1.;
        }
        let mut previous = 0.08;
        for i in (0..=500).rev() {
            c.speed = i as f64 / 50.;
            sample(&mut m, &c, 1.);
            assert!(m.v3.requested[1].abs() < 1e-12);
            let peak = m.v3.requested[4];
            assert!(peak <= previous + 1e-12 && previous - peak < 0.001);
            previous = peak;
        }
        assert_eq!(previous, 0.);
        c.speed = 10.;
        for side in [0, 1] {
            let w = &mut c.dynamics.as_mut().unwrap().wheels;
            w[side].force[0] = -3000.;
            w[1 - side].force[0] = -1000.;
            sample(&mut m, &c, 1.);
            assert!(if side == 0 {
                m.v3.requested[1] < 0.
            } else {
                m.v3.requested[1] > 0.
            });
        }
        let mut throttle = mixer();
        sample(&mut throttle, &c, 0.);
        assert_eq!(throttle.v3.requested[4], 0.);
    }
    #[test]
    fn straight_asphalt_peak_and_rms_at_road_speeds() {
        for kph in [30., 60., 100.] {
            let mut rms = [0.; 2];
            for (i, mat) in [Surface::Asphalt, Surface::Cobbles].into_iter().enumerate() {
                let mut c = fixture(kph / 3.6);
                for w in &mut c.dynamics.as_mut().unwrap().wheels {
                    w.material = Some(mat);
                }
                let mut m = mixer();
                for _ in 0..600 {
                    c.metres += c.speed * DT;
                    sample(&mut m, &c, 0.);
                    if i == 0 {
                        assert!(m.normalized.abs() <= 0.018);
                    }
                    rms[i] += m.normalized.powi(2) / 600.;
                }
            }
            assert!(rms[0].sqrt() < 0.25 * rms[1].sqrt());
        }
    }
}

mod vehicle_tests {
    use super::*;
    use drive_sim::{
        Input, Track,
        physics::{R, Simulator},
        transforms::{self as tf, V},
    };

    fn chassis() -> (Simulator, Car) {
        let mut s = Simulator::new(Track::Proving, Default::default());
        let mut c = Car::new(Track::Proving);
        for _ in 0..60 {
            s.tick(
                &mut c,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
        }
        assert!(s.state.wheels.iter().all(|w| w.contact && w.load > 0.));
        (s, c)
    }

    // Constrain the body motion on a skidpad while the actual contact model solves tyre forces.
    fn sweep(speed: f64, steer: f64, yaw: f64, side_speed: f64, gas: f64) -> (f64, f64, f64) {
        let (mut s, mut c) = chassis();
        for w in &mut s.state.wheels {
            w.omega = speed / R;
        }
        let mut old = Mixer {
            revision: 2,
            ..Default::default()
        };
        let mut new = Mixer {
            revision: 3,
            ..Default::default()
        };
        let mut means = [0.; 3];
        for tick in 0..72 {
            let b = &mut s.bodies[s.chassis];
            let v = tf::world_direction(b.position(), V::new(speed, side_speed, 0.));
            let omega = tf::world_direction(b.position(), V::new(0., 0., yaw));
            b.set_linvel(v, true);
            b.set_angvel(omega, true);
            s.tick(
                &mut c,
                Input {
                    steer,
                    gas,
                    ..Default::default()
                },
            );
            old.sample(&c, s.parameters.trail);
            new.sample(&c, s.parameters.trail);
            let b = &s.bodies[s.chassis];
            let right = tf::world_direction(b.position(), -V::y());
            let forward = tf::world_direction(b.position(), V::x());
            let velocity = b.linvel() + b.angvel().cross(&(forward * ANCHORS[0][0]));
            let target = velocity.dot(&right).atan2(velocity.dot(&forward));
            let w = &s.state.wheels;
            let error = target + (w[0].steer + w[1].steer) / 2.;
            assert!(new.v3.delivered[2] * error >= -1e-10);
            if tick >= 48 {
                means[0] += old.steering.abs() / 24.;
                means[1] += new.steering.abs() / 24.;
                means[2] += new.v3.desired_catch.abs() / 24.;
            }
        }
        (means[0], means[1], means[2])
    }
    #[test]
    fn free_chassis_rear_rotation_transients() {
        for sign in [-1., 1.] {
            for power in [false, true] {
                let (mut sim, mut car) = chassis();
                let b = &mut sim.bodies[sim.chassis];
                let v = tf::world_direction(b.position(), V::new(18., -3.2 * sign, 0.));
                let spin = tf::world_direction(b.position(), V::new(0., 0., 1.8 * sign));
                b.set_linvel(v, true);
                b.set_angvel(spin, true);
                for w in &mut sim.state.wheels {
                    w.omega = 18. / R;
                }
                let mut m = Mixer {
                    revision: 3,
                    ..Default::default()
                };
                let mut peak: f64 = 0.;
                for n in 0..50 {
                    sim.tick(
                        &mut car,
                        Input {
                            gas: if power || n < 3 { 1. } else { 0. },
                            ..Default::default()
                        },
                    );
                    m.sample(&car, sim.parameters.trail);
                    peak = peak.max(m.v3.desired_catch.abs());
                    let b = &sim.bodies[sim.chassis];
                    let forward = tf::world_direction(b.position(), V::x());
                    let right = tf::world_direction(b.position(), -V::y());
                    let velocity = b.linvel() + b.angvel().cross(&(forward * ANCHORS[0][0]));
                    let wheels = &sim.state.wheels;
                    let error = velocity.dot(&right).atan2(velocity.dot(&forward))
                        + (wheels[0].steer + wheels[1].steer) * 0.5;
                    assert!(m.v3.delivered[2] * error >= -1e-10);
                }
                assert!(peak > 0.001);
            }
        }
    }

    #[test]
    fn anti_lock_brakes_reduce_brake_scrub_without_steering_bias() {
        let locked = braking_scrub_peak(false);
        let regulated = braking_scrub_peak(true);
        assert!(locked > 0.035);
        assert!(regulated < 0.01, "ABS scrub peak {regulated}");
    }

    fn braking_scrub_peak(anti_lock_brakes: bool) -> f64 {
        let (mut sim, mut car) = chassis();
        sim.config.anti_lock_brakes = anti_lock_brakes;
        let b = &mut sim.bodies[sim.chassis];
        let forward = tf::world_direction(b.position(), V::x());
        b.set_linvel(forward * 18., true);
        for w in &mut sim.state.wheels {
            w.omega = 18. / R;
        }
        let mut m = Mixer {
            revision: 3,
            ..Default::default()
        };
        let mut bias = 0.;
        let mut peak: f64 = 0.;
        for _ in 0..120 {
            sim.tick(
                &mut car,
                Input {
                    brake: 1.,
                    clutch: 1.,
                    ..Default::default()
                },
            );
            m.v3.prepare(
                &car,
                1.,
                sim.parameters.mass,
                [100; 2],
                ConditionMode::Damper,
                false,
            );
            m.sample(&car, sim.parameters.trail);
            bias += m.v3.delivered[1] / 120.;
            peak = peak.max(m.v3.delivered[4]);
        }
        assert!(bias.abs() < 0.01, "braking bias {bias}");
        peak
    }

    #[test]
    fn small_corrections_and_locked_deceleration() {
        let (mut sim, mut car) = chassis();
        let mut m = Mixer {
            revision: 3,
            ..Default::default()
        };
        let mut rows =
            String::from("tick,speed,steer_deg,brake_peak,rack,damper,road_peak,lateral_peak\n");
        let mut tick = 0;
        for (stage, speed) in [
            10.,
            3.,
            0.2,
            0.5,
            1.,
            2.,
            3.,
            30. / 3.6,
            60. / 3.6,
            100. / 3.6,
        ]
        .into_iter()
        .enumerate()
        {
            for n in 0..240 {
                let t = n as f64 / 239.;
                let v = match stage {
                    0 => speed * (1. - t),
                    1 => speed * (1. - (2. * t - 1.).abs()),
                    _ => speed,
                };
                let angle = if stage < 2 || n < 60 || n >= 180 {
                    0.
                } else {
                    2. * (TAU * n as f64 / 60.).sin()
                };
                let b = &mut sim.bodies[sim.chassis];
                let forward = tf::world_direction(b.position(), V::x());
                b.set_linvel(forward * v, true);
                b.set_angvel(V::zeros(), true);
                for w in &mut sim.state.wheels {
                    w.omega = if stage == 0 { 0. } else { v / R };
                }
                let brake = if stage == 0 { 1. } else { 0. };
                sim.tick(
                    &mut car,
                    Input {
                        steer: angle.to_radians() / 16. / 0.48,
                        brake,
                        clutch: 1.,
                        ..Default::default()
                    },
                );
                m.v3.prepare(
                    &car,
                    brake,
                    sim.parameters.mass,
                    [100; 2],
                    ConditionMode::Damper,
                    false,
                );
                m.sample(&car, sim.parameters.trail);
                assert!(m.v3.damper > 0);
                if car.speed < 2. {
                    assert_eq!(m.v3.delivered[4], 0.);
                }
                use std::fmt::Write;
                writeln!(
                    rows,
                    "{tick},{v},{angle},{},{},{},{},{}",
                    m.v3.delivered[4],
                    m.steering,
                    m.v3.damper,
                    m.v3.delivered[6],
                    m.v3.delivered[5]
                )
                .unwrap();
                tick += 1;
            }
        }
        if let Some(path) = std::env::var_os("FTD_GRIP_SWEEP_CSV") {
            std::fs::write(path, rows).unwrap();
        }
    }

    #[test]
    fn mirrored_steering_speed_and_rotation_sweeps() {
        for sign in [-1., 1.] {
            let mut rack = Vec::new();
            for steering in [0.02, 0.05, 0.1, 0.2, 0.4, 0.7, 1.] {
                let (old, new, _) = sweep(15., steering * sign, 0., 0., 0.);
                if steering <= 0.05 {
                    assert!((old - new).abs() <= 0.1 * old);
                }
                rack.push(new);
            }
            eprintln!("steering sweep sign {sign}: {rack:?}");
            let peak = rack.iter().copied().fold(0., f64::max);
            assert!(rack.last().unwrap() < &(0.75 * peak), "{rack:?}");
            for speed in [6., 15., 25.] {
                // Impose a 35 m radius, then increase steering with lateral acceleration.
                let steer = (2.6_f64 / 35.).atan() / 0.48 + 0.0007 * speed * speed;
                let (old, new, _) = sweep(speed, sign * steer, -sign * speed / 35., 0., 0.);
                eprintln!("radius 35 m, {speed} m/s, sign {sign}: rack v2 {old:.3} v3 {new:.3}");
            }
            for gas in [0., 1.] {
                // Opposite lateral velocities at the two axles create rear-dominant slip.
                let (_, _, catch) = sweep(15., 0., sign * 1.8, -sign * 3.2, gas);
                assert!(catch > 0.001, "rear rotation at throttle {gas}: {catch}");
            }
        }
    }
}

#[test]
fn shift_pulse_waits_for_takeup_and_respects_headroom() {
    fn shift(from: i8, to: i8, load: f64, strength: u8, room: f64) -> Vec<f64> {
        let mut pulse = super::ShiftPulse {
            minimum: 0.14,
            maximum: 0.22,
            ..Default::default()
        };
        assert_eq!(pulse.sample(from, load, strength, room), 0.);
        assert_eq!(pulse.sample(to, 0., strength, room), 0.);
        assert_eq!(pulse.sample(to, 0., strength, room), 0.);
        (0..24)
            .map(|_| pulse.sample(to, 300., strength, room))
            .collect()
    }
    let hard = shift(3, 2, 270., 100, 1.);
    assert!(hard[..12].iter().all(|v| v.abs() > 0.));
    assert!(hard[12..].iter().all(|v| *v == 0.));
    assert!(hard.iter().sum::<f64>().abs() < 1e-12);
    let peak = |xs: Vec<f64>| xs.into_iter().map(f64::abs).fold(0., f64::max);
    assert!((peak(hard) - 0.22).abs() < 1e-12);
    assert!((peak(shift(2, 3, 0., 100, 1.)) - 0.14).abs() < 1e-12);
    assert_eq!(peak(shift(2, 3, 270., 100, 0.01)), 0.01);
    for (from, to, strength) in [(2, 2, 100), (1, 0, 100), (2, 3, 0)] {
        assert_eq!(peak(shift(from, to, 270., strength, 1.)), 0.);
    }
}
