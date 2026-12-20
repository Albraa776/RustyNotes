//! Backup engine.
//!
//! Every backup is a **single, self-contained `.rnotes` file** holding a
//! complete snapshot of all notes (plus the encrypted vault blob and the list
//! of referenced media). Snapshot files are compressed with Deflate and
//! protected by BLAKE3 checksums.
//!
//! * Local snapshots reference media in the shared media pool (hybrid design).
//! * "Full export" bundles embed the referenced media bytes in the same file
//!   so it can be moved to another phone as one file.
//!
//! File layout (little-endian):
//! ```text
//! "RNOTES01" | u32 header_len | header JSON | deflate(payload JSON)
//! [optional bundle: u32 count | (u16 name_len | name | u64 data_len | data)* | "RNEND001"]
//! ```

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};

use crate::alarm::{local_from_ms, ms_from_local};
use crate::crypto::EncryptedBlob;
use crate::error::{CoreError, Result};
use crate::model::{MediaRef, Note};
use crate::settings::{BackupFrequency, BackupSettings};

/// Magic bytes at the start of every `.rnotes` snapshot file.
pub const SNAPSHOT_MAGIC: &[u8; 8] = b"RNOTES01";
/// Trailer written after a media bundle section.
pub const BUNDLE_TRAILER: &[u8; 8] = b"RNEND001";
/// Current file format version.
pub const SNAPSHOT_FORMAT: u32 = 1;
/// File extension of snapshot files.
pub const SNAPSHOT_EXT: &str = "rnotes";

/// Kind of a snapshot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum SnapshotKind {
    Daily,
    Weekly,
    Monthly,
    Yearly,
    Manual,
    /// Automatic snapshot taken right before restoring another snapshot.
    Safety,
}

impl SnapshotKind {
    /// Stable key used in snapshot ids.
    pub fn key(self) -> &'static str {
        match self {
            SnapshotKind::Daily => "daily",
            SnapshotKind::Weekly => "weekly",
            SnapshotKind::Monthly => "monthly",
            SnapshotKind::Yearly => "yearly",
            SnapshotKind::Manual => "manual",
            SnapshotKind::Safety => "safety",
        }
    }

    /// Arabic display name.
    pub fn name_ar(self) -> &'static str {
        match self {
            SnapshotKind::Daily => "يومية",
            SnapshotKind::Weekly => "أسبوعية",
            SnapshotKind::Monthly => "شهرية",
            SnapshotKind::Yearly => "سنوية",
            SnapshotKind::Manual => "يدوية",
            SnapshotKind::Safety => "أمان",
        }
    }

    /// Whether this kind is produced by the automatic schedule.
    pub fn is_auto(self) -> bool {
        matches!(
            self,
            SnapshotKind::Daily
                | SnapshotKind::Weekly
                | SnapshotKind::Monthly
                | SnapshotKind::Yearly
        )
    }
}

/// Metadata header of a snapshot file (stored uncompressed at the start).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SnapshotHeader {
    pub format: u32,
    /// Unique snapshot id, e.g. `2026-12-20_1432_daily`.
    pub id: String,
    pub kind: SnapshotKind,
    /// Creation time (epoch ms).
    pub created_at: i64,
    pub app_version: String,
    #[serde(default)]
    pub device: String,
    pub note_count: u32,
    pub archived_count: u32,
    pub trashed_count: u32,
    pub vault_present: bool,
    pub media_count: u32,
    /// Whether a media bundle section is embedded in the file.
    pub has_bundle: bool,
    /// Whether videos were excluded from the bundle.
    #[serde(default)]
    pub bundle_excludes_video: bool,
    /// BLAKE3 of the uncompressed payload JSON.
    pub payload_blake3: String,
    pub payload_raw_len: u64,
    pub payload_compressed_len: u64,
    /// BLAKE3 of the compressed payload bytes.
    pub checksum: String,
}

/// The full content of a snapshot.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SnapshotPayload {
    /// All non-vault notes (active, archived and — depending on settings — trashed).
    #[serde(default)]
    pub notes: Vec<Note>,
    /// The encrypted vault blob (still encrypted with the user's PIN).
    #[serde(default)]
    pub vault: Option<EncryptedBlob>,
    /// Metadata of every media file referenced by the notes (or the vault).
    #[serde(default)]
    pub media: Vec<MediaRef>,
    /// User-created templates (built-in templates ship with the app).
    #[serde(default)]
    pub templates: Vec<crate::model::Template>,
}

/// One media file embedded in a full export bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaBundleEntry {
    /// `<hash>.<ext>` file name.
    pub name: String,
    pub data: Vec<u8>,
}

