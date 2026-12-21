//! App-level storage helpers: paths, backups on disk, media pool, thumbnails,
//! Keep import, and background alarm entry points called from Kotlin via JNI.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use rnotes_core::alarm::next_trigger;
use rnotes_core::backup::{
    self, blake3_hex, build_snapshot_payload, decode_snapshot, encode_snapshot,
    list_snapshot_files, make_snapshot_id, plan_retention, read_snapshot_file, unique_snapshot_id,
    write_snapshot_file, BundleOptions, DecodedSnapshot, MediaBundleEntry, RetentionEntry,
    SnapshotFileInfo, SnapshotKind, SnapshotPayload,
};
use rnotes_core::keep_import::import_keep_zip_full;
use rnotes_core::model::{new_id, now_ms, Alarm, MediaKind, MediaRef, Note, Template};
use rnotes_core::settings::{AppSettings, BackupFrequency};
use rnotes_core::store::Store;
use rnotes_core::{CoreError, Result};

use crate::platform;

/// Name shown as the device in snapshot headers.
pub const DEVICE_LABEL: &str = "RustyNotes";

// ----------------------------------------------------------------------
// Paths
// ----------------------------------------------------------------------

pub fn data_dir() -> PathBuf {
    platform::data_dir()
}

pub fn db_path() -> PathBuf {
    data_dir().join("rnotes.redb")
}

pub fn backups_dir() -> PathBuf {
    data_dir().join("backups")
}

pub fn media_dir() -> PathBuf {
    data_dir().join("media")
}

pub fn display_dir() -> PathBuf {
    data_dir().join("display")
}

pub fn thumbs_dir() -> PathBuf {
    data_dir().join("thumbs")
}

pub fn sounds_dir() -> PathBuf {
    data_dir().join("sounds")
}

pub fn bridge_in_dir() -> PathBuf {
    data_dir().join("bridge_in")
}

pub fn bridge_out_dir() -> PathBuf {
    data_dir().join("bridge_out")
}

pub fn vault_bio_path() -> PathBuf {
    data_dir().join("vault_bio.bin")
}

/// Open (once) the global store.
pub fn store() -> &'static Store {
    static STORE: OnceLock<Store> = OnceLock::new();
    STORE.get_or_init(|| {
        Store::open(db_path()).unwrap_or_else(|e| {
            panic!("failed to open RustyNotes database: {e}");
        })
    })
}

