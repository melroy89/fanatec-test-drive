//! Continuous axle scrub and a single driven-wheel breakaway chirp.
use anyhow::{Result, ensure};
use drive_sim::{Input, Surface, physics::VehicleState};
use std::{path::Path, sync::Arc};

pub(super) struct Tyres {
    textures: [Vec<f32>; 2],
    rolling: [Vec<f32>; 2],
    strikes: [Vec<f32>; 3],
    chirp: Vec<f32>,
    hard_chirp: Vec<f32>,
}

impl Tyres {
    pub fn load(dir: &Path) -> Result<Self> {
        fn read(path: &Path) -> Result<Vec<f32>> {
            let mut reader = hound::WavReader::open(path)?;
            let spec = reader.spec();
            ensure!(
                spec.channels == 1 && spec.sample_rate == 48000 && spec.bits_per_sample == 16,
                "expected mono 48 kHz PCM at {}",
                path.display()
            );
            let pcm = reader
                .samples::<i16>()
                .map(|s| s.map(|x| f32::from(x) / 32768.))
                .collect::<Result<Vec<_>, _>>()?;
            ensure!(!pcm.is_empty(), "empty tyre sample");
            Ok(pcm)
        }
        let scrub = read(&dir.join("scrub_long.wav"))?;
        let light = 247_200..410_400;
        let strong = 48_000..585_600;
        ensure!(
            scrub.len() >= light.end.max(strong.end),
            "incomplete Chrysler cornering take"
        );
        let cobble = read(&dir.join("cobble.wav"))?;
        ensure!(cobble.len() >= 4800, "incomplete cobble recording");
        let asphalt = read(&dir.join("asphalt.wav"))?;
        ensure!(asphalt.len() >= 4800, "incomplete asphalt recording");
        Ok(Self {
            rolling: [seam(&cobble), seam(&asphalt)],
            strikes: [
                read(&dir.join("kerb-1.wav"))?,
                read(&dir.join("kerb-2.wav"))?,
                read(&dir.join("kerb-3.wav"))?,
            ],
            // Take 04: light scrub at 5.15–8.55 s and sustained squeal at 1.00–12.20 s.
            textures: [seam(&scrub[light]), seam(&scrub[strong])],
            chirp: read(&dir.join("screech.wav"))?,
            hard_chirp: read(&dir.join("hard-screech.wav"))?,
        })
    }
}

// Rotate the overlapping endpoints into the beginning of each loop.
fn seam(source: &[f32]) -> Vec<f32> {
    let overlap = 2400;
    let end = source.len() - overlap;
    let mut pcm = source[..end].to_vec();
    for (i, dst) in pcm[..overlap].iter_mut().enumerate() {
        let t = i as f32 / overlap as f32;
        let t = t * t * (3. - 2. * t);
        *dst = source[end + i] * (1. - t) + *dst * t;
    }
    pcm
}

