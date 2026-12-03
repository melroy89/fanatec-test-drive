//! Offline verification of Linux usbmon text captures for the CSL DD.
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::HashSet, io::BufRead, path::Path};
#[derive(Debug, Serialize)]
pub struct Evidence {
    pub transfers: u32,
    pub coefficients: [Vec<u8>; 3],
    pub stops: [bool; 3],
    pub signs: [Vec<[u8; 2]>; 3],
}
pub fn verify(path: &Path, bus: u16, device: u16, expected: &[u8]) -> Result<Evidence> {
    verify_signs(path, bus, device, expected, &[[0, 0]])
}
pub fn verify_signs(
    path: &Path,
    bus: u16,
    device: u16,
    expected: &[u8],
    signs: &[[u8; 2]],
) -> Result<Evidence> {
    let address = format!("Io:{bus}:{device:03}:1");
    let mut pending = HashSet::new();
    let mut result = Evidence {
        transfers: 0,
        coefficients: Default::default(),
        stops: [false; 3],
        signs: Default::default(),
    };
    for line in std::io::BufReader::new(std::fs::File::open(path)?).lines() {
        let line = line?;
        let p: Vec<_> = line.split_whitespace().collect();
        if p.get(3) != Some(&address.as_str()) {
            continue;
        }
        ensure!(p.len() >= 7, "truncated USB record");
        match p[2] {
            "S" => {
                ensure!(pending.insert(p[0].to_owned()), "duplicate submission");
                let hex = p[7..].join("");
                ensure!(p[5] == "8" && hex.len() == 16, "unexpected Fanatec report");
                let mut b = [0u8; 8];
                for (i, v) in b.iter_mut().enumerate() {
                    *v = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)?
                }
                ensure!(b[0] == 1, "incorrect report ID");
                let slot = b[1] >> 4;
                if (2..=4).contains(&slot) {
                    let n = slot as usize - 2;
                    match b[1] & 15 {
                        1 => {
                            ensure!(
                                b[2] == 12 && b[3] == b[5] && b[4] <= 1 && b[6] <= 1 && b[7] == 3,
                                "unexpected limit/sign/command"
                            );
                            let pair = [b[4], b[6]];
                            if result.signs[n].last() != Some(&pair) {
                                result.signs[n].push(pair)
                            }
                            result.stops[n] = false;
                            if result.coefficients[n].last() != Some(&b[3]) {
                                result.coefficients[n].push(b[3])
                            }
                        }
                        3 => {
                            ensure!(b[2..] == [12, 0, 0, 0, 0, 255], "invalid stop");
                            result.stops[n] = true
                        }
                        _ => {}
                    }
                }
            }
            "C" => {
                ensure!(
                    pending.remove(p[0]) && p[4] == "0:1" && p[5] == "8",
                    "missing or failed completion"
                );
                result.transfers += 1
            }
            _ => anyhow::bail!("transfer error"),
        }
    }
    ensure!(
        pending.is_empty() && result.stops == [true; 3],
        "unfinished transfers or effects"
    );
    for c in &result.coefficients {
        ensure!(
            c == expected,
            "coefficient sequence {c:?}, expected {expected:?}"
        )
    }
    ensure!(
        result.signs.iter().all(|v| v == signs),
        "unexpected coefficient signs"
    );
    Ok(result)
}
pub fn address(path: &Path) -> Result<(u16, u16)> {
    let p = path.canonicalize()?;
    let class = if p.starts_with("/dev/input") {
        "input"
    } else {
        "hidraw"
    };
    let parent = Path::new("/sys/class")
        .join(class)
        .join(p.file_name().context("missing device")?)
        .join("device")
        .canonicalize()?;
    for a in parent.ancestors() {
        if let (Ok(b), Ok(d)) = (
            std::fs::read_to_string(a.join("busnum")),
            std::fs::read_to_string(a.join("devnum")),
        ) {
            return Ok((b.trim().parse()?, d.trim().parse()?));
        }
    }
    anyhow::bail!("no USB parent")
}

/// Drain a pre-authorized usbmon text reader. Retain only the wheel output endpoint.
pub struct Capture {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    worker: Option<std::thread::JoinHandle<Result<()>>>,
    pub path: std::path::PathBuf,
    pub bus: u16,
    pub device: u16,
}
impl Capture {
    pub fn start(source: &Path, out: &Path, wheel: &Path) -> Result<Self> {
        Self::open(source, out, wheel, true)
    }
    pub fn record(source: &Path, out: &Path, wheel: &Path) -> Result<Self> {
        Self::open(source, out, wheel, false)
    }
    fn open(source: &Path, out: &Path, wheel: &Path, wait_ready: bool) -> Result<Self> {
        use std::io::{BufReader, Write};
        use std::os::unix::fs::OpenOptionsExt;
        let (bus, device) = address(wheel)?;
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(source)?;
        let mut writer = std::fs::File::create_new(out)?;
        let endpoint = format!("Io:{bus}:{device:03}:1");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let quit = stop.clone();
        let (ready, started) = std::sync::mpsc::sync_channel(1);
        let worker = std::thread::spawn(move || {
            let mut buf = BufReader::new(reader);
            let mut line = String::new();
            let mut first = true;
            while !quit.load(std::sync::atomic::Ordering::Acquire) {
                match buf.read_line(&mut line) {
                    Ok(0) => std::thread::sleep(std::time::Duration::from_millis(2)),
                    Ok(_) => {
                        if line.ends_with('\n') {
                            if first {
                                let _ = ready.send(());
                                first = false;
                            }
                            if line.split_whitespace().nth(3) == Some(&endpoint) {
                                writer.write_all(line.as_bytes())?
                            }
                            line.clear();
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(1))
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            writer.flush()?;
            Ok(())
        });
        if wait_ready
            && started
                .recv_timeout(std::time::Duration::from_secs(3))
                .is_err()
        {
            stop.store(true, std::sync::atomic::Ordering::Release);
            let _ = worker.join();
            anyhow::bail!("USB monitor produced no traffic before playback");
        }
        Ok(Self {
            stop,
            worker: Some(worker),
            path: out.into(),
            bus,
            device,
        })
    }
    pub fn finish(&mut self) -> Result<()> {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Some(h) = self.worker.take() {
            h.join()
                .map_err(|_| anyhow::anyhow!("capture worker panicked"))??;
        }
        Ok(())
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
