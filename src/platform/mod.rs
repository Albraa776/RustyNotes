//! Platform bridge.
//!
//! On Android, RustyNotes runs natively and talks to a small Kotlin bridge in
//! `MainActivity` (alarms, notifications, file pickers, biometrics, keystore).
//! All core logic stays in Rust; everything here is a thin OS adapter.

#[cfg(target_os = "android")]
mod android;
#[cfg(not(target_os = "android"))]
mod stub;

#[cfg(target_os = "android")]
use android as imp;
#[cfg(not(target_os = "android"))]
use stub as imp;

use std::path::PathBuf;

/// A file-picker / save-document result delivered asynchronously by the OS.
#[derive(Clone, Debug)]
pub enum FileEvent {
    /// The user picked one or more files. Files have been copied into the
    /// app's private `bridge_in/` directory.
    Picked {
        request_id: i64,
        ok: bool,
        paths: Vec<String>,
        names: Vec<String>,
    },
    /// A save-document request finished.
    Saved {
        request_id: i64,
        ok: bool,
        path: Option<String>,
    },
}

/// Actions coming from Android intents or notification buttons.
#[derive(Clone, Debug)]
pub enum IntentAction {
    /// Open a note by id (from a notification tap).
    OpenNote(String),
    /// Create a new note from shared text / link.
    NewNoteFromShare { text: String },
    /// Files received through share / "open with" (already copied to `bridge_in/`).
    IncomingFiles {
        paths: Vec<String>,
        names: Vec<String>,
    },
    /// Open the app on a specific screen (`backups`, `vault`, …).
    OpenScreen(String),
    /// Hardware / gesture back was pressed (only delivered when not at root).
    BackPressed,
}

/// Permission request results.
#[derive(Clone, Debug)]
pub enum PermissionEvent {
    Notifications { granted: bool },
}

/// App-private data directory (`filesDir` on Android).
pub fn data_dir() -> PathBuf {
    imp::data_dir()
}

/// Whether we are running on Android (real device APIs available).
pub fn is_android() -> bool {
    cfg!(target_os = "android")
}

/// Base URL of the local media server (`http://127.0.0.1:PORT`), if running.
pub fn media_base_url() -> Option<String> {
    imp::media_base_url()
}

/// Publish the local media server URL (called once at startup).
pub fn set_media_base_url(url: String) {
    imp::set_media_base_url(url)
}

/// Schedule (or cancel, with `None`) the silent backup alarm.
pub fn schedule_backup_alarm(next_ms: Option<i64>) {
    imp::schedule_backup_alarm(next_ms)
}

/// Replace the full list of note alarms known to the OS scheduler.
/// `alarms_json` is a JSON array of `{id, trigger_ms, vault}`.
pub fn set_note_alarms(alarms_json: &str) {
    imp::set_note_alarms(alarms_json)
}

/// Ask the OS to open a document picker. Results arrive via [`take_file_events`].
pub fn pick_document(request_id: i64, mime: &str, multiple: bool) {
    imp::pick_document(request_id, mime, multiple)
}

/// Ask the OS to create a document from a local temp file.
pub fn save_document(request_id: i64, display_name: &str, mime: &str, tmp_path: &str) {
    imp::save_document(request_id, display_name, mime, tmp_path)
}

/// Share plain text through the Android share sheet.
pub fn share_text(text: &str, title: &str) {
    imp::share_text(text, title)
}

/// Open a URL in the system browser.
pub fn open_url(url: &str) {
    imp::open_url(url)
}

/// Show a biometric prompt (fingerprint / face / device lock). Result arrives
/// via [`take_biometric_results`] as `(request_id, success)`.
pub fn request_biometric(request_id: i64, title: &str) {
    imp::request_biometric(request_id, title)
}

/// Wrap bytes with an Android-Keystore-protected key (base64 in / base64 out).
pub fn keystore_wrap(b64: &str) -> Option<String> {
    imp::keystore_wrap(b64)
}

/// Unwrap bytes previously wrapped by [`keystore_wrap`].
pub fn keystore_unwrap(b64: &str) -> Option<String> {
    imp::keystore_unwrap(b64)
}

/// Generate a JPEG thumbnail for a video file (via MediaMetadataRetriever).
pub fn video_thumbnail(src_path: &str, out_path: &str) -> bool {
    imp::video_thumbnail(src_path, out_path)
}

/// Show a short native toast (used for non-blocking feedback).
pub fn toast(msg: &str) {
    imp::toast(msg)
}

/// Ask for the Android 13+ notification permission.
pub fn request_notification_permission() {
    imp::request_notification_permission()
}

/// Whether notifications are currently allowed.
pub fn notifications_enabled() -> bool {
    imp::notifications_enabled()
}

/// Tell the native side whether the UI is currently at its root (Home with no
/// overlays). When true, the hardware back button exits the app; otherwise
/// back is routed to the UI as an [`IntentAction::BackPressed`] event.
pub fn set_at_root(at_root: bool) {
    imp::set_at_root(at_root)
}

// ----------------------------------------------------------------------
// Event queues (filled by JNI callbacks, drained by the UI)
// ----------------------------------------------------------------------

fn file_events() -> &'static std::sync::Mutex<Vec<FileEvent>> {
    static Q: std::sync::OnceLock<std::sync::Mutex<Vec<FileEvent>>> = std::sync::OnceLock::new();
    Q.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

/// Called from JNI callbacks (or stubs) to enqueue a file event.
pub fn push_file_event(ev: FileEvent) {
    if let Ok(mut q) = file_events().lock() {
        q.push(ev);
    }
}

/// Drain pending file events.
pub fn take_file_events() -> Vec<FileEvent> {
    match file_events().lock() {
        Ok(mut q) => std::mem::take(&mut *q),
        Err(_) => Vec::new(),
    }
}

fn biometric_results() -> &'static std::sync::Mutex<Vec<(i64, bool)>> {
    static Q: std::sync::OnceLock<std::sync::Mutex<Vec<(i64, bool)>>> = std::sync::OnceLock::new();
    Q.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn push_biometric_result(request_id: i64, ok: bool) {
    if let Ok(mut q) = biometric_results().lock() {
        q.push((request_id, ok));
    }
}

pub fn take_biometric_results() -> Vec<(i64, bool)> {
    match biometric_results().lock() {
        Ok(mut q) => std::mem::take(&mut *q),
        Err(_) => Vec::new(),
    }
}

fn intent_actions() -> &'static std::sync::Mutex<Vec<IntentAction>> {
    static Q: std::sync::OnceLock<std::sync::Mutex<Vec<IntentAction>>> = std::sync::OnceLock::new();
    Q.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn push_intent_action(a: IntentAction) {
    if let Ok(mut q) = intent_actions().lock() {
        q.push(a);
    }
}

pub fn take_intent_actions() -> Vec<IntentAction> {
    match intent_actions().lock() {
        Ok(mut q) => std::mem::take(&mut *q),
        Err(_) => Vec::new(),
    }
}

fn permission_events() -> &'static std::sync::Mutex<Vec<PermissionEvent>> {
    static Q: std::sync::OnceLock<std::sync::Mutex<Vec<PermissionEvent>>> =
        std::sync::OnceLock::new();
    Q.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub fn push_permission_event(ev: PermissionEvent) {
    if let Ok(mut q) = permission_events().lock() {
        q.push(ev);
    }
}

pub fn take_permission_events() -> Vec<PermissionEvent> {
    match permission_events().lock() {
        Ok(mut q) => std::mem::take(&mut *q),
        Err(_) => Vec::new(),
    }
}
