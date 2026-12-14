//! What Handy knows about each meeting beyond its recording: a title, a
//! topic, whether it was online or on site, who took part and notes. Kept
//! in `history.db` next to History, in tables of their own, so a released
//! Handy opening the same database never sees them.

use anyhow::{anyhow, Result};
use log::{info, warn};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS meeting_topics (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE COLLATE NOCASE,
        context_dir TEXT,
        context_notes TEXT NOT NULL DEFAULT ''
    );
    CREATE TABLE IF NOT EXISTS meetings (
        id TEXT PRIMARY KEY,
        file_name TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL DEFAULT '',
        topic_id INTEGER,
        kind TEXT NOT NULL DEFAULT 'online',
        started_at_ms INTEGER NOT NULL,
        duration_ms INTEGER NOT NULL DEFAULT 0,
        participants TEXT NOT NULL DEFAULT '',
        notes TEXT NOT NULL DEFAULT '',
        export_path TEXT,
        summary TEXT NOT NULL DEFAULT ''
    );
    CREATE TABLE IF NOT EXISTS meeting_settings (
        key TEXT PRIMARY KEY,
        value TEXT NOT NULL
    );
";

const MEETING_COLUMNS: &str = "m.id, m.file_name, m.title, m.topic_id, m.kind, m.started_at_ms, \
    m.duration_ms, m.participants, m.notes, m.summary, h.id AS history_id, h.transcription_text";

const EXPORT_DIR_KEY: &str = "export_dir";
const LAST_KIND_KEY: &str = "last_kind";
const LAST_TOPIC_KEY: &str = "last_topic_id";
const AUTO_SUMMARY_KEY: &str = "auto_summary";
const CLAUDE_PATH_KEY: &str = "claude_path";
const SUMMARY_MODEL_KEY: &str = "summary_model";
const DETECT_KEY: &str = "detect_meetings";
const AUTO_STOP_KEY: &str = "auto_stop_meetings";
const CALENDAR_KEY: &str = "calendar_enabled";
/// Calendars left out, as a JSON list of ids: a calendar added later shows.
const CALENDAR_HIDDEN_KEY: &str = "calendar_hidden";

const MS_PER_SECOND: i64 = 1000;

/// Which Claude writes summaries. Each alias always means its latest model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SummaryModel {
    /// Careful with long and misheard transcripts.
    #[default]
    Sonnet,
    /// Faster, and uses less of the subscription.
    Haiku,
    /// The most thorough, and uses the most of the subscription.
    Opus,
}

impl SummaryModel {
    /// What `claude --model` calls it.
    pub fn alias(self) -> &'static str {
        match self {
            Self::Sonnet => "sonnet",
            Self::Haiku => "haiku",
            Self::Opus => "opus",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "haiku" => Self::Haiku,
            "opus" => Self::Opus,
            _ => Self::Sonnet,
        }
    }
}

/// Where a meeting took place, which decides what is recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MeetingKind {
    /// A call: the microphone and the system audio.
    #[default]
    Online,
    /// Everyone in one room: only the microphone.
    OnSite,
}

impl MeetingKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::OnSite => "on_site",
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "on_site" => Self::OnSite,
            _ => Self::Online,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MeetingTopic {
    pub id: i64,
    pub name: String,
    /// A folder the summary may read for this topic's background, such as
    /// its notes in Obsidian or its slides.
    pub context_dir: Option<String>,
    /// What the summary should know about this topic: who is who, terms.
    pub context_notes: String,
}

impl MeetingTopic {
    fn new(id: i64, name: String) -> Self {
        Self {
            id,
            name,
            context_dir: None,
            context_notes: String::new(),
        }
    }
}

/// A meeting as the Meeting page lists it.
#[derive(Clone, Debug, Serialize, Deserialize, Type)]
pub struct Meeting {
    pub id: String,
    /// Its recording, as History knows it.
    pub file_name: String,
    /// Its History entry; `None` once that is deleted.
    pub history_id: Option<i64>,
    pub title: String,
    pub topic_id: Option<i64>,
    pub kind: MeetingKind,
    pub started_at_ms: i64,
    pub duration_ms: i64,
    pub participants: String,
    pub notes: String,
    /// The transcript History shows; empty until it is transcribed.
    pub transcript: String,
    /// The AI summary as Markdown; empty until one is made.
    pub summary: String,
}

