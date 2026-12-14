//! Meeting recording: the microphone ("you") and the system audio ("the
//! others") at once, each written to its own track as it arrives. An on-site
//! meeting records only the microphone. Stopping mixes the tracks into one
//! recording and queues it as a file transcription, so the result lands in
//! History. Each meeting also has details (title, topic, …) in
//! [`records`], and can be exported as a Markdown note ([`export`]).
//!
//! Tracks live in `<app data>/meetings/<id>/` until their recording exists;
//! a meeting cut short by a crash is imported on the next start. They are
//! kept after that for transcribing each side on its own, and removed with
//! their History entry.

pub mod calendar;
mod detect;
mod export;
mod live;
mod mic_users;
mod microphone;
pub mod prompt;
mod records;
mod summary;
mod system_audio;
mod track;
mod transcript;

pub use export::topic_folder as topic_export_folder;
pub use records::{
    Meeting, MeetingDetails, MeetingKind, MeetingRecords, MeetingStartOptions, MeetingTopic,
    SummaryModel,
};
pub use transcript::Turn;

use anyhow::{anyhow, Result};
use handy_recorder::{Recorder, RecorderConfig};
use log::{error, info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use crate::audio_toolkit::{read_wav_samples, save_wav_file};
use crate::managers::audio::AudioRecordingManager;
use crate::managers::history::{HistoryEntry, HistoryManager};
use crate::managers::transcription::{
    ChunkControl, TimedText, TimedTranscription, Transcription, TranscriptionManager,
};
use crate::managers::transcription_jobs::TranscriptionJobManager;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use detect::{Action, Detector};
use export::{note_path, render_note, ExportLabels};
use live::{check_complete, LiveTranscription};
use microphone::{FailureHandler, MicrophoneCapture, MicrophoneEvent};
use system_audio::{SystemAudioCapture, SystemAudioOutcome};
use track::mix_tracks;
use transcript::{drop_echo, format_transcript, merge_turns, SpeakerLabels};

const MEETINGS_DIR: &str = "meetings";
const MIC_TRACK: &str = "mic.wav";
const SYSTEM_TRACK: &str = "system.wav";
/// The turns of the last transcription, for showing and exporting a meeting.
const TRANSCRIPT_FILE: &str = "transcript.json";
/// A meeting's recording is `handy-meeting-<id>.wav`; its tracks are in
/// `meetings/<id>/`.
const RECORDING_PREFIX: &str = "handy-meeting-";
const HISTORY_DB: &str = "history.db";
const SAMPLES_PER_MS: usize = 16;

/// Whether a meeting is being recorded, and since when.
#[derive(
    Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, tauri_specta::Event,
)]
pub struct MeetingState {
    pub recording: bool,
    /// Unix milliseconds; set while recording.
    pub started_at_ms: Option<i64>,
    /// The microphone stopped during the recording and is being reopened.
    pub microphone_lost: bool,
}

struct Active {
    id: String,
    dir: PathBuf,
    started_at_ms: i64,
    /// Why the microphone isn't recording, when it couldn't be opened.
    microphone: Result<MicrophoneCapture, String>,
    /// `None` on site, where only the microphone records.
    system: Option<SystemAudioCapture>,
    live: LiveTranscription,
}

/// How often Handy looks for a call.
const DETECT_INTERVAL: Duration = Duration::from_secs(2);

/// How far ahead upcoming events are listed: today and tomorrow.
const UPCOMING_DAYS: i64 = 2;
/// How many upcoming events are listed.
const UPCOMING_LIMIT: usize = 6;
/// Calendar events this long ago are still read, for one under way.
const EVENT_LOOKBACK_MS: i64 = 12 * 60 * 60 * 1000;

/// A call Handy noticed and asks about.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MeetingPrompt {
    /// The app the call is in, such as "Teams".
    pub app_name: String,
    /// The calendar event under way, if there is one.
    pub event_title: Option<String>,
}

/// The question shown, or `None` once it is gone.
#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct MeetingPromptEvent {
    pub prompt: Option<MeetingPrompt>,
}

/// A recorded meeting's live transcription, finishing for its job.
struct PendingLive {
    live: LiveTranscription,
    has_microphone: bool,
    has_system: bool,
}

pub struct MeetingManager {
    app: AppHandle,
    active: Mutex<Option<Active>>,
    records: MeetingRecords,
    /// Live transcriptions of stopped meetings, by id, until their job takes
    /// them.
    live: Mutex<HashMap<String, PendingLive>>,
    detector: Mutex<Detector>,
    /// The meeting microphone is lost and being reopened.
    microphone_lost: AtomicBool,
    prompt: Mutex<Option<MeetingPrompt>>,
    /// Ids of the meetings being summarised.
    summarizing: Mutex<HashSet<String>>,
}

