//! The Mac's calendars (EventKit), read-only: upcoming events for the
//! Meeting page, and the event under way when a recording starts, for its
//! title and participants. Everything stays on the Mac. Elsewhere there are
//! no calendars.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;

/// A recording this long before an event starts already belongs to it.
pub const EARLY_START_MS: i64 = 10 * 60 * 1000;

/// Whether Handy may read the calendars.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CalendarAccess {
    /// Never asked.
    NotDetermined,
    /// Refused, or restricted by the Mac's management.
    Denied,
    Granted,
    /// No calendars on this system.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CalendarInfo {
    pub id: String,
    pub title: String,
    /// The account it belongs to, such as iCloud or a Google address.
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub all_day: bool,
    pub calendar_id: String,
    pub calendar_title: String,
    /// Everyone invited except the user.
    pub attendees: Vec<String>,
}

/// The events worth listing as upcoming: timed, not over yet, from shown
/// calendars, soonest first.
pub fn upcoming(
    events: Vec<CalendarEvent>,
    now_ms: i64,
    hidden: &HashSet<String>,
    limit: usize,
) -> Vec<CalendarEvent> {
    let mut upcoming: Vec<CalendarEvent> = events
        .into_iter()
        .filter(|e| !e.all_day && e.end_ms > now_ms && !hidden.contains(&e.calendar_id))
        .collect();
    upcoming.sort_by_key(|e| e.start_ms);
    upcoming.truncate(limit);
    upcoming
}

/// The event a recording starting at `now_ms` belongs to: one under way,
/// or about to start. Of several, the one that began last.
pub fn current_event<'a>(
    events: &'a [CalendarEvent],
    now_ms: i64,
    hidden: &HashSet<String>,
) -> Option<&'a CalendarEvent> {
    events
        .iter()
        .filter(|e| {
            !e.all_day
                && !hidden.contains(&e.calendar_id)
                && e.start_ms - EARLY_START_MS <= now_ms
                && now_ms < e.end_ms
        })
        .max_by_key(|e| e.start_ms)
}

#[cfg(target_os = "macos")]
pub use macos::{access, calendars, events, request_access};

#[cfg(not(target_os = "macos"))]
pub fn access() -> CalendarAccess {
    CalendarAccess::Unsupported
}

#[cfg(not(target_os = "macos"))]
pub fn request_access() -> anyhow::Result<bool> {
    Ok(false)
}

#[cfg(not(target_os = "macos"))]
pub fn calendars() -> Vec<CalendarInfo> {
    Vec::new()
}

#[cfg(not(target_os = "macos"))]
pub fn events(_from_ms: i64, _to_ms: i64) -> Vec<CalendarEvent> {
    Vec::new()
}

#[cfg(target_os = "macos")]
mod macos {
    use anyhow::{anyhow, Result};
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::runtime::Bool;
    use objc2_event_kit::{
        EKAuthorizationStatus, EKCalendar, EKEntityType, EKEvent, EKEventStore, EKParticipant,
    };
    use objc2_foundation::{NSDate, NSError};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::{CalendarAccess, CalendarEvent, CalendarInfo};

    /// How long the permission question may stay unanswered.
    const ASK_TIMEOUT: Duration = Duration::from_secs(5 * 60);
    const MS_PER_SECOND: f64 = 1000.0;

    pub fn access() -> CalendarAccess {
        // SAFETY: a class method without arguments beyond the entity type.
        let status = unsafe { EKEventStore::authorizationStatusForEntityType(EKEntityType::Event) };
        match status {
            EKAuthorizationStatus::NotDetermined => CalendarAccess::NotDetermined,
            EKAuthorizationStatus::FullAccess => CalendarAccess::Granted,
            // Write-only can't read events, which is all Handy does.
            _ => CalendarAccess::Denied,
        }
    }

    /// Asks the user for access, if macOS still asks; whether Handy has it.
    pub fn request_access() -> Result<bool> {
        if access() != CalendarAccess::NotDetermined {
            return Ok(access() == CalendarAccess::Granted);
        }
        let (tx, rx) = mpsc::channel();
        let block = RcBlock::new(move |granted: Bool, _error: *mut NSError| {
            let _ = tx.send(granted.as_bool());
        });
        // SAFETY: the store lives until the answer comes, and the block is
        // copied by EventKit.
        unsafe {
            let store = EKEventStore::new();
            store.requestFullAccessToEventsWithCompletion(RcBlock::as_ptr(&block));
            let answer = rx.recv_timeout(ASK_TIMEOUT);
            drop(store);
            answer.map_err(|_| anyhow!("The calendar permission question went unanswered"))
        }
    }