/// What the user can change about a meeting.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Type)]
pub struct MeetingDetails {
    pub title: String,
    pub topic_id: Option<i64>,
    pub kind: MeetingKind,
    pub participants: String,
    pub notes: String,
}

/// How the next meeting starts: from the Meeting page, or the shortcut and
/// tray, which reuse what the page last started with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MeetingStartOptions {
    pub kind: MeetingKind,
    pub topic_id: Option<i64>,
    pub title: String,
    /// Names, separated by commas; filled from the calendar when empty.
    #[serde(default)]
    pub participants: String,
}

pub struct MeetingRecords {
    db_path: PathBuf,
}

impl MeetingRecords {
    /// The tables in `history.db` at `db_path`, created on first use.
    pub fn new(db_path: PathBuf) -> Self {
        Self { db_path }
    }

    fn connection(&self) -> Result<Connection> {
        let conn = Connection::open(&self.db_path)?;
        conn.execute_batch(SCHEMA)?;
        // Tables from before summaries and topic context.
        add_missing_column(&conn, "meetings", "summary", "TEXT NOT NULL DEFAULT ''")?;
        add_missing_column(&conn, "meeting_topics", "context_dir", "TEXT")?;
        add_missing_column(
            &conn,
            "meeting_topics",
            "context_notes",
            "TEXT NOT NULL DEFAULT ''",
        )?;
        Ok(conn)
    }

    /// Adds the meeting when it starts, so a crash still leaves its details.
    pub fn insert(
        &self,
        id: &str,
        file_name: &str,
        started_at_ms: i64,
        options: &MeetingStartOptions,
    ) -> Result<()> {
        let conn = self.connection()?;
        insert_with(&conn, id, file_name, started_at_ms, options)
    }

    /// Records how long the meeting ran, adding it if it was never added
    /// (a meeting recorded before meetings had details).
    pub fn finish(&self, id: &str, file_name: &str, duration_ms: i64) -> Result<()> {
        let conn = self.connection()?;
        let started_at_ms = id.parse::<i64>().unwrap_or_default();
        conn.execute(
            "INSERT OR IGNORE INTO meetings (id, file_name, started_at_ms) VALUES (?1, ?2, ?3)",
            params![id, file_name, started_at_ms],
        )?;
        conn.execute(
            "UPDATE meetings SET duration_ms = ?1 WHERE id = ?2",
            params![duration_ms, id],
        )?;
        Ok(())
    }

