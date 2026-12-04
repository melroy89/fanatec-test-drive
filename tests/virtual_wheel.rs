//! Execute the shipped CLI against an isolated Linux uinput FF endpoint.
use anyhow::{Context, Result, ensure};
use evdev::{
    AttributeSet, BusType, EventSummary, FFEffectCode, InputId, UInputCode, uinput::VirtualDevice,
};
use linux_raw_sys::ioctl::{UI_BEGIN_FF_UPLOAD, UI_END_FF_UPLOAD};
use std::{
    fs,
    os::fd::AsRawFd,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[repr(C)]
struct Upload {
    request_id: u32,
    retval: i32,
    effect: libc::ff_effect,
    old: libc::ff_effect,
}
#[derive(Default)]
struct Seen {
    coefficients: Vec<[[i16; 2]; 2]>,
    starts: Vec<i32>,
    erases: usize,
}
struct Wheel {
    node: PathBuf,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<Result<Seen>>>,
}
impl Wheel {
    fn new(slots: u32) -> Result<Self> {
        let mut dev = VirtualDevice::builder()?
            .name("Fanatec Test Drive isolated fixture")
            .input_id(InputId::new(BusType::BUS_VIRTUAL, 0x0eb7, 0xfffe, 1))
            .with_ff(&AttributeSet::from_iter([
                FFEffectCode::FF_CONSTANT,
                FFEffectCode::FF_PERIODIC,
                FFEffectCode::FF_SINE,
                FFEffectCode::FF_SPRING,
                FFEffectCode::FF_DAMPER,
                FFEffectCode::FF_INERTIA,
                FFEffectCode::FF_FRICTION,
            ]))?
            .with_ff_effects_max(slots)
            .build()?;
        let node = dev
            .enumerate_dev_nodes_blocking()?
            .next()
            .context("missing virtual event node")??;
        ensure!(
            fs::canonicalize(Path::new("/sys/class/input").join(node.file_name().unwrap()))?
                .starts_with("/sys/devices/virtual/input"),
            "expected virtual input"
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            match fs::OpenOptions::new().read(true).write(true).open(&node) {
                Ok(_) => break,
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(25)),
                Err(e) => {
                    return Err(e)
                        .with_context(|| format!("virtual event node {}", node.display()));
                }
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let shutdown = stop.clone();
        let worker = thread::spawn(move || {
            let mut seen = Seen::default();
            let fd = dev.as_raw_fd();
            let mut poll = libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            };
            while !shutdown.load(Ordering::Acquire) {
                if unsafe { libc::poll(&mut poll, 1, 20) } <= 0 {
                    continue;
                }
                let events: Vec<_> = dev.fetch_events()?.collect();
                for event in events {
                    match event.destructure() {
                        EventSummary::UInput(_, UInputCode::UI_FF_UPLOAD, request) => {
                            let mut u: Upload = unsafe { std::mem::zeroed() };
                            u.request_id = request as u32;
                            if unsafe { libc::ioctl(fd, UI_BEGIN_FF_UPLOAD as _, &mut u) } < 0 {
                                return Err(std::io::Error::last_os_error().into());
                            }
                            let blocks = unsafe {
                                &*u.effect.u.as_ptr().cast::<[libc::ff_condition_effect; 2]>()
                            };
                            seen.coefficients.push(
                                [0, 1].map(|i| [blocks[i].right_coeff, blocks[i].left_coeff]),
                            );
                            u.retval = 0;
                            if unsafe { libc::ioctl(fd, UI_END_FF_UPLOAD as _, &u) } < 0 {
                                return Err(std::io::Error::last_os_error().into());
                            }
                        }
                        EventSummary::UInput(event, UInputCode::UI_FF_ERASE, _) => {
                            let mut req = dev.process_ff_erase(event)?;
                            req.set_retval(0);
                            seen.erases += 1;
                        }
                        EventSummary::ForceFeedback(_, id, count) => {
                            ensure!(u32::from(id.0) < slots, "unexpected effect slot");
                            seen.starts.push(count);
                        }
                        _ => {}
                    }
                }
            }
            Ok(seen)
        });
        Ok(Self {
            node,
            stop,
            worker: Some(worker),
        })
    }
    fn disconnect(&mut self) -> Result<Seen> {
        self.stop.store(true, Ordering::Release);
        self.worker.take().unwrap().join().unwrap()
    }
}
impl Drop for Wheel {
    fn drop(&mut self) {
        if self.worker.is_some() {
            let _ = self.disconnect();
        }
    }
}
fn launch(w: &Wheel, out: &Path, scenario: &str) -> Result<Child> {
    Ok(Command::new(env!("CARGO_BIN_EXE_fanatec-test-drive"))
        .args([
            "run",
            "--headless",
            "--backend",
            "evdev",
            "--arm-hardware",
            "--signed-hardware",
            "--scenario",
            scenario,
            "--device",
        ])
        .arg(&w.node)
        .arg("--out")
        .arg(out)
        .stdout(Stdio::null())
        .spawn()?)
}
fn wait(mut child: Child) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_secs(40);
    while Instant::now() < deadline {
        if let Some(status) = child.try_wait()? {
            return Ok(status.success());
        }
        thread::sleep(Duration::from_millis(20));
    }
    child.kill()?;
    child.wait()?;
    anyhow::bail!("fixture timed out")
}
#[test]
#[ignore = "requires writable /dev/uinput"]
fn linux_effect_lifecycle_disconnect_reconnect_and_watchdog() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("ftd-uinput-{}", std::process::id()));
    fs::create_dir_all(&dir)?;
    let mut wheel = Wheel::new(1)?;
    ensure!(wait(launch(&wheel, &dir.join("lifecycle"), "lifecycle")?)?);
    let observed = wheel.disconnect()?;
    ensure!(
        [0, 2, 3].iter().all(|i| observed.starts.contains(i)) && observed.erases >= 4,
        "repeat/stop/reuse missing: {:?}, {} erases",
        observed.starts,
        observed.erases
    );
    let mut wheel = Wheel::new(8)?;
    let out = dir.join("lost");
    let child = launch(&wheel, &out, "lap")?;
    thread::sleep(Duration::from_millis(450));
    wheel.disconnect()?;
    ensure!(!wait(child)?);
    let summary: serde_json::Value = serde_json::from_slice(&fs::read(out.join("summary.json"))?)?;
    ensure!(summary["status"] != "completed" && summary["accepted_batches"].as_u64().unwrap() > 0);
    let mut wheel = Wheel::new(1)?;
    ensure!(wait(launch(
        &wheel,
        &dir.join("reconnected"),
        "spring-gain"
    )?)?);
    let seen = wheel.disconnect()?;
    for wanted in [
        [[0, 0], [0, 0]],
        [[1638, 819], [4096, 2048]],
        [[3277, 1638], [8192, 4096]],
    ] {
        ensure!(
            seen.coefficients.contains(&wanted),
            "missing spring coefficients {wanted:?}"
        );
    }
    let mut wheel = Wheel::new(1)?;
    let out = dir.join("stalled");
    let child = launch(&wheel, &out, "stationary")?;
    let pid = child.id() as i32;
    thread::sleep(Duration::from_millis(500));
    ensure!(unsafe { libc::kill(pid, libc::SIGSTOP) } == 0);
    thread::sleep(Duration::from_millis(500));
    ensure!(unsafe { libc::kill(pid, libc::SIGCONT) } == 0);
    ensure!(!wait(child)?);
    let summary: serde_json::Value = serde_json::from_slice(&fs::read(out.join("summary.json"))?)?;
    ensure!(summary["status"] == "hardware command deadline missed");
    let seen = wheel.disconnect()?;
    ensure!(seen.starts.last() == Some(&0));
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
#[ignore = "requires writable /dev/uinput"]
fn native_signed_coefficients_reach_the_wheel() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("ftd-uinput-signed-{}", std::process::id()));
    let mut wheel = Wheel::new(1)?;
    ensure!(wait(launch(
        &wheel,
        &dir.join("signed"),
        "signed-boundaries"
    )?)?);
    let seen = wheel.disconnect()?;
    let values = [
        0, 64, 65, 1092, 1093, 16383, 16384, -64, -1093, -16384, 32767, -32768,
    ];
    for (&a, &b) in values.iter().zip(values.iter().rev()) {
        ensure!(
            seen.coefficients.contains(&[[a, b], [b, a]]),
            "lost native signed boundary {a}"
        );
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}

