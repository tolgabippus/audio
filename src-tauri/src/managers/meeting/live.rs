//! A meeting transcribed while it is recorded. A thread reads what each
//! track has written to disk so far and feeds it to a timed transcription,
//! so when the meeting stops only its last chunk is left to decode.
//! Dictation still goes first: the thread waits while someone dictates.

use anyhow::{anyhow, Result};
use log::info;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

use crate::managers::transcription::{
    ChunkControl, TimedSession, TimedTranscription, TranscriptionManager,
};

/// How often the tracks are read while recording. A chunk is only cut once
/// a pause past ~30 s of audio is certain, so reading more often gains little.
const READ_INTERVAL: Duration = Duration::from_secs(10);
/// How often a waiting thread looks at its flags.
const POLL_INTERVAL: Duration = Duration::from_millis(200);
const BYTES_PER_SAMPLE: usize = 2;
const RIFF_HEADER_BYTES: usize = 12;
const CHUNK_HEADER_BYTES: usize = 8;

/// Both tracks, transcribed.
pub struct LiveResult {
    pub microphone: Option<TimedTranscription>,
    pub system: Option<TimedTranscription>,
}

struct Shared {
    /// The recording ended and its tracks are closed: read the rest, finish.
    recording_ended: AtomicBool,
    cancelled: AtomicBool,
    /// Samples read from the tracks, and those decoded or skipped.
    read: AtomicUsize,
    done: AtomicUsize,
}

/// A meeting's transcription as it records, on its own thread.
pub struct LiveTranscription {
    shared: Arc<Shared>,
    handle: JoinHandle<Result<Option<LiveResult>>>,
}

impl LiveTranscription {
    /// Starts transcribing the tracks at these paths as they are written.
    pub fn start(app: &AppHandle, microphone: Option<PathBuf>, system: Option<PathBuf>) -> Self {
        let shared = Arc::new(Shared {
            recording_ended: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            read: AtomicUsize::new(0),
            done: AtomicUsize::new(0),
        });
        let app = app.clone();
        let thread_shared = Arc::clone(&shared);
        let handle = thread::Builder::new()
            .name("meeting-live-transcription".into())
            .spawn(move || {
                let tm = Arc::clone(&app.state::<Arc<TranscriptionManager>>());
                tm.set_live_active(true);
                let result = run(&app, &tm, &thread_shared, microphone, system);
                tm.set_live_active(false);
                if !tm.job_active() && !crate::tray::dictation_in_progress(&app) {
                    tm.maybe_unload_immediately("meeting transcription");
                }
                result
            })
            .expect("Failed to start the meeting transcription thread");
        Self { shared, handle }
    }

    /// The recording stopped and both tracks are closed.
    pub fn recording_ended(&self) {
        self.shared.recording_ended.store(true, Ordering::Release);
    }

    /// Waits for the transcription to finish, reporting its progress to
    /// `control` and stopping it if `control` says to. `None` when stopped.
    pub fn wait(self, control: &dyn ChunkControl) -> Result<Option<LiveResult>> {
        self.recording_ended();
        while !self.handle.is_finished() {
            if !control.proceed() {
                self.shared.cancelled.store(true, Ordering::Release);
            }
            let read = self.shared.read.load(Ordering::Acquire);
            let done = self.shared.done.load(Ordering::Acquire);
            control.progress(done.min(read), read.max(1));
            thread::sleep(POLL_INTERVAL);
        }
        self.handle
            .join()
            .unwrap_or_else(|_| Err(anyhow!("The meeting transcription crashed")))
    }
}

struct Track {
    tail: TrackTail,
    session: TimedSession,
}