/// Options for embedding media bytes into an export bundle.
#[derive(Clone, Copy, Debug)]
pub struct BundleOptions<'a> {
    pub entries: &'a [MediaBundleEntry],
    pub excludes_video: bool,
}

/// Result of decoding a `.rnotes` file.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedSnapshot {
    pub header: SnapshotHeader,
    pub payload: SnapshotPayload,
    /// Embedded media (empty for pool-only snapshots).
    pub media_files: Vec<MediaBundleEntry>,
}

/// Information about a snapshot file on disk.
#[derive(Clone, Debug)]
pub struct SnapshotFileInfo {
    pub path: PathBuf,
    pub file_name: String,
    /// File size in bytes.
    pub size: u64,
    /// Parsed header (None when the file is corrupt / not a snapshot).
    pub header: Option<SnapshotHeader>,
}

/// BLAKE3 hex digest helper.
pub fn blake3_hex(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

/// Build a snapshot id like `2026-12-20_1432_daily` from a timestamp.
pub fn make_snapshot_id(kind: SnapshotKind, now_ms: i64) -> String {
    let dt = local_from_ms(now_ms);
    format!(
        "{:04}-{:02}-{:02}_{:02}{:02}_{}",
        dt.year(),
        dt.month(),
        dt.day(),
        dt.hour(),
        dt.minute(),
        kind.key()
    )
}

/// Make `base` unique inside `dir` by appending `_2`, `_3`, …
pub fn unique_snapshot_id(dir: &Path, base: &str) -> String {
    let exists = |id: &str| dir.join(format!("{id}.{SNAPSHOT_EXT}")).exists();
    if !exists(base) {
        return base.to_string();
    }
    let mut i = 2u32;
    loop {
        let candidate = format!("{base}_{i}");
        if !exists(&candidate) {
            return candidate;
        }
        i += 1;
    }
}

/// Build the payload of a snapshot from the current notes, vault blob and
/// custom templates.
pub fn build_snapshot_payload(
    notes: &[Note],
    vault: Option<EncryptedBlob>,
    include_trashed: bool,
    templates: Vec<crate::model::Template>,
) -> SnapshotPayload {
    let mut out_notes: Vec<Note> = Vec::new();
    let mut media: Vec<MediaRef> = Vec::new();
    for n in notes {
        if n.vault {
            continue;
        }
        if !include_trashed && n.is_trashed() {
            continue;
        }
        for m in &n.attachments {
            if !media.iter().any(|x| x.hash == m.hash) {
                media.push(m.clone());
            }
        }
        out_notes.push(n.clone());
    }
    SnapshotPayload {
        notes: out_notes,
        vault,
        media,
        templates: templates.into_iter().filter(|t| !t.builtin).collect(),
    }
}

/// Encode a snapshot into `.rnotes` bytes.
pub fn encode_snapshot(
    id: &str,
    kind: SnapshotKind,
    created_at: i64,
    app_version: &str,
    device: &str,
    payload: &SnapshotPayload,
    bundle: Option<BundleOptions<'_>>,
) -> Result<Vec<u8>> {
    let payload_json = serde_json::to_vec(payload)?;
    let raw_len = payload_json.len() as u64;
    let payload_hash = blake3_hex(&payload_json);

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::new(6));
    encoder
        .write_all(&payload_json)
        .map_err(|e| CoreError::Backup(format!("compress: {e}")))?;
    let compressed = encoder
        .finish()
        .map_err(|e| CoreError::Backup(format!("compress: {e}")))?;
    let checksum = blake3_hex(&compressed);

    let archived = payload
        .notes
        .iter()
        .filter(|n| n.archived && !n.is_trashed())
        .count() as u32;
    let trashed = payload.notes.iter().filter(|n| n.is_trashed()).count() as u32;
    let header = SnapshotHeader {
        format: SNAPSHOT_FORMAT,
        id: id.to_string(),
        kind,
        created_at,
        app_version: app_version.to_string(),
        device: device.to_string(),
        note_count: payload.notes.len() as u32,
        archived_count: archived,
        trashed_count: trashed,
        vault_present: payload.vault.is_some(),
        media_count: payload.media.len() as u32,
        has_bundle: bundle.is_some(),
        bundle_excludes_video: bundle.map(|b| b.excludes_video).unwrap_or(false),
        payload_blake3: payload_hash,
        payload_raw_len: raw_len,
        payload_compressed_len: compressed.len() as u64,
        checksum,
    };
    let header_json = serde_json::to_vec(&header)?;

    let mut out = Vec::with_capacity(8 + 4 + header_json.len() + compressed.len() + 16);
    out.extend_from_slice(SNAPSHOT_MAGIC);
    out.extend_from_slice(&(header_json.len() as u32).to_le_bytes());
    out.extend_from_slice(&header_json);
    out.extend_from_slice(&compressed);

    if let Some(b) = bundle {
        out.extend_from_slice(&(b.entries.len() as u32).to_le_bytes());
        for e in b.entries {
            let name_bytes = e.name.as_bytes();
            if name_bytes.len() > u16::MAX as usize {
                return Err(CoreError::Backup("media name too long".to_string()));
            }
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&(e.data.len() as u64).to_le_bytes());
            out.extend_from_slice(&e.data);
        }
        out.extend_from_slice(BUNDLE_TRAILER);
    }
    Ok(out)
}

