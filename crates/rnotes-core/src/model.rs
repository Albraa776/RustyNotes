//! Core data model: notes, media, alarms, templates.

use serde::{Deserialize, Serialize};

/// Current epoch time in milliseconds.
pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// Generate a new random identifier (UUID v4).
pub fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The 12 Google-Keep-inspired card colors plus the default one.
///
/// Colors are stored as stable string keys; each theme maps them to actual
/// palette values in CSS.
pub const NOTE_COLORS: [&str; 13] = [
    "default", "red", "orange", "yellow", "green", "teal", "blue", "darkblue", "purple", "pink",
    "brown", "gray", "mint",
];

/// Returns `true` when `color` is a known color key.
pub fn is_valid_color(color: &str) -> bool {
    NOTE_COLORS.contains(&color)
}

/// Whether an attached media file is an image or a video.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Video,
}

/// Metadata describing an attached media file. The original bytes are stored
/// untouched (byte-for-byte) in the media pool keyed by `hash`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct MediaRef {
    /// BLAKE3 hex digest of the original file bytes.
    pub hash: String,
    /// Lower-case file extension without the dot (e.g. `jpg`, `mp4`).
    pub ext: String,
    /// Image or video.
    pub kind: MediaKind,
    /// Original file name as shown to the user.
    #[serde(default)]
    pub name: String,
    /// Original size in bytes.
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    /// Duration in milliseconds for videos.
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// When the media was attached (epoch ms).
    #[serde(default)]
    pub added_at: i64,
}

impl MediaRef {
    /// File name inside the media pool: `<hash>.<ext>`.
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.hash, self.ext)
    }
}

/// A single note.
///
/// The note body is Markdown source text — it is the single source of truth
/// for the note content. `title` is an optional explicit title; when empty the
/// title is derived from the first line of the body.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub archived: bool,
    /// Epoch ms when the note was moved to trash (`None` = not trashed).
    #[serde(default)]
    pub trashed_at: Option<i64>,
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    #[serde(default)]
    pub attachments: Vec<MediaRef>,
    /// Media hash used as the card cover in gallery view.
    #[serde(default)]
    pub cover: Option<String>,
    /// Manual sort position (higher = earlier in the list).
    #[serde(default)]
    pub position: f64,
    pub created_at: i64,
    pub updated_at: i64,
    /// Vault notes only live in the encrypted vault payload.
    #[serde(default)]
    pub vault: bool,
}

fn default_color() -> String {
    "default".to_string()
}

impl Note {
    /// Create a new empty note with the given metadata.
    pub fn new(now: i64, position: f64) -> Self {
        Self {
            id: new_id(),
            title: String::new(),
            body: String::new(),
            color: default_color(),
            labels: Vec::new(),
            pinned: false,
            archived: false,
            trashed_at: None,
            alarms: Vec::new(),
            attachments: Vec::new(),
            cover: None,
            position,
            created_at: now,
            updated_at: now,
            vault: false,
        }
    }

    /// The title shown on cards: explicit title, otherwise derived from body.
    pub fn display_title(&self) -> String {
        let explicit = self.title.trim();
        if !explicit.is_empty() {
            return explicit.to_string();
        }
        crate::markup::derive_title(&self.body)
    }

    /// Whether the note is currently in the trash.
    pub fn is_trashed(&self) -> bool {
        self.trashed_at.is_some()
    }

    /// Whether there is at least one enabled alarm.
    pub fn has_active_alarm(&self) -> bool {
        self.alarms.iter().any(|a| a.enabled)
    }
}

/// How an alarm repeats.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RepeatRule {
    /// Fires once at the anchor time.
    Once,
    /// Fires every `every` units (minutes, hours, days, weeks, months, years).
    Interval { unit: RepeatUnit, every: u32 },
    /// Fires on the given week days (`0` = Monday … `6` = Sunday) at the anchor's time of day.
    Weekly { days: Vec<u8> },
    /// Fires on the given days of month (`1..=31`; clamped to the month's last day).
    Monthly { days: Vec<u8> },
    /// Fires on the last day of every month.
    LastDayOfMonth,
    /// Fires once a year on `month`/`day` (1-based) at the anchor's time of day.
    Yearly { month: u8, day: u8 },
}

/// Unit used by [`RepeatRule::Interval`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RepeatUnit {
    Minute,
    Hour,
    Day,
    Week,
    Month,
    Year,
}