fn run(
    app: &AppHandle,
    tm: &TranscriptionManager,
    shared: &Shared,
    microphone: Option<PathBuf>,
    system: Option<PathBuf>,
) -> Result<Option<LiveResult>> {
    let started = Instant::now();
    let control = LiveControl { app, shared };
    let track = |path: Option<PathBuf>| {
        path.map(|path| Track {
            tail: TrackTail::new(path),
            session: tm.timed_session(None),
        })
    };
    let mut tracks = [track(microphone), track(system)];

    loop {
        // Read after seeing the end: then nothing written before it is missed.
        let ended = shared.recording_ended.load(Ordering::Acquire);
        for track in tracks.iter_mut().flatten() {
            let samples = track.tail.read_new()?;
            if !tm.feed_timed(&mut track.session, &samples, &control)? {
                return Ok(None);
            }
        }
        report(shared, &tracks);
        if ended {
            break;
        }
        let waiting = Instant::now();
        while waiting.elapsed() < READ_INTERVAL
            && !shared.recording_ended.load(Ordering::Acquire)
            && !shared.cancelled.load(Ordering::Acquire)
        {
            thread::sleep(POLL_INTERVAL);
        }
        if shared.cancelled.load(Ordering::Acquire) {
            return Ok(None);
        }
    }

    let [microphone, system] = tracks;
    let finish = |track: Option<Track>| -> Result<Option<Option<TimedTranscription>>> {
        match track {
            None => Ok(Some(None)),
            Some(track) => Ok(tm.finish_timed(track.session, &control)?.map(Some)),
        }
    };
    let Some(microphone) = finish(microphone)? else {
        return Ok(None);
    };
    let Some(system) = finish(system)? else {
        return Ok(None);
    };
    info!(
        "Finished the meeting's live transcription, {:.0}s after it started",
        started.elapsed().as_secs_f64()
    );
    Ok(Some(LiveResult { microphone, system }))
}

fn report(shared: &Shared, tracks: &[Option<Track>]) {
    let (read, done) = tracks.iter().flatten().fold((0, 0), |(read, done), track| {
        (read + track.session.samples(), done + track.session.done())
    });
    shared.read.store(read, Ordering::Release);
    shared.done.store(done, Ordering::Release);
}

struct LiveControl<'a> {
    app: &'a AppHandle,
    shared: &'a Shared,
}

impl ChunkControl for LiveControl<'_> {
    fn proceed(&self) -> bool {
        loop {
            if self.shared.cancelled.load(Ordering::Acquire) {
                return false;
            }
            if !crate::tray::dictation_in_progress(self.app) {
                return true;
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    fn progress(&self, _done: usize, _total: usize) {}
}

/// The samples a track's WAV file has gained since the last read. The file
/// is still being written, so its header's sizes aren't trusted: data runs
/// to the end of the file.
struct TrackTail {
    path: PathBuf,
    /// Where the samples start, once the header has been read.
    data_start: Option<u64>,
    /// Bytes of samples read so far.
    consumed: u64,
}

impl TrackTail {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            data_start: None,
            consumed: 0,
        }
    }

    fn read_new(&mut self) -> Result<Vec<f32>> {
        let mut file = match File::open(&self.path) {
            Ok(file) => file,
            // Not written yet.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let data_start = match self.data_start {
            Some(start) => start,
            None => {
                let Some(start) = find_data_start(&mut file)? else {
                    return Ok(Vec::new());
                };
                self.data_start = Some(start);
                start
            }
        };
        file.seek(SeekFrom::Start(data_start + self.consumed))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        // A sample cut in half by the writer waits for its other half.
        bytes.truncate(bytes.len() / BYTES_PER_SAMPLE * BYTES_PER_SAMPLE);
        self.consumed += bytes.len() as u64;
        Ok(decode_samples(&bytes))
    }
}

/// Where a WAV file's samples begin; `None` while its header is incomplete.
fn find_data_start(file: &mut File) -> Result<Option<u64>> {
    let mut header = Vec::new();
    file.seek(SeekFrom::Start(0))?;
    file.take(4096).read_to_end(&mut header)?;
    Ok(data_offset(&header))
}

