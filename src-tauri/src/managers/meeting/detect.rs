//! Noticing a call from which apps use the microphone: Zoom, Teams and
//! friends by name, any other app by recording and playing audio at once.
//! Handy only ever asks; it never starts recording on its own.

use std::time::{Duration, Instant};

/// Handy itself, which records while dictating.
const OWN_BUNDLE: &str = "com.pais.handy";
/// A known meeting app counts once it has held the microphone this long,
/// so a quick mic test doesn't ask.
const KNOWN_DELAY: Duration = Duration::from_secs(4);
/// Any other app counts after recording and playing audio this long.
const UNKNOWN_DELAY: Duration = Duration::from_secs(10);
/// An unanswered question goes away after this long.
pub const PROMPT_TIMEOUT: Duration = Duration::from_secs(60);
/// A meeting started from a question stops once its app has let go of the
/// microphone this long. Calls drop the microphone briefly when switching
/// devices.
pub const END_GRACE: Duration = Duration::from_secs(20);

/// Meeting apps by the start of the bundle id of the process that records,
/// which for some is a helper (Teams records in
/// `com.microsoft.teams2.modulehost`).
const KNOWN_APPS: &[(&str, &str)] = &[
    ("us.zoom.", "Zoom"),
    ("com.microsoft.teams", "Teams"),
    ("com.cisco.webex", "Webex"),
    ("Cisco-Systems.Spark", "Webex"),
    ("com.tinyspeck.slackmacgap", "Slack"),
    ("com.apple.FaceTime", "FaceTime"),
    ("com.apple.avconferenced", "FaceTime"),
    ("com.hnc.Discord", "Discord"),
    ("net.whatsapp.WhatsApp", "WhatsApp"),
    ("com.skype.", "Skype"),
    // Browsers, for Google Meet and other calls on the web.
    ("com.google.Chrome", "Chrome"),
    ("com.apple.Safari", "Safari"),
    ("com.apple.WebKit", "Safari"),
    ("company.thebrowser.", "Arc"),
    ("com.microsoft.edgemac", "Edge"),
    ("org.mozilla.firefox", "Firefox"),
    ("com.brave.Browser", "Brave"),
    ("com.vivaldi.Vivaldi", "Vivaldi"),
    ("com.operasoftware.Opera", "Opera"),
];

/// A process using a microphone right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicUser {
    /// Its bundle id, or its executable's name without one.
    pub bundle: String,
    /// It is also playing audio.
    pub playing: bool,
}

/// The app a call seems to be in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallApp {
    /// What identifies the call: the known prefix, or the bundle id.
    pub key: String,
    /// What the question calls it.
    pub name: String,
    pub known: bool,
}

/// What to do after an observation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Ask whether to record this call.
    Ask(CallApp),
    /// Take the question back: the call ended, it timed out, or the user
    /// started recording another way.
    Withdraw,
    /// Stop the meeting started from a question: its call ended.
    Stop,
}

/// The call `user` is in, if it looks like one.
pub fn classify(user: &MicUser) -> Option<CallApp> {
    if user.bundle.starts_with(OWN_BUNDLE) {
        return None;
    }
    if let Some((prefix, name)) = KNOWN_APPS
        .iter()
        .find(|(prefix, _)| user.bundle.starts_with(prefix))
    {
        return Some(CallApp {
            key: (*prefix).to_string(),
            name: (*name).to_string(),
            known: true,
        });
    }
    user.playing.then(|| CallApp {
        key: user.bundle.clone(),
        name: display_name(&user.bundle),
        known: false,
    })
}

/// `com.example.CallApp` → `CallApp`.
fn display_name(bundle: &str) -> String {
    bundle
        .rsplit('.')
        .find(|part| !part.is_empty())
        .unwrap_or(bundle)
        .to_string()
}

#[derive(Default)]
pub struct Detector {
    /// The call seen last time and since when.
    candidate: Option<(CallApp, Instant)>,
    /// The question on screen and since when.
    asked: Option<(CallApp, Instant)>,
    /// A call the user answered or ignored; not asked about again until it
    /// ends.
    settled: Option<String>,
    /// The call a meeting was started for, and when it last held the
    /// microphone.
    recording_for: Option<(String, Instant)>,
}