/// Remove stale files inside `bridge_in/` and `bridge_out/` older than 1 day.
pub fn cleanup_bridge_dirs() {
    let cutoff = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
    for dir in [bridge_in_dir(), bridge_out_dir()] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                if let Ok(meta) = e.metadata() {
                    if let Ok(modified) = meta.modified() {
                        if modified < cutoff {
                            let _ = std::fs::remove_file(e.path());
                        }
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Snapshots
// ----------------------------------------------------------------------

/// Create a snapshot in `backups_dir` from the current store state.
///
/// Handles id generation, encoding, writing, retention pruning and updating
/// `last_auto_at` / `last_manual_at` in settings.
pub fn create_snapshot(kind: SnapshotKind, now: i64) -> Result<SnapshotFileInfo> {
    let store = store();
    let mut settings = store.load_settings()?;
    let notes = store.list_notes()?;
    let vault = store.vault_blob()?;
    let templates = store.list_custom_templates()?;
    let payload = build_snapshot_payload(&notes, vault, settings.backup.include_trashed, templates);

    let dir = backups_dir();
    let base = make_snapshot_id(kind, now);
    let id = unique_snapshot_id(&dir, &base);
    let bytes = encode_snapshot(
        &id,
        kind,
        now,
        rnotes_core::version(),
        DEVICE_LABEL,
        &payload,
        None,
    )?;
    let file_name = format!("{id}.{}", backup::SNAPSHOT_EXT);
    let path = write_snapshot_file(&dir, &file_name, &bytes)?;

    // Update last-run timestamps and apply retention.
    match kind {
        SnapshotKind::Manual => settings.backup.last_manual_at = Some(now),
        SnapshotKind::Daily
        | SnapshotKind::Weekly
        | SnapshotKind::Monthly
        | SnapshotKind::Yearly => settings.backup.last_auto_at = Some(now),
        SnapshotKind::Safety => {}
    }
    store.save_settings(&settings)?;
    apply_retention(&settings)?;
    gc_media();

    let header = backup::peek_header_from_file(&path)?;
    Ok(SnapshotFileInfo {
        path,
        file_name,
        size: bytes.len() as u64,
        header: Some(header),
    })
}

/// Delete local snapshots that exceed the retention limits.
pub fn apply_retention(settings: &AppSettings) -> Result<Vec<String>> {
    let files = list_snapshot_files(&backups_dir())?;
    let entries: Vec<RetentionEntry> = files
        .iter()
        .filter_map(|f| {
            f.header.as_ref().map(|h| RetentionEntry {
                id: h.id.clone(),
                kind: h.kind,
                created_at: h.created_at,
            })
        })
        .collect();
    let to_delete = plan_retention(&entries, &settings.backup);
    if to_delete.is_empty() {
        return Ok(to_delete);
    }
    for f in &files {
        if let Some(h) = &f.header {
            if to_delete.iter().any(|id| id == &h.id) {
                let _ = std::fs::remove_file(&f.path);
            }
        }
    }
    Ok(to_delete)
}

/// Remove cached thumbnails/display copies for media hashes no longer
/// referenced by any retained snapshot or live note. Original files in the
/// media pool are kept if referenced by a snapshot; unreferenced pool files
/// are deleted only when no snapshot references them.
pub fn gc_media() {
    let mut referenced: Vec<String> = Vec::new();
    // Live notes
    if let Ok(notes) = store().list_notes() {
        for n in &notes {
            for m in &n.attachments {
                if !referenced.contains(&m.hash) {
                    referenced.push(m.hash.clone());
                }
            }
        }
    }
    // Snapshots (decode payloads; they are small text files)
    if let Ok(files) = list_snapshot_files(&backups_dir()) {
        for f in files {
            if let Ok(dec) = read_snapshot_file(&f.path) {
                for m in &dec.payload.media {
                    if !referenced.contains(&m.hash) {
                        referenced.push(m.hash.clone());
                    }
                }
            }
        }
    }
    // Remove unreferenced pool files (thumbnails & display copies too).
    for dir in [media_dir(), display_dir(), thumbs_dir()] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let hash = name.split('.').next().unwrap_or("").to_string();
                if !hash.is_empty() && !referenced.contains(&hash) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
}

/// Build a full, portable export bundle (snapshot + referenced media bytes).
pub fn build_full_bundle(
    kind: SnapshotKind,
    exclude_video: bool,
    now: i64,
) -> Result<(String, Vec<u8>)> {
    let store = store();
    let settings = store.load_settings()?;
    let notes = store.list_notes()?;
    let vault = store.vault_blob()?;
    let templates = store.list_custom_templates()?;
    let payload = build_snapshot_payload(&notes, vault, settings.backup.include_trashed, templates);

    // Collect media bytes from the pool.
    let mut entries: Vec<MediaBundleEntry> = Vec::new();
    for m in &payload.media {
        if exclude_video && m.kind == MediaKind::Video {
            continue;
        }
        let p = media_dir().join(m.file_name());
        if let Ok(bytes) = std::fs::read(&p) {
            entries.push(MediaBundleEntry {
                name: m.file_name(),
                data: bytes,
            });
        }
    }
    let base = make_snapshot_id(kind, now);
    let id = format!("{base}_full");
    let bytes = encode_snapshot(
        &id,
        kind,
        now,
        rnotes_core::version(),
        DEVICE_LABEL,
        &payload,
        Some(BundleOptions {
            entries: &entries,
            excludes_video: exclude_video,
        }),
    )?;
    let file_name = format!("RustyNotes_{base}.{}", backup::SNAPSHOT_EXT);
    Ok((file_name, bytes))
}

/// Decode imported `.rnotes` bytes and put any embedded media files into the
/// media pool so the snapshot can be previewed/restored immediately.
pub fn import_snapshot_bytes(bytes: &[u8]) -> Result<DecodedSnapshot> {
    let dec = decode_snapshot(bytes)?;
    for e in &dec.media_files {
        if is_safe_file_name(&e.name) {
            let _ = std::fs::create_dir_all(media_dir());
            let _ = std::fs::write(media_dir().join(&e.name), &e.data);
        }
    }
    Ok(dec)
}

fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// Replace the store content with a decoded snapshot. The caller is expected
/// to have taken a Safety snapshot first.
pub fn restore_snapshot(dec: &DecodedSnapshot) -> Result<()> {
    // Make sure embedded media exists in the pool.
    for e in &dec.media_files {
        if is_safe_file_name(&e.name) {
            let _ = std::fs::create_dir_all(media_dir());
            let dest = media_dir().join(&e.name);
            if !dest.exists() {
                let _ = std::fs::write(dest, &e.data);
            }
        }
    }
    let payload = &dec.payload;
    store().replace_content(&payload.notes, payload.vault.as_ref(), &payload.templates)?;
    reschedule_os_alarms();
    Ok(())
}

/// Restore a single non-vault note from a snapshot as a new live note.
pub fn restore_single_note(dec: &DecodedSnapshot, note_id: &str, now: i64) -> Result<Option<Note>> {
    // Ensure bundle media (if any) is in the pool.
    for e in &dec.media_files {
        if is_safe_file_name(&e.name) {
            let _ = std::fs::create_dir_all(media_dir());
            let _ = std::fs::write(media_dir().join(&e.name), &e.data);
        }
    }
    let Some(src) = dec.payload.notes.iter().find(|n| n.id == note_id) else {
        return Ok(None);
    };
    let mut copy = src.clone();
    copy.id = new_id();
    copy.position = store().next_position()?;
    copy.created_at = now;
    copy.updated_at = now;
    copy.trashed_at = None;
    copy.archived = false;
    copy.vault = false;
    copy.alarms = copy
        .alarms
        .iter()
        .map(|a| {
            let mut na = a.clone();
            na.id = new_id();
            na.note_id = copy.id.clone();
            na
        })
        .collect();
    store().put_note(&copy)?;
    reschedule_os_alarms();
    Ok(Some(copy))
}

// ----------------------------------------------------------------------
// Media pool
// ----------------------------------------------------------------------

fn ext_of(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.len() <= 5 && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .unwrap_or_else(|| "bin".to_string())
}

/// Classify a file name as image, video or `None` (unsupported).
pub fn media_kind_for_name(name: &str) -> Option<MediaKind> {
    let e = ext_of(name);
    match e.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "heif" | "avif" => {
            Some(MediaKind::Image)
        }
        "mp4" | "webm" | "mkv" | "mov" | "m4v" | "3gp" | "avi" => Some(MediaKind::Video),
        _ => None,
    }
}

pub fn mime_for_name(name: &str) -> &'static str {
    match ext_of(name).as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "heic" | "heif" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mov" => "video/quicktime",
        "3gp" => "video/3gpp",
        "rnotes" => "application/octet-stream",
        "zip" => "application/zip",
        "md" => "text/markdown",
        _ => "application/octet-stream",
    }
}

