//! Import notes from a Google Keep Takeout export (ZIP).
//!
//! Takeout stores one JSON file per note (plus an HTML twin we ignore). We
//! read the JSON files inside any `Keep/` folder, map Keep metadata to
//! [`Note`]s and collect referenced image/video attachments so the caller can
//! store them in the media pool.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use serde::Deserialize;

use crate::error::{CoreError, Result};
use crate::model::{new_id, MediaKind, MediaRef, Note};

/// Maximum total uncompressed size we are willing to read from a ZIP (2 GiB).
const MAX_TOTAL_UNCOMPRESSED: u64 = 2 * 1024 * 1024 * 1024;
/// Maximum number of ZIP entries to inspect.
const MAX_FILES: usize = 20_000;

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct KeepJson {
    #[serde(default)]
    title: String,
    #[serde(default)]
    text_content: Option<String>,
    #[serde(default)]
    list_content: Option<Vec<KeepListItem>>,
    #[serde(default)]
    attachments: Vec<KeepAttachment>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    is_archived: bool,
    #[serde(default)]
    is_trashed: bool,
    #[serde(default)]
    is_pinned: bool,
    #[serde(default)]
    labels: Vec<KeepLabel>,
    #[serde(default)]
    created_timestamp_usec: Option<i64>,
    #[serde(default)]
    user_edited_timestamp_usec: Option<i64>,
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct KeepListItem {
    #[serde(default)]
    text: String,
    #[serde(default)]
    is_checked: bool,
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
struct KeepAttachment {
    #[serde(default)]
    file_path: String,
    #[serde(default)]
    mimetype: String,
}

#[allow(dead_code)]
#[derive(Deserialize, Debug)]
struct KeepLabel {
    #[serde(default)]
    name: String,
}

/// Outcome of a Keep import.
#[derive(Clone, Debug, Default)]
pub struct KeepImport {
    /// Imported notes (ready to be stored).
    pub notes: Vec<Note>,
    /// Metadata of every attachment whose bytes were found in the ZIP.
    pub media: Vec<MediaRef>,
    /// `(file_name, bytes)` for each imported attachment (to write into the pool).
    pub media_files: Vec<(String, Vec<u8>)>,
    /// Number of Keep JSON files that could not be parsed.
    pub skipped: usize,
}

/// Map a Google Keep color name to a RustyNotes color key.
pub fn map_keep_color(raw: &str) -> String {
    let c = raw.trim().to_ascii_uppercase();
    let c = c.strip_prefix("DEFAULT_").unwrap_or(&c);
    match c {
        "RED" => "red",
        "ORANGE" => "orange",
        "YELLOW" => "yellow",
        "GREEN" => "green",
        "TEAL" | "AQUA" => "teal",
        "BLUE" => "blue",
        "CERULEAN" | "DARKBLUE" | "DARK_BLUE" => "darkblue",
        "PURPLE" => "purple",
        "PINK" => "pink",
        "BROWN" => "brown",
        "GRAY" | "GREY" => "gray",
        _ => "default",
    }
    .to_string()
}

/// Heuristic: does this JSON text look like a Google Keep note document?
pub fn looks_like_keep_note(json: &str) -> bool {
    if !json.trim_start().starts_with('{') {
        return false;
    }
    let has_timestamp =
        json.contains("userEditedTimestampUsec") || json.contains("createdTimestampUsec");
    let has_content = json.contains("\"title\"")
        || json.contains("\"textContent\"")
        || json.contains("\"listContent\"")
        || json.contains("\"attachments\"");
    has_timestamp && has_content
}

fn guess_ext(path: &str, mime: &str) -> String {
    if let Some((_, ext)) = path.rsplit_once('.') {
        if !ext.is_empty() && ext.len() <= 5 && ext.chars().all(|c| c.is_ascii_alphanumeric()) {
            return ext.to_ascii_lowercase();
        }
    }
    match mime.to_ascii_lowercase().as_str() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/gif" => "gif",
        "image/webp" => "webp",
        "image/heic" | "image/heif" => "heic",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/3gpp" => "3gp",
        _ => "bin",
    }
    .to_string()
}

/// Decode the light escaping Google Keep applies to `filePath` values.
fn unescape_keep_path(path: &str) -> String {
    let replaced = path.replace("\\u0026", "&").replace("\\u003d", "=");
    let bytes = replaced.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = &replaced[i + 1..i + 3];
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn is_media_mime(mime: &str) -> bool {
    let m = mime.to_ascii_lowercase();
    m.starts_with("image/") || m.starts_with("video/")
}

/// Convert one Keep note JSON document into a [`Note`].
///
/// Attachments are added as placeholders with an empty `hash`; they are
/// dropped again if no matching bytes are found in the archive.
pub fn parse_keep_note(json: &str, now: i64, position: f64) -> Result<Note> {
    let k: KeepJson = serde_json::from_str(json)?;
    let mut body_parts: Vec<String> = Vec::new();
    if let Some(text) = k.text_content.as_ref() {
        let t = text.trim_end();
        if !t.is_empty() {
            body_parts.push(t.to_string());
        }
    }
    if let Some(list) = k.list_content.as_ref() {
        if !list.is_empty() {
            let mut lines: Vec<String> = Vec::new();
            for item in list {
                let mark = if item.is_checked { "x" } else { " " };
                lines.push(format!("- [{mark}] {}", item.text.trim()));
            }
            body_parts.push(lines.join("\n"));
        }
    }
    let body = body_parts.join("\n\n");
    let created = k.created_timestamp_usec.map(|u| u / 1000).unwrap_or(now);
    let updated = k
        .user_edited_timestamp_usec
        .map(|u| u / 1000)
        .unwrap_or(created);

    let mut labels: Vec<String> = Vec::new();
    for l in &k.labels {
        let name = l.name.trim();
        if !name.is_empty() && !labels.iter().any(|x| x == name) {
            labels.push(name.to_string());
        }
    }

    let mut note = Note::new(created, position);
    note.id = new_id();
    note.title = k.title.trim().to_string();
    note.body = body;
    note.color = map_keep_color(k.color.as_deref().unwrap_or(""));
    note.labels = labels;
    note.pinned = k.is_pinned;
    note.archived = k.is_archived;
    note.trashed_at = if k.is_trashed { Some(updated) } else { None };
    note.created_at = created;
    note.updated_at = updated;
    for a in &k.attachments {
        let path = unescape_keep_path(&a.file_path);
        if path.is_empty() || !is_media_mime(&a.mimetype) {
            continue;
        }
        let kind = if a.mimetype.to_ascii_lowercase().starts_with("video/") {
            MediaKind::Video
        } else {
            MediaKind::Image
        };
        let ext = guess_ext(&path, &a.mimetype);
        let name = path.rsplit('/').next().unwrap_or(&path).to_string();
        note.attachments.push(MediaRef {
            hash: String::new(),
            ext,
            kind,
            name,
            size: 0,
            width: None,
            height: None,
            duration_ms: None,
            added_at: now,
        });
    }
    Ok(note)
}

fn is_candidate_file(ext_lower: &str) -> bool {
    matches!(
        ext_lower,
        "json"
            | "jpg"
            | "jpeg"
            | "png"
            | "gif"
            | "webp"
            | "heic"
            | "heif"
            | "bmp"
            | "mp4"
            | "webm"
            | "3gp"
            | "mkv"
            | "mov"
    )
}

/// Import a Google Keep Takeout ZIP archive.
///
/// Only files under a `Keep/` folder are read. Returns the imported notes plus
/// the bytes of every attachment that could be matched.
pub fn import_keep_zip_full(zip_bytes: &[u8]) -> Result<KeepImport> {
    let cursor = Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| CoreError::InvalidInput(format!("invalid_zip: {e}")))?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut total: u64 = 0;

    for i in 0..archive.len().min(MAX_FILES) {
        let mut file = match archive.by_index(i) {
            Ok(f) => f,
            Err(_) => continue,
        };
        let Some(path) = file.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let name = path.to_string_lossy().replace('\\', "/");
        let lower = name.to_ascii_lowercase();
        let is_keep = lower.contains("/keep/") || lower.starts_with("keep/");
        if !is_keep || file.is_dir() {
            continue;
        }
        let ext = lower.rsplit('.').next().unwrap_or("");
        if !is_candidate_file(ext) {
            continue;
        }
        let mut buf = Vec::new();
        if file.read_to_end(&mut buf).is_err() {
            continue;
        }
        total += buf.len() as u64;
        if total > MAX_TOTAL_UNCOMPRESSED {
            return Err(CoreError::InvalidInput("keep_zip_too_large".to_string()));
        }
        files.insert(name, buf);
    }

    // Index media files by full path and by file name for fuzzy matching.
    let mut by_full: BTreeMap<String, String> = BTreeMap::new();
    let mut by_file: BTreeMap<String, String> = BTreeMap::new();
    for key in files.keys() {
        let lower = key.to_ascii_lowercase();
        if lower.ends_with(".json") {
            continue;
        }
        by_full.insert(lower.clone(), key.clone());
        let fname = lower.rsplit('/').next().unwrap_or(&lower).to_string();
        by_file.entry(fname).or_insert_with(|| key.clone());
    }

    let now = crate::model::now_ms();
    let mut notes: Vec<Note> = Vec::new();
    let mut skipped = 0usize;
    let mut pending: Vec<(usize, usize, String)> = Vec::new();
    let mut position = 0.0f64;

    for (name, bytes) in &files {
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".json") {
            continue;
        }
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        if !looks_like_keep_note(text) {
            continue;
        }
        let Ok(k) = serde_json::from_str::<KeepJson>(text) else {
            skipped += 1;
            continue;
        };
        let Ok(mut note) = parse_keep_note(text, now, position) else {
            skipped += 1;
            continue;
        };
        let mut placeholder = 0usize;
        for a in &k.attachments {
            if !is_media_mime(&a.mimetype) {
                continue;
            }
            if placeholder < note.attachments.len() {
                pending.push((notes.len(), placeholder, unescape_keep_path(&a.file_path)));
            }
            placeholder += 1;
        }
        note.position = position;
        position += 1.0;
        notes.push(note);
    }

    let mut media_by_hash: BTreeMap<String, MediaRef> = BTreeMap::new();
    let mut bytes_by_hash: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for (note_idx, att_idx, keep_path) in pending {
        let lower = keep_path.to_ascii_lowercase();
        let mut key: Option<String> = by_full.get(&lower).cloned();
        if key.is_none() {
            for (full, k) in &by_full {
                if full.ends_with(&lower) || lower.ends_with(full.as_str()) {
                    key = Some(k.clone());
                    break;
                }
            }
        }
        if key.is_none() {
            let fname = lower.rsplit('/').next().unwrap_or(&lower).to_string();
            key = by_file.get(&fname).cloned();
        }
        let Some(key) = key else { continue };
        let Some(bytes) = files.get(&key) else {
            continue;
        };
        let hash = crate::backup::blake3_hex(bytes);
        let mut meta = notes[note_idx].attachments[att_idx].clone();
        meta.hash = hash.clone();
        meta.size = bytes.len() as u64;
        media_by_hash
            .entry(hash.clone())
            .or_insert_with(|| meta.clone());
        bytes_by_hash
            .entry(hash.clone())
            .or_insert_with(|| bytes.clone());
        notes[note_idx].attachments[att_idx] = meta;
    }

    for note in &mut notes {
        note.attachments.retain(|a| !a.hash.is_empty());
        if note.cover.is_none() {
            note.cover = note
                .attachments
                .iter()
                .find(|a| a.kind == MediaKind::Image)
                .map(|a| a.hash.clone());
        }
    }
    let media: Vec<MediaRef> = media_by_hash.values().cloned().collect();
    let mut media_files: Vec<(String, Vec<u8>)> = Vec::new();
    for (hash, bytes) in &bytes_by_hash {
        if let Some(m) = media_by_hash.get(hash) {
            media_files.push((m.file_name(), bytes.clone()));
        }
    }
    Ok(KeepImport {
        notes,
        media,
        media_files,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTE_JSON: &str = r#"{
        "title": "قائمة التسوق",
        "textContent": "ملاحظة نصية",
        "listContent": [
            {"text": "حليب", "isChecked": true},
            {"text": "خبز", "isChecked": false}
        ],
        "color": "DEFAULT_BLUE",
        "isArchived": true,
        "isTrashed": false,
        "isPinned": true,
        "labels": [{"name": "شخصي"}, {"name": "بيت"}],
        "createdTimestampUsec": 1700000000000000,
        "userEditedTimestampUsec": 1700000100000000,
        "attachments": [{"filePath": "Keep/photo%201.jpg", "mimetype": "image/jpeg"}]
    }"#;

    #[test]
    fn keep_note_is_parsed() {
        let n = parse_keep_note(NOTE_JSON, 42, 1.0).unwrap();
        assert_eq!(n.title, "قائمة التسوق");
        assert_eq!(n.body, "ملاحظة نصية\n\n- [x] حليب\n- [ ] خبز");
        assert_eq!(n.color, "blue");
        assert!(n.archived && n.pinned && !n.is_trashed());
        assert_eq!(n.labels, vec!["شخصي".to_string(), "بيت".to_string()]);
        assert_eq!(n.created_at, 1700000000000);
        assert_eq!(n.updated_at, 1700000100000);
        assert_eq!(n.attachments.len(), 1);
        assert_eq!(n.attachments[0].kind, MediaKind::Image);
        assert_eq!(n.attachments[0].ext, "jpg");
        assert!(n.attachments[0].hash.is_empty());
        assert!(crate::markup::has_checklist(&n.body));
    }

    #[test]
    fn keep_colors_map() {
        assert_eq!(map_keep_color("DEFAULT_RED"), "red");
        assert_eq!(map_keep_color("blue"), "blue");
        assert_eq!(map_keep_color("CERULEAN"), "darkblue");
        assert_eq!(map_keep_color("WHATEVER"), "default");
    }

    #[test]
    fn trashed_and_archived_flags() {
        let json =
            r#"{"title":"x","isTrashed":true,"isArchived":true,"userEditedTimestampUsec":5000000}"#;
        let n = parse_keep_note(json, 1, 0.0).unwrap();
        assert!(n.archived);
        assert_eq!(n.trashed_at, Some(5000));
    }

    #[test]
    fn heuristic_detection() {
        assert!(looks_like_keep_note(NOTE_JSON));
        assert!(!looks_like_keep_note("[1,2,3]"));
        assert!(!looks_like_keep_note("{}"));
        assert!(!looks_like_keep_note(r#"{"foo":"bar"}"#));
    }

    #[test]
    fn path_unescaping() {
        assert_eq!(unescape_keep_path("Keep/photo%201.jpg"), "Keep/photo 1.jpg");
        assert_eq!(unescape_keep_path("Keep/a\\u0026b.png"), "Keep/a&b.png");
    }
}