/// How a meeting's summary is coming along.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MeetingSummaryStatus {
    Running,
    /// The meeting has its new summary.
    Finished,
    Failed {
        error: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct MeetingSummaryEvent {
    pub id: String,
    pub status: MeetingSummaryStatus,
}

impl MeetingManager {
    pub fn new(app: &AppHandle) -> Arc<Self> {
        let db_path = match crate::portable::app_data_dir(app) {
            Ok(dir) => dir.join(HISTORY_DB),
            Err(e) => {
                error!("Failed to find the app data folder for meetings: {e}");
                PathBuf::from(HISTORY_DB)
            }
        };
        Arc::new(Self {
            app: app.clone(),
            active: Mutex::new(None),
            records: MeetingRecords::new(db_path),
            summarizing: Mutex::new(HashSet::new()),
            live: Mutex::new(HashMap::new()),
            detector: Mutex::new(Detector::default()),
            microphone_lost: AtomicBool::new(false),
            prompt: Mutex::new(None),
        })
    }

    /// The Claude Code summaries run with, if there is one.
    pub fn claude(&self) -> Option<PathBuf> {
        let picked = self.records.claude_path().unwrap_or_else(|e| {
            warn!("Failed to read the chosen Claude Code: {e}");
            None
        });
        summary::find_claude(picked)
    }

    /// Ids of the meetings being summarised now.
    pub fn summarizing(&self) -> Vec<String> {
        self.summarizing_lock().iter().cloned().collect()
    }

    fn summarizing_lock(&self) -> MutexGuard<'_, HashSet<String>> {
        self.summarizing
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Summarises the meeting on its own thread, unless that is already
    /// happening. Progress and the outcome come as [`MeetingSummaryEvent`]s.
    pub fn summarize(self: &Arc<Self>, id: &str) {
        if !self.summarizing_lock().insert(id.to_string()) {
            return;
        }
        self.summary_event(id, MeetingSummaryStatus::Running);
        let manager = Arc::clone(self);
        let id = id.to_string();
        std::thread::spawn(move || {
            let result = manager.write_summary(&id);
            manager.summarizing_lock().remove(&id);
            match result {
                Ok(()) => {
                    info!("Summarised meeting {id}");
                    manager.summary_event(&id, MeetingSummaryStatus::Finished);
                }
                Err(e) => {
                    warn!("Failed to summarise meeting {id}: {e}");
                    notices::raise(
                        &manager.app,
                        Notice::new(NoticeCode::MeetingSummaryFailed, NoticeSource::Meeting)
                            .with_detail(e.to_string()),
                    );
                    manager.summary_event(
                        &id,
                        MeetingSummaryStatus::Failed {
                            error: e.to_string(),
                        },
                    );
                }
            }
        });
    }

    fn write_summary(&self, id: &str) -> Result<()> {
        let meeting = self
            .records
            .get(id)?
            .ok_or_else(|| anyhow!("Meeting {id} not found"))?;
        if meeting.transcript.trim().is_empty() {
            return Err(anyhow!("The meeting has no transcript to summarise yet"));
        }
        let claude = self.claude().ok_or_else(|| {
            anyhow!("Claude Code wasn't found. Install it, or choose it on the Meeting page.")
        })?;
        let topic = match meeting.topic_id {
            Some(id) => self.records.topic(id)?,
            None => None,
        };
        let background = topic.as_ref().map(|t| t.context_notes.as_str());
        let folder = topic.as_ref().and_then(context_folder);
        let strings = crate::tray_i18n::get_tray_translations(Some(
            crate::settings::get_settings(&self.app).app_language,
        ));
        let prompt = summary::system_prompt(
            &summary::SummaryWords {
                language: &strings.meeting_summary_language,
                action_items: &strings.meeting_action_items,
                you: &strings.meeting_speaker_you,
                others: &strings.meeting_speaker_others,
            },
            folder.is_some(),
        );
        let model = self.records.summary_model()?;
        let text = summary::summarize(
            &claude,
            model,
            &prompt,
            &summary::meeting_input(
                &meeting,
                topic.as_ref().map(|t| t.name.as_str()),
                background.unwrap_or_default(),
            ),
            folder.as_deref(),
        )?;
        self.records.set_summary(id, &text)?;
        export_quietly(&self.app, &meeting.file_name);
        Ok(())
    }

    fn summary_event(&self, id: &str, status: MeetingSummaryStatus) {
        let event = MeetingSummaryEvent {
            id: id.to_string(),
            status,
        };
        if let Err(e) = event.emit(&self.app) {
            error!("Failed to emit the meeting summary event: {e}");
        }
    }

    pub fn records(&self) -> &MeetingRecords {
        &self.records
    }

    fn lock(&self) -> MutexGuard<'_, Option<Active>> {
        self.active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn is_recording(&self) -> bool {
        self.lock().is_some()
    }

    pub fn state(&self) -> MeetingState {
        match self.lock().as_ref() {
            Some(active) => MeetingState {
                recording: true,
                started_at_ms: Some(active.started_at_ms),
                microphone_lost: self.microphone_lost.load(Ordering::Acquire),
            },
            None => MeetingState::default(),
        }
    }

    fn meetings_dir(&self) -> Result<PathBuf> {
        Ok(crate::portable::app_data_dir(&self.app)?.join(MEETINGS_DIR))
    }

    /// Starts recording. Online, the microphone failing to open is only a
    /// warning: the system audio still makes a useful recording. On site it
    /// is all there is, so the meeting doesn't start.
    pub fn start(&self, options: MeetingStartOptions) -> Result<MeetingState> {
        // Read before the lock: a calendar can be slow.
        let options = self.with_calendar(options);
        let mut active = self.lock();
        if active.is_some() {
            return Err(anyhow!("A meeting is already being recorded"));
        }
        let started = Instant::now();
        let started_at_ms = chrono::Utc::now().timestamp_millis();
        let id = started_at_ms.to_string();
        let dir = self.meetings_dir()?.join(&id);
        std::fs::create_dir_all(&dir)?;

        let online = options.kind == MeetingKind::Online;
        let system = if online {
            Some(SystemAudioCapture::start(dir.join(SYSTEM_TRACK), started)?)
        } else {
            None
        };
        self.microphone_lost.store(false, Ordering::Release);
        let microphone = self
            .open_microphone(&dir, started)
            .map_err(|e| e.to_string());
        if let (None, Err(problem)) = (&system, &microphone) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(anyhow!("{problem}"));
        }
        let microphone_problem = microphone.as_ref().err().cloned();
        let live = LiveTranscription::start(
            &self.app,
            microphone.is_ok().then(|| dir.join(MIC_TRACK)),
            system.is_some().then(|| dir.join(SYSTEM_TRACK)),
        );

        if let Err(e) = self
            .records
            .insert(&id, &recording_file_name(&id), started_at_ms, &options)
            .and_then(|()| self.records.remember_start_options(&options))
        {
            warn!("Failed to save the meeting's details: {e}");
        }

        info!("Started meeting recording {id}");
        *active = Some(Active {
            id,
            dir,
            started_at_ms,
            microphone,
            system,
            live,
        });
        // Raising a notice rebuilds the tray, which reads this lock.
        drop(active);
        if let Some(problem) = microphone_problem {
            self.warn(NoticeCode::MeetingNoMicrophone, problem);
        }
        self.changed();
        Ok(self.state())
    }

    /// Opens the meeting microphone, kept recording until the meeting
    /// stops: a loss is reported and the microphone reopened.
    fn open_microphone(&self, dir: &Path, started: Instant) -> Result<MicrophoneCapture> {
        let app = self.app.clone();
        let opener = Box::new(move |handler: FailureHandler| {
            let device = app
                .state::<Arc<AudioRecordingManager>>()
                .selected_microphone_device();
            let open = |device: Option<String>, handler: FailureHandler| {
                Recorder::open_with_failure_handler(
                    RecorderConfig {
                        device,
                        ..RecorderConfig::speech()
                    },
                    handler,
                )
            };
            match device {
                // The chosen device may be gone (headphones put away); then
                // the default one, rather than nothing.
                Some(chosen) => {
                    let shared = Arc::new(Mutex::new(Some(handler)));
                    let relay = |shared: &Arc<Mutex<Option<FailureHandler>>>| -> FailureHandler {
                        let shared = Arc::clone(shared);
                        Box::new(move |error| {
                            if let Some(handler) = lock_or_recover(&shared).take() {
                                handler(error);
                            }
                        })
                    };
                    open(Some(chosen.clone()), relay(&shared))
                        .or_else(|e| {
                            warn!("The chosen microphone {chosen} didn't open ({e}); using the default one");
                            open(None, relay(&shared))
                        })
                        .map_err(Into::into)
                }
                None => open(None, handler).map_err(Into::into),
            }
        });
        let app = self.app.clone();
        let events = Box::new(move |event: MicrophoneEvent| {
            app.state::<Arc<MeetingManager>>().microphone_event(event);
        });
        MicrophoneCapture::start(&dir.join(MIC_TRACK), started, opener, events)
    }

    /// The meeting microphone was lost or came back.
    fn microphone_event(&self, event: MicrophoneEvent) {
        match event {
            MicrophoneEvent::Lost(reason) => {
                self.microphone_lost.store(true, Ordering::Release);
                self.warn(NoticeCode::MeetingMicrophoneLost, reason);
            }
            MicrophoneEvent::Back => {
                self.microphone_lost.store(false, Ordering::Release);
            }
        }
        self.changed();
    }

    /// Stops recording and hands the meeting to History. Mixing a long
    /// meeting takes a moment, so callers run this off the UI thread.
    pub fn stop(&self) -> Result<HistoryEntry> {
        let active = self
            .lock()
            .take()
            .ok_or_else(|| anyhow!("No meeting is being recorded"))?;
        self.changed();
        info!("Stopping meeting recording {}", active.id);

        let has_microphone = active.microphone.is_ok();
        let microphone_problem = match active.microphone {
            Ok(capture) => {
                let outcome = capture.finish();
                if outcome.outages > 0 {
                    warn!(
                        "The meeting microphone was lost {} time(s)",
                        outcome.outages
                    );
                }
                outcome.problem
            }
            Err(problem) => Some(problem),
        };
        self.microphone_lost.store(false, Ordering::Release);
        let system = active.system.map(SystemAudioCapture::finish);
        // Both tracks are closed: the live transcription reads their rest.
        active.live.recording_ended();
        self.live_lock().insert(
            active.id.clone(),
            PendingLive {
                live: active.live,
                has_microphone,
                has_system: system.is_some(),
            },
        );
        if let Some(system) = system.as_ref().filter(|s| s.dropped_packets > 0) {
            warn!(
                "System audio lost {} packets during the meeting",
                system.dropped_packets
            );
        }

        let result = self.import(&active.id, &active.dir);
        match &result {
            Ok(_) => {
                // Clear first, so a warning about this meeting survives it.
                notices::clear(&self.app, NoticeSource::Meeting);
                if let Some(problem) = system.as_ref().and_then(system_problem) {
                    self.warn(NoticeCode::MeetingNoSystemAudio, problem);
                } else if let Some(problem) = microphone_problem {
                    self.warn(NoticeCode::MeetingNoMicrophone, problem);
                }
            }
            Err(e) => {
                error!("Failed to save meeting {}: {e}", active.id);
                notices::raise(
                    &self.app,
                    Notice::new(NoticeCode::MeetingRecordingFailed, NoticeSource::Meeting)
                        .with_detail(e.to_string()),
                );
            }
        }
        result
    }

    fn warn(&self, code: NoticeCode, detail: String) {
        warn!("Meeting recording: {detail}");
        notices::raise(
            &self.app,
            Notice::new(code, NoticeSource::Meeting).with_detail(detail),
        );
    }

    /// Starts recording the way the Meeting page last did, or stops a
    /// recording on its own thread.
    pub fn toggle(self: &Arc<Self>) {
        if !self.is_recording() {
            let options = self.records.last_start_options().unwrap_or_else(|e| {
                warn!("Failed to read how the last meeting started: {e}");
                MeetingStartOptions::default()
            });
            if let Err(e) = self.start(options) {
                error!("Failed to start meeting recording: {e}");
                notices::raise(
                    &self.app,
                    Notice::new(NoticeCode::MeetingRecordingFailed, NoticeSource::Meeting)
                        .with_detail(e.to_string()),
                );
            }
            return;
        }
        let manager = Arc::clone(self);
        std::thread::spawn(move || {
            if let Err(e) = manager.stop() {
                error!("Failed to stop meeting recording: {e}");
            }
        });
    }

    /// Mixes the meeting's tracks into its recording and queues it.
    fn import(&self, id: &str, dir: &Path) -> Result<HistoryEntry> {
        let read = |name: &str| {
            let path = dir.join(name);
            if path.exists() {
                read_wav_samples(&path).map_err(|e| anyhow!("Failed to read {name}: {e}"))
            } else {
                Ok(Vec::new())
            }
        };
        let mixed = mix_tracks(&read(MIC_TRACK)?, &read(SYSTEM_TRACK)?);
        if mixed.is_empty() {
            return Err(anyhow!("The meeting recorded no audio"));
        }

        let hm = self.app.state::<Arc<HistoryManager>>();
        let file_name = recording_file_name(id);
        let duration_ms = (mixed.len() / SAMPLES_PER_MS) as i64;
        if let Err(e) = self.records.finish(id, &file_name, duration_ms) {
            warn!("Failed to save the meeting's length: {e}");
        }
        let recording = hm.get_audio_file_path(&file_name);
        // Written aside and renamed: the recording's existence is what marks
        // the meeting as imported.
        let partial = recording.with_extension("wav.partial");
        save_wav_file(&partial, &mixed)?;
        std::fs::rename(&partial, &recording)?;
        drop(mixed);

        self.app
            .state::<Arc<TranscriptionJobManager>>()
            .transcribe_recording(file_name, self.history_name(id))
    }

    /// Imports meetings a crash or quit cut short. Runs once at startup.
    pub fn recover_unfinished(&self) {
        let Ok(dir) = self.meetings_dir() else {
            return;
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return;
        };
        let hm = self.app.state::<Arc<HistoryManager>>();
        if let Err(e) = self
            .records
            .adopt_existing(hm.recordings_dir(), RECORDING_PREFIX)
        {
            warn!("Failed to add details for earlier meetings: {e}");
        }
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            let recording_now = self.lock().as_ref().is_some_and(|active| active.id == id);
            if recording_now
                || !path.is_dir()
                || hm.get_audio_file_path(&recording_file_name(&id)).exists()
            {
                continue;
            }
            match self.import(&id, &path) {
                Ok(entry) => info!(
                    "Recovered unfinished meeting {id} as history entry {}",
                    entry.id
                ),
                Err(e) => warn!("Failed to recover unfinished meeting {id}: {e}"),
            }
        }
    }

    /// What History calls the meeting: its title, or its start.
    fn history_name(&self, id: &str) -> String {
        match self.records.get(id) {
            Ok(Some(meeting)) if !meeting.title.trim().is_empty() => {
                meeting.title.trim().to_string()
            }
            _ => source_name(id),
        }
    }

    /// Saves the meeting's details, renames it in History and updates its
    /// exported note.
    pub fn update_details(&self, id: &str, details: &MeetingDetails) -> Result<Meeting> {
        let meeting = self.records.update(id, details)?;
        if let Err(e) = self
            .app
            .state::<Arc<HistoryManager>>()
            .set_source_name(&meeting.file_name, &self.history_name(id))
        {
            warn!("Failed to rename meeting {id} in History: {e}");
        }
        export_quietly(&self.app, &meeting.file_name);
        Ok(meeting)
    }

    /// Watches for calls on its own thread for as long as Handy runs.
    pub fn start_detection(self: &Arc<Self>) {
        let manager = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("meeting-detection".into())
            .spawn(move || {
                let mut reported_failure = false;
                loop {
                    std::thread::sleep(DETECT_INTERVAL);
                    if let Err(e) = manager.detect_once() {
                        // Once, not every two seconds.
                        if !reported_failure {
                            warn!("Meeting detection failed: {e}");
                            reported_failure = true;
                        }
                    }
                }
            });
        if let Err(e) = spawned {
            error!("Failed to start meeting detection: {e}");
        }
    }

    fn detect_once(self: &Arc<Self>) -> Result<()> {
        if !self.records.detect_meetings()? {
            lock_or_recover(&self.detector).reset();
            self.set_prompt(None);
            return Ok(());
        }
        let users = mic_users::microphone_users()?;
        let recording = self.is_recording();
        let actions = lock_or_recover(&self.detector).observe(Instant::now(), &users, recording);
        for action in actions {
            match action {
                Action::Ask(call) => {
                    if !call.known {
                        info!("{} looks like a call (not a known meeting app)", call.key);
                    }
                    info!("Noticed a call in {}", call.name);
                    self.set_prompt(Some(MeetingPrompt {
                        app_name: call.name,
                        event_title: self.event_now().map(|e| e.title),
                    }));
                }
                Action::Withdraw => self.set_prompt(None),
                Action::Stop => {
                    if self.records.auto_stop_meetings()? {
                        info!("The call ended; stopping its meeting recording");
                        let manager = Arc::clone(self);
                        std::thread::spawn(move || {
                            if let Err(e) = manager.stop() {
                                error!("Failed to stop the meeting after its call: {e}");
                            }
                        });
                    }
                }
            }
        }
        Ok(())
    }

    fn set_prompt(&self, prompt: Option<MeetingPrompt>) {
        {
            let mut current = lock_or_recover(&self.prompt);
            if *current == prompt {
                return;
            }
            *current = prompt.clone();
        }
        if prompt.is_some() {
            prompt::show(&self.app);
        } else {
            prompt::hide(&self.app);
        }
        if let Err(e) = (MeetingPromptEvent { prompt }).emit(&self.app) {
            error!("Failed to emit the meeting prompt: {e}");
        }
    }

    /// The question on screen, if any.
    pub fn current_prompt(&self) -> Option<MeetingPrompt> {
        lock_or_recover(&self.prompt).clone()
    }

    /// The user answered the question: record the call, or leave it be.
    pub fn answer_prompt(&self, record: bool) -> Result<()> {
        let Some(prompt) = self.current_prompt() else {
            return Ok(());
        };
        {
            let mut detector = lock_or_recover(&self.detector);
            if record {
                detector.accepted(Instant::now());
            } else {
                detector.ignored();
            }
        }
        self.set_prompt(None);
        if !record || self.is_recording() {
            return Ok(());
        }
        let mut options = self.records.last_start_options().unwrap_or_default();
        options.kind = MeetingKind::Online;
        let now = chrono::Local::now().format("%H:%M");
        options.title = prompt
            .event_title
            .clone()
            .unwrap_or_else(|| format!("{} {now}", prompt.app_name));
        if let Err(e) = self.start(options) {
            error!("Failed to start the meeting from the question: {e}");
            notices::raise(
                &self.app,
                Notice::new(NoticeCode::MeetingRecordingFailed, NoticeSource::Meeting)
                    .with_detail(e.to_string()),
            );
            return Err(e);
        }
        Ok(())
    }

    /// The calendar event under way, if calendars are connected.
    pub fn event_now(&self) -> Option<calendar::CalendarEvent> {
        if !self.records.calendar_enabled().unwrap_or(false) {
            return None;
        }
        let hidden = self.records.hidden_calendars().unwrap_or_default();
        let now = chrono::Utc::now().timestamp_millis();
        let events = calendar::events(now - EVENT_LOOKBACK_MS, now + calendar::EARLY_START_MS);
        calendar::current_event(&events, now, &hidden).cloned()
    }

    /// The events of today and tomorrow still to come or under way;
    /// nothing unless calendars are connected.
    pub fn upcoming_events(&self) -> Vec<calendar::CalendarEvent> {
        if !self.records.calendar_enabled().unwrap_or(false) {
            return Vec::new();
        }
        let hidden = self.records.hidden_calendars().unwrap_or_default();
        let now = chrono::Local::now();
        let start_of_today = now
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|t| t.and_local_timezone(chrono::Local).single())
            .map(|t| t.timestamp_millis())
            .unwrap_or_else(|| now.timestamp_millis());
        let end = start_of_today + UPCOMING_DAYS * 24 * 60 * 60 * 1000;
        let events = calendar::events(start_of_today, end);
        calendar::upcoming(events, now.timestamp_millis(), &hidden, UPCOMING_LIMIT)
    }

    /// Fills an empty title and participants from the event under way.
    fn with_calendar(&self, mut options: MeetingStartOptions) -> MeetingStartOptions {
        if !options.title.trim().is_empty() && !options.participants.trim().is_empty() {
            return options;
        }
        let Some(event) = self.event_now() else {
            return options;
        };
        info!("The meeting belongs to a calendar event");
        if options.title.trim().is_empty() {
            options.title = event.title;
        }
        if options.participants.trim().is_empty() {
            options.participants = event.attendees.join(", ");
        }
        options
    }

    fn live_lock(&self) -> MutexGuard<'_, HashMap<String, PendingLive>> {
        self.live
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn take_live(&self, id: &str) -> Option<PendingLive> {
        self.live_lock().remove(id)
    }

    fn changed(&self) {
        if let Err(e) = self.state().emit(&self.app) {
            error!("Failed to emit meeting state: {e}");
        }
        crate::tray::update_tray_menu(&self.app);
    }
}

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Why the meeting has no system audio, if it doesn't.
fn system_problem(outcome: &SystemAudioOutcome) -> Option<String> {
    if outcome.heard_sound {
        return None;
    }
    Some(outcome.error.clone().unwrap_or_else(|| {
        "Only silence came in. On macOS, check System Audio Recording for Handy in \
         Privacy & Security."
            .into()
    }))
}