/// Import a media file (image/video) from a path into the media pool.
/// Original bytes are kept untouched; a thumbnail and display copy are made.
pub fn import_media(path: &Path, display_name: &str) -> Result<MediaRef> {
    let kind = media_kind_for_name(display_name)
        .or_else(|| media_kind_for_name(&path.to_string_lossy()))
        .ok_or_else(|| CoreError::InvalidInput("unsupported_media_type".to_string()))?;
    let bytes = std::fs::read(path)?;
    if bytes.is_empty() {
        return Err(CoreError::InvalidInput("empty_file".to_string()));
    }
    let hash = blake3_hex(&bytes);
    let path_lossy = path.to_string_lossy().to_string();
    let name_for_ext: &str = if display_name.contains('.') {
        display_name
    } else {
        &path_lossy
    };
    let ext = ext_of(name_for_ext);
    let mut m = MediaRef {
        hash: hash.clone(),
        ext: ext.clone(),
        kind,
        name: display_name.to_string(),
        size: bytes.len() as u64,
        width: None,
        height: None,
        duration_ms: None,
        added_at: now_ms(),
    };
    std::fs::create_dir_all(media_dir())?;
    let original = media_dir().join(m.file_name());
    if !original.exists() {
        std::fs::write(&original, &bytes)?;
    }

    match kind {
        MediaKind::Image => {
            // Probe dimensions and create thumbnail + display copy with the
            // pure-Rust `image` crate. Unsupported formats (e.g. HEIC) are
            // still stored untouched; the WebView may render them directly.
            if let Ok(img) = image::load_from_memory(&bytes) {
                m.width = Some(img.width());
                m.height = Some(img.height());
                make_image_copies(&img, &hash);
            }
        }
        MediaKind::Video => {
            // Thumbnail via Android MediaMetadataRetriever.
            std::fs::create_dir_all(thumbs_dir())?;
            let thumb = thumbs_dir().join(format!("{hash}.jpg"));
            if !thumb.exists() {
                let _ = platform::video_thumbnail(
                    &original.to_string_lossy(),
                    &thumb.to_string_lossy(),
                );
            }
        }
    }
    Ok(m)
}

