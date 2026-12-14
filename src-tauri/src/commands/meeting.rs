use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};

use crate::managers::history::HistoryEntry;
use crate::managers::meeting::calendar::{self, CalendarAccess, CalendarEvent};
use crate::managers::meeting::{
    self, Meeting, MeetingDetails, MeetingManager, MeetingPrompt, MeetingStartOptions,
    MeetingState, MeetingTopic, SummaryModel, Turn,
};

fn text<T>(result: anyhow::Result<T>) -> Result<T, String> {
    result.map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn get_meeting_state(meetings: State<'_, Arc<MeetingManager>>) -> MeetingState {
    meetings.state()
}

/// How the last meeting started from the Meeting page; the page's defaults.
#[tauri::command]
#[specta::specta]
pub fn get_last_meeting_options(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<MeetingStartOptions, String> {
    text(meetings.records().last_start_options())
}

/// Starts recording: the microphone, and online also the system audio.
#[tauri::command]
#[specta::specta]
pub async fn start_meeting(
    meetings: State<'_, Arc<MeetingManager>>,
    options: MeetingStartOptions,
) -> Result<MeetingState, String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || meetings.start(options))
        .await
        .map_err(|e| format!("Failed to start the meeting: {}", e))?
        .map_err(|e| e.to_string())
}

/// Stops recording and queues the meeting's transcription in History.
#[tauri::command]
#[specta::specta]
pub async fn stop_meeting(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<HistoryEntry, String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || meetings.stop())
        .await
        .map_err(|e| format!("Failed to stop the meeting: {}", e))?
        .map_err(|e| e.to_string())
}

/// Every recorded meeting, newest first.
#[tauri::command]
#[specta::specta]
pub fn list_meetings(meetings: State<'_, Arc<MeetingManager>>) -> Result<Vec<Meeting>, String> {
    text(meetings.records().list())
}

/// The meeting's transcript by speaker; `None` if it has none yet, or was
/// transcribed before speakers were told apart.
#[tauri::command]
#[specta::specta]
pub fn get_meeting_turns(
    app: AppHandle,
    meetings: State<'_, Arc<MeetingManager>>,
    id: String,
) -> Result<Option<Vec<Turn>>, String> {
    let Some(found) = text(meetings.records().get(&id))? else {
        return Ok(None);
    };
    text(meeting::turns(&app, &found))
}

#[tauri::command]
#[specta::specta]
pub fn update_meeting(
    meetings: State<'_, Arc<MeetingManager>>,
    id: String,
    details: MeetingDetails,
) -> Result<Meeting, String> {
    text(meetings.update_details(&id, &details))
}

#[tauri::command]
#[specta::specta]
pub fn list_meeting_topics(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<Vec<MeetingTopic>, String> {
    text(meetings.records().topics())
}

#[tauri::command]
#[specta::specta]
pub fn create_meeting_topic(
    meetings: State<'_, Arc<MeetingManager>>,
    name: String,
) -> Result<MeetingTopic, String> {
    text(meetings.records().create_topic(&name))
}

#[tauri::command]
#[specta::specta]
pub fn rename_meeting_topic(
    meetings: State<'_, Arc<MeetingManager>>,
    id: i64,
    name: String,
) -> Result<MeetingTopic, String> {
    text(meetings.records().rename_topic(id, &name))
}

/// Sets the folder the summary may read for the topic and what it should
/// know about it; `None` and empty notes take them away.
#[tauri::command]
#[specta::specta]
pub fn set_meeting_topic_context(
    meetings: State<'_, Arc<MeetingManager>>,
    id: i64,
    dir: Option<String>,
    notes: String,
) -> Result<MeetingTopic, String> {
    let dir = dir.map(PathBuf::from);
    if let Some(dir) = &dir {
        if !dir.is_dir() {
            return Err(format!("{} is not a folder", dir.display()));
        }
    }
    text(
        meetings
            .records()
            .set_topic_context(id, dir.as_deref(), &notes),
    )
}

/// The folder the topic's notes are exported to, made if it isn't there
/// yet; `None` without an export folder.
#[tauri::command]
#[specta::specta]
pub fn get_meeting_topic_export_folder(
    meetings: State<'_, Arc<MeetingManager>>,
    id: i64,
) -> Result<Option<String>, String> {
    let records = meetings.records();
    let Some(dir) = text(records.export_dir())? else {
        return Ok(None);
    };
    let topic = text(records.topic(id))?.ok_or_else(|| format!("Topic {id} not found"))?;
    let folder = crate::managers::meeting::topic_export_folder(&dir, &topic.name);
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("Failed to make {}: {e}", folder.display()))?;
    Ok(Some(folder.to_string_lossy().into_owned()))
}