fn read_u32(data: &[u8], pos: &mut usize) -> Result<u32> {
    if *pos + 4 > data.len() {
        return Err(CoreError::Backup("unexpected_end_of_file".to_string()));
    }
    let v = u32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]);
    *pos += 4;
    Ok(v)
}

fn read_u64(data: &[u8], pos: &mut usize) -> Result<u64> {
    if *pos + 8 > data.len() {
        return Err(CoreError::Backup("unexpected_end_of_file".to_string()));
    }
    let mut arr = [0u8; 8];
    arr.copy_from_slice(&data[*pos..*pos + 8]);
    *pos += 8;
    Ok(u64::from_le_bytes(arr))
}

fn read_u16(data: &[u8], pos: &mut usize) -> Result<u16> {
    if *pos + 2 > data.len() {
        return Err(CoreError::Backup("unexpected_end_of_file".to_string()));
    }
    let v = u16::from_le_bytes([data[*pos], data[*pos + 1]]);
    *pos += 2;
    Ok(v)
}

fn parse_header(data: &[u8]) -> Result<(SnapshotHeader, usize)> {
    if data.len() < 12 || &data[..8] != SNAPSHOT_MAGIC {
        return Err(CoreError::Backup("not_a_snapshot_file".to_string()));
    }
    let mut pos = 8usize;
    let header_len = read_u32(data, &mut pos)? as usize;
    if header_len == 0 || header_len > 1_000_000 || pos + header_len > data.len() {
        return Err(CoreError::Backup("invalid_header".to_string()));
    }
    let header: SnapshotHeader = serde_json::from_slice(&data[pos..pos + header_len])
        .map_err(|_| CoreError::Backup("invalid_header".to_string()))?;
    pos += header_len;
    if header.format != SNAPSHOT_FORMAT {
        return Err(CoreError::Backup(format!(
            "unsupported_format:{}",
            header.format
        )));
    }
    Ok((header, pos))
}

/// Parse only the header of an `.rnotes` byte slice.
pub fn peek_header(data: &[u8]) -> Result<SnapshotHeader> {
    Ok(parse_header(data)?.0)
}

/// Decode and fully verify `.rnotes` bytes.
pub fn decode_snapshot(data: &[u8]) -> Result<DecodedSnapshot> {
    let (header, mut pos) = parse_header(data)?;
    let comp_len = header.payload_compressed_len as usize;
    if pos + comp_len > data.len() {
        return Err(CoreError::Backup("truncated_payload".to_string()));
    }
    let compressed = &data[pos..pos + comp_len];
    pos += comp_len;
    if blake3_hex(compressed) != header.checksum {
        return Err(CoreError::Backup("checksum_mismatch".to_string()));
    }
    let mut raw = Vec::with_capacity(header.payload_raw_len as usize);
    DeflateDecoder::new(compressed)
        .read_to_end(&mut raw)
        .map_err(|e| CoreError::Backup(format!("decompress: {e}")))?;
    if raw.len() as u64 != header.payload_raw_len {
        return Err(CoreError::Backup("payload_length_mismatch".to_string()));
    }
    if blake3_hex(&raw) != header.payload_blake3 {
        return Err(CoreError::Backup("payload_corrupt".to_string()));
    }
    let payload: SnapshotPayload = serde_json::from_slice(&raw)
        .map_err(|e| CoreError::Backup(format!("invalid_payload: {e}")))?;

    let mut media_files: Vec<MediaBundleEntry> = Vec::new();
    if header.has_bundle {
        let count = read_u32(data, &mut pos)? as usize;
        if count > 100_000 {
            return Err(CoreError::Backup("invalid_bundle".to_string()));
        }
        for _ in 0..count {
            let name_len = read_u16(data, &mut pos)? as usize;
            if pos + name_len > data.len() {
                return Err(CoreError::Backup("truncated_bundle".to_string()));
            }
            let name = String::from_utf8_lossy(&data[pos..pos + name_len]).to_string();
            pos += name_len;
            let data_len = read_u64(data, &mut pos)? as usize;
            if pos + data_len > data.len() {
                return Err(CoreError::Backup("truncated_bundle".to_string()));
            }
            let bytes = data[pos..pos + data_len].to_vec();
            pos += data_len;
            // Verify embedded media against its content hash.
            let hash = name.split('.').next().unwrap_or("");
            if blake3_hex(&bytes) != hash {
                return Err(CoreError::Backup(format!("media_checksum_mismatch:{name}")));
            }
            media_files.push(MediaBundleEntry { name, data: bytes });
        }
        if pos + BUNDLE_TRAILER.len() > data.len() || &data[pos..pos + 8] != BUNDLE_TRAILER {
            return Err(CoreError::Backup("missing_bundle_trailer".to_string()));
        }
        pos += 8;
    }
    if pos != data.len() {
        return Err(CoreError::Backup("trailing_data".to_string()));
    }
    Ok(DecodedSnapshot {
        header,
        payload,
        media_files,
    })
}