fn make_image_copies(img: &image::DynamicImage, hash: &str) {
    use image::imageops::FilterType;
    let _ = std::fs::create_dir_all(thumbs_dir());
    let _ = std::fs::create_dir_all(display_dir());
    let (w, h) = (img.width(), img.height());
    // Thumbnail (max 512 px)
    let thumb_path = thumbs_dir().join(format!("{hash}.jpg"));
    if !thumb_path.exists() {
        let scale = 512.0 / (w.max(h).max(1) as f32);
        let tw = ((w as f32 * scale).round() as u32).clamp(1, 512);
        let th = ((h as f32 * scale).round() as u32).clamp(1, 512);
        let small = img.resize(tw, th, FilterType::Triangle);
        let rgb = small.to_rgb8();
        if let Ok(f) = std::fs::File::create(&thumb_path) {
            let mut writer = std::io::BufWriter::new(f);
            let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 78)
                .encode_image(&rgb);
        }
    }
    // Display copy (max 1600 px, JPEG q84)
    let disp_path = display_dir().join(format!("{hash}.jpg"));
    if !disp_path.exists() {
        let max_dim = w.max(h);
        let shown = if max_dim > 1600 {
            let scale = 1600.0 / max_dim as f32;
            let dw = ((w as f32 * scale).round() as u32).max(1);
            let dh = ((h as f32 * scale).round() as u32).max(1);
            img.resize(dw, dh, FilterType::Lanczos3)
        } else {
            img.clone()
        };
        let rgb = shown.to_rgb8();
        if let Ok(f) = std::fs::File::create(&disp_path) {
            let mut writer = std::io::BufWriter::new(f);
            let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 84)
                .encode_image(&rgb);
        }
    }
}

/// URL for an original media file served by the local media server.
pub fn media_url(name: &str) -> Option<String> {
    platform::media_base_url().map(|base| format!("{base}/m/{name}"))
}

/// URL for the display-size copy of an image (or original if none).
pub fn display_url(name: &str) -> Option<String> {
    let base = platform::media_base_url()?;
    let hash = name.split('.').next().unwrap_or(name);
    Some(format!("{base}/d/{hash}.jpg"))
}

/// URL for a thumbnail (`<hash>.jpg` in thumbs dir).
pub fn thumb_url(hash: &str) -> Option<String> {
    platform::media_base_url().map(|base| format!("{base}/t/{hash}.jpg"))
}

// ----------------------------------------------------------------------
// Markdown media resolution
// ----------------------------------------------------------------------

/// Resolver passed to the Markdown renderer.
pub struct AppMedia;

impl rnotes_core::markdown::MediaResolver for AppMedia {
    fn src(&self, name: &str) -> Option<String> {
        if media_kind_for_name(name)? == MediaKind::Video {
            media_url(name)
        } else {
            display_url(name).or_else(|| media_url(name))
        }
    }
    fn kind(&self, name: &str) -> Option<MediaKind> {
        media_kind_for_name(name)
    }
}

// ----------------------------------------------------------------------
// Keep import
// ----------------------------------------------------------------------

/// Result summary of a Google Keep import.
#[derive(Clone, Debug, Default)]
pub struct KeepImportSummary {
    pub imported: usize,
    pub skipped: usize,
    pub media_imported: usize,
}