fn recording_file_name(id: &str) -> String {
    format!("{RECORDING_PREFIX}{id}.wav")
}

/// What History shows for a meeting: its local start time.
fn source_name(id: &str) -> String {
    let started = id
        .parse::<i64>()
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis)
        .map(|utc| {
            utc.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        })
        .unwrap_or_else(|| id.to_string());
    format!("Meeting {started}")
}

/// The folder of the meeting whose recording is `file_name`, if it is one.
fn tracks_dir(app: &AppHandle, file_name: &str) -> Option<PathBuf> {
    let id = file_name
        .strip_prefix(RECORDING_PREFIX)
        .and_then(|rest| rest.strip_suffix(".wav"))?;
    let dir = crate::portable::app_data_dir(app)
        .ok()?
        .join(MEETINGS_DIR)
        .join(id);
    dir.is_dir().then_some(dir)
}

/// Removes a meeting's tracks and details along with its History entry.
/// An exported note stays: it belongs to the vault now.
pub fn remove_tracks(app: &AppHandle, file_name: &str) {
    if file_name.starts_with(RECORDING_PREFIX) {
        if let Err(e) = app
            .state::<Arc<MeetingManager>>()
            .records
            .remove_by_file_name(file_name)
        {
            error!("Failed to remove the details of {file_name}: {e}");
        }
    }
    let Some(dir) = tracks_dir(app, file_name) else {
        return;
    };
    if let Err(e) = std::fs::remove_dir_all(&dir) {
        if e.kind() != std::io::ErrorKind::NotFound {
            error!("Failed to remove meeting tracks {}: {e}", dir.display());
        }
    }
}