// ----------------------------------------------------------------------
// File-system helpers
// ----------------------------------------------------------------------

/// Write snapshot bytes to `dir/<file_name>` atomically (temp file + rename).
pub fn write_snapshot_file(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let final_path = dir.join(file_name);
    let tmp_path = dir.join(format!(".{file_name}.tmp"));
    fs::write(&tmp_path, bytes)?;
    fs::rename(&tmp_path, &final_path)?;
    Ok(final_path)
}

/// Read only the header from the beginning of a snapshot file.
pub fn peek_header_from_file(path: &Path) -> Result<SnapshotHeader> {
    let mut f = fs::File::open(path)?;
    let mut prefix = [0u8; 12];
    f.read_exact(&mut prefix)
        .map_err(|_| CoreError::Backup("not_a_snapshot_file".to_string()))?;
    if &prefix[..8] != SNAPSHOT_MAGIC {
        return Err(CoreError::Backup("not_a_snapshot_file".to_string()));
    }
    let header_len = u32::from_le_bytes([prefix[8], prefix[9], prefix[10], prefix[11]]) as usize;
    if header_len == 0 || header_len > 1_000_000 {
        return Err(CoreError::Backup("invalid_header".to_string()));
    }
    let mut header_bytes = vec![0u8; header_len];
    f.read_exact(&mut header_bytes)
        .map_err(|_| CoreError::Backup("invalid_header".to_string()))?;
    let header: SnapshotHeader = serde_json::from_slice(&header_bytes)
        .map_err(|_| CoreError::Backup("invalid_header".to_string()))?;
    Ok(header)
}

/// List snapshot files in `dir`, sorted newest first. Non-snapshot files are
/// skipped.
pub fn list_snapshot_files(dir: &Path) -> Result<Vec<SnapshotFileInfo>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') || !name.ends_with(&format!(".{SNAPSHOT_EXT}")) {
            continue;
        }
        let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
        let header = peek_header_from_file(&path).ok();
        out.push(SnapshotFileInfo {
            path,
            file_name: name,
            size,
            header,
        });
    }
    out.sort_by(|a, b| {
        let ta = a.header.as_ref().map(|h| h.created_at).unwrap_or(0);
        let tb = b.header.as_ref().map(|h| h.created_at).unwrap_or(0);
        tb.cmp(&ta).then_with(|| b.file_name.cmp(&a.file_name))
    });
    Ok(out)
}

/// Read and verify a snapshot file.
pub fn read_snapshot_file(path: &Path) -> Result<DecodedSnapshot> {
    let bytes = fs::read(path)?;
    decode_snapshot(&bytes)
}

// ----------------------------------------------------------------------
// Retention (GFS-style limits per kind)
// ----------------------------------------------------------------------

/// Minimal information needed to plan retention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetentionEntry {
    pub id: String,
    pub kind: SnapshotKind,
    pub created_at: i64,
}

/// Maximum number of snapshots kept for `kind`; `None` = unlimited.
pub fn retention_limit(kind: SnapshotKind, s: &BackupSettings) -> Option<usize> {
    let n = match kind {
        SnapshotKind::Daily => s.retention_daily,
        SnapshotKind::Weekly => s.retention_weekly,
        SnapshotKind::Monthly => s.retention_monthly,
        SnapshotKind::Yearly => s.retention_yearly,
        SnapshotKind::Manual => s.retention_manual,
        SnapshotKind::Safety => s.retention_safety,
    };
    if n == 0 {
        None
    } else {
        Some(n as usize)
    }
}

