//! Background transcription, always chunked: chunks are the unit of
//! progress, of yielding to dictation, and of retry.

use anyhow::Result;
use log::{debug, info, warn};
use std::time::Instant;
use transcribe_cpp::Transcript;

use super::{
    agreed_language, engine_error, post_process_transcription_text, real_time_factor, BatchContext,
    RunSetup, Transcription, TranscriptionManager,
};
use crate::audio_toolkit::chunking::Chunker;
use crate::audio_toolkit::constants::WHISPER_SAMPLE_RATE;
use crate::engine_supervisor::EngineError;
use crate::language_detection::speech::speech_head;
use crate::language_detection::LanguageDecision;
use crate::managers::audio::{create_detector, create_smoothed_detector};
use crate::settings::{get_settings, AppSettings};

/// Tries per chunk when a dictation's cancel interrupts it.
const MAX_CHUNK_ATTEMPTS: usize = 3;

/// Audio handed to the chunker at a time: the first chunk is transcribed
/// without scoring the whole file first. Cuts match the whole-file plan (a
/// rare short blip at a feed boundary can nudge one within its pause).
const FEED_SAMPLES: usize = 60 * 16_000;

/// A chunk with less speech than this is silence: a timed transcription
/// skips it rather than decode it. Silero's own minimum speech length.
const MIN_SPEECH_SAMPLES: usize = WHISPER_SAMPLE_RATE as usize / 4;

const MS_PER_SECOND: u64 = 1000;

/// What a background transcription asks of whoever runs it.
pub trait ChunkControl {
    /// Called before each feed to the chunker and before each chunk is
    /// decoded. Blocks while dictation is using the engine; `false` stops the
    /// transcription.
    fn proceed(&self) -> bool;
    /// `done` of `total` samples are transcribed.
    fn progress(&self, done: usize, total: usize);
}

/// One stretch of speech, with its time in the audio it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedText {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// A transcription kept as timed stretches rather than one text.
pub struct TimedTranscription {
    pub texts: Vec<TimedText>,
    /// The language it ran in and how that was chosen; `None` when no chunk
    /// had speech.
    pub language: Option<LanguageDecision>,
}

/// How the runs of a background transcription are set up, read once.
struct RunContext {
    settings: AppSettings,
    active_model: String,
    setup: RunSetup,
}

impl RunContext {
    /// A chunk's text, cleaned up like any transcription.
    fn post_process(&self, text: String, language: Option<String>) -> String {
        let output_language = self.setup.output_language(&self.settings, language);
        post_process_transcription_text(
            text,
            &self.settings,
            self.setup.custom_words_prompted(),
            &output_language,
            &self.setup.languages,
        )
    }

    fn language<'a>(
        &self,
        transcripts: impl IntoIterator<Item = &'a Transcript>,
    ) -> LanguageDecision {
        let agreed = agreed_language(transcripts);
        self.setup.spoken_language(agreed.as_deref())
    }
}

/// Every chunk of a background transcription, decoded.
struct DecodedChunks {
    transcripts: Vec<Transcript>,
    context: RunContext,
}

/// A timed transcription fed as its audio arrives, such as a meeting track
/// while it is recorded. A chunk is decoded as soon as its cut is certain;
/// [`TranscriptionManager::finish_timed`] decodes the rest.
pub struct TimedSession {
    chunker: Chunker,
    /// Read when the first chunk with speech is decoded, so a model is only
    /// loaded once there is something to transcribe.
    context: Option<RunContext>,
    /// Samples cut into chunks so far.
    cut: usize,
    /// The whole audio's length when it is known, for progress.
    total: Option<usize>,
    texts: Vec<TimedText>,
    transcripts: Vec<Transcript>,
    skipped: usize,
}

impl TimedSession {
    /// Samples fed so far.
    pub fn samples(&self) -> usize {
        self.chunker.samples()
    }

    /// Samples whose chunks are decoded (or skipped as silence).
    pub fn done(&self) -> usize {
        self.cut
    }
}

impl TranscriptionManager {
    /// Transcribe `audio` chunk by chunk with the selected model, one
    /// paragraph per chunk. `None` if `control` stopped it.
    pub fn transcribe_in_chunks(
        &self,
        audio: Vec<f32>,
        control: &dyn ChunkControl,
    ) -> Result<Option<Transcription>> {
        if audio.is_empty() {
            return Ok(Some(Transcription {
                text: String::new(),
                language: None,
            }));
        }
        let Some(decoded) = self.decode_in_chunks(audio, control)? else {
            return Ok(None);
        };
        let context = &decoded.context;
        let language = context.language(&decoded.transcripts);
        let paragraphs: Vec<String> = decoded
            .transcripts
            .iter()
            .map(|t| context.post_process(t.text.clone(), t.language.clone()))
            .filter(|p| !p.trim().is_empty())
            .collect();
        Ok(Some(Transcription {
            text: paragraphs.join("\n\n"),
            language: Some(language),
        }))
    }

