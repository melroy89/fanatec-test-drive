use super::{Session, View, drive};
use crate::engine_audio::{Bank, Drive, FRAMES_PER_TICK, Mixer, RATE};
use bevy::{
    audio::{AddAudioSource, ChannelCount, SampleRate, Source},
    prelude::*,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

fn user_dir(var: &str, fallback: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(fallback)))
        .map(|p| p.join("fanatec-test-drive"))
}
fn preference() -> Option<PathBuf> {
    user_dir("XDG_CONFIG_HOME", ".config").map(|d| d.join("engine-volume"))
}
pub(super) fn volume() -> u8 {
    preference()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| s.trim().parse::<u8>().ok())
        .unwrap_or(100)
        .min(100)
}
pub(super) fn save_volume(value: u8) -> anyhow::Result<()> {
    let path = preference().ok_or_else(|| anyhow::anyhow!("No configuration directory"))?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, format!("{value}\n"))?;
    std::fs::rename(temp, path)?;
    Ok(())
}

#[derive(Resource, Default)]
struct Controls {
    // One coherent snapshot for the audio thread, with no locks or allocations.
    packed: Arc<AtomicU64>,
    generation: u16,
    tick: Option<u64>,
}
impl Controls {
    fn publish(&self, rpm: f64, torque: f64, volume: u8) {
        let rpm = (rpm.clamp(0., 16000.) * 4.).round() as u64;
        let load = ((torque / 270.).clamp(0., 1.) * 65535.).round() as u64;
        self.packed.store(
            rpm | load << 16 | (volume as u64) << 32 | (self.generation as u64) << 40,
            Ordering::Relaxed,
        );
    }
}
#[derive(Asset, TypePath)]
struct EngineSound {
    bank: Arc<Bank>,
    controls: Arc<AtomicU64>,
}
struct Playback {
    mixer: Mixer,
    controls: Arc<AtomicU64>,
    last: u64,
    poll: u8,
    right: Option<f32>,
}
impl Decodable for EngineSound {
    type Decoder = Playback;
    fn decoder(&self) -> Playback {
        Playback {
            mixer: Mixer::new(self.bank.clone()),
            controls: self.controls.clone(),
            last: u64::MAX,
            poll: 0,
            right: None,
        }
    }
}
impl Iterator for Playback {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        if self.poll == 0 {
            let word = self.controls.load(Ordering::Relaxed);
            if word != self.last {
                let target = Drive {
                    rpm: (word as u16) as f32 * 0.25,
                    load: ((word >> 16) as u16) as f32 / 65535.,
                    volume: ((word >> 32) as u8) as f32 / 100.,
                };
                let volume_change = (word >> 32) as u8 != (self.last >> 32) as u8;
                self.mixer.aim(
                    target,
                    if volume_change {
                        RATE as usize / 50
                    } else {
                        FRAMES_PER_TICK
                    },
                    word >> 40 != self.last >> 40,
                );
                self.last = word;
            }
        }
        self.poll = (self.poll + 1) % 16;
        let [left, right] = self.mixer.frame();
        self.right = Some(right);
        Some(left)
    }
}
impl Source for Playback {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(2).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

pub(super) fn install(app: &mut App, assets: &Path) {
    let bundled = assets.join("audio/procar");
    let dir = if bundled.is_dir() {
        bundled
    } else {
        user_dir("XDG_DATA_HOME", ".local/share")
            .unwrap_or_default()
            .join("audio/procar")
    };
    let bank = match Bank::load(&dir) {
        Ok(bank) => Arc::new(bank),
        Err(e) => {
            warn!("Procar engine audio unavailable: {e:#}");
            return;
        }
    };
    let controls = Controls::default();
    let sound = EngineSound {
        bank,
        controls: controls.packed.clone(),
    };
    app.add_audio_source::<EngineSound>()
        .insert_resource(controls);
    let handle = app
        .world_mut()
        .resource_mut::<Assets<EngineSound>>()
        .add(sound);
    app.world_mut().spawn(AudioPlayer(handle));
    app.add_systems(FixedUpdate, publish.after(drive))
        .add_systems(PostUpdate, publish)
        .add_systems(Last, fade_on_exit.after(super::close));
}

fn publish(mut controls: ResMut<Controls>, s: NonSend<Session>, view: Res<View>) {
    if controls.tick != Some(s.car.tick) {
        if s.recovered || controls.tick.is_none_or(|t| t > s.car.tick) {
            controls.generation = controls.generation.wrapping_add(1);
        }
        controls.tick = Some(s.car.tick);
    }
    if let Some(d) = &s.car.dynamics {
        let active = !s.done && !view.garage && !view.paused_for_focus;
        controls.publish(
            d.engine_omega * 60. / std::f64::consts::TAU,
            d.engine_drive_torque_nm,
            if active { view.engine_volume } else { 0 },
        );
    } else {
        controls.publish(860., 0., 0);
    }
}
fn fade_on_exit(
    mut exit: MessageReader<AppExit>,
    controls: Res<Controls>,
    sinks: Query<&AudioSink, With<AudioPlayer<EngineSound>>>,
) {
    if exit.read().next().is_some() && !sinks.is_empty() {
        controls.packed.fetch_and(!(0xff << 32), Ordering::Relaxed);
        // Only during teardown, after the wheel has been disarmed.
        std::thread::sleep(Duration::from_millis(30));
    }
}