/// Return the ids of snapshots that exceed the retention limits (oldest first
/// within each kind).
pub fn plan_retention(entries: &[RetentionEntry], settings: &BackupSettings) -> Vec<String> {
    let mut to_delete = Vec::new();
    for kind in [
        SnapshotKind::Daily,
        SnapshotKind::Weekly,
        SnapshotKind::Monthly,
        SnapshotKind::Yearly,
        SnapshotKind::Manual,
        SnapshotKind::Safety,
    ] {
        let Some(limit) = retention_limit(kind, settings) else {
            continue;
        };
        let mut of_kind: Vec<&RetentionEntry> = entries.iter().filter(|e| e.kind == kind).collect();
        // Newest first.
        of_kind.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        for e in of_kind.into_iter().skip(limit) {
            to_delete.push(e.id.clone());
        }
    }
    to_delete
}

// ----------------------------------------------------------------------
// Scheduling (computed in local time)
// ----------------------------------------------------------------------

fn clamp_day(year: i32, month: u32, day: u32) -> u32 {
    let dim = crate::alarm::days_in_month(year, month);
    day.clamp(1, dim)
}

fn local_dt_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> Option<i64> {
    let date = NaiveDate::from_ymd_opt(year, month, clamp_day(year, month, day))?;
    let time = NaiveTime::from_hms_opt(hour.min(23), minute.min(59), 0)?;
    ms_from_local(date.and_time(time))
}

fn shift_month(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let total = year * 12 + (month as i32 - 1) + delta;
    let ny = total.div_euclid(12);
    let nm = total.rem_euclid(12) as u32 + 1;
    (ny, nm)
}

/// The most recent scheduled backup slot at or before `now_ms`.
pub fn latest_due_slot(freq: BackupFrequency, s: &BackupSettings, now_ms: i64) -> Option<i64> {
    let now = local_from_ms(now_ms).naive_local();
    let (h, m) = (s.hour as u32 % 24, s.minute as u32 % 60);
    match freq {
        BackupFrequency::Off => None,
        BackupFrequency::Daily => {
            let today = local_dt_ms(now.year(), now.month(), now.day(), h, m)?;
            if today <= now_ms {
                Some(today)
            } else {
                let prev = now.date() - chrono::Duration::days(1);
                local_dt_ms(prev.year(), prev.month(), prev.day(), h, m)
            }
        }
        BackupFrequency::Weekly => {
            let target = (s.weekday % 7) as i64;
            let wd_now = now.date().weekday().num_days_from_monday() as i64;
            let delta = (wd_now - target).rem_euclid(7);
            let date = now.date() - chrono::Duration::days(delta);
            let cand = local_dt_ms(date.year(), date.month(), date.day(), h, m)?;
            if cand <= now_ms {
                Some(cand)
            } else {
                let prev = date - chrono::Duration::days(7);
                local_dt_ms(prev.year(), prev.month(), prev.day(), h, m)
            }
        }
        BackupFrequency::Monthly => {
            let cand = local_dt_ms(now.year(), now.month(), s.day_of_month as u32, h, m)?;
            if cand <= now_ms {
                Some(cand)
            } else {
                let (py, pm) = shift_month(now.year(), now.month(), -1);
                local_dt_ms(py, pm, s.day_of_month as u32, h, m)
            }
        }
        BackupFrequency::Yearly => {
            let cand = local_dt_ms(now.year(), s.month as u32, s.month_day as u32, h, m)?;
            if cand <= now_ms {
                Some(cand)
            } else {
                local_dt_ms(now.year() - 1, s.month as u32, s.month_day as u32, h, m)
            }
        }
    }
}

/// The next scheduled backup slot strictly after `now_ms`.
pub fn next_slot(freq: BackupFrequency, s: &BackupSettings, now_ms: i64) -> Option<i64> {
    let now = local_from_ms(now_ms).naive_local();
    let (h, m) = (s.hour as u32 % 24, s.minute as u32 % 60);
    match freq {
        BackupFrequency::Off => None,
        BackupFrequency::Daily => {
            let today = local_dt_ms(now.year(), now.month(), now.day(), h, m)?;
            if today > now_ms {
                Some(today)
            } else {
                let next = now.date() + chrono::Duration::days(1);
                local_dt_ms(next.year(), next.month(), next.day(), h, m)
            }
        }
        BackupFrequency::Weekly => {
            let target = (s.weekday % 7) as i64;
            let wd_now = now.date().weekday().num_days_from_monday() as i64;
            let delta = (target - wd_now).rem_euclid(7);
            let mut date = now.date() + chrono::Duration::days(delta);
            let mut cand = local_dt_ms(date.year(), date.month(), date.day(), h, m)?;
            if cand <= now_ms {
                date += chrono::Duration::days(7);
                cand = local_dt_ms(date.year(), date.month(), date.day(), h, m)?;
            }
            Some(cand)
        }
        BackupFrequency::Monthly => {
            let cand = local_dt_ms(now.year(), now.month(), s.day_of_month as u32, h, m)?;
            if cand > now_ms {
                Some(cand)
            } else {
                let (ny, nm) = shift_month(now.year(), now.month(), 1);
                local_dt_ms(ny, nm, s.day_of_month as u32, h, m)
            }
        }
        BackupFrequency::Yearly => {
            let cand = local_dt_ms(now.year(), s.month as u32, s.month_day as u32, h, m)?;
            if cand > now_ms {
                Some(cand)
            } else {
                local_dt_ms(now.year() + 1, s.month as u32, s.month_day as u32, h, m)
            }
        }
    }
}