    /// [`transcribe_in_chunks`](Self::transcribe_in_chunks), kept as timed
    /// stretches: the model's segments where it gives them, otherwise one
    /// stretch per chunk. Times are in milliseconds from the start of `audio`.
    /// Chunks without speech are skipped.
    pub fn transcribe_in_chunks_timed(
        &self,
        audio: Vec<f32>,
        control: &dyn ChunkControl,
    ) -> Result<Option<TimedTranscription>> {
        let started = Instant::now();
        let total = audio.len();
        let mut session = self.timed_session(Some(total));
        control.progress(0, total);
        for piece in audio.chunks(FEED_SAMPLES) {
            if !self.feed_timed(&mut session, piece, control)? {
                return Ok(None);
            }
        }
        let result = self.finish_timed(session, control)?;
        log_speed(total, started);
        Ok(result)
    }

    /// A timed transcription to feed with [`feed_timed`](Self::feed_timed).
    /// `total` is the audio's whole length when it is known.
    pub fn timed_session(&self, total: Option<usize>) -> TimedSession {
        let backend = get_settings(&self.app_handle).vad_backend;
        let app_handle = self.app_handle.clone();
        TimedSession {
            chunker: Chunker::new(Box::new(move || create_detector(backend, &app_handle))),
            context: None,
            cut: 0,
            total,
            texts: Vec::new(),
            transcripts: Vec::new(),
            skipped: 0,
        }
    }

    /// Adds the next `audio` to the session and decodes every chunk it
    /// completes. `false` if `control` stopped it.
    pub fn feed_timed(
        &self,
        session: &mut TimedSession,
        audio: &[f32],
        control: &dyn ChunkControl,
    ) -> Result<bool> {
        if audio.is_empty() {
            return Ok(true);
        }
        // Scoring waits out dictation too, and stops on cancel.
        if !control.proceed() {
            return Ok(false);
        }
        let chunks = session.chunker.push(audio.to_vec());
        self.decode_session_chunks(session, chunks, control)
    }

    /// Decodes what is left of the session. `None` if `control` stopped it.
    pub fn finish_timed(
        &self,
        mut session: TimedSession,
        control: &dyn ChunkControl,
    ) -> Result<Option<TimedTranscription>> {
        let chunks = session.chunker.finish();
        if !self.decode_session_chunks(&mut session, chunks, control)? {
            return Ok(None);
        }
        if session.skipped > 0 {
            info!("Skipped {} chunks without speech", session.skipped);
        }
        let language = session
            .context
            .as_ref()
            .map(|context| context.language(&session.transcripts));
        Ok(Some(TimedTranscription {
            texts: session.texts,
            language,
        }))
    }

    fn decode_session_chunks(
        &self,
        session: &mut TimedSession,
        chunks: Vec<Vec<f32>>,
        control: &dyn ChunkControl,
    ) -> Result<bool> {
        for chunk in chunks {
            let offset = session.cut;
            let len = chunk.len();
            if !self.has_speech(&chunk) {
                session.skipped += 1;
            } else {
                if session.context.is_none() {
                    session.context = Some(self.run_context(&chunk)?);
                }
                let context = session.context.as_ref().expect("set above");
                let Some(transcript) = self.decode_chunk(&chunk, context, control)? else {
                    return Ok(false);
                };
                let offset_ms = samples_to_ms(offset);
                for (start_ms, end_ms, raw) in chunk_stretches(&transcript, len) {
                    let text = context.post_process(raw, transcript.language.clone());
                    let text = text.trim();
                    if !text.is_empty() {
                        session.texts.push(TimedText {
                            start_ms: offset_ms + start_ms,
                            end_ms: offset_ms + end_ms,
                            text: text.to_string(),
                        });
                    }
                }
                session.transcripts.push(transcript);
            }
            session.cut += len;
            if let Some(total) = session.total {
                control.progress(session.cut, total);
            }
        }
        Ok(true)
    }

    /// Whether `chunk` has any speech. When the VAD fails, it might.
    fn has_speech(&self, chunk: &[f32]) -> bool {
        let backend = get_settings(&self.app_handle).vad_backend;
        let speech = create_smoothed_detector(backend, &self.app_handle)
            .and_then(|mut vad| speech_head(&mut vad, chunk, MIN_SPEECH_SAMPLES));
        match speech {
            Ok(speech) => speech.len() >= MIN_SPEECH_SAMPLES,
            Err(e) => {
                warn!("Failed to check a chunk for speech, transcribing it: {e:#}");
                true
            }
        }
    }

    /// Loads the model if it isn't, and reads how its runs are set up. The
    /// language is detected from `audio` when that is how it is chosen.
    fn run_context(&self, audio: &[f32]) -> Result<RunContext> {
        self.touch_activity();
        self.initiate_model_load(false);
        let BatchContext {
            settings,
            active_model,
            setup,
            ..
        } = self.batch_context(audio)?;
        Ok(RunContext {
            settings,
            active_model,
            setup,
        })
    }