/// The sound played when an alarm fires.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AlarmSound {
    /// System default notification sound.
    #[default]
    Default,
    /// No sound (vibration only / silent).
    Silent,
    /// A ringtone/notification sound provided by the device.
    Device { uri: String, name: String },
    /// A user-imported audio file stored by RustyNotes (`hash.ext`).
    Custom { hash: String, name: String },
}

/// Vibration pattern used by an alarm.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum VibrationPattern {
    #[default]
    Default,
    Light,
    Strong,
    Pulse,
    Heartbeat,
    Knock,
    Silent,
}

/// A per-note alarm / reminder.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    pub id: String,
    pub note_id: String,
    /// Whether the alarm is active.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// First trigger time (epoch ms). For repeating rules this defines the
    /// series start (its local time-of-day is used for all occurrences).
    pub anchor: i64,
    pub repeat: RepeatRule,
    #[serde(default)]
    pub sound: AlarmSound,
    #[serde(default)]
    pub vibration: VibrationPattern,
    /// Snooze duration offered in the notification (minutes).
    #[serde(default = "default_snooze")]
    pub snooze_minutes: u32,
    /// Optional early heads-up before the main alarm (minutes).
    #[serde(default)]
    pub pre_alert_minutes: Option<u32>,
    /// Keep ringing loudly until the user explicitly stops it.
    #[serde(default)]
    pub ring_until_stopped: bool,
    /// Re-alert every N minutes until the user acknowledges (done) the alarm.
    #[serde(default)]
    pub realert_every_minutes: Option<u32>,
    /// Stop repeating when every checklist item of the note is checked.
    #[serde(default)]
    pub stop_on_checklist_done: bool,
    /// Optional short caption shown in the notification (e.g. "اتصل بأحمد").
    #[serde(default)]
    pub label: String,
}

fn default_true() -> bool {
    true
}

fn default_snooze() -> u32 {
    10
}

impl Alarm {
    /// Create a simple one-shot alarm.
    pub fn once(note_id: impl Into<String>, anchor: i64) -> Self {
        Self {
            id: new_id(),
            note_id: note_id.into(),
            enabled: true,
            anchor,
            repeat: RepeatRule::Once,
            sound: AlarmSound::Default,
            vibration: VibrationPattern::Default,
            snooze_minutes: 10,
            pre_alert_minutes: None,
            ring_until_stopped: false,
            realert_every_minutes: None,
            stop_on_checklist_done: false,
            label: String::new(),
        }
    }
}

/// A note template (built-in or user-defined).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Template {
    pub id: String,
    pub name: String,
    /// Emoji or short symbol shown as the template icon.
    #[serde(default)]
    pub icon: String,
    /// Pre-filled body (Markdown).
    #[serde(default)]
    pub body: String,
    /// Pre-filled title.
    #[serde(default)]
    pub title: String,
    /// Pre-filled labels.
    #[serde(default)]
    pub labels: Vec<String>,
    /// Pre-filled color key.
    #[serde(default = "default_color")]
    pub color: String,
    /// Built-in templates cannot be deleted (they can be duplicated).
    #[serde(default)]
    pub builtin: bool,
    /// Sort order among templates.
    #[serde(default)]
    pub position: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A checklist item parsed from a Markdown body.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct ChecklistItem {
    /// 0-based index among all task items in the note.
    pub index: usize,
    /// 1-based line number in the Markdown source.
    pub line: usize,
    pub checked: bool,
    /// Item text without the checkbox marker.
    pub text: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_valid() {
        for c in NOTE_COLORS {
            assert!(is_valid_color(c));
        }
        assert!(!is_valid_color("not-a-color"));
    }

    #[test]
    fn note_title_prefers_explicit() {
        let mut n = Note::new(0, 0.0);
        n.body = "# عنوان من النص\nسطر".into();
        assert_eq!(n.display_title(), "عنوان من النص");
        n.title = "عنوان صريح".into();
        assert_eq!(n.display_title(), "عنوان صريح");
    }

    #[test]
    fn media_file_name() {
        let m = MediaRef {
            hash: "abc".into(),
            ext: "jpg".into(),
            kind: MediaKind::Image,
            name: "x.jpg".into(),
            size: 10,
            width: None,
            height: None,
            duration_ms: None,
            added_at: 0,
        };
        assert_eq!(m.file_name(), "abc.jpg");
    }
}