    /// Gives every meeting in History that has no details yet a row, timed
    /// from its recording. Runs at startup; existing rows are left alone.
    pub fn adopt_existing(&self, recordings_dir: &Path, prefix: &str) -> Result<()> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare(
            "SELECT h.file_name FROM transcription_history h
             LEFT JOIN meetings m ON m.file_name = h.file_name
             WHERE h.file_name LIKE ?1 AND m.id IS NULL",
        )?;
        let orphans: Vec<String> = stmt
            .query_map([format!("{prefix}%")], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for file_name in orphans {
            let Some(id) = file_name
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(".wav"))
            else {
                continue;
            };
            let duration_ms = wav_duration_ms(&recordings_dir.join(&file_name)).unwrap_or(0);
            let started_at_ms = id.parse::<i64>().unwrap_or_default();
            conn.execute(
                "INSERT OR IGNORE INTO meetings (id, file_name, started_at_ms, duration_ms)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, file_name, started_at_ms, duration_ms],
            )?;
            info!("Added details for the earlier meeting {id}");
        }
        Ok(())
    }

    /// Every meeting, newest first.
    pub fn list(&self) -> Result<Vec<Meeting>> {
        let conn = self.connection()?;
        let mut stmt = conn.prepare(&format!(
            "SELECT {MEETING_COLUMNS} FROM meetings m
             LEFT JOIN transcription_history h ON h.file_name = m.file_name
             ORDER BY m.started_at_ms DESC"
        ))?;
        let meetings = stmt
            .query_map([], map_meeting)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(meetings)
    }

    pub fn get(&self, id: &str) -> Result<Option<Meeting>> {
        let conn = self.connection()?;
        get_with(&conn, id)
    }

    pub fn by_file_name(&self, file_name: &str) -> Result<Option<Meeting>> {
        let conn = self.connection()?;
        let id: Option<String> = conn
            .query_row(
                "SELECT id FROM meetings WHERE file_name = ?1",
                [file_name],
                |row| row.get(0),
            )
            .optional()?;
        match id {
            Some(id) => get_with(&conn, &id),
            None => Ok(None),
        }
    }

    pub fn update(&self, id: &str, details: &MeetingDetails) -> Result<Meeting> {
        let conn = self.connection()?;
        let changed = conn.execute(
            "UPDATE meetings SET title = ?1, topic_id = ?2, kind = ?3, participants = ?4, notes = ?5
             WHERE id = ?6",
            params![
                details.title.trim(),
                details.topic_id,
                details.kind.as_str(),
                details.participants.trim(),
                details.notes,
                id
            ],
        )?;
        if changed == 0 {
            return Err(anyhow!("Meeting {id} not found"));
        }
        get_with(&conn, id)?.ok_or_else(|| anyhow!("Meeting {id} not found"))
    }

    pub fn set_summary(&self, id: &str, summary: &str) -> Result<()> {
        let changed = self.connection()?.execute(
            "UPDATE meetings SET summary = ?1 WHERE id = ?2",
            params![summary, id],
        )?;
        if changed == 0 {
            return Err(anyhow!("Meeting {id} not found"));
        }
        Ok(())
    }

    /// Whether a meeting is summarised as soon as it is transcribed. On
    /// until turned off.
    pub fn auto_summary(&self) -> Result<bool> {
        Ok(self.setting(AUTO_SUMMARY_KEY)?.as_deref() != Some("false"))
    }

    pub fn set_auto_summary(&self, enabled: bool) -> Result<()> {
        self.set_setting(AUTO_SUMMARY_KEY, Some(enabled.to_string()))
    }

    /// The Claude Code the user picked; `None` to find it.
    pub fn claude_path(&self) -> Result<Option<PathBuf>> {
        Ok(self.setting(CLAUDE_PATH_KEY)?.map(PathBuf::from))
    }

    pub fn set_claude_path(&self, path: Option<&Path>) -> Result<()> {
        self.set_setting(
            CLAUDE_PATH_KEY,
            path.map(|p| p.to_string_lossy().into_owned()),
        )
    }

    /// Whether Handy asks to record a call it notices. On until turned off.
    pub fn detect_meetings(&self) -> Result<bool> {
        Ok(self.setting(DETECT_KEY)?.as_deref() != Some("false"))
    }

    pub fn set_detect_meetings(&self, enabled: bool) -> Result<()> {
        self.set_setting(DETECT_KEY, Some(enabled.to_string()))
    }

    /// Whether a meeting started from that question stops when its call
    /// ends. On until turned off.
    pub fn auto_stop_meetings(&self) -> Result<bool> {
        Ok(self.setting(AUTO_STOP_KEY)?.as_deref() != Some("false"))
    }

    pub fn set_auto_stop_meetings(&self, enabled: bool) -> Result<()> {
        self.set_setting(AUTO_STOP_KEY, Some(enabled.to_string()))
    }

    /// Whether the Mac's calendars name meetings. Off until connected.
    pub fn calendar_enabled(&self) -> Result<bool> {
        Ok(self.setting(CALENDAR_KEY)?.as_deref() == Some("true"))
    }

    pub fn set_calendar_enabled(&self, enabled: bool) -> Result<()> {
        self.set_setting(CALENDAR_KEY, Some(enabled.to_string()))
    }

    /// Ids of the calendars left out.
    pub fn hidden_calendars(&self) -> Result<HashSet<String>> {
        Ok(self
            .setting(CALENDAR_HIDDEN_KEY)?
            .and_then(|json| serde_json::from_str::<Vec<String>>(&json).ok())
            .unwrap_or_default()
            .into_iter()
            .collect())
    }

    pub fn set_calendar_shown(&self, id: &str, shown: bool) -> Result<()> {
        let mut hidden = self.hidden_calendars()?;
        if shown {
            hidden.remove(id);
        } else {
            hidden.insert(id.to_string());
        }
        let mut list: Vec<String> = hidden.into_iter().collect();
        list.sort();
        self.set_setting(CALENDAR_HIDDEN_KEY, Some(serde_json::to_string(&list)?))
    }

    pub fn summary_model(&self) -> Result<SummaryModel> {
        Ok(self
            .setting(SUMMARY_MODEL_KEY)?
            .map(|m| SummaryModel::parse(&m))
            .unwrap_or_default())
    }

    pub fn set_summary_model(&self, model: SummaryModel) -> Result<()> {
        self.set_setting(SUMMARY_MODEL_KEY, Some(model.alias().to_string()))
    }

    pub fn remove_by_file_name(&self, file_name: &str) -> Result<()> {
        self.connection()?
            .execute("DELETE FROM meetings WHERE file_name = ?1", [file_name])?;
        Ok(())
    }

    pub fn export_path(&self, id: &str) -> Result<Option<PathBuf>> {
        let path: Option<String> = self
            .connection()?
            .query_row(
                "SELECT export_path FROM meetings WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(path.map(PathBuf::from))
    }

    pub fn set_export_path(&self, id: &str, path: &Path) -> Result<()> {
        self.connection()?.execute(
            "UPDATE meetings SET export_path = ?1 WHERE id = ?2",
            params![path.to_string_lossy(), id],
        )?;
        Ok(())
    }

    pub fn topics(&self) -> Result<Vec<MeetingTopic>> {
        let conn = self.connection()?;
        topics_with(&conn)
    }

    pub fn create_topic(&self, name: &str) -> Result<MeetingTopic> {
        let name = topic_name(name)?;
        let conn = self.connection()?;
        conn.execute("INSERT INTO meeting_topics (name) VALUES (?1)", [&name])
            .map_err(|e| duplicate_or(e, &name))?;
        Ok(MeetingTopic::new(conn.last_insert_rowid(), name))
    }

    pub fn rename_topic(&self, id: i64, name: &str) -> Result<MeetingTopic> {
        let name = topic_name(name)?;
        let conn = self.connection()?;
        let changed = conn
            .execute(
                "UPDATE meeting_topics SET name = ?1 WHERE id = ?2",
                params![&name, id],
            )
            .map_err(|e| duplicate_or(e, &name))?;
        if changed == 0 {
            return Err(anyhow!("Topic {id} not found"));
        }
        topic_with(&conn, id)?.ok_or_else(|| anyhow!("Topic {id} not found"))
    }

    pub fn topic(&self, id: i64) -> Result<Option<MeetingTopic>> {
        topic_with(&self.connection()?, id)
    }

    /// Sets what the summary reads about the topic; no folder and no notes
    /// leave the summary as it is without them.
    pub fn set_topic_context(
        &self,
        id: i64,
        dir: Option<&Path>,
        notes: &str,
    ) -> Result<MeetingTopic> {
        let conn = self.connection()?;
        let changed = conn.execute(
            "UPDATE meeting_topics SET context_dir = ?1, context_notes = ?2 WHERE id = ?3",
            params![
                dir.map(|d| d.to_string_lossy().into_owned()),
                notes.trim(),
                id
            ],
        )?;
        if changed == 0 {
            return Err(anyhow!("Topic {id} not found"));
        }
        topic_with(&conn, id)?.ok_or_else(|| anyhow!("Topic {id} not found"))
    }

    /// Deletes the topic; its meetings keep everything else.
    pub fn delete_topic(&self, id: i64) -> Result<()> {
        let mut conn = self.connection()?;
        let tx = conn.transaction()?;
        tx.execute(
            "UPDATE meetings SET topic_id = NULL WHERE topic_id = ?1",
            [id],
        )?;
        tx.execute("DELETE FROM meeting_topics WHERE id = ?1", [id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn topic_name(&self, id: Option<i64>) -> Result<Option<String>> {
        let Some(id) = id else {
            return Ok(None);
        };
        Ok(self
            .connection()?
            .query_row(
                "SELECT name FROM meeting_topics WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn export_dir(&self) -> Result<Option<PathBuf>> {
        Ok(self.setting(EXPORT_DIR_KEY)?.map(PathBuf::from))
    }

    pub fn set_export_dir(&self, dir: Option<&Path>) -> Result<()> {
        self.set_setting(
            EXPORT_DIR_KEY,
            dir.map(|d| d.to_string_lossy().into_owned()),
        )
    }

    /// What the last meeting started from the Meeting page used.
    pub fn last_start_options(&self) -> Result<MeetingStartOptions> {
        let conn = self.connection()?;
        let kind = setting_with(&conn, LAST_KIND_KEY)?
            .map(|k| MeetingKind::parse(&k))
            .unwrap_or_default();
        let topic_id = setting_with(&conn, LAST_TOPIC_KEY)?.and_then(|t| t.parse().ok());
        // A topic deleted since is no topic.
        let topic_id =
            topic_id.filter(|id| topics_with(&conn).is_ok_and(|t| t.iter().any(|t| t.id == *id)));
        Ok(MeetingStartOptions {
            kind,
            topic_id,
            ..Default::default()
        })
    }

    pub fn remember_start_options(&self, options: &MeetingStartOptions) -> Result<()> {
        self.set_setting(LAST_KIND_KEY, Some(options.kind.as_str().to_string()))?;
        self.set_setting(LAST_TOPIC_KEY, options.topic_id.map(|id| id.to_string()))
    }

    fn setting(&self, key: &str) -> Result<Option<String>> {
        setting_with(&self.connection()?, key)
    }

    fn set_setting(&self, key: &str, value: Option<String>) -> Result<()> {
        let conn = self.connection()?;
        match value {
            Some(value) => conn.execute(
                "INSERT INTO meeting_settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?,
            None => conn.execute("DELETE FROM meeting_settings WHERE key = ?1", [key])?,
        };
        Ok(())
    }
}

fn insert_with(
    conn: &Connection,
    id: &str,
    file_name: &str,
    started_at_ms: i64,
    options: &MeetingStartOptions,
) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO meetings
             (id, file_name, title, topic_id, kind, started_at_ms, participants)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            file_name,
            options.title.trim(),
            options.topic_id,
            options.kind.as_str(),
            started_at_ms,
            options.participants.trim()
        ],
    )?;
    Ok(())
}

fn get_with(conn: &Connection, id: &str) -> Result<Option<Meeting>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {MEETING_COLUMNS} FROM meetings m
                 LEFT JOIN transcription_history h ON h.file_name = m.file_name
                 WHERE m.id = ?1"
            ),
            [id],
            map_meeting,
        )
        .optional()?)
}