/// Transcribes a meeting from its two tracks, so each side keeps its words
/// and the transcript says who spoke when. `None` when the recording isn't a
/// meeting with tracks (transcribe its recording instead), `Some(None)` when
/// `control` stopped it.
pub fn transcribe_tracks(
    app: &AppHandle,
    file_name: &str,
    control: &dyn ChunkControl,
) -> Option<Result<Option<Transcription>>> {
    let dir = tracks_dir(app, file_name)?;
    Some(transcribe_dir(app, &dir, control))
}

fn transcribe_dir(
    app: &AppHandle,
    dir: &Path,
    control: &dyn ChunkControl,
) -> Result<Option<Transcription>> {
    // A meeting just recorded was transcribed while it ran: only its end is
    // left. Transcribing again always starts over.
    let id = dir.file_name().map(|n| n.to_string_lossy().into_owned());
    let pending = id.and_then(|id| app.state::<Arc<MeetingManager>>().take_live(&id));
    if let Some(pending) = pending {
        match pending.live.wait(control) {
            Ok(None) => return Ok(None),
            Ok(Some(result)) => {
                match check_complete(&result, pending.has_microphone, pending.has_system) {
                    Ok(()) => {
                        info!("Using the meeting's live transcription");
                        let none = || TimedTranscription {
                            texts: Vec::new(),
                            language: None,
                        };
                        return Ok(Some(finish_turns(
                            app,
                            dir,
                            result.microphone.unwrap_or_else(none),
                            result.system.unwrap_or_else(none),
                        )));
                    }
                    Err(e) => warn!("{e}; transcribing the tracks instead"),
                }
            }
            Err(e) => warn!("The live transcription failed, transcribing the tracks instead: {e}"),
        }
    }

    let read = |name: &str| -> Result<Vec<f32>> {
        let path = dir.join(name);
        if !path.exists() {
            return Ok(Vec::new());
        }
        read_wav_samples(&path).map_err(|e| anyhow!("Failed to load {name}: {e}"))
    };
    let microphone = read(MIC_TRACK)?;
    let system = read(SYSTEM_TRACK)?;
    let total = microphone.len() + system.len();
    if total == 0 {
        return Err(anyhow!("Recording has no audio samples"));
    }

    let tm = app.state::<Arc<TranscriptionManager>>();
    let mic_len = microphone.len();
    let Some(mic) = tm.transcribe_in_chunks_timed(
        microphone,
        &Share {
            inner: control,
            before: 0,
            total,
        },
    )?
    else {
        return Ok(None);
    };
    let Some(others) = tm.transcribe_in_chunks_timed(
        system,
        &Share {
            inner: control,
            before: mic_len,
            total,
        },
    )?
    else {
        return Ok(None);
    };
    Ok(Some(finish_turns(app, dir, mic, others)))
}