#[test]
#[ignore = "requires writable /dev/uinput"]
fn continuous_updates_renew_without_replaying_samples_and_stall_stops() -> Result<()> {
    use drive_sim::Effect;
    use drive_wheel::device::continuous::{Frame, Worker};
    for (slots, condition) in [
        (2, None),
        (3, None),
        (4, Some((10, 491))),
        (4, Some((11, 819))),
    ] {
        let mut wheel = Wheel::new(slots)?;
        let mut output = Worker::new(&wheel.node, true)?;
        let effect = Effect {
            kind: 1,
            coeff: 0,
            level: 2000,
            period: 0,
            gain: 5,
        };
        for tick in 0..70 {
            let frame = Frame {
                extra: condition.map(|(kind, coeff)| Effect {
                    kind,
                    coeff,
                    ..effect
                }),
                tick,
                rack: Effect {
                    level: 2000 + tick as i16,
                    ..effect
                },
                mixed_level: 1900 + tick as i16,
                damper: Effect {
                    kind: 9,
                    coeff: 1200,
                    ..effect
                },
                cobbles: Some(Effect {
                    kind: 4,
                    period: 60,
                    level: 100,
                    ..effect
                }),
            };
            output.publish(frame)?;
            thread::sleep(Duration::from_millis(8));
        }
        let active = output.stats();
        ensure!(active.uploads > 40 && active.renewals >= 4 && active.missed == 0);
        ensure!(active.starts < active.uploads / 2 && active.rack_id.is_some());
        ensure!(active.fallback.is_some() == (slots == 2));
        thread::sleep(Duration::from_millis(160));
        let stopped = output.stats();
        ensure!(stopped.fault.is_some() && stopped.watchdog_stops == 1);
        output.stop();
        let seen = wheel.disconnect()?;
        ensure!(seen.erases == slots as usize && seen.starts.last() == Some(&0));
    }
    Ok(())
}
