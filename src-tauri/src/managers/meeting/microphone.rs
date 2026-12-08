//! The meeting microphone, kept recording. When it fails (the Mac slept
//! with its lid closed, the device went away) it is reopened, again and
//! again, until the meeting ends, and the recording carries on. Whoever
//! started it hears about every loss and every return, so the user is never
//! left with a recording that silently stopped.

use anyhow::{anyhow, Result};
use handy_recorder::{AudioChunk, Recorder, Sink};
use log::{info, warn};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::track::TrackWriter;

/// How often the supervisor looks at the microphone.
const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// The first retry after a loss, doubled after each failed one up to
/// `MAX_RETRY_DELAY`.
const FIRST_RETRY_DELAY: Duration = Duration::from_secs(1);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(10);

/// Called with a recorder failure.
pub type FailureHandler = Box<dyn FnOnce(handy_recorder::Error) + Send + 'static>;
/// Opens the microphone, calling the handler the moment it fails.
pub type Opener = Box<dyn Fn(FailureHandler) -> Result<Recorder<MicSink>> + Send + Sync + 'static>;

/// What happened to the microphone, for whoever started it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MicrophoneEvent {
    /// It stopped delivering audio; it is being reopened.
    Lost(String),
    /// It records again.
    Back,
}

/// What a finished capture reports.
#[derive(Debug, Default)]
pub struct MicrophoneOutcome {
    /// How often it was lost during the meeting.
    pub outages: u32,
    /// Why some of the meeting has no microphone, if some hasn't.
    pub problem: Option<String>,
}

type SharedTrack = Arc<Mutex<Option<TrackWriter>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|p| p.into_inner())
}

/// Writes the meeting microphone to its track, which outlives any one
/// recorder.
pub struct MicSink {
    track: SharedTrack,
    started: Instant,
    /// The first write error; later audio is dropped.
    error: Arc<Mutex<Option<String>>>,
}

impl Sink for MicSink {
    fn process_chunk(&mut self, chunk: AudioChunk<'_>) {
        let real = &chunk.samples[..chunk.valid_frames * chunk.channels as usize];
        let duration =
            Duration::from_secs_f64(chunk.valid_frames as f64 / chunk.sample_rate as f64);
        let offset = self.started.elapsed().saturating_sub(duration);
        let mut track = lock(&self.track);
        let Some(writer) = track.as_mut() else {
            return;
        };
        if lock(&self.error).is_some() {
            return;
        }
        if let Err(e) = writer.write(real, offset) {
            *lock(&self.error) = Some(format!("Failed to save the microphone: {e}"));
        }
    }
}

/// A running microphone. `finish` stops it and closes the track.
pub struct MicrophoneCapture {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<MicrophoneOutcome>,
}

/// A recorder recording, and whether it has failed.
struct Live {
    recorder: Recorder<MicSink>,
    failed: Arc<Mutex<Option<String>>>,
}

struct Supervisor {
    opener: Opener,
    track: SharedTrack,
    started: Instant,
    write_error: Arc<Mutex<Option<String>>>,
}

impl Supervisor {
    fn open(&self) -> Result<Live> {
        let failed = Arc::new(Mutex::new(None));
        let handler: FailureHandler = {
            let failed = Arc::clone(&failed);
            Box::new(move |error| *lock(&failed) = Some(error.to_string()))
        };
        let recorder = (self.opener)(handler)?;
        let sink = MicSink {
            track: Arc::clone(&self.track),
            started: self.started,
            error: Arc::clone(&self.write_error),
        };
        recorder
            .start(sink)
            .map_err(|e| anyhow!("Failed to start the microphone: {}", e.error))?;
        Ok(Live { recorder, failed })
    }
}

impl MicrophoneCapture {
    /// Opens the microphone and records it to `path`, times counted from
    /// `started`. Fails if it can't be opened now; once open, a loss is
    /// reported to `events` and the microphone reopened until `finish`.
    pub fn start(
        path: &Path,
        started: Instant,
        opener: Opener,
        events: Box<dyn Fn(MicrophoneEvent) + Send + 'static>,
    ) -> Result<Self> {
        let supervisor = Supervisor {
            opener,
            track: Arc::new(Mutex::new(Some(TrackWriter::create(path)?))),
            started,
            write_error: Arc::new(Mutex::new(None)),
        };
        let live = supervisor.open()?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("meeting-microphone".into())
            .spawn(move || supervise(supervisor, live, &thread_stop, events))?;
        Ok(Self { stop, thread })
    }

    /// Stops the microphone and closes its track.
    pub fn finish(self) -> MicrophoneOutcome {
        self.stop.store(true, Ordering::Release);
        self.thread.join().unwrap_or_else(|_| MicrophoneOutcome {
            outages: 0,
            problem: Some("The microphone crashed".into()),
        })
    }
}