/// Import a Google Keep Takeout ZIP file at `path`.
pub fn import_keep_zip_file(path: &Path) -> Result<KeepImportSummary> {
    let bytes = std::fs::read(path)?;
    let imp = import_keep_zip_full(&bytes)?;
    std::fs::create_dir_all(media_dir())?;
    for (file_name, data) in &imp.media_files {
        if is_safe_file_name(file_name) {
            let dest = media_dir().join(file_name);
            if !dest.exists() {
                let _ = std::fs::write(&dest, data);
            }
            // Generate thumbnails for imported images.
            if let Some(m) = imp.media.iter().find(|m| m.file_name() == *file_name) {
                if m.kind == MediaKind::Image {
                    if let Ok(img) = image::load_from_memory(data) {
                        make_image_copies(&img, &m.hash);
                    }
                } else if m.kind == MediaKind::Video {
                    std::fs::create_dir_all(thumbs_dir())?;
                    let thumb = thumbs_dir().join(format!("{}.jpg", m.hash));
                    if !thumb.exists() {
                        let _ = platform::video_thumbnail(
                            &dest.to_string_lossy(),
                            &thumb.to_string_lossy(),
                        );
                    }
                }
            }
        }
    }
    store().import_notes(&imp.notes)?;
    reschedule_os_alarms();
    Ok(KeepImportSummary {
        imported: imp.notes.len(),
        skipped: imp.skipped,
        media_imported: imp.media.len(),
    })
}

// ----------------------------------------------------------------------
// OS alarm scheduling
// ----------------------------------------------------------------------

/// Push the current backup schedule and note alarms to the OS.
pub fn reschedule_os_alarms() {
    let now = now_ms();
    let settings = store().load_settings().unwrap_or_default();
    let next_backup = if settings.backup.enabled {
        backup::next_slot(settings.backup.frequency, &settings.backup, now)
    } else {
        None
    };
    platform::schedule_backup_alarm(next_backup);

    // Note alarms → JSON list for Kotlin (includes the full alarm data so the
    // receivers can build notifications without calling back into Rust).
    let ui_lang = if settings.locale == "en" { "en" } else { "ar" };
    let notes = store().list_notes().unwrap_or_default();
    let upcoming = store().upcoming_alarms(now).unwrap_or_default();
    let mut entries: Vec<serde_json::Value> = Vec::new();
    for u in &upcoming {
        let title = if u.vault {
            String::new()
        } else {
            notes
                .iter()
                .find(|n| n.id == u.alarm.note_id)
                .map(|n| n.display_title())
                .unwrap_or_default()
        };
        let alarm_val = serde_json::to_value(&u.alarm).unwrap_or(serde_json::Value::Null);
        entries.push(serde_json::json!({
            "id": u.alarm.id,
            "note_id": u.alarm.note_id,
            "trigger_ms": u.trigger_ms,
            "vault": u.vault,
            "title": title,
            "alarm": alarm_val,
            "ui_lang": ui_lang,
        }));
    }
    let json = serde_json::to_string(&entries).unwrap_or_else(|_| "[]".to_string());
    platform::set_note_alarms(&json);
}

/// Next backup trigger time for UI display.
pub fn next_backup_time(settings: &AppSettings, now: i64) -> Option<i64> {
    if !settings.backup.enabled {
        return None;
    }
    backup::next_slot(settings.backup.frequency, &settings.backup, now)
}

// ----------------------------------------------------------------------
// Entry points called from the Android background receivers (JNI)
// ----------------------------------------------------------------------

/// Run the automatic backup if one is due. Returns the next trigger time in
/// ms (0 when scheduling is off). Never opens the UI.
pub fn run_due_backup_from_background() -> Option<i64> {
    let now = now_ms();
    let store = store();
    let mut settings = store.load_settings().ok()?;
    if backup::is_backup_due(&settings.backup, now) {
        if let Some(kind) = backup::kind_for_frequency(settings.backup.frequency) {
            let _ = create_snapshot(kind, now);
            // create_snapshot saved settings; reload to get the fresh value.
            if let Ok(s) = store.load_settings() {
                settings = s;
            }
        }
    }
    // Purge expired trash while we are awake anyway.
    let _ = run_trash_purge(now);
    if settings.backup.enabled {
        backup::next_slot(settings.backup.frequency, &settings.backup, now)
    } else {
        None
    }
}

