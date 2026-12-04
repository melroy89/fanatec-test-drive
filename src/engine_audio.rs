//! Stereo Procar sample bank shared by real-time playback and offline rendering.
use anyhow::{Context, Result, ensure};
use std::{path::Path, sync::Arc};

pub const RATE: u32 = 48_000;
pub const FRAMES_PER_TICK: usize = RATE as usize / drive_sim::HZ as usize;
const ANCHORS: [f64; 4] = [3200., 5497., 3200., 5785.];

struct Layer {
    frames: Vec<[f32; 2]>,
    stride: f64,
}

pub struct Bank(Vec<Layer>);

impl Bank {
    pub fn load(dir: &Path) -> Result<Self> {
        let mut layers = Vec::new();
        for (i, name) in ["on_low", "on_midhigh", "off_lower", "off_midhigh"]
            .iter()
            .enumerate()
        {
            let path = dir.join(format!("{name}.wav"));
            let mut reader =
                hound::WavReader::open(&path).with_context(|| path.display().to_string())?;
            let spec = reader.spec();
            ensure!(
                spec.channels == 2
                    && spec.sample_format == hound::SampleFormat::Float
                    && spec.bits_per_sample == 32
                    && spec.sample_rate > 0,
                "expected stereo float WAV at {}",
                path.display()
            );
            let pcm: Vec<_> = reader.samples::<f32>().collect::<Result<_, _>>()?;
            ensure!(
                pcm.len() >= 4 && pcm.len() % 2 == 0,
                "empty or incomplete stereo loop"
            );
            let rms =
                (pcm.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / pcm.len() as f64).sqrt();
            ensure!(rms.is_finite() && rms > 0., "invalid loop level");
            let trim = if i < 2 { 0.13 } else { 0.075 } / rms as f32;
            let frames = pcm
                .chunks_exact(2)
                .map(|p| [p[0] * trim, p[1] * trim])
                .collect();
            layers.push(Layer {
                frames,
                stride: f64::from(spec.sample_rate) / (f64::from(RATE) * ANCHORS[i]),
            });
        }
        Ok(Self(layers))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Drive {
    pub rpm: f32,
    pub load: f32,
    pub volume: f32,
}
impl Default for Drive {
    fn default() -> Self {
        Self {
            rpm: 860.,
            load: 0.,
            volume: 0.,
        }
    }
}
pub struct Mixer {
    bank: Arc<Bank>,
    phase: [f64; 4],
    current: Drive,
    target: Drive,
    remaining: usize,
}
impl Mixer {
    pub fn new(bank: Arc<Bank>) -> Self {
        Self {
            bank,
            phase: [0.; 4],
            current: Drive::default(),
            target: Drive::default(),
            remaining: 0,
        }
    }
    pub fn aim(&mut self, target: Drive, frames: usize, reset: bool) {
        if reset {
            self.current.rpm = target.rpm;
            self.current.load = target.load;
        }
        self.target = target;
        self.remaining = frames.max(1);
    }
    pub fn frame(&mut self) -> [f32; 2] {
        let c = &mut self.current;
        if self.remaining > 0 {
            let f = 1. / self.remaining as f32;
            c.rpm += (self.target.rpm - c.rpm) * f;
            c.load += (self.target.load - c.load) * f;
            c.volume += (self.target.volume - c.volume) * f;
            self.remaining -= 1;
        }
        if c.volume == 0. {
            return [0.; 2];
        }
        let mut out = [0.; 2];
        for (pair, load) in [c.load.sqrt(), (1. - c.load).sqrt()]
            .into_iter()
            .enumerate()
        {
            let low = pair * 2;
            let x = ((c.rpm - ANCHORS[low] as f32) / (ANCHORS[low + 1] - ANCHORS[low]) as f32)
                .clamp(0., 1.);
            let (high_gain, low_gain) = (x * std::f32::consts::FRAC_PI_2).sin_cos();
            for (i, gain) in [(low, low_gain), (low + 1, high_gain)] {
                let layer = &self.bank.0[i];
                let pos = &mut self.phase[i];
                *pos += f64::from(c.rpm) * layer.stride;
                if *pos >= layer.frames.len() as f64 {
                    *pos %= layer.frames.len() as f64;
                }
                let index = *pos as usize;
                let frac = (*pos - index as f64) as f32;
                let a = layer.frames[index];
                let b = layer.frames.get(index + 1).unwrap_or(&layer.frames[0]);
                for ch in 0..2 {
                    out[ch] += (a[ch] + (b[ch] - a[ch]) * frac) * gain * load * c.volume;
                }
            }
        }
        out.map(|v| v.clamp(-1., 1.))
    }
}