/// Both sides' stretches as one transcript by speaker, saved with the
/// meeting.
fn finish_turns(
    app: &AppHandle,
    dir: &Path,
    mic: TimedTranscription,
    others: TimedTranscription,
) -> Transcription {
    // The side that said more decides the language History shows.
    let language = if spoken_chars(&mic.texts) >= spoken_chars(&others.texts) {
        mic.language.or(others.language)
    } else {
        others.language.or(mic.language)
    };
    let turns = merge_turns(drop_echo(mic.texts, &others.texts), others.texts);
    if let Err(e) = serde_json::to_vec_pretty(&turns)
        .map_err(anyhow::Error::from)
        .and_then(|json| std::fs::write(dir.join(TRANSCRIPT_FILE), json).map_err(Into::into))
    {
        warn!("Failed to save the meeting's turns: {e}");
    }

    let strings = crate::tray_i18n::get_tray_translations(Some(
        crate::settings::get_settings(app).app_language,
    ));
    let labels = SpeakerLabels {
        you: &strings.meeting_speaker_you,
        others: &strings.meeting_speaker_others,
    };
    Transcription {
        text: format_transcript(&turns, &labels),
        language,
    }
}

/// The meeting's transcript by speaker, if it was transcribed from its
/// tracks.
pub fn turns(app: &AppHandle, meeting: &Meeting) -> Result<Option<Vec<Turn>>> {
    let Some(dir) = tracks_dir(app, &meeting.file_name) else {
        return Ok(None);
    };
    let path = dir.join(TRANSCRIPT_FILE);
    if !path.exists() {
        return Ok(None);
    }
    let json = std::fs::read(&path)?;
    Ok(Some(serde_json::from_slice(&json)?))
}