    /// Decodes one chunk, trying again when a dictation's cancel caught it.
    /// `None` if `control` stopped it.
    fn decode_chunk(
        &self,
        chunk: &[f32],
        context: &RunContext,
        control: &dyn ChunkControl,
    ) -> Result<Option<Transcript>> {
        let mut attempts = 0;
        loop {
            if !control.proceed() {
                return Ok(None);
            }
            attempts += 1;
            // A fresh mark per chunk: a dictation's cancel stops only the
            // chunk it caught, which is then tried again.
            let mark = self.engine.cancel_mark();
            match self.run_batch(
                mark,
                chunk.to_vec(),
                &context.setup.run_options,
                &context.active_model,
            ) {
                Ok(transcript) => return Ok(Some(transcript)),
                Err(EngineError::Cancelled) if attempts < MAX_CHUNK_ATTEMPTS => {
                    warn!("A background chunk was cancelled; trying it again");
                }
                Err(e) => return Err(engine_error(e)),
            }
        }
    }

    /// Cuts `audio` at pauses and decodes each chunk. `None` if `control`
    /// stopped it.
    fn decode_in_chunks(
        &self,
        audio: Vec<f32>,
        control: &dyn ChunkControl,
    ) -> Result<Option<DecodedChunks>> {
        let started = Instant::now();
        let total = audio.len();
        // Read once: the model can't change until the job ends.
        let context = self.run_context(&audio)?;

        let backend = context.settings.vad_backend;
        let app_handle = self.app_handle.clone();
        let mut chunker = Chunker::new(Box::new(move || create_detector(backend, &app_handle)));
        let mut pieces = audio.chunks(FEED_SAMPLES);

        let mut transcripts: Vec<Transcript> = Vec::new();
        let mut done = 0;
        control.progress(done, total);
        loop {
            // Scoring waits out dictation too, and stops on cancel.
            if !control.proceed() {
                return Ok(None);
            }
            let (chunks, last) = match pieces.next() {
                Some(piece) => (chunker.push(piece), false),
                None => (chunker.finish(), true),
            };
            for chunk in chunks {
                let Some(transcript) = self.decode_chunk(&chunk, &context, control)? else {
                    return Ok(None);
                };
                transcripts.push(transcript);
                done += chunk.len();
                control.progress(done, total);
            }
            if last {
                break;
            }
        }

        debug!("Transcribed {} chunks in the background", transcripts.len());
        log_speed(total, started);
        Ok(Some(DecodedChunks {
            transcripts,
            context,
        }))
    }
}

fn log_speed(samples: usize, started: Instant) {
    let elapsed_secs = started.elapsed().as_secs_f64();
    let audio_secs = samples as f64 / WHISPER_SAMPLE_RATE as f64;
    info!(
        "Background transcription of {:.1}s of audio took {:.1}s ({:.1}x real time)",
        audio_secs,
        elapsed_secs,
        real_time_factor(audio_secs, elapsed_secs)
    );
}

fn samples_to_ms(samples: usize) -> u64 {
    (samples as u64 * MS_PER_SECOND) / WHISPER_SAMPLE_RATE as u64
}

/// A chunk's `(start_ms, end_ms, text)` stretches relative to the chunk: its
/// timed segments, or the whole chunk (`len` samples) when the model gave
/// none.
fn chunk_stretches(transcript: &Transcript, len: usize) -> Vec<(u64, u64, String)> {
    let timed: Vec<(u64, u64, String)> = transcript
        .segments
        .iter()
        .filter(|s| s.t1_ms > s.t0_ms && !s.text.trim().is_empty())
        .map(|s| (s.t0_ms.max(0) as u64, s.t1_ms as u64, s.text.clone()))
        .collect();
    if timed.is_empty() {
        vec![(0, samples_to_ms(len), transcript.text.clone())]
    } else {
        timed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use transcribe_cpp::Segment;

    fn transcript(text: &str, segments: Vec<Segment>) -> Transcript {
        Transcript {
            text: text.to_string(),
            segments,
            ..Default::default()
        }
    }

    fn segment(t0_ms: i64, t1_ms: i64, text: &str) -> Segment {
        Segment {
            t0_ms,
            t1_ms,
            text: text.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn a_chunk_keeps_its_timed_segments() {
        let stretches = chunk_stretches(
            &transcript(
                "Erstens. Zweitens.",
                vec![
                    segment(500, 2_000, "Erstens."),
                    segment(3_000, 4_500, "Zweitens."),
                ],
            ),
            16_000 * 10,
        );
        assert_eq!(
            stretches,
            vec![
                (500, 2_000, "Erstens.".to_string()),
                (3_000, 4_500, "Zweitens.".to_string())
            ]
        );
    }

    #[test]
    fn a_chunk_without_timestamps_is_one_stretch() {
        // Untimed rows, as speaker-attributed or untimed models return them.
        let stretches = chunk_stretches(
            &transcript("Alles in einem.", vec![segment(0, 0, "Alles in einem.")]),
            16_000 * 30,
        );
        assert_eq!(stretches, vec![(0, 30_000, "Alles in einem.".to_string())]);
    }

    #[test]
    fn samples_convert_to_milliseconds_at_16_khz() {
        assert_eq!(samples_to_ms(16_000), 1_000);
        assert_eq!(samples_to_ms(8), 0);
        assert_eq!(samples_to_ms(16_000 * 3_600), 3_600_000);
    }
}
