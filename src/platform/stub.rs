//! Non-Android fallback platform (used only when compiling for desktop/dev).

use std::path::PathBuf;
use std::sync::OnceLock;

fn dir() -> &'static PathBuf {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::var("RNOTES_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir().join("rustynotes-dev"));
        let _ = std::fs::create_dir_all(&d);
        d
    })
}

pub fn data_dir() -> PathBuf {
    dir().clone()
}
pub fn media_base_url() -> Option<String> {
    None
}
pub fn set_media_base_url(_url: String) {}
pub fn schedule_backup_alarm(_next_ms: Option<i64>) {}
pub fn set_note_alarms(_alarms_json: &str) {}
pub fn pick_document(_request_id: i64, _mime: &str, _multiple: bool) {}
pub fn save_document(_request_id: i64, _display_name: &str, _mime: &str, _tmp_path: &str) {}
pub fn share_text(_text: &str, _title: &str) {}
pub fn open_url(_url: &str) {}
pub fn request_biometric(_request_id: i64, _title: &str) {}
pub fn keystore_wrap(_b64: &str) -> Option<String> {
    None
}
pub fn keystore_unwrap(_b64: &str) -> Option<String> {
    None
}
pub fn video_thumbnail(_src_path: &str, _out_path: &str) -> bool {
    false
}
pub fn toast(_msg: &str) {}
pub fn request_notification_permission() {}
pub fn notifications_enabled() -> bool {
    false
}
pub fn set_at_root(_at_root: bool) {}