/// Writes the meeting's note into the export folder, replacing the note it
/// wrote before (which moves when the title or topic changes). The note's
/// path; `None` without an export folder.
pub fn export(app: &AppHandle, id: &str) -> Result<Option<PathBuf>> {
    let records = &app.state::<Arc<MeetingManager>>().records;
    let Some(dir) = records.export_dir()? else {
        return Ok(None);
    };
    let meeting = records
        .get(id)?
        .ok_or_else(|| anyhow!("Meeting {id} not found"))?;
    let topic = records.topic_name(meeting.topic_id)?;
    let turns = turns(app, &meeting).unwrap_or_else(|e| {
        warn!("Failed to read the turns of meeting {id}: {e}");
        None
    });
    let strings = crate::tray_i18n::get_tray_translations(Some(
        crate::settings::get_settings(app).app_language,
    ));
    let labels = ExportLabels {
        you: &strings.meeting_speaker_you,
        others: &strings.meeting_speaker_others,
        untitled: &strings.meeting_untitled,
        no_topic: &strings.meeting_no_topic,
        notes: &strings.meeting_notes,
        transcript: &strings.meeting_transcript,
        summary: &strings.meeting_summary,
    };

    let path = note_path(&dir, &meeting, topic.as_deref(), &labels);
    let note = render_note(&meeting, topic.as_deref(), turns.as_deref(), &labels);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, note)?;
    if let Some(previous) = records.export_path(id)?.filter(|p| *p != path) {
        remove_previous_note(&previous);
    }
    records.set_export_path(id, &path)?;
    info!("Exported meeting {id} to {}", path.display());
    Ok(Some(path))
}