/// The snapshot kind produced by a backup frequency.
pub fn kind_for_frequency(freq: BackupFrequency) -> Option<SnapshotKind> {
    match freq {
        BackupFrequency::Off => None,
        BackupFrequency::Daily => Some(SnapshotKind::Daily),
        BackupFrequency::Weekly => Some(SnapshotKind::Weekly),
        BackupFrequency::Monthly => Some(SnapshotKind::Monthly),
        BackupFrequency::Yearly => Some(SnapshotKind::Yearly),
    }
}

/// Whether an automatic backup is due at `now_ms`.
pub fn is_backup_due(s: &BackupSettings, now_ms: i64) -> bool {
    if !s.enabled {
        return false;
    }
    let Some(slot) = latest_due_slot(s.frequency, s, now_ms) else {
        return false;
    };
    match s.last_auto_at {
        Some(t) => t < slot,
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Alarm, MediaKind, MediaRef};

    fn local_ms(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
        crate::alarm::ms_from_local(
            NaiveDate::from_ymd_opt(y, mo, d)
                .unwrap()
                .and_hms_opt(h, mi, 0)
                .unwrap(),
        )
        .unwrap()
    }

    fn sample_payload() -> SnapshotPayload {
        let mut n1 = Note::new(local_ms(2026, 12, 1, 10, 0), 2.0);
        n1.id = "n1".into();
        n1.title = "ملاحظة أولى".into();
        n1.body = "# عنوان\n- [ ] مهمة\n#وسم".into();
        n1.attachments.push(MediaRef {
            hash: "a".repeat(64),
            ext: "jpg".into(),
            kind: MediaKind::Image,
            name: "صورة.jpg".into(),
            size: 3,
            width: Some(10),
            height: Some(10),
            duration_ms: None,
            added_at: 1,
        });
        n1.alarms
            .push(Alarm::once("n1", local_ms(2030, 1, 1, 8, 0)));
        let mut n2 = Note::new(2000, 1.0);
        n2.id = "n2".into();
        n2.archived = true;
        let mut n3 = Note::new(3000, 0.0);
        n3.id = "n3".into();
        n3.trashed_at = Some(4000);
        SnapshotPayload {
            notes: vec![n1, n2, n3],
            vault: None,
            media: vec![MediaRef {
                hash: "a".repeat(64),
                ext: "jpg".into(),
                kind: MediaKind::Image,
                name: "صورة.jpg".into(),
                size: 3,
                width: Some(10),
                height: Some(10),
                duration_ms: None,
                added_at: 1,
            }],
            templates: vec![],
        }
    }

    #[test]
    fn snapshot_id_contains_date_and_kind() {
        let now = local_ms(2026, 12, 20, 14, 32);
        let id = make_snapshot_id(SnapshotKind::Daily, now);
        assert_eq!(id, "2026-12-20_1432_daily");
        assert_eq!(
            make_snapshot_id(SnapshotKind::Yearly, now),
            "2026-12-20_1432_yearly"
        );
    }

    #[test]
    fn encode_decode_roundtrip_without_bundle() {
        let payload = sample_payload();
        let bytes = encode_snapshot(
            "2026-12-20_1432_daily",
            SnapshotKind::Daily,
            123456789,
            "0.1.0",
            "هاتف",
            &payload,
            None,
        )
        .unwrap();
        let dec = decode_snapshot(&bytes).unwrap();
        assert_eq!(dec.header.note_count, 3);
        assert_eq!(dec.header.archived_count, 1);
        assert_eq!(dec.header.trashed_count, 1);
        assert!(!dec.header.vault_present);
        assert!(!dec.header.has_bundle);
        assert_eq!(dec.header.media_count, 1);
        assert_eq!(dec.payload, payload);
        assert!(dec.media_files.is_empty());
        assert_eq!(peek_header(&bytes).unwrap(), dec.header);
    }

    #[test]
    fn encode_decode_roundtrip_with_bundle() {
        let payload = sample_payload();
        let data = vec![1u8, 2, 3];
        let hash = blake3_hex(&data);
        let media = vec![MediaBundleEntry {
            name: format!("{hash}.jpg"),
            data: data.clone(),
        }];
        let bytes = encode_snapshot(
            "2026-12-20_1433_manual",
            SnapshotKind::Manual,
            1,
            "0.1.0",
            "هاتف",
            &payload,
            Some(BundleOptions {
                entries: &media,
                excludes_video: true,
            }),
        )
        .unwrap();
        let dec = decode_snapshot(&bytes).unwrap();
        assert!(dec.header.has_bundle);
        assert!(dec.header.bundle_excludes_video);
        assert_eq!(dec.media_files.len(), 1);
        assert_eq!(dec.media_files[0].data, vec![1, 2, 3]);
        assert_eq!(dec.payload, payload);
    }

    #[test]
    fn tampering_truncation_and_garbage_are_detected() {
        let payload = sample_payload();
        let bytes =
            encode_snapshot("id", SnapshotKind::Manual, 1, "v", "d", &payload, None).unwrap();

        // Tamper with a payload byte.
        let mut bad = bytes.clone();
        let header_len = u32::from_le_bytes([bad[8], bad[9], bad[10], bad[11]]) as usize;
        bad[12 + header_len + 5] ^= 0xFF;
        assert!(decode_snapshot(&bad).is_err());

        // Truncated file.
        assert!(decode_snapshot(&bytes[..bytes.len() - 3]).is_err());

        // Trailing garbage.
        let mut extra = bytes.clone();
        extra.push(0);
        assert!(decode_snapshot(&extra).is_err());

        // Wrong magic.
        let mut wrong = bytes.clone();
        wrong[0] = b'X';
        assert!(decode_snapshot(&wrong).is_err());
    }

    #[test]
    fn bundle_media_hash_is_verified() {
        let payload = sample_payload();
        let media = vec![MediaBundleEntry {
            name: format!("{}.jpg", "b".repeat(64)), // hash does not match data
            data: vec![9, 9, 9],
        }];
        let bytes = encode_snapshot(
            "id",
            SnapshotKind::Manual,
            1,
            "v",
            "d",
            &payload,
            Some(BundleOptions {
                entries: &media,
                excludes_video: false,
            }),
        )
        .unwrap();
        // Encoding does not validate, decoding does.
        assert!(decode_snapshot(&bytes).is_err());
    }

    #[test]
    fn build_payload_filters_trash_and_vault() {
        let mut notes = sample_payload().notes;
        let mut v = Note::new(1, 0.0);
        v.id = "vault-note".into();
        v.vault = true;
        notes.push(v);
        let p = build_snapshot_payload(&notes, None, false, vec![]);
        assert_eq!(p.notes.len(), 2); // trashed excluded, vault excluded
        assert!(p.notes.iter().all(|n| !n.is_trashed() && !n.vault));
        let p2 = build_snapshot_payload(&notes, None, true, vec![]);
        assert_eq!(p2.notes.len(), 3);
        assert_eq!(p2.media.len(), 1); // deduplicated
    }

    #[test]
    fn files_listing_and_unique_ids() {
        let dir = tempfile::tempdir().unwrap();
        let payload = sample_payload();
        let a = encode_snapshot(
            "2026-12-20_1000_daily",
            SnapshotKind::Daily,
            100,
            "v",
            "d",
            &payload,
            None,
        )
        .unwrap();
        let b = encode_snapshot(
            "2026-12-21_1000_daily",
            SnapshotKind::Daily,
            200,
            "v",
            "d",
            &payload,
            None,
        )
        .unwrap();
        write_snapshot_file(dir.path(), "2026-12-20_1000_daily.rnotes", &a).unwrap();
        write_snapshot_file(dir.path(), "2026-12-21_1000_daily.rnotes", &b).unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"ignore me").unwrap();
        let list = list_snapshot_files(dir.path()).unwrap();
        assert_eq!(list.len(), 2);
        // Newest first.
        assert_eq!(list[0].file_name, "2026-12-21_1000_daily.rnotes");
        assert_eq!(list[0].header.as_ref().unwrap().created_at, 200);
        let data = read_snapshot_file(&list[0].path).unwrap();
        assert_eq!(data.payload, payload);

        let base = "2026-12-21_1000_daily";
        assert_eq!(
            unique_snapshot_id(dir.path(), base),
            "2026-12-21_1000_daily_2"
        );
    }

    #[test]
    fn retention_plan_keeps_newest_and_respects_unlimited() {
        let s = BackupSettings {
            retention_daily: 2,
            retention_manual: 0, // unlimited
            retention_safety: 1,
            ..Default::default()
        };
        let mk = |id: &str, kind, t: i64| RetentionEntry {
            id: id.to_string(),
            kind,
            created_at: t,
        };
        let entries = vec![
            mk("d1", SnapshotKind::Daily, 10),
            mk("d2", SnapshotKind::Daily, 20),
            mk("d3", SnapshotKind::Daily, 30),
            mk("m1", SnapshotKind::Manual, 1),
            mk("m2", SnapshotKind::Manual, 2),
            mk("m3", SnapshotKind::Manual, 3),
            mk("s1", SnapshotKind::Safety, 5),
            mk("s2", SnapshotKind::Safety, 6),
        ];
        let del = plan_retention(&entries, &s);
        assert!(del.contains(&"d1".to_string()));
        assert!(!del.contains(&"d2".to_string()));
        assert!(!del.contains(&"d3".to_string()));
        assert!(del.contains(&"s1".to_string()));
        assert!(!del.contains(&"s2".to_string()));
        assert_eq!(del.iter().filter(|d| d.starts_with('m')).count(), 0);
        assert_eq!(del.len(), 2);

        // Unlimited everything → nothing deleted.
        let unlimited = BackupSettings {
            retention_daily: 0,
            retention_safety: 0,
            ..Default::default()
        };
        assert!(plan_retention(&entries, &unlimited).is_empty());
    }

    #[test]
    fn scheduling_daily_weekly_monthly_yearly() {
        let mut s = BackupSettings {
            enabled: true,
            hour: 2,
            minute: 30,
            ..Default::default()
        };

        // Daily at 02:30 — at 01:00 the latest due slot is yesterday 02:30.
        s.frequency = BackupFrequency::Daily;
        let now = local_ms(2026, 12, 21, 1, 0);
        assert_eq!(
            latest_due_slot(BackupFrequency::Daily, &s, now),
            Some(local_ms(2026, 12, 20, 2, 30))
        );
        assert_eq!(
            next_slot(BackupFrequency::Daily, &s, now),
            Some(local_ms(2026, 12, 21, 2, 30))
        );
        // At 03:00 the latest slot is today 02:30.
        let now2 = local_ms(2026, 12, 21, 3, 0);
        assert_eq!(
            latest_due_slot(BackupFrequency::Daily, &s, now2),
            Some(local_ms(2026, 12, 21, 2, 30))
        );
        assert_eq!(
            next_slot(BackupFrequency::Daily, &s, now2),
            Some(local_ms(2026, 12, 22, 2, 30))
        );

        // Due logic.
        s.last_auto_at = None;
        assert!(is_backup_due(&s, now2));
        s.last_auto_at = Some(local_ms(2026, 12, 21, 2, 30));
        assert!(!is_backup_due(&s, local_ms(2026, 12, 21, 23, 0)));
        assert!(is_backup_due(&s, local_ms(2026, 12, 22, 2, 31)));

        // Weekly: 2026-12-21 is a Monday. weekday=4 → Friday.
        s.frequency = BackupFrequency::Weekly;
        s.weekday = 4;
        let wed = local_ms(2026, 12, 23, 12, 0);
        assert_eq!(
            next_slot(BackupFrequency::Weekly, &s, wed),
            Some(local_ms(2026, 12, 25, 2, 30))
        );
        assert_eq!(
            latest_due_slot(BackupFrequency::Weekly, &s, wed),
            Some(local_ms(2026, 12, 18, 2, 30))
        );

        // Monthly on day 31 at 02:30, February 2027 has 28 days.
        s.frequency = BackupFrequency::Monthly;
        s.day_of_month = 31;
        let feb = local_ms(2027, 2, 10, 12, 0);
        assert_eq!(
            next_slot(BackupFrequency::Monthly, &s, feb),
            Some(local_ms(2027, 2, 28, 2, 30))
        );

        // Yearly on March 15.
        s.frequency = BackupFrequency::Yearly;
        s.month = 3;
        s.month_day = 15;
        let nov = local_ms(2026, 11, 1, 0, 0);
        assert_eq!(
            next_slot(BackupFrequency::Yearly, &s, nov),
            Some(local_ms(2027, 3, 15, 2, 30))
        );
        let dec = local_ms(2027, 3, 15, 3, 0);
        assert_eq!(
            latest_due_slot(BackupFrequency::Yearly, &s, dec),
            Some(local_ms(2027, 3, 15, 2, 30))
        );

        // Off / disabled never due.
        s.frequency = BackupFrequency::Off;
        assert!(!is_backup_due(&s, nov));
        s.frequency = BackupFrequency::Daily;
        s.enabled = false;
        assert!(!is_backup_due(&s, nov));

        assert_eq!(
            kind_for_frequency(BackupFrequency::Monthly),
            Some(SnapshotKind::Monthly)
        );
        assert_eq!(kind_for_frequency(BackupFrequency::Off), None);
    }
}