fn supervise(
    supervisor: Supervisor,
    first: Live,
    stop: &AtomicBool,
    events: Box<dyn Fn(MicrophoneEvent) + Send>,
) -> MicrophoneOutcome {
    let mut live = Some(first);
    let mut outages = 0;
    let mut delay = FIRST_RETRY_DELAY;
    let mut next_try = Instant::now();
    let mut last_problem: Option<String> = None;

    while !stop.load(Ordering::Acquire) {
        if let Some(current) = &live {
            let failure = lock(&current.failed).clone();
            if let Some(reason) = failure {
                // Takes the sink back; the track stays open for the next one.
                let current = live.take().expect("checked above");
                let _ = current.recorder.stop();
                drop(current);
                outages += 1;
                warn!("The meeting microphone was lost: {reason}");
                events(MicrophoneEvent::Lost(reason.clone()));
                last_problem = Some(reason);
                delay = FIRST_RETRY_DELAY;
                next_try = Instant::now() + delay;
            }
        } else if Instant::now() >= next_try {
            match supervisor.open() {
                Ok(reopened) => {
                    info!("The meeting microphone is back");
                    live = Some(reopened);
                    events(MicrophoneEvent::Back);
                }
                Err(e) => {
                    warn!("Reopening the meeting microphone failed: {e}");
                    delay = (delay * 2).min(MAX_RETRY_DELAY);
                    next_try = Instant::now() + delay;
                }
            }
        }
        thread::sleep(POLL_INTERVAL);
    }

    let still_out = live.is_none();
    if let Some(current) = live {
        let _ = current.recorder.stop();
    }
    let saved = lock(&supervisor.track)
        .take()
        .map(TrackWriter::finalize)
        .and_then(|r| r.err())
        .map(|e| format!("Failed to save the microphone: {e}"));
    let problem = lock(&supervisor.write_error)
        .clone()
        .or(saved)
        .or_else(|| {
            still_out.then(|| {
                format!(
                    "The microphone stopped and didn't come back: {}",
                    last_problem.unwrap_or_default()
                )
            })
        })
        .or_else(|| {
            (outages > 0).then(|| {
                format!("The microphone was lost {outages} time(s); those parts are silent")
            })
        });
    MicrophoneOutcome { outages, problem }
}

#[cfg(test)]
mod tests {
    use super::*;
    use handy_recorder::testing::{FakeError, FakeMic};
    use handy_recorder::RecorderConfig;
    use std::sync::mpsc;

    const RATE: u32 = 16_000;
    const OPEN_TIMEOUT: Duration = Duration::from_secs(2);
    const WAIT: Duration = Duration::from_secs(10);

    fn opener(mic: Arc<FakeMic>) -> Opener {
        Box::new(move |handler| {
            mic.open(RecorderConfig::speech(), Some(handler), OPEN_TIMEOUT)
                .map_err(Into::into)
        })
    }

    fn push_until_streaming(mic: &FakeMic, samples: &[f32]) {
        let deadline = Instant::now() + WAIT;
        while !mic.push(samples) {
            assert!(
                Instant::now() < deadline,
                "the fake microphone never streamed"
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_lost_microphone_is_reopened_and_the_recording_carries_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mic.wav");
        let mic = Arc::new(FakeMic::new(RATE, 1));
        let (tx, rx) = mpsc::channel();
        let capture = MicrophoneCapture::start(
            &path,
            Instant::now(),
            opener(Arc::clone(&mic)),
            Box::new(move |event| {
                let _ = tx.send(event);
            }),
        )
        .unwrap();

        push_until_streaming(&mic, &[0.25; 1_600]);
        // The Mac goes to sleep: the device is gone, and so is the first try.
        mic.fail_next_open(FakeError::DeviceNotAvailable);
        assert!(mic.report_error(FakeError::DeviceNotAvailable));
        assert!(matches!(
            rx.recv_timeout(WAIT),
            Ok(MicrophoneEvent::Lost(_))
        ));
        assert_eq!(rx.recv_timeout(WAIT), Ok(MicrophoneEvent::Back));
        push_until_streaming(&mic, &[0.5; 1_600]);
        thread::sleep(Duration::from_millis(300));

        let outcome = capture.finish();
        assert_eq!(outcome.outages, 1);
        assert!(outcome.problem.unwrap().contains("lost 1 time"));
        let samples = crate::audio_toolkit::read_wav_samples(&path).unwrap();
        assert!(samples.iter().any(|&s| (s - 0.25).abs() < 0.01));
        assert!(samples.iter().any(|&s| (s - 0.5).abs() < 0.01));
    }

    #[test]
    fn a_microphone_that_never_comes_back_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let mic = Arc::new(FakeMic::new(RATE, 1));
        let never_again = Arc::clone(&mic);
        let opened = Arc::new(AtomicBool::new(false));
        let capture = MicrophoneCapture::start(
            &dir.path().join("mic.wav"),
            Instant::now(),
            Box::new(move |handler| {
                // Only the first open works.
                if opened.swap(true, Ordering::AcqRel) {
                    return Err(anyhow!("no microphone"));
                }
                never_again
                    .open(RecorderConfig::speech(), Some(handler), OPEN_TIMEOUT)
                    .map_err(Into::into)
            }),
            Box::new(|_| {}),
        )
        .unwrap();
        push_until_streaming(&mic, &[0.25; 1_600]);
        assert!(mic.report_error(FakeError::DeviceNotAvailable));
        thread::sleep(Duration::from_millis(800));
        let outcome = capture.finish();
        assert_eq!(outcome.outages, 1);
        assert!(outcome.problem.unwrap().contains("didn't come back"));
    }
}
