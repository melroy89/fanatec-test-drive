//! Evdev driving output. Dropping and joining a worker forms a generation
//! barrier: no queued sample can outlive a reset, pause or disarm.
use super::*;
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
pub(super) const LEASE_MS: u16 = 500;
const RENEW: Duration = Duration::from_millis(200);
const STALL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub struct Frame {
    pub tick: u64,
    pub rack: Effect,
    pub mixed_level: i16,
    pub damper: Effect,
    pub extra: Option<Effect>,
    pub cobbles: Option<Effect>,
}
#[derive(Clone, Default, serde::Serialize)]
pub struct Stats {
    pub tick: u64,
    pub submitted: u64,
    pub uploads: u64,
    pub starts: u64,
    pub renewals: u64,
    pub missed: u64,
    pub lead_ms: Option<f64>,
    pub gap_ms: f64,
    pub sample_age_ms: f64,
    pub max_delta: u32,
    pub max_rate: f64,
    pub rack_start_tick: u64,
    pub rack_start_unix_us: u64,
    pub rack_lead_ms: Option<f64>,
    pub watchdog_stops: u64,
    pub rack_id: Option<i16>,
    pub level: i16,
    pub delta: i32,
    pub rate: f64,
    pub fallback: Option<String>,
    pub fault: Option<String>,
}
#[derive(Default)]
struct Mail {
    latest: Option<(Instant, Frame)>,
    quit: bool,
    stats: Stats,
}
type Shared = Arc<(Mutex<Mail>, Condvar)>;
pub struct Worker {
    shared: Shared,
    thread: Option<JoinHandle<()>>,
}
struct Slot {
    backend: OutputBackend,
    last: Option<(Instant, Effect)>,
}
impl Slot {
    fn new(path: &Path) -> Result<Self> {
        Ok(Self {
            backend: OutputBackend::open(Backend::Evdev, Some(path), true)?,
            last: None,
        })
    }
    fn update(&mut self, e: Effect, now: Instant, stats: &mut Stats) -> Result<()> {
        let age = self.last.map(|(at, _)| now - at);
        let start = age.is_none_or(|a| a >= RENEW);
        if !start && self.last.is_some_and(|(_, old)| old == e) {
            return Ok(());
        }
        stats.submitted += 1;
        self.backend
            .write_effect(e, [false; 2], Playback::default(), Some(start))?;
        stats.uploads += 1;
        if start {
            stats.starts += 1;
            if let Some(age) = age {
                stats.renewals += 1;
                stats.lead_ms = Some(f64::from(LEASE_MS) - age.as_secs_f64() * 1000.);
                stats.missed += u64::from(age >= Duration::from_millis(LEASE_MS.into()));
            }
        }
        let at = if start { now } else { self.last.unwrap().0 };
        self.last = Some((at, e));
        Ok(())
    }
}
impl Worker {
    pub fn new(path: &Path, periodic: bool) -> Result<Self> {
        let mut rack = Slot::new(path)?;
        let mut damper = Slot::new(path)?;
        let shared = Shared::default();
        let mut texture = if periodic {
            Some(Slot::new(path)?)
        } else {
            None
        };
        let device = path.to_owned();
        let mut extra = None;
        let mailbox = shared.clone();
        let thread = thread::Builder::new()
            .name("evdev-steering".into())
            .spawn(move || {
                let (lock, wake) = &*mailbox;
                let mut last = None;
                let mut delivered = None;
                let mut stats = Stats::default();
                let result = (|| -> Result<()> {
                    loop {
                        let mut m = lock.lock().unwrap();
                        if m.quit {
                            return Ok(());
                        }
                        let now = Instant::now();
                        if last.is_some_and(|t| now - t >= STALL) {
                            stats.watchdog_stops += 1;
                            anyhow::bail!("FFB producer stalled");
                        }
                        let Some((stamp, mut frame)) = m.latest.take() else {
                            if let Some(t) = last {
                                drop(wake.wait_timeout(m, STALL.saturating_sub(now - t)).unwrap());
                            } else {
                                drop(wake.wait(m).unwrap());
                            }
                            continue;
                        };
                        drop(m);
                        if now.saturating_duration_since(stamp) >= STALL {
                            stats.watchdog_stops += 1;
                            anyhow::bail!("expired FFB sample")
                        }
                        last = Some(stamp);
                        // Reserve the primary slot before allocating optional texture.
                        if rack.last.is_none() {
                            let mut zero = frame.rack;
                            zero.level = 0;
                            rack.update(zero, now, &mut stats)?;
                        }
                        if let Some(effect) = frame.extra {
                            if extra.is_none() {
                                extra = Some(Slot::new(&device)?);
                            }
                            extra.as_mut().unwrap().update(effect, now, &mut stats)?;
                        }
                        damper.update(frame.damper, now, &mut stats)?;
                        if let (Some(slot), Some(effect)) = (&mut texture, frame.cobbles) {
                            if let Err(e) = slot.update(effect, now, &mut stats) {
                                stats.fallback = Some(e.to_string());
                                texture = None;
                            }
                        }
                        if texture.is_none() {
                            frame.rack.level = frame.mixed_level;
                        }
                        let previous_start = rack.last.map(|(at, _)| at);
                        rack.update(frame.rack, now, &mut stats)?;
                        if previous_start != rack.last.map(|(at, _)| at) || stats.rack_id.is_none()
                        {
                            stats.rack_start_tick = frame.tick;
                            stats.rack_start_unix_us = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_micros()
                                as u64;
                            stats.rack_lead_ms = previous_start
                                .filter(|t| *t != now)
                                .map(|t| f64::from(LEASE_MS) - (now - t).as_secs_f64() * 1000.);
                        }
                        stats.sample_age_ms = stamp.elapsed().as_secs_f64() * 1000.;
                        if let OutputBackend::Ev(_, id, _) = rack.backend {
                            stats.rack_id = Some(id);
                        }
                        let level =
                            (i32::from(frame.rack.level) * i32::from(frame.rack.gain) / 100) as i16;
                        if let Some(t) = delivered {
                            let dt: Duration = now - t;
                            stats.gap_ms = dt.as_secs_f64() * 1000.;
                            stats.delta = i32::from(level) - i32::from(stats.level);
                            stats.rate = f64::from(stats.delta) / dt.as_secs_f64().max(1e-9);
                        }
                        stats.max_delta = stats.max_delta.max(stats.delta.unsigned_abs());
                        stats.max_rate = stats.max_rate.max(stats.rate.abs());
                        delivered = Some(now);
                        stats.tick = frame.tick;
                        stats.level = level;
                        lock.lock().unwrap().stats = stats.clone();
                    }
                })();
                drop(texture);
                drop(damper);
                drop(rack);
                stats.fault = result.err().map(|e| e.to_string());
                lock.lock().unwrap().stats = stats;
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }
    pub fn publish(&self, frame: Frame) -> Result<()> {
        let mut m = self.shared.0.lock().unwrap();
        if let Some(e) = &m.stats.fault {
            anyhow::bail!("{e}")
        }
        m.latest = Some((Instant::now(), frame));
        self.shared.1.notify_one();
        Ok(())
    }
    pub fn stats(&self) -> Stats {
        self.shared.0.lock().unwrap().stats.clone()
    }
    pub fn stop(&mut self) {
        self.shared.0.lock().unwrap().quit = true;
        self.shared.1.notify_one();
        if let Some(thread) = self.thread.take() {
            thread.join().expect("evdev worker panicked");
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}