impl Detector {
    /// Looks at who uses the microphone at `now`, while a meeting is
    /// `recording` or not.
    pub fn observe(&mut self, now: Instant, users: &[MicUser], recording: bool) -> Vec<Action> {
        let calls: Vec<CallApp> = users.iter().filter_map(classify).collect();
        // A known app wins over a guess.
        let call = calls
            .iter()
            .find(|c| c.known)
            .or_else(|| calls.first())
            .cloned();
        let mut actions = Vec::new();

        if recording {
            if self.asked.take().is_some() {
                actions.push(Action::Withdraw);
            }
            self.candidate = None;
            if let Some((key, last_seen)) = self.recording_for.as_mut() {
                if calls.iter().any(|c| &c.key == key) {
                    *last_seen = now;
                } else if now.duration_since(*last_seen) >= END_GRACE {
                    self.recording_for = None;
                    actions.push(Action::Stop);
                }
            }
            return actions;
        }
        // Stopped by hand, or after its call ended.
        self.recording_for = None;

        let Some(call) = call else {
            self.candidate = None;
            self.settled = None;
            if self.asked.take().is_some() {
                actions.push(Action::Withdraw);
            }
            return actions;
        };
        if self.settled.as_deref() == Some(call.key.as_str()) {
            return actions;
        }
        if let Some((asked, at)) = &self.asked {
            if asked.key == call.key {
                if now.duration_since(*at) >= PROMPT_TIMEOUT {
                    self.settled = Some(call.key.clone());
                    self.asked = None;
                    actions.push(Action::Withdraw);
                }
                return actions;
            }
            // Another call now: its own question replaces this one.
            self.asked = None;
            actions.push(Action::Withdraw);
        }
        let since = match &self.candidate {
            Some((seen, since)) if seen.key == call.key => *since,
            _ => {
                self.candidate = Some((call.clone(), now));
                now
            }
        };
        let delay = if call.known {
            KNOWN_DELAY
        } else {
            UNKNOWN_DELAY
        };
        if now.duration_since(since) >= delay {
            self.asked = Some((call.clone(), now));
            actions.push(Action::Ask(call));
        }
        actions
    }

    /// The user chose to record the call asked about: stop when it ends.
    pub fn accepted(&mut self, now: Instant) {
        if let Some((call, _)) = self.asked.take() {
            self.settled = Some(call.key.clone());
            self.recording_for = Some((call.key, now));
        }
    }

    /// The user ignored the call asked about.
    pub fn ignored(&mut self) {
        if let Some((call, _)) = self.asked.take() {
            self.settled = Some(call.key);
        }
    }

