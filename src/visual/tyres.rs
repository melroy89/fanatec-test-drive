//! One-shot recordings for loaded lateral scrub and traction breakaway.
use anyhow::{Result, ensure};
use drive_sim::{Surface, physics::VehicleState};
use std::{path::Path, sync::Arc};

pub(super) struct Tyres {
    scrub: Vec<f32>,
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
        Ok(Self {
            scrub: read(&dir.join("scrub.wav"))?,
            chirp: read(&dir.join("screech.wav"))?,
            hard_chirp: read(&dir.join("hard-screech.wav"))?,
        })
    }
}

/// Smooth lateral scrub gives way to squeal as the patch slides faster.
/// Reconstruct slip velocities using the solver's low-speed denominators.
pub(super) fn level(state: &VehicleState) -> u16 {
    let mut power = 0.;
    let mut lateral_power = 0.;
    for w in &state.wheels {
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
        let slide = (w.longitudinal_slip * vx.max(2.)).hypot(lateral);
        let demand = ((w.grip_demand - 0.5) / 0.55).clamp(0., 1.);
        let intensity = ((slide - 0.22) / 4.).clamp(0., 1.) * demand;
        let weight = (w.load / 3200.).min(1.6);
        power += weight * intensity * intensity;
        lateral_power += weight * (((lateral - 0.3) / 3.).clamp(0., 1.) * demand).powi(2);
    }
    let quantize = |power: f64| ((power * 0.55).sqrt().min(1.) * 255.).round() as u16;
    quantize(power) << 8 | quantize(lateral_power)
}

pub(super) struct Playback {
    bank: Arc<Tyres>,
    scrub_pos: usize,
    scrub_armed: bool,
    lateral_frames: usize,
    scrub_cooldown: usize,
    chirp_pos: usize,
    armed: bool,
    quiet_frames: usize,
    hard_blend: f32,
    hard_target: f32,
    gain: [f32; 2],
    target: [f32; 2],
}

impl Playback {
    pub fn new(bank: Arc<Tyres>) -> Self {
        Self {
            chirp_pos: bank.chirp.len(),
            scrub_pos: bank.scrub.len(),
            scrub_armed: true,
            lateral_frames: 0,
            scrub_cooldown: 0,
            bank,
            armed: true,
            quiet_frames: 0,
            hard_blend: 0.,
            hard_target: 0.,
            gain: [0.; 2],
            target: [0.; 2],
        }
    }

    pub fn aim(&mut self, level: u16) {
        let slip = f32::from(level >> 8) / 255.;
        self.hard_target = ((slip - 0.7) / 0.3).clamp(0., 1.);
        let lateral = f32::from(level as u8) / 255.;
        self.target = [lateral * 0.40, (slip * 2.).min(1.) * 0.75];
        if slip < 0.08 {
            // Called every sixteen frames. Require sustained grip before another chirp.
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
        // Controls are sampled every 16 audio frames at 48 kHz.
        self.scrub_cooldown = self.scrub_cooldown.saturating_sub(16);
        const MIN_SLIDE: usize = 7200; // 150 ms
        self.lateral_frames = if lateral >= 0.16 {
            (self.lateral_frames + 16).min(MIN_SLIDE)
        } else {
            0
        };
        if lateral < 0.06 {
            self.scrub_armed = true;
        }
        if self.scrub_armed && self.lateral_frames == MIN_SLIDE && self.scrub_cooldown == 0 {
            self.scrub_armed = false;
            self.scrub_cooldown = 8 * 48000;
            self.scrub_pos = 0;
        }
    }

    pub fn frame(&mut self) -> f32 {
        for (gain, target) in self.gain.iter_mut().zip(self.target) {
            *gain += (target - *gain) * 0.002;
            if *gain < 1e-8 {
                *gain = 0.;
            }
        }
        let mut sample = 0.;
        if let Some(scrub) = self.bank.scrub.get(self.scrub_pos) {
            sample += scrub * self.gain[0];
            self.scrub_pos += 1;
        }
        if let Some(chirp) = self.bank.chirp.get(self.chirp_pos) {
            self.hard_blend += (self.hard_target - self.hard_blend) * 0.002;
            let mut voice = *chirp;
            if let Some(hard) = self.bank.hard_chirp.get(self.chirp_pos) {
                // Both takes share the event cursor. Ease back to the longer take at the seam.
                let remaining = self.bank.hard_chirp.len() - self.chirp_pos;
                let blend = self.hard_blend * (remaining as f32 / 960.).min(1.);
                voice += (hard * 0.55 - voice) * blend;
            }
            sample += voice * self.gain[1];
            self.chirp_pos += 1;
        }
        sample
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn held_cornering_scrub_plays_once() {
        let mut playback = Playback::new(Arc::new(Tyres {
            scrub: vec![1.; 32],
            chirp: vec![0.; 32],
            hard_chirp: vec![0.; 16],
        }));
        for block in 0..30000 {
            playback.aim(0x2240);
            let sound: f32 = (0..16).map(|_| playback.frame()).sum();
            assert_eq!(sound > 0., (449..451).contains(&block));
        }
    }

    #[test]
    fn separate_slides_respect_scrub_cooldown() {
        let mut playback = Playback::new(Arc::new(Tyres {
            scrub: vec![1.; 32],
            chirp: vec![0.],
            hard_chirp: vec![0.],
        }));
        let mut run = |level, blocks| {
            let mut audible = false;
            for _ in 0..blocks {
                playback.aim(level);
                for _ in 0..16 {
                    audible |= playback.frame() > 0.;
                }
            }
            audible
        };
        assert!(!run(0x2240, 100));
        run(0, 600);
        assert!(run(0x2240, 500));
        run(0, 1200);
        assert!(!run(0x2240, 500));
        // The new slide began inside the cooldown and is still in progress when it expires.
        assert!(run(0x2240, 24000));
        assert!(!run(0x2240, 25000));
    }

    #[test]
    fn held_wheelspin_fires_once_and_rearms_after_grip_returns() {
        let mut playback = Playback::new(Arc::new(Tyres {
            scrub: vec![0.],
            chirp: vec![1.; 32],
            hard_chirp: vec![1.; 16],
        }));
        let mut block = |level| {
            playback.aim(level);
            (0..16).map(|_| playback.frame()).sum::<f32>()
        };
        assert_eq!(block(0), 0.);
        assert!(block(0xff00) > 0.);
        assert!(block(0xff00) > 0.);
        for _ in 0..1000 {
            assert_eq!(block(0xff00), 0.);
        }
        block(0);
        assert_eq!(block(0xff00), 0.);
        for _ in 0..600 {
            block(0);
        }
        assert!(block(0xff00) > 0.);
    }
}