const TOPIC_COLUMNS: &str = "id, name, context_dir, context_notes";

fn topics_with(conn: &Connection) -> Result<Vec<MeetingTopic>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {TOPIC_COLUMNS} FROM meeting_topics ORDER BY name COLLATE NOCASE"
    ))?;
    let topics = stmt
        .query_map([], map_topic)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(topics)
}

fn topic_with(conn: &Connection, id: i64) -> Result<Option<MeetingTopic>> {
    Ok(conn
        .query_row(
            &format!("SELECT {TOPIC_COLUMNS} FROM meeting_topics WHERE id = ?1"),
            [id],
            map_topic,
        )
        .optional()?)
}

fn map_topic(row: &rusqlite::Row<'_>) -> rusqlite::Result<MeetingTopic> {
    Ok(MeetingTopic {
        id: row.get("id")?,
        name: row.get("name")?,
        context_dir: row.get("context_dir")?,
        context_notes: row.get("context_notes")?,
    })
}

/// Adds a column a table made by an older version of the fork lacks.
fn add_missing_column(conn: &Connection, table: &str, column: &str, kind: &str) -> Result<()> {
    let exists: bool = conn.query_row(
        &format!("SELECT COUNT(*) > 0 FROM pragma_table_info('{table}') WHERE name = ?1"),
        [column],
        |row| row.get(0),
    )?;
    if !exists {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {kind}"),
            [],
        )?;
    }
    Ok(())
}