fn data_offset(header: &[u8]) -> Option<u64> {
    if header.len() < RIFF_HEADER_BYTES || &header[0..4] != b"RIFF" || &header[8..12] != b"WAVE" {
        return None;
    }
    let mut at = RIFF_HEADER_BYTES;
    while at + CHUNK_HEADER_BYTES <= header.len() {
        let id = &header[at..at + 4];
        let size = u32::from_le_bytes(header[at + 4..at + 8].try_into().ok()?) as usize;
        let body = at + CHUNK_HEADER_BYTES;
        if id == b"data" {
            return Some(body as u64);
        }
        // Chunks are padded to an even length.
        at = body + size + size % 2;
    }
    None
}

fn decode_samples(bytes: &[u8]) -> Vec<f32> {
    let (samples, _) = bytes.as_chunks::<BYTES_PER_SAMPLE>();
    samples
        .iter()
        .map(|&b| i16::from_le_bytes(b) as f32 / i16::MAX as f32)
        .collect()
}

/// Why a live result can't be used, if it can't: a track that was recorded
/// must have been transcribed.
pub fn check_complete(result: &LiveResult, has_microphone: bool, has_system: bool) -> Result<()> {
    if has_microphone && result.microphone.is_none() {
        return Err(anyhow!("The microphone wasn't transcribed live"));
    }
    if has_system && result.system.is_none() {
        return Err(anyhow!("The system audio wasn't transcribed live"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::managers::meeting::track::TrackWriter;

    #[test]
    fn a_growing_track_is_read_in_pieces_without_losing_a_sample() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mic.wav");
        let mut tail = TrackTail::new(path.clone());
        assert!(tail.read_new().unwrap().is_empty(), "no file yet");

        let mut writer = TrackWriter::create(&path).unwrap();
        let first: Vec<f32> = (0..1_000).map(|i| (i as f32 / 1_000.0) - 0.5).collect();
        writer.write(&first, Duration::ZERO).unwrap();
        writer.flush().unwrap();
        let read_first = tail.read_new().unwrap();
        assert_eq!(read_first.len(), 1_000);
        assert!((read_first[10] - first[10]).abs() < 0.001);

        let second = vec![0.25f32; 500];
        writer.write(&second, Duration::ZERO).unwrap();
        writer.finalize().unwrap();
        let read_second = tail.read_new().unwrap();
        assert_eq!(read_second.len(), 500);
        assert!((read_second[0] - 0.25).abs() < 0.001);
        assert!(tail.read_new().unwrap().is_empty());
    }

    #[test]
    fn the_data_chunk_is_found_after_any_other_chunk() {
        let mut header = b"RIFF\0\0\0\0WAVE".to_vec();
        header.extend_from_slice(b"fmt ");
        header.extend_from_slice(&16u32.to_le_bytes());
        header.extend_from_slice(&[0; 16]);
        header.extend_from_slice(b"LIST");
        header.extend_from_slice(&3u32.to_le_bytes());
        header.extend_from_slice(&[0; 4]); // three bytes, padded to four
        header.extend_from_slice(b"data");
        header.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(data_offset(&header), Some(header.len() as u64));
        assert_eq!(data_offset(b"RIFF"), None);
        assert_eq!(data_offset(b"RIFF\0\0\0\0WAVEfmt "), None);
    }

    #[test]
    fn a_track_that_should_be_there_must_be_transcribed() {
        let empty = || TimedTranscription {
            texts: Vec::new(),
            language: None,
        };
        let both = LiveResult {
            microphone: Some(empty()),
            system: Some(empty()),
        };
        assert!(check_complete(&both, true, true).is_ok());
        let on_site = LiveResult {
            microphone: Some(empty()),
            system: None,
        };
        assert!(check_complete(&on_site, true, false).is_ok());
        assert!(check_complete(&on_site, true, true).is_err());
    }
}