fn ramp(value: f64, start: f64, end: f64) -> f64 {
    let t = ((value - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn byte(value: f64) -> u8 {
    (255. * value.clamp(0., 1.)).round() as u8
}

// Each tyre contributes its share of rolling noise even with no slip.
pub(super) fn road_level(state: &VehicleState) -> u64 {
    let mut gain = [0.; 2];
    let mut word = [0; 8];
    for (index, w) in state.wheels.iter().enumerate() {
        if !w.contact || w.load <= 0. {
            continue;
        }
        let load = (w.load / 3200.).min(1.6).sqrt();
        let speed = w.contact_vx.abs();
        match w.material {
            Some(Surface::Cobbles) => gain[0] += 0.25 * load * ramp(speed, 0.2, 14.),
            Some(Surface::Asphalt) => gain[1] += 0.25 * load * ramp(speed, 0.2, 28.),
            Some(Surface::Kerb) => word[2 + index] = byte(load * ramp(speed, 0.4, 12.)),
            _ => {}
        }
    }
    word[0] = byte(gain[0]);
    word[1] = byte(gain[1]);
    u64::from_le_bytes(word)
}

#[derive(Default)]
struct Rolling {
    pos: usize,
    gain: f32,
    target: f32,
}

impl Rolling {
    fn frame(&mut self, pcm: &[f32], muted: bool) -> f32 {
        let target = if muted { 0. } else { self.target };
        self.gain += (target - self.gain) / if muted { 192. } else { 1440. };
        if self.gain < 1e-8 {
            self.gain = 0.;
            return 0.;
        }
        let sample = pcm[self.pos] * self.gain;
        self.pos += 1;
        if self.pos == pcm.len() {
            self.pos = 0;
        }
        sample
    }
}

#[derive(Default)]
struct Strike {
    quiet_frames: usize,
    position: usize,
    variation: usize,
    gain: f32,
}

/// One little-endian word: two axles (light, tonal, right share), launch, active/generation.
pub(super) fn level(state: &VehicleState, input: Input, bonnet: bool, generation: u16) -> u64 {
    let mut control = [0; 8];
    let mut launch_power = 0.;
    for (axle, wheels) in state.wheels.chunks_exact(2).enumerate() {
        let mut light = 0.0_f64;
        let mut tonal = 0.0_f64;
        let mut sides = [0.; 2];
        for (i, w) in wheels.iter().enumerate() {
            if !w.contact
                || w.load <= 0.
                || !matches!(
                    w.material,
                    Some(Surface::Asphalt | Surface::Cobbles | Surface::Kerb)
                )
            {
                continue;
            }
            let vx = w.contact_vx.abs();
            let lateral = (w.slip_angle.tan() * vx.max(0.1)).abs();
            let longitudinal = w.longitudinal_slip * vx.max(2.);
            let direction = if vx > 0.25 {
                w.contact_vx.signum()
            } else {
                f64::from(state.gear.signum())
            };
            let relative = longitudinal * direction;
            let load = (w.load / 3200.).min(1.6);
            let demand = ((w.grip_demand - 0.5) / 0.55).clamp(0., 1.);
            let powering = input.gas > 0. && input.clutch < 1. && state.gear != 0;
            if axle == 1 && powering && direction == f64::from(state.gear.signum()) && relative > 0.
            {
                let spin = ((relative - 0.22) / 4.).clamp(0., 1.) * demand;
                launch_power += load * spin * spin;
            }
            let braking = input.brake > 0. || (axle == 1 && input.handbrake > 0.);
            let skid = if braking {
                lateral.hypot((-relative).max(0.).min(vx))
            } else {
                lateral
            };
            let weight = load.sqrt() * demand;
            let strong = ramp(skid, 1., 2.5);
            let soft = ramp(skid, 0.4, 1.15) * (1. - strong);
            light = light.max(soft * weight);
            tonal = tonal.max(strong * weight);
            sides[i] = (soft + strong) * weight;
        }
        let total = sides[0] + sides[1];
        let perspective = if bonnet && axle == 1 { 0.83 } else { 1. };
        let j = axle * 3;
        control[j] = byte(light * perspective);
        control[j + 1] = byte(tonal * perspective);
        control[j + 2] = if total > 0. {
            byte(sides[1] / total)
        } else {
            128
        };
    }
    control[6] = byte((launch_power * 0.55).sqrt());
    control[7] = 0x80 | (generation as u8 & 0x7f);
    u64::from_le_bytes(control)
}

#[derive(Default)]
struct Axle {
    pos: [usize; 2],
    gain: [f32; 2],
    target: [f32; 2],
    pan: f32,
    pan_target: f32,
}
impl Axle {
    fn frame(&mut self, bank: &Tyres, muted: bool) -> [f32; 2] {
        let mut sample = 0.;
        for (i, pcm) in bank.textures.iter().enumerate() {
            let gain = &mut self.gain[i];
            // Exponential time constants at 48 kHz: 40 ms up, 100 ms down, 4 ms mute.
            let step = if muted {
                1. / 192.
            } else if self.target[i] > *gain {
                1. / 1920.
            } else {
                1. / 4800.
            };
            *gain += (self.target[i] - *gain) * step;
            if *gain < 1e-8 && self.target[i] == 0. {
                *gain = 0.;
                continue;
            }
            sample += pcm[self.pos[i]] * *gain;
            self.pos[i] += 1;
            if self.pos[i] == pcm.len() {
                self.pos[i] = 0;
            }
        }
        self.pan += (self.pan_target - self.pan) / 1920.;
        [sample * (1. - self.pan), sample * (1. + self.pan)]
    }
}

pub(super) struct Playback {
    bank: Arc<Tyres>,
    axles: [Axle; 2],
    rolling: [Rolling; 2],
    strikes: [Strike; 4],
    last: u8,
    chirp_pos: usize,
    armed: bool,
    quiet_frames: usize,
    hard_blend: f32,
    hard_target: f32,
    gain: f32,
    target: f32,
}

impl Playback {
    pub fn new(bank: Arc<Tyres>) -> Self {
        Self {
            chirp_pos: bank.chirp.len(),
            bank,
            rolling: Default::default(),
            strikes: Default::default(),
            axles: [Axle::default(), Axle::default()],
            last: 0,
            armed: true,
            quiet_frames: 0,
            hard_blend: 0.,
            hard_target: 0.,
            gain: 0.,
            target: 0.,
        }
    }
    pub fn aim_road(&mut self, level: u64) {
        let bytes = level.to_le_bytes();
        self.rolling[0].target = f32::from(bytes[0]) / 255. * 0.1685;
        self.rolling[1].target = f32::from(bytes[1]) / 255. * 0.13;
        for (i, strike) in self.strikes.iter_mut().enumerate() {
            if bytes[2 + i] == 0 {
                strike.quiet_frames = (strike.quiet_frames + 16).min(4800);
            } else if self.last != 0 {
                if strike.quiet_frames >= 4800 {
                    strike.variation = (strike.variation + 1) % 3;
                    strike.position = 0;
                    strike.gain = f32::from(bytes[2 + i]) / 255. * 0.42;
                }
                strike.quiet_frames = 0;
            }
        }
    }
    pub fn aim(&mut self, word: u64) {
        let control = word.to_le_bytes();
        let tag = control[7];
        if tag != self.last && tag != 0 {
            for (i, strike) in self.strikes.iter_mut().enumerate() {
                *strike = Strike {
                    quiet_frames: 4800,
                    variation: i % 3,
                    ..Default::default()
                };
            }
            self.armed = true;
            self.quiet_frames = 0;
            self.chirp_pos = self.bank.chirp.len();
            for (i, axle) in self.axles.iter_mut().enumerate() {
                axle.pos = self.bank.textures.each_ref().map(|p| i * p.len() / 2);
            }
        }
        self.last = tag;
        for (i, axle) in self.axles.iter_mut().enumerate() {
            let j = i * 3;
            axle.target = [
                f32::from(control[j]) / 255. * 0.1126, // Match the louder light passage to the previous mix.
                f32::from(control[j + 1]) / 255. * 0.1698,
            ];
            axle.pan_target = (f32::from(control[j + 2]) / 255. - 0.5) * 0.46;
        }
        let slip = f32::from(control[6]) / 255.;
        self.hard_target = ((slip - 0.7) / 0.3).clamp(0., 1.);
        self.target = (slip * 2.).min(1.) * 0.5957;
        if slip < 0.08 {
            self.quiet_frames = (self.quiet_frames + 16).min(9600);
            self.armed |= self.quiet_frames == 9600;
        } else {
            self.quiet_frames = 0;
            if self.armed && slip >= 0.32 {
                self.hard_blend = self.hard_target;
                self.chirp_pos = 0;
                self.armed = false;
            }
        }
    }
    pub fn frame(&mut self) -> [f32; 2] {
        let mut chirp = 0.;
        self.gain += (self.target - self.gain) * 0.002;
        if self.gain < 1e-8 {
            self.gain = 0.;
        }
        if let Some(voice) = self.bank.chirp.get(self.chirp_pos) {
            chirp = *voice;
            self.hard_blend += (self.hard_target - self.hard_blend) * 0.002;
            if let Some(hard) = self.bank.hard_chirp.get(self.chirp_pos) {
                let remaining = self.bank.hard_chirp.len() - self.chirp_pos;
                let blend = self.hard_blend * (remaining as f32 / 960.).min(1.);
                chirp += (hard * 0.55 - chirp) * blend;
            }
            chirp *= self.gain;
            self.chirp_pos += 1;
        }
        let [front, rear] = self
            .axles
            .each_mut()
            .map(|a| a.frame(&self.bank, self.last == 0));
        let mut road = 0.;
        for (voice, pcm) in self.rolling.iter_mut().zip(&self.bank.rolling) {
            road += voice.frame(pcm, self.last == 0);
        }
        let mut stereo = [
            front[0] + rear[0] + chirp + road,
            front[1] + rear[1] + chirp + road,
        ];
        for (i, voice) in self.strikes.iter_mut().enumerate() {
            if voice.gain == 0. {
                continue;
            }
            if self.last == 0 {
                voice.gain *= 0.995;
            }
            if let Some(sample) = self.bank.strikes[voice.variation].get(voice.position) {
                let v = sample * voice.gain;
                stereo[i % 2] += v;
                stereo[1 - i % 2] += 0.32 * v;
                voice.position += 1;
            } else {
                voice.gain = 0.;
            }
        }
        stereo
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drive_sim::physics::WheelState;

    fn wheel(vx: f64, vy: f64, slip: f64) -> WheelState {
        WheelState {
            contact: true,
            material: Some(Surface::Asphalt),
            load: 3200.,
            grip_demand: 1.2,
            contact_vx: vx,
            slip_angle: vy.atan2(vx.abs().max(0.1)),
            longitudinal_slip: slip,
            ..Default::default()
        }
    }

    #[test]
    fn cobbles_follow_loaded_rolling_contacts_without_slip() {
        let mut state = VehicleState::default();
        state.wheels = [wheel(14., 0., 0.); 4];
        assert_eq!(road_level(&state).to_le_bytes()[0], 0);
        state.wheels[0].material = Some(Surface::Cobbles);
        assert_eq!(road_level(&state).to_le_bytes()[0], 64);
        state.wheels[1] = state.wheels[0];
        assert_eq!(road_level(&state).to_le_bytes()[0], 128);
        state.wheels[0].contact = false;
        state.wheels[1].contact_vx = 0.;
        assert_eq!(road_level(&state).to_le_bytes()[0], 0);
    }

    #[test]
    fn lateral_slip_controls_axle_texture_and_side() {
        let mut state = VehicleState::default();
        for (index, vy) in [(0, 0.), (0, 0.8), (1, 3.), (2, 1.5)] {
            state.wheels = [WheelState::default(); 4];
            state.wheels[index] = wheel(20., vy, 0.);
            let c = level(
                &state,
                Input {
                    gas: 1.,
                    ..Default::default()
                },
                false,
                0,
            )
            .to_le_bytes();
            let axle = (index / 2) * 3;
            assert_eq!(c[6], 0);
            assert_eq!(c[(axle + 3) % 6], 0);
            assert_eq!(c[(axle + 4) % 6], 0);
            assert_eq!(c[axle] > 0, vy > 0.4 && vy < 2.5);
            assert_eq!(c[axle + 1] > 0, vy > 1.);
            if vy > 0. {
                assert_eq!(c[axle + 2], if index % 2 == 1 { 255 } else { 0 });
            }
        }
        state.wheels[2].load = 0.;
        assert_eq!(
            level(&state, Input::default(), false, 0).to_le_bytes()[3..5],
            [0, 0]
        );
    }

    #[test]
    fn wheelspin_and_lockup_use_separate_voices_in_either_direction() {
        let mut s = VehicleState::default();
        for gear in [1, -1] {
            s.gear = gear;
            let sign = f64::from(gear);
            let power = Input {
                gas: 1.,
                ..Default::default()
            };
            s.wheels[2] = wheel(0., 0., 3. * sign);
            let c = level(&s, power, false, 0).to_le_bytes();
            assert!(c[6] > 82 && c[3] == 0 && c[4] == 0);
            assert_eq!(
                level(
                    &s,
                    Input {
                        clutch: 1.,
                        ..power
                    },
                    false,
                    0
                )
                .to_le_bytes()[6],
                0
            );
            s.wheels[2] = wheel(12. * sign, 0., -sign);
            let c = level(
                &s,
                Input {
                    brake: 1.,
                    ..Default::default()
                },
                false,
                0,
            )
            .to_le_bytes();
            assert!(c[4] > 0 && c[6] == 0);
            assert_eq!(level(&s, Input::default(), false, 0).to_le_bytes()[4], 0);
        }
    }

    fn bank() -> Arc<Tyres> {
        Arc::new(Tyres {
            rolling: [vec![0.1; 100], vec![0.1; 100]],
            strikes: [vec![0.1; 50], vec![0.1; 50], vec![0.1; 50]],
            textures: [vec![0.1; 63], vec![0.2; 61]],
            chirp: vec![0.5; 64],
            hard_chirp: vec![0.4; 32],
        })
    }
    fn play(p: &mut Playback, control: [u8; 8], blocks: usize) -> f32 {
        let mut last = 0.;
        for _ in 0..blocks {
            p.aim(u64::from_le_bytes(control));
            for _ in 0..16 {
                last = p.frame()[0];
            }
        }
        last
    }
    #[test]
    fn right_kerb_only_rearms_after_leaving_the_strip() {
        let mut p = Playback::new(bank());
        p.aim(128u64 << 56);
        let right_front = 255u64 << 24;
        p.aim_road(right_front);
        let [left, right] = p.frame();
        assert!(right > left && left > 0.);
        for _ in 0..100 {
            p.frame();
        }
        p.aim_road(0);
        p.aim_road(right_front);
        assert_eq!(p.frame(), [0.; 2]);
        for _ in 0..300 {
            p.aim_road(0);
        }
        p.aim_road(right_front);
        assert!(p.frame()[1] > 0.);
    }

    #[test]
    fn cornering_sustains_releases_and_returns_without_a_cooldown() {
        let mut p = Playback::new(bank());
        let corner = [80, 200, 128, 0, 0, 128, 0, 128];
        let sustained = play(&mut p, corner, 12000);
        assert!(sustained > 0.01);
        assert!(play(&mut p, [0, 0, 128, 0, 0, 128, 0, 128], 2400) < 0.001);
        assert!(play(&mut p, corner, 400) > sustained * 0.9);
        assert!(play(&mut p, [0; 8], 120) < 0.001);
    }
    #[test]
    fn wheelspin_chirps_once_until_grip_returns() {
        let mut p = Playback::new(bank());
        let spin = [0, 0, 128, 0, 0, 128, 255, 128];
        assert!(play(&mut p, spin, 1) > 0.);
        assert_eq!(play(&mut p, spin, 2400), 0.);
        play(&mut p, [0, 0, 128, 0, 0, 128, 0, 128], 600);
        assert!(play(&mut p, spin, 1) > 0.);
    }
}
