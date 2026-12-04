//! Render a procar_trace CSV using the game's sample bank and mixer.
#[path = "../src/engine_audio.rs"]
mod engine_audio;
use anyhow::{Context, Result, ensure};
use engine_audio::*;
use std::{io::BufRead, path::PathBuf, sync::Arc};
fn main() -> Result<()> {
    let dir = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("expected audition directory")?,
    );
    let mut mixer = Mixer::new(Arc::new(Bank::load(&dir)?));
    let input = std::io::BufReader::new(std::fs::File::open(dir.join("trace.csv"))?);
    let mut output = hound::WavWriter::create(
        dir.join("Procar-runtime.wav"),
        hound::WavSpec {
            channels: 2,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )?;
    for (n, line) in input.lines().skip(1).enumerate() {
        let line = line?;
        let fields: Vec<f32> = line.split(',').map(str::parse).collect::<Result<_, _>>()?;
        ensure!(fields.len() == 6, "invalid trace row");
        mixer.aim(
            Drive {
                rpm: fields[1],
                load: (fields[2] / 270.).clamp(0., 1.),
                volume: 1.,
            },
            FRAMES_PER_TICK,
            n == 0,
        );
        for _ in 0..FRAMES_PER_TICK {
            for v in mixer.frame() {
                output.write_sample((v * 32767.).round() as i16)?;
            }
        }
    }
    output.finalize()?;
    Ok(())
}
