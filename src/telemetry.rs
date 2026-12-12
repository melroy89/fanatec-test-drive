//! Keep filesystem stalls out of the driving loop.
use std::{
    io::{self, Write},
    sync::mpsc::{self, Receiver, SyncSender},
    thread::{self, JoinHandle},
};

// One second of driving. Longer stalls apply backpressure instead of losing samples.
const QUEUE: usize = drive_sim::HZ as usize;

pub(crate) struct Recorder {
    lines: SyncSender<Vec<u8>>,
    buffers: Receiver<Vec<u8>>,
    worker: JoinHandle<io::Result<()>>,
}

impl Recorder {
    pub fn new(mut output: impl Write + Send + 'static) -> io::Result<Self> {
        let (lines, pending) = mpsc::sync_channel::<Vec<u8>>(QUEUE);
        let (recycle, buffers) = mpsc::sync_channel(QUEUE);
        let worker = thread::Builder::new()
            .name("telemetry".into())
            .spawn(move || {
                for mut line in pending {
                    output.write_all(&line)?;
                    line.clear();
                    // Reuse is optional. Shutdown must never wait for a buffer consumer.
                    let _ = recycle.try_send(line);
                }
                output.flush()
            })?;
        Ok(Self {
            lines,
            buffers,
            worker,
        })
    }

    pub fn record(&self, frame: &serde_json::Value) -> io::Result<()> {
        let mut line = self.buffers.try_recv().unwrap_or_default();
        serde_json::to_writer(&mut line, frame)?;
        line.push(b'\n');
        self.lines
            .send(line)
            .map_err(|_| io::Error::other("telemetry writer stopped"))
    }

    pub fn finish(self) -> io::Result<()> {
        drop(self.lines);
        self.worker
            .join()
            .map_err(|_| io::Error::other("telemetry writer panicked"))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Sink(Arc<Mutex<Vec<u8>>>);
    impl Write for Sink {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(data);
            Ok(data.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn stalled_output_does_not_block_a_burst_and_finish_drains_in_order() {
        let bytes = Arc::new(Mutex::new(Vec::new()));
        let blocked = bytes.lock().unwrap();
        let recorder = Recorder::new(Sink(bytes.clone())).unwrap();
        for tick in 0..QUEUE {
            recorder.record(&tick.into()).unwrap();
        }
        drop(blocked);
        recorder.finish().unwrap();
        let expected: String = (0..QUEUE).map(|tick| format!("{tick}\n")).collect();
        assert_eq!(*bytes.lock().unwrap(), expected.as_bytes());
    }

    #[test]
    fn finish_reports_last_write_failure() {
        let recorder = Recorder::new(std::fs::File::open("/dev/null").unwrap()).unwrap();
        recorder.record(&1.into()).unwrap();
        assert!(recorder.finish().is_err());
    }
}