    /// Detection was turned off: forget everything.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(bundle: &str, playing: bool) -> MicUser {
        MicUser {
            bundle: bundle.into(),
            playing,
        }
    }

    const TEAMS: &str = "com.microsoft.teams2.modulehost";

    fn seconds(start: Instant, s: u64) -> Instant {
        start + Duration::from_secs(s)
    }

    #[test]
    fn apps_are_told_apart() {
        assert_eq!(classify(&user("com.pais.handy", false)), None);
        let teams = classify(&user(TEAMS, true)).unwrap();
        assert_eq!((teams.name.as_str(), teams.known), ("Teams", true));
        assert_eq!(classify(&user("us.zoom.xos", false)).unwrap().name, "Zoom");
        // An unknown app only counts while it plays audio too.
        assert_eq!(classify(&user("com.example.Dictaphone", false)), None);
        let guess = classify(&user("com.example.CallApp", true)).unwrap();
        assert_eq!((guess.name.as_str(), guess.known), ("CallApp", false));
    }

    #[test]
    fn a_call_is_asked_about_once_it_lasts() {
        let start = Instant::now();
        let mut detector = Detector::default();
        let teams = [user(TEAMS, true)];
        assert!(detector.observe(start, &teams, false).is_empty());
        assert!(detector
            .observe(seconds(start, 2), &teams, false)
            .is_empty());
        let actions = detector.observe(seconds(start, 4), &teams, false);
        assert!(matches!(&actions[..], [Action::Ask(c)] if c.name == "Teams"));
        // Asked once, not again every poll.
        assert!(detector
            .observe(seconds(start, 6), &teams, false)
            .is_empty());
    }

    #[test]
    fn dictating_alone_never_asks() {
        let start = Instant::now();
        let mut detector = Detector::default();
        let handy = [user("com.pais.handy", false)];
        for s in 0..30 {
            assert!(detector
                .observe(seconds(start, s), &handy, false)
                .is_empty());
        }
    }

    #[test]
    fn an_unknown_app_needs_longer() {
        let start = Instant::now();
        let mut detector = Detector::default();
        let call = [user("com.example.CallApp", true)];
        assert!(detector.observe(start, &call, false).is_empty());
        assert!(detector.observe(seconds(start, 8), &call, false).is_empty());
        assert!(matches!(
            &detector.observe(seconds(start, 10), &call, false)[..],
            [Action::Ask(_)]
        ));
    }

    #[test]
    fn the_question_goes_when_the_call_ends_or_times_out() {
        let start = Instant::now();
        let mut detector = Detector::default();
        let teams = [user(TEAMS, true)];
        detector.observe(start, &teams, false);
        detector.observe(seconds(start, 4), &teams, false);
        assert_eq!(
            detector.observe(seconds(start, 5), &[], false),
            vec![Action::Withdraw]
        );

        // A new call asks again, and an unanswered question times out.
        detector.observe(seconds(start, 10), &teams, false);
        detector.observe(seconds(start, 14), &teams, false);
        assert_eq!(
            detector.observe(seconds(start, 14 + 60), &teams, false),
            vec![Action::Withdraw]
        );
        assert!(detector
            .observe(seconds(start, 80), &teams, false)
            .is_empty());
    }

    #[test]
    fn an_ignored_call_is_not_asked_about_again() {
        let start = Instant::now();
        let mut detector = Detector::default();
        let teams = [user(TEAMS, true)];
        detector.observe(start, &teams, false);
        detector.observe(seconds(start, 4), &teams, false);
        detector.ignored();
        for s in 5..120 {
            assert!(detector
                .observe(seconds(start, s), &teams, false)
                .is_empty());
        }
        // Once it ends, the next call is asked about.
        detector.observe(seconds(start, 120), &[], false);
        detector.observe(seconds(start, 130), &teams, false);
        assert!(matches!(
            &detector.observe(seconds(start, 134), &teams, false)[..],
            [Action::Ask(_)]
        ));
    }

    #[test]
    fn a_meeting_started_from_the_question_stops_after_its_call() {
        let start = Instant::now();
        let mut detector = Detector::default();
        let teams = [user(TEAMS, true)];
        let handy_and_teams = [user("com.pais.handy", false), user(TEAMS, true)];
        detector.observe(start, &teams, false);
        detector.observe(seconds(start, 4), &teams, false);
        detector.accepted(seconds(start, 5));
        assert!(detector
            .observe(seconds(start, 60), &handy_and_teams, true)
            .is_empty());
        // A short drop is not the end.
        assert!(detector.observe(seconds(start, 70), &[], true).is_empty());
        assert!(detector
            .observe(seconds(start, 75), &teams, true)
            .is_empty());
        assert!(detector.observe(seconds(start, 90), &[], true).is_empty());
        assert_eq!(
            detector.observe(seconds(start, 95), &[], true),
            vec![Action::Stop]
        );
    }

    #[test]
    fn a_meeting_started_by_hand_is_never_stopped() {
        let start = Instant::now();
        let mut detector = Detector::default();
        let teams = [user(TEAMS, true)];
        detector.observe(start, &teams, false);
        // Recording by hand takes the question back.
        assert_eq!(detector.observe(seconds(start, 2), &teams, true), vec![]);
        detector.observe(seconds(start, 3), &teams, false);
        detector.observe(seconds(start, 7), &teams, false);
        assert_eq!(
            detector.observe(seconds(start, 8), &teams, true),
            vec![Action::Withdraw]
        );
        for s in 9..200 {
            assert!(detector.observe(seconds(start, s), &[], true).is_empty());
        }
    }
}