fn remove_previous_note(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            warn!("Failed to remove the old note {}: {e}", path.display());
        }
    }
}

/// Checks that Claude Code at `claude` runs and is signed in.
pub fn check_claude(claude: &Path, model: SummaryModel) -> Result<()> {
    summary::check(claude, model)
}

/// Summarises the meeting just transcribed as `file_name`, if summaries are
/// on and Claude Code is there. Without Claude Code it stays quiet: the user
/// never set summaries up.
/// The topic's folder, if it still is one: a folder moved or deleted since
/// leaves the summary without it rather than failing it.
fn context_folder(topic: &MeetingTopic) -> Option<PathBuf> {
    let dir = PathBuf::from(topic.context_dir.as_deref()?);
    if dir.is_dir() {
        Some(dir)
    } else {
        warn!(
            "The folder of topic '{}' is gone, so the summary goes without it: {}",
            topic.name,
            dir.display()
        );
        None
    }
}

pub fn summarize_after_transcription(app: &AppHandle, file_name: &str) {
    if !file_name.starts_with(RECORDING_PREFIX) {
        return;
    }
    let manager = app.state::<Arc<MeetingManager>>();
    match manager.records.auto_summary() {
        Ok(true) => {}
        Ok(false) => return,
        Err(e) => {
            warn!("Failed to read whether to summarise meetings: {e}");
            return;
        }
    }
    let meeting = match manager.records.by_file_name(file_name) {
        Ok(Some(meeting)) => meeting,
        Ok(None) => return,
        Err(e) => {
            warn!("Failed to read the meeting {file_name}: {e}");
            return;
        }
    };
    if manager.claude().is_none() {
        info!(
            "Not summarising meeting {}: Claude Code wasn't found",
            meeting.id
        );
        return;
    }
    manager.summarize(&meeting.id);
}