/// Permanently delete notes that have been in the trash longer than
/// `settings.purge_days`. Returns the number of purged notes.
pub fn run_trash_purge(now: i64) -> Result<usize> {
    let settings = store().load_settings()?;
    let days = settings.purge_days.max(1) as i64;
    let cutoff = now - days * 86_400_000;
    let purged = store().purge_trash(cutoff)?;
    if !purged.is_empty() {
        gc_media();
    }
    Ok(purged.len())
}

/// Next trigger of a note alarm after `after_ms` (called from the alarm
/// receiver after an alarm fires).
pub fn alarm_next_trigger(alarm_id: &str, after_ms: i64) -> Option<i64> {
    let entries = store().list_alarm_index().ok()?;
    let entry = entries.into_iter().find(|e| e.alarm.id == alarm_id)?;
    if !entry.alarm.enabled {
        return None;
    }
    next_trigger(&entry.alarm, after_ms)
}

/// Snoozed trigger time for an alarm.
pub fn snooze_alarm(_alarm_id: &str, minutes: i64) -> Option<i64> {
    Some(now_ms() + minutes * 60_000)
}

/// Called when an alarm is dismissed; no-op for now (one-shot alarms have no
/// future trigger automatically).
pub fn dismiss_alarm_fired(_alarm_id: &str) {}

// ----------------------------------------------------------------------
// Vault blob (encrypted) ↔ backup helpers
// ----------------------------------------------------------------------

/// Refresh the OS alarm schedule after notes changed.
pub fn on_notes_changed() {
    reschedule_os_alarms();
}

/// Update stale alarm objects inside notes is handled by the UI; helper to
/// build a default alarm for a note.
pub fn new_alarm_for(note_id: &str, anchor_ms: i64) -> Alarm {
    Alarm::once(note_id, anchor_ms)
}

/// Save custom templates (used by the templates editor).
pub fn save_template(t: &Template) -> Result<()> {
    store().put_template(t)
}

/// Export a single note as Markdown text (with optional front matter).
pub fn note_to_markdown(note: &Note, include_front_matter: bool, date_label: &str) -> String {
    if !include_front_matter {
        let mut out = String::new();
        if !note.title.trim().is_empty() {
            out.push_str("# ");
            out.push_str(note.title.trim());
            out.push_str("\n\n");
        }
        out.push_str(&note.body);
        out.push('\n');
        return out;
    }
    let mut out = String::from("---\n");
    let title = note.display_title();
    out.push_str(&format!("title: \"{}\"\n", title.replace('"', "\\\"")));
    out.push_str(&format!("created: {}\n", date_label));
    if !note.labels.is_empty() {
        out.push_str("tags:\n");
        for l in &note.labels {
            out.push_str(&format!("  - \"{}\"\n", l.replace('"', "\\\"")));
        }
    }
    out.push_str("---\n\n");
    out.push_str(&note.body);
    out.push('\n');
    out
}

/// Write a temp file for export (used before asking the OS to save it).
pub fn write_bridge_out(name: &str, bytes: &[u8]) -> Result<String> {
    let dir = bridge_out_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    std::fs::write(&path, bytes)?;
    Ok(path.to_string_lossy().to_string())
}

/// Base64 helper for the biometric-wrapped vault key storage.
pub fn b64_encode(bytes: &[u8]) -> String {
    B64.encode(bytes)
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    B64.decode(s).ok()
}

/// Convenience: build a `SnapshotPayload` clone of what a full bundle would
/// contain (used by tests/preview). Kept small.
pub fn peek_snapshot_payload(path: &Path) -> Result<SnapshotPayload> {
    Ok(read_snapshot_file(path)?.payload)
}

/// Format a byte count in a short human-readable form.
pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} بايت")
    } else if b < KB * KB {
        format!("{:.1} ك.ب", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.2} م.ب", b / (KB * KB))
    } else {
        format!("{:.2} ج.ب", b / (KB * KB * KB))
    }
}

/// Unused frequency helper kept for UI convenience.
pub fn frequency_label_ar(f: BackupFrequency) -> &'static str {
    match f {
        BackupFrequency::Off => "إيقاف",
        BackupFrequency::Daily => "يومي",
        BackupFrequency::Weekly => "أسبوعي",
        BackupFrequency::Monthly => "شهري",
        BackupFrequency::Yearly => "سنوي",
    }
}