/// Deletes the topic. Its meetings stay, without a topic. Exported notes
/// stay where they are until a meeting is exported again.
#[tauri::command]
#[specta::specta]
pub fn delete_meeting_topic(
    meetings: State<'_, Arc<MeetingManager>>,
    id: i64,
) -> Result<(), String> {
    text(meetings.records().delete_topic(id))
}

/// The folder meetings are exported to, such as an Obsidian vault.
#[tauri::command]
#[specta::specta]
pub fn get_meeting_export_dir(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<Option<String>, String> {
    Ok(text(meetings.records().export_dir())?.map(|d| d.to_string_lossy().into_owned()))
}

/// Sets the export folder; `None` stops exporting.
#[tauri::command]
#[specta::specta]
pub fn set_meeting_export_dir(
    meetings: State<'_, Arc<MeetingManager>>,
    dir: Option<String>,
) -> Result<(), String> {
    let dir = dir.map(PathBuf::from);
    if let Some(dir) = dir.as_ref().filter(|d| !d.is_dir()) {
        return Err(format!("{} is not a folder", dir.display()));
    }
    text(meetings.records().set_export_dir(dir.as_deref()))
}

/// Writes the meeting's note again; the note's path.
#[tauri::command]
#[specta::specta]
pub async fn export_meeting(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || meeting::export(&app, &id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?
        .map(|p| p.to_string_lossy().into_owned())
        .ok_or_else(|| "No export folder is set".to_string())
}

/// Writes every meeting's note again; how many were written.
#[tauri::command]
#[specta::specta]
pub async fn export_all_meetings(
    app: AppHandle,
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<u32, String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<u32> {
        let mut count = 0;
        for found in meetings.records().list()? {
            if meeting::export(&app, &found.id)?.is_some() {
                count += 1;
            }
        }
        Ok(count)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Summarises the meeting with Claude Code in the background; the outcome
/// comes as `MeetingSummaryEvent`s.
#[tauri::command]
#[specta::specta]
pub fn summarize_meeting(meetings: State<'_, Arc<MeetingManager>>, id: String) {
    meetings.summarize(&id);
}

/// Ids of the meetings being summarised now.
#[tauri::command]
#[specta::specta]
pub fn get_summarizing_meetings(meetings: State<'_, Arc<MeetingManager>>) -> Vec<String> {
    meetings.summarizing()
}

/// How summaries are set up.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct SummarySettings {
    /// Summarise each meeting once it is transcribed.
    pub auto: bool,
    pub model: SummaryModel,
    /// The Claude Code the user chose, if they chose one.
    pub claude_path: Option<String>,
    /// The Claude Code summaries would use now, if there is one.
    pub found_path: Option<String>,
}

#[tauri::command]
#[specta::specta]
pub async fn get_summary_settings(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<SummarySettings, String> {
    let meetings = Arc::clone(&meetings);
    // Finding Claude Code may ask the login shell, which takes a moment.
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<SummarySettings> {
        let records = meetings.records();
        Ok(SummarySettings {
            auto: records.auto_summary()?,
            model: records.summary_model()?,
            claude_path: records
                .claude_path()?
                .map(|p| p.to_string_lossy().into_owned()),
            found_path: meetings.claude().map(|p| p.to_string_lossy().into_owned()),
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn set_auto_summary(
    meetings: State<'_, Arc<MeetingManager>>,
    enabled: bool,
) -> Result<(), String> {
    text(meetings.records().set_auto_summary(enabled))
}

#[tauri::command]
#[specta::specta]
pub fn set_summary_model(
    meetings: State<'_, Arc<MeetingManager>>,
    model: SummaryModel,
) -> Result<(), String> {
    text(meetings.records().set_summary_model(model))
}

/// Chooses the Claude Code to use; `None` finds it again.
#[tauri::command]
#[specta::specta]
pub fn set_claude_path(
    meetings: State<'_, Arc<MeetingManager>>,
    path: Option<String>,
) -> Result<(), String> {
    let path = path.map(PathBuf::from);
    if let Some(path) = path.as_ref().filter(|p| !p.is_file()) {
        return Err(format!("{} is not a file", path.display()));
    }
    text(meetings.records().set_claude_path(path.as_deref()))
}

/// Checks that Claude Code runs and is signed in, with a one-word request.
#[tauri::command]
#[specta::specta]
pub async fn check_claude(meetings: State<'_, Arc<MeetingManager>>) -> Result<(), String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || {
        let claude = meetings
            .claude()
            .ok_or_else(|| anyhow::anyhow!("Claude Code wasn't found"))?;
        meeting::check_claude(&claude, meetings.records().summary_model()?)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// The call Handy is asking about, if it is asking.
#[tauri::command]
#[specta::specta]
pub fn get_meeting_prompt(meetings: State<'_, Arc<MeetingManager>>) -> Option<MeetingPrompt> {
    meetings.current_prompt()
}

/// Records the call Handy asked about, or leaves it be.
#[tauri::command]
#[specta::specta]
pub async fn answer_meeting_prompt(
    meetings: State<'_, Arc<MeetingManager>>,
    record: bool,
) -> Result<(), String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || meetings.answer_prompt(record))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Whether calls are noticed, and whether their meetings stop on their own.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct DetectionSettings {
    pub enabled: bool,
    pub auto_stop: bool,
}

#[tauri::command]
#[specta::specta]
pub fn get_detection_settings(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<DetectionSettings, String> {
    let records = meetings.records();
    Ok(DetectionSettings {
        enabled: text(records.detect_meetings())?,
        auto_stop: text(records.auto_stop_meetings())?,
    })
}

#[tauri::command]
#[specta::specta]
pub fn set_detect_meetings(
    meetings: State<'_, Arc<MeetingManager>>,
    enabled: bool,
) -> Result<(), String> {
    text(meetings.records().set_detect_meetings(enabled))
}

#[tauri::command]
#[specta::specta]
pub fn set_auto_stop_meetings(
    meetings: State<'_, Arc<MeetingManager>>,
    enabled: bool,
) -> Result<(), String> {
    text(meetings.records().set_auto_stop_meetings(enabled))
}

/// A calendar and whether its events are used.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct CalendarChoice {
    pub id: String,
    pub title: String,
    pub source: String,
    pub shown: bool,
}

/// Whether the Mac's calendars are connected, and which are used.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct CalendarStatus {
    pub access: CalendarAccess,
    pub enabled: bool,
    pub calendars: Vec<CalendarChoice>,
}

fn calendar_status(meetings: &MeetingManager) -> anyhow::Result<CalendarStatus> {
    let records = meetings.records();
    let hidden = records.hidden_calendars()?;
    Ok(CalendarStatus {
        access: calendar::access(),
        enabled: records.calendar_enabled()?,
        calendars: calendar::calendars()
            .into_iter()
            .map(|c| CalendarChoice {
                shown: !hidden.contains(&c.id),
                id: c.id,
                title: c.title,
                source: c.source,
            })
            .collect(),
    })
}

#[tauri::command]
#[specta::specta]
pub async fn get_calendar_status(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<CalendarStatus, String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || calendar_status(&meetings))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Asks macOS for the calendars, if it still asks, and uses them if given.
#[tauri::command]
#[specta::specta]
pub async fn connect_calendar(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<CalendarStatus, String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || {
        if calendar::request_access()? {
            meetings.records().set_calendar_enabled(true)?;
        }
        calendar_status(&meetings)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub fn set_calendar_enabled(
    meetings: State<'_, Arc<MeetingManager>>,
    enabled: bool,
) -> Result<(), String> {
    text(meetings.records().set_calendar_enabled(enabled))
}

#[tauri::command]
#[specta::specta]
pub fn set_calendar_shown(
    meetings: State<'_, Arc<MeetingManager>>,
    id: String,
    shown: bool,
) -> Result<(), String> {
    text(meetings.records().set_calendar_shown(&id, shown))
}

/// Today's and tomorrow's events still to come; empty unless connected.
#[tauri::command]
#[specta::specta]
pub async fn get_upcoming_events(
    meetings: State<'_, Arc<MeetingManager>>,
) -> Result<Vec<CalendarEvent>, String> {
    let meetings = Arc::clone(&meetings);
    tauri::async_runtime::spawn_blocking(move || meetings.upcoming_events())
        .await
        .map_err(|e| e.to_string())
}