/// Exports the meeting recorded as `file_name` if there is an export folder,
/// after its transcript or details changed. A failure is a warning: the
/// meeting itself is fine.
pub fn export_quietly(app: &AppHandle, file_name: &str) {
    if !file_name.starts_with(RECORDING_PREFIX) {
        return;
    }
    let records = &app.state::<Arc<MeetingManager>>().records;
    let meeting = match records.by_file_name(file_name) {
        Ok(Some(meeting)) => meeting,
        Ok(None) => return,
        Err(e) => {
            warn!("Failed to read the meeting {file_name}: {e}");
            return;
        }
    };
    if let Err(e) = export(app, &meeting.id) {
        warn!("Failed to export meeting {}: {e}", meeting.id);
        notices::raise(
            app,
            Notice::new(NoticeCode::MeetingExportFailed, NoticeSource::Meeting)
                .with_detail(e.to_string()),
        );
    }
}

fn spoken_chars(texts: &[TimedText]) -> usize {
    texts.iter().map(|t| t.text.len()).sum()
}

/// One track's part of a meeting's progress: the microphone first, then the
/// system audio, counted together.
struct Share<'a> {
    inner: &'a dyn ChunkControl,
    before: usize,
    total: usize,
}

impl ChunkControl for Share<'_> {
    fn proceed(&self) -> bool {
        self.inner.proceed()
    }

    fn progress(&self, done: usize, _total: usize) {
        self.inner.progress(self.before + done, self.total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meeting_recording_maps_back_to_its_tracks() {
        let file_name = recording_file_name("1730740000000");
        assert_eq!(file_name, "handy-meeting-1730740000000.wav");
        assert_eq!(
            file_name
                .strip_prefix(RECORDING_PREFIX)
                .and_then(|rest| rest.strip_suffix(".wav")),
            Some("1730740000000")
        );
    }

    #[test]
    fn history_names_a_meeting_by_its_start() {
        assert!(source_name("1730740000000").starts_with("Meeting 2024-11-0"));
        assert_eq!(source_name("not-a-time"), "Meeting not-a-time");
    }

    #[test]
    fn silent_system_audio_is_reported_with_its_reason() {
        let heard = SystemAudioOutcome {
            heard_sound: true,
            error: Some("ignored".into()),
            dropped_packets: 0,
        };
        assert_eq!(system_problem(&heard), None);
        let failed = SystemAudioOutcome {
            heard_sound: false,
            error: Some("no device".into()),
            dropped_packets: 0,
        };
        assert_eq!(system_problem(&failed).as_deref(), Some("no device"));
        let silent = SystemAudioOutcome {
            heard_sound: false,
            error: None,
            dropped_packets: 0,
        };
        assert!(system_problem(&silent)
            .unwrap()
            .contains("System Audio Recording"));
    }
}