    pub fn calendars() -> Vec<CalendarInfo> {
        if access() != CalendarAccess::Granted {
            return Vec::new();
        }
        // SAFETY: plain reads of a store Handy may read.
        unsafe {
            let store = EKEventStore::new();
            store
                .calendarsForEntityType(EKEntityType::Event)
                .iter()
                .map(|calendar| CalendarInfo {
                    id: calendar.calendarIdentifier().to_string(),
                    title: calendar.title().to_string(),
                    source: calendar
                        .source()
                        .map(|source| source.title().to_string())
                        .unwrap_or_default(),
                })
                .collect()
        }
    }

    fn date(ms: i64) -> Retained<NSDate> {
        NSDate::dateWithTimeIntervalSince1970(ms as f64 / MS_PER_SECOND)
    }

    fn millis(date: &NSDate) -> i64 {
        (date.timeIntervalSince1970() * MS_PER_SECOND) as i64
    }

    fn attendee_names(event: &EKEvent) -> Vec<String> {
        // SAFETY: plain reads of an event from the store.
        unsafe {
            event
                .attendees()
                .map(|attendees| {
                    attendees
                        .iter()
                        .filter(|p: &Retained<EKParticipant>| !p.isCurrentUser())
                        .filter_map(|p| p.name().map(|n| n.to_string()))
                        .filter(|n| !n.trim().is_empty())
                        .collect()
                })
                .unwrap_or_default()
        }
    }

    fn calendar_of(event: &EKEvent) -> (String, String) {
        // SAFETY: plain reads of an event from the store.
        unsafe {
            event
                .calendar()
                .map(|c: Retained<EKCalendar>| {
                    (c.calendarIdentifier().to_string(), c.title().to_string())
                })
                .unwrap_or_default()
        }
    }

    /// Events overlapping `from_ms`..`to_ms` in every calendar.
    pub fn events(from_ms: i64, to_ms: i64) -> Vec<CalendarEvent> {
        if access() != CalendarAccess::Granted {
            return Vec::new();
        }
        // SAFETY: plain reads of a store Handy may read.
        unsafe {
            let store = EKEventStore::new();
            let predicate = store.predicateForEventsWithStartDate_endDate_calendars(
                &date(from_ms),
                &date(to_ms),
                None,
            );
            store
                .eventsMatchingPredicate(&predicate)
                .iter()
                .map(|event| {
                    let (calendar_id, calendar_title) = calendar_of(&event);
                    CalendarEvent {
                        id: event
                            .eventIdentifier()
                            .map(|id| id.to_string())
                            .unwrap_or_default(),
                        title: event.title().to_string(),
                        start_ms: millis(&event.startDate()),
                        end_ms: millis(&event.endDate()),
                        all_day: event.isAllDay(),
                        calendar_id,
                        calendar_title,
                        attendees: attendee_names(&event),
                    }
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60 * 1000;

    fn event(id: &str, start_min: i64, end_min: i64) -> CalendarEvent {
        CalendarEvent {
            id: id.into(),
            title: id.into(),
            start_ms: start_min * MIN,
            end_ms: end_min * MIN,
            all_day: false,
            calendar_id: "work".into(),
            calendar_title: "Work".into(),
            attendees: Vec::new(),
        }
    }

    #[test]
    fn upcoming_skips_the_past_all_day_and_hidden_calendars() {
        let mut holiday = event("holiday", 0, 1_440);
        holiday.all_day = true;
        let mut shift = event("shift", 200, 300);
        shift.calendar_id = "shifts".into();
        let events = vec![
            event("later", 300, 360),
            event("over", 10, 60),
            holiday,
            event("now", 90, 150),
            shift,
        ];
        let hidden: HashSet<String> = ["shifts".to_string()].into();
        let ids: Vec<String> = upcoming(events, 120 * MIN, &hidden, 5)
            .into_iter()
            .map(|e| e.id)
            .collect();
        assert_eq!(ids, ["now", "later"]);
    }

    #[test]
    fn a_recording_belongs_to_the_event_under_way_or_about_to_start() {
        let events = vec![event("lecture", 60, 180), event("call", 120, 150)];
        let none = HashSet::new();
        let at = |minute: i64| current_event(&events, minute * MIN, &none).map(|e| e.id.as_str());
        assert_eq!(at(30), None);
        assert_eq!(at(55), Some("lecture"));
        // Of two under way, the one that began last.
        assert_eq!(at(115), Some("call"));
        assert_eq!(at(140), Some("call"));
        assert_eq!(at(160), Some("lecture"));
        assert_eq!(at(180), None);
        let hidden: HashSet<String> = ["work".to_string()].into();
        assert_eq!(current_event(&events, 140 * MIN, &hidden), None);
    }
}