fn setting_with(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT value FROM meeting_settings WHERE key = ?1",
            [key],
            |row| row.get(0),
        )
        .optional()?)
}

fn map_meeting(row: &rusqlite::Row<'_>) -> rusqlite::Result<Meeting> {
    Ok(Meeting {
        id: row.get("id")?,
        file_name: row.get("file_name")?,
        history_id: row.get("history_id")?,
        title: row.get("title")?,
        topic_id: row.get("topic_id")?,
        kind: MeetingKind::parse(&row.get::<_, String>("kind")?),
        started_at_ms: row.get("started_at_ms")?,
        duration_ms: row.get("duration_ms")?,
        participants: row.get("participants")?,
        notes: row.get("notes")?,
        transcript: row
            .get::<_, Option<String>>("transcription_text")?
            .unwrap_or_default(),
        summary: row.get("summary")?,
    })
}

fn topic_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(anyhow!("A topic needs a name"));
    }
    Ok(name.to_string())
}

fn duplicate_or(error: rusqlite::Error, name: &str) -> anyhow::Error {
    match error {
        rusqlite::Error::SqliteFailure(e, _)
            if e.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            anyhow!("A topic named \"{name}\" already exists")
        }
        other => other.into(),
    }
}

fn wav_duration_ms(path: &Path) -> Option<i64> {
    match hound::WavReader::open(path) {
        Ok(reader) => {
            let rate = i64::from(reader.spec().sample_rate.max(1));
            Some(i64::from(reader.duration()) * MS_PER_SECOND / rate)
        }
        Err(e) => {
            warn!("Failed to read the length of {}: {e}", path.display());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PREFIX: &str = "handy-meeting-";

    /// A database with History's table, as `HistoryManager` creates it.
    fn records() -> (tempfile::TempDir, MeetingRecords) {
        let dir = tempfile::tempdir().expect("temp dir");
        let db = dir.path().join("history.db");
        Connection::open(&db)
            .expect("open db")
            .execute_batch(
                "CREATE TABLE transcription_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    file_name TEXT NOT NULL,
                    timestamp INTEGER NOT NULL,
                    saved BOOLEAN NOT NULL DEFAULT 0,
                    title TEXT NOT NULL,
                    transcription_text TEXT NOT NULL
                );",
            )
            .expect("create history");
        let records = MeetingRecords::new(db);
        (dir, records)
    }

    fn add_history(records: &MeetingRecords, file_name: &str, text: &str) {
        records
            .connection()
            .unwrap()
            .execute(
                "INSERT INTO transcription_history (file_name, timestamp, title, transcription_text)
                 VALUES (?1, 0, '', ?2)",
                params![file_name, text],
            )
            .unwrap();
    }

    #[test]
    fn earlier_meetings_are_adopted_once_and_keep_their_transcript() {
        let (dir, records) = records();
        add_history(
            &records,
            "handy-meeting-1730740000000.wav",
            "[00:00:01] Du: Hallo",
        );
        add_history(&records, "handy-1730740000.wav", "a dictation");

        records.adopt_existing(dir.path(), PREFIX).unwrap();
        records.adopt_existing(dir.path(), PREFIX).unwrap();

        let meetings = records.list().unwrap();
        assert_eq!(meetings.len(), 1);
        let meeting = &meetings[0];
        assert_eq!(meeting.id, "1730740000000");
        assert_eq!(meeting.started_at_ms, 1_730_740_000_000);
        assert_eq!(meeting.kind, MeetingKind::Online);
        assert_eq!(meeting.transcript, "[00:00:01] Du: Hallo");
        assert!(meeting.history_id.is_some());
    }

    #[test]
    fn a_meeting_keeps_what_it_started_with_and_what_was_changed() {
        let (_dir, records) = records();
        let topic = records.create_topic(" Kunde A ").unwrap();
        assert_eq!(topic.name, "Kunde A");
        let options = MeetingStartOptions {
            kind: MeetingKind::OnSite,
            topic_id: Some(topic.id),
            title: "Kickoff".into(),
            ..Default::default()
        };
        records
            .insert("1", "handy-meeting-1.wav", 1, &options)
            .unwrap();
        records.finish("1", "handy-meeting-1.wav", 90_000).unwrap();

        let meeting = records.get("1").unwrap().unwrap();
        assert_eq!(
            (
                meeting.title.as_str(),
                meeting.topic_id,
                meeting.kind,
                meeting.duration_ms
            ),
            ("Kickoff", Some(topic.id), MeetingKind::OnSite, 90_000)
        );
        assert_eq!(meeting.history_id, None);

        let updated = records
            .update(
                "1",
                &MeetingDetails {
                    title: "Kickoff Projekt X".into(),
                    topic_id: None,
                    kind: MeetingKind::Online,
                    participants: "Anna, Ben".into(),
                    notes: "Folgetermin".into(),
                },
            )
            .unwrap();
        assert_eq!(updated.title, "Kickoff Projekt X");
        assert_eq!(updated.participants, "Anna, Ben");
        assert_eq!(updated.topic_id, None);
    }

    #[test]
    fn topics_are_unique_and_deleting_one_keeps_its_meetings() {
        let (_dir, records) = records();
        let topic = records.create_topic("Intern").unwrap();
        assert!(records.create_topic("intern").is_err());
        assert!(records.create_topic("  ").is_err());
        let options = MeetingStartOptions {
            topic_id: Some(topic.id),
            ..Default::default()
        };
        records
            .insert("2", "handy-meeting-2.wav", 2, &options)
            .unwrap();
        records.remember_start_options(&options).unwrap();

        records.delete_topic(topic.id).unwrap();

        assert!(records.topics().unwrap().is_empty());
        assert_eq!(records.get("2").unwrap().unwrap().topic_id, None);
        assert_eq!(records.last_start_options().unwrap().topic_id, None);
    }

    #[test]
    fn a_table_from_before_summaries_gains_the_column() {
        let (dir, records) = records();
        let old = dir.path().join("old.db");
        let conn = Connection::open(&old).unwrap();
        conn.execute_batch(
            "CREATE TABLE transcription_history (id INTEGER PRIMARY KEY, file_name TEXT NOT NULL,
                 timestamp INTEGER NOT NULL, saved BOOLEAN NOT NULL DEFAULT 0, title TEXT NOT NULL,
                 transcription_text TEXT NOT NULL);
             CREATE TABLE meetings (id TEXT PRIMARY KEY, file_name TEXT NOT NULL UNIQUE,
                 title TEXT NOT NULL DEFAULT '', topic_id INTEGER, kind TEXT NOT NULL DEFAULT 'online',
                 started_at_ms INTEGER NOT NULL, duration_ms INTEGER NOT NULL DEFAULT 0,
                 participants TEXT NOT NULL DEFAULT '', notes TEXT NOT NULL DEFAULT '', export_path TEXT);
             INSERT INTO meetings (id, file_name, started_at_ms) VALUES ('7', 'handy-meeting-7.wav', 7);",
        )
        .unwrap();
        drop(records);
        let records = MeetingRecords::new(old);

        assert_eq!(records.get("7").unwrap().unwrap().summary, "");
        records
            .set_summary("7", "## Aufgaben\n- [ ] Angebot")
            .unwrap();
        assert_eq!(
            records.get("7").unwrap().unwrap().summary,
            "## Aufgaben\n- [ ] Angebot"
        );
        assert!(records.set_summary("8", "x").is_err());
    }

    #[test]
    fn a_topic_keeps_its_context_through_a_rename() {
        let (dir, records) = records();
        let topic = records.create_topic("Seminar").unwrap();
        assert_eq!(topic.context_dir, None);
        assert_eq!(topic.context_notes, "");

        let set = records
            .set_topic_context(topic.id, Some(dir.path()), "  Prof. Weber leitet  ")
            .unwrap();
        assert_eq!(
            set.context_dir.as_deref(),
            Some(dir.path().to_string_lossy().as_ref())
        );
        assert_eq!(set.context_notes, "Prof. Weber leitet");

        let renamed = records.rename_topic(topic.id, "Seminar KI").unwrap();
        assert_eq!(renamed.context_notes, "Prof. Weber leitet");
        assert_eq!(records.topic(topic.id).unwrap(), Some(renamed));

        let cleared = records.set_topic_context(topic.id, None, "").unwrap();
        assert_eq!(cleared.context_dir, None);
        assert!(records.set_topic_context(99, None, "").is_err());
    }

    #[test]
    fn a_topics_table_from_before_context_gains_the_columns() {
        let (dir, records) = records();
        let old = dir.path().join("old.db");
        Connection::open(&old)
            .unwrap()
            .execute_batch(
                "CREATE TABLE meeting_topics (id INTEGER PRIMARY KEY AUTOINCREMENT,
                     name TEXT NOT NULL UNIQUE COLLATE NOCASE);
                 INSERT INTO meeting_topics (name) VALUES ('Alt');",
            )
            .unwrap();
        drop(records);
        let records = MeetingRecords::new(old);

        let topics = records.topics().unwrap();
        assert_eq!(topics, vec![MeetingTopic::new(1, "Alt".to_string())]);
    }

    #[test]
    fn summaries_are_on_until_turned_off() {
        let (_dir, records) = records();
        assert!(records.auto_summary().unwrap());
        records.set_auto_summary(false).unwrap();
        assert!(!records.auto_summary().unwrap());
        assert_eq!(records.claude_path().unwrap(), None);
        records
            .set_claude_path(Some(Path::new("/usr/local/bin/claude")))
            .unwrap();
        assert_eq!(
            records.claude_path().unwrap(),
            Some(PathBuf::from("/usr/local/bin/claude"))
        );
    }

    #[test]
    fn summaries_use_sonnet_until_another_model_is_chosen() {
        let (_dir, records) = records();
        assert_eq!(records.summary_model().unwrap(), SummaryModel::Sonnet);
        for model in [
            SummaryModel::Haiku,
            SummaryModel::Opus,
            SummaryModel::Sonnet,
        ] {
            records.set_summary_model(model).unwrap();
            assert_eq!(records.summary_model().unwrap(), model);
        }
        assert_eq!(SummaryModel::parse("from_the_future"), SummaryModel::Sonnet);
    }

    #[test]
    fn detection_and_auto_stop_are_on_until_turned_off() {
        let (_dir, records) = records();
        assert!(records.detect_meetings().unwrap());
        assert!(records.auto_stop_meetings().unwrap());
        records.set_detect_meetings(false).unwrap();
        records.set_auto_stop_meetings(false).unwrap();
        assert!(!records.detect_meetings().unwrap());
        assert!(!records.auto_stop_meetings().unwrap());
    }

    #[test]
    fn calendars_are_off_until_connected_and_can_be_hidden() {
        let (_dir, records) = records();
        assert!(!records.calendar_enabled().unwrap());
        records.set_calendar_enabled(true).unwrap();
        assert!(records.calendar_enabled().unwrap());
        assert!(records.hidden_calendars().unwrap().is_empty());
        records.set_calendar_shown("shifts", false).unwrap();
        records.set_calendar_shown("holidays", false).unwrap();
        records.set_calendar_shown("holidays", true).unwrap();
        assert_eq!(
            records.hidden_calendars().unwrap(),
            ["shifts".to_string()].into()
        );
    }

    #[test]
    fn participants_given_at_the_start_are_kept() {
        let (_dir, records) = records();
        let options = MeetingStartOptions {
            title: "Kickoff".into(),
            participants: " Anna, Ben ".into(),
            ..Default::default()
        };
        records
            .insert("3", "handy-meeting-3.wav", 3, &options)
            .unwrap();
        assert_eq!(records.get("3").unwrap().unwrap().participants, "Anna, Ben");
    }

    #[test]
    fn the_export_folder_can_be_set_and_cleared() {
        let (_dir, records) = records();
        assert_eq!(records.export_dir().unwrap(), None);
        records
            .set_export_dir(Some(Path::new("/vault/Meetings")))
            .unwrap();
        assert_eq!(
            records.export_dir().unwrap(),
            Some(PathBuf::from("/vault/Meetings"))
        );
        records.set_export_dir(None).unwrap();
        assert_eq!(records.export_dir().unwrap(), None);
    }
}
