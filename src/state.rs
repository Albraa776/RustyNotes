//! Application state: signals + actions shared by all UI views.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;

use dioxus::prelude::*;
use rnotes_core::backup::{
    self, is_backup_due, kind_for_frequency, DecodedSnapshot, SnapshotFileInfo, SnapshotKind,
};
use rnotes_core::crypto::{
    decrypt_with_key, derive_key, encrypt_with_pin, reencrypt_with_pin, validate_pin,
    EncryptedBlob, KdfParams, VAULT_AAD,
};
use rnotes_core::markup;
use rnotes_core::model::{new_id, now_ms, Alarm, MediaKind, MediaRef, Note, Template};
use rnotes_core::search::{NoteFilter, NoteScope};
use rnotes_core::settings::*;
use rnotes_core::store::{StoreStats, UpcomingAlarm};
use rnotes_core::vault::{VaultContent, VaultMedia};

use crate::platform::{self, FileEvent, IntentAction, PermissionEvent};
use crate::storage;

// ----------------------------------------------------------------------
// Navigation / overlay types
// ----------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Home,
    Upcoming,
    Backups,
    Vault,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorView {
    Write,
    Preview,
}

/// Bottom sheets / dialogs.
#[derive(Clone, Debug, PartialEq)]
pub enum Sheet {
    None,
    Colors,
    Labels,
    Alarm,
    Templates,
    SortFilter,
    Attachments,
    ExportNote,
    BackupExport,
    NoteActions,
    VaultMenu,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditorState {
    pub note: Note,
    pub is_new: bool,
    pub in_vault: bool,
    pub dirty: bool,
    pub view: EditorView,
    pub alarm_draft: Option<Alarm>,
    pub new_label: String,
    /// Previously saved snapshot of the note to detect real changes.
    pub original_json: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PreviewSource {
    Local(String),
    Imported(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewState {
    pub decoded: Rc<DecodedSnapshot>,
    pub source: PreviewSource,
    pub open_note: Option<String>,
    pub view: EditorView,
    /// Decrypted vault of the previewed snapshot (after entering the PIN).
    pub vault: Option<Rc<VaultContent>>,
    pub query: String,
    pub scope: NoteScope,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VaultSession {
    pub key: [u8; 32],
    pub kdf: KdfParams,
    pub content: VaultContent,
}

/// All shared app state. `Copy` (signals are handles).
#[derive(Clone, Copy)]
pub struct App {
    pub settings: Signal<AppSettings>,
    pub notes: Signal<Vec<Note>>,
    pub labels: Signal<Vec<(String, usize)>>,
    pub stats: Signal<StoreStats>,
    pub templates: Signal<Vec<Template>>,
    pub screen: Signal<Screen>,
    pub scope: Signal<NoteScope>,
    pub query: Signal<String>,
    pub filter: Signal<NoteFilter>,
    pub editor: Signal<Option<EditorState>>,
    pub sheet: Signal<Sheet>,
    pub template_edit: Signal<Option<Template>>,
    pub preview: Signal<Option<PreviewState>>,
    pub backup_files: Signal<Vec<SnapshotFileInfo>>,
    pub upcoming: Signal<Vec<UpcomingAlarm>>,
    pub vault_session: Signal<Option<Rc<VaultSession>>>,
    pub vault_unlock_prompt: Signal<bool>,
    pub vault_note_count: Signal<usize>,
    pub toast: Signal<Option<(String, i64)>>,
    pub tick: Signal<u64>,
    pub booted: Signal<bool>,
    pub importing: Signal<bool>,
    pub lightbox: Signal<Option<String>>,
    pub system_dark: Signal<bool>,
    /// Note targeted by action sheets opened from a card: (note id, is_vault).
    pub action_note: Signal<Option<(String, bool)>>,
}

impl App {
    /// Create the initial (default) state. Must be called inside a component.
    pub fn new() -> Self {
        let defaults = AppSettings::default();
        Self {
            settings: Signal::new(defaults),
            notes: Signal::new(Vec::new()),
            labels: Signal::new(Vec::new()),
            stats: Signal::new(StoreStats::default()),
            templates: Signal::new(Vec::new()),
            screen: Signal::new(Screen::Home),
            scope: Signal::new(NoteScope::Active),
            query: Signal::new(String::new()),
            filter: Signal::new(NoteFilter::default()),
            editor: Signal::new(None),
            sheet: Signal::new(Sheet::None),
            template_edit: Signal::new(None),
            preview: Signal::new(None),
            backup_files: Signal::new(Vec::new()),
            upcoming: Signal::new(Vec::new()),
            vault_session: Signal::new(None),
            vault_unlock_prompt: Signal::new(false),
            vault_note_count: Signal::new(0),
            toast: Signal::new(None),
            tick: Signal::new(0),
            booted: Signal::new(false),
            importing: Signal::new(false),
            lightbox: Signal::new(None),
            system_dark: Signal::new(true),
            action_note: Signal::new(None),
        }
    }
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

/// Read helpers (cloned snapshots of each signal).
impl App {
    pub fn settings(&self) -> AppSettings {
        self.settings.read().clone()
    }
    pub fn system_dark(&self) -> bool {
        *self.system_dark.read()
    }
    pub fn notes(&self) -> Vec<Note> {
        self.notes.read().clone()
    }
    pub fn labels(&self) -> Vec<(String, usize)> {
        self.labels.read().clone()
    }
    pub fn stats(&self) -> StoreStats {
        self.stats.read().clone()
    }
    pub fn templates(&self) -> Vec<Template> {
        self.templates.read().clone()
    }
    pub fn screen(&self) -> Screen {
        *self.screen.read()
    }
    pub fn scope(&self) -> NoteScope {
        *self.scope.read()
    }
    pub fn query(&self) -> String {
        self.query.read().clone()
    }
    pub fn filter(&self) -> NoteFilter {
        self.filter.read().clone()
    }
    pub fn editor(&self) -> Option<EditorState> {
        self.editor.read().clone()
    }
    pub fn sheet(&self) -> Sheet {
        self.sheet.read().clone()
    }
    pub fn template_edit(&self) -> Option<Template> {
        self.template_edit.read().clone()
    }
    pub fn preview(&self) -> Option<PreviewState> {
        self.preview.read().clone()
    }
    pub fn backup_files(&self) -> Vec<SnapshotFileInfo> {
        self.backup_files.read().clone()
    }
    pub fn upcoming(&self) -> Vec<UpcomingAlarm> {
        self.upcoming.read().clone()
    }
    pub fn vault_session(&self) -> Option<Rc<VaultSession>> {
        self.vault_session.read().clone()
    }
    pub fn vault_unlock_prompt(&self) -> bool {
        *self.vault_unlock_prompt.read()
    }
    pub fn toast(&self) -> Option<(String, i64)> {
        self.toast.read().clone()
    }
    pub fn tick(&self) -> u64 {
        *self.tick.read()
    }
    pub fn booted(&self) -> bool {
        *self.booted.read()
    }
    pub fn lightbox(&self) -> Option<String> {
        self.lightbox.read().clone()
    }
    pub fn action_note(&self) -> Option<(String, bool)> {
        self.action_note.read().clone()
    }
}

/// Toast helper.
pub fn toast(mut app: App, msg: impl Into<String>) {
    app.toast.set(Some((msg.into(), now())));
}

pub fn now() -> i64 {
    now_ms()
}

// ----------------------------------------------------------------------
// Pending async OS requests
// ----------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum FilePurpose {
    ImportSnapshot,
    ImportKeepZip,
    AttachMedia,
    PickRingtone,
    ExportSnapshotBundle {
        kind: SnapshotKind,
        exclude_video: bool,
    },
    ExportNoteMd {
        note_id: String,
    },
    ExportNoteZip {
        note_id: String,
    },
}

static REQUEST_COUNTER: AtomicI64 = AtomicI64::new(1);
static PENDING_FILES: Mutex<Option<HashMap<i64, FilePurpose>>> = Mutex::new(None);

pub fn next_request_id() -> i64 {
    REQUEST_COUNTER.fetch_add(1, Ordering::SeqCst)
}

fn register_request(purpose: FilePurpose) -> i64 {
    let id = next_request_id();
    let mut guard = PENDING_FILES.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(id, purpose);
    id
}

fn take_request(id: i64) -> Option<FilePurpose> {
    let mut guard = PENDING_FILES.lock().unwrap();
    guard.as_mut().and_then(|m| m.remove(&id))
}

pub fn start_import_snapshot() {
    let id = register_request(FilePurpose::ImportSnapshot);
    platform::pick_document(id, "*/*", false);
}

pub fn start_import_keep_zip() {
    let id = register_request(FilePurpose::ImportKeepZip);
    platform::pick_document(id, "*/*", false);
}

pub fn start_attach_media() {
    let id = register_request(FilePurpose::AttachMedia);
    platform::pick_document(id, "image/*,video/*", true);
}

pub fn start_pick_ringtone() {
    let id = register_request(FilePurpose::PickRingtone);
    platform::pick_document(id, "audio/*", false);
}

pub fn start_export_snapshot(kind: SnapshotKind, exclude_video: bool) {
    let now = now();
    match storage::build_full_bundle(kind, exclude_video, now) {
        Ok((file_name, bytes)) => match storage::write_bridge_out(&file_name, &bytes) {
            Ok(tmp) => {
                let id = register_request(FilePurpose::ExportSnapshotBundle {
                    kind,
                    exclude_video,
                });
                platform::save_document(id, &file_name, "application/octet-stream", &tmp);
            }
            Err(e) => {
                // toast handled by caller through the result signal; ignore
                let _ = e;
            }
        },
        Err(_) => {}
    }
}

pub fn start_export_note_md(note_id: &str, with_zip: bool) {
    let Some(note) = find_note_by_id(note_id) else {
        return;
    };
    let md = storage::note_to_markdown(&note, true, &fmt_date(now()));
    if !with_zip {
        let file_name = format!("{}.md", safe_file_stem(&note.display_title()));
        if let Ok(tmp) = storage::write_bridge_out(&file_name, md.as_bytes()) {
            let id = register_request(FilePurpose::ExportNoteMd {
                note_id: note_id.to_string(),
            });
            platform::save_document(id, &file_name, "text/markdown", &tmp);
        }
        return;
    }
    // ZIP with markdown + attached images
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zw = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default();
        let _ = zw.start_file(
            format!("{}.md", safe_file_stem(&note.display_title())),
            opts,
        );
        use std::io::Write as _;
        let _ = zw.write_all(md.as_bytes());
        for a in &note.attachments {
            let p = storage::media_dir().join(a.file_name());
            if let Ok(bytes) = std::fs::read(&p) {
                let _ = zw.start_file(format!("media/{}", a.file_name()), opts);
                let _ = zw.write_all(&bytes);
            }
        }
        let _ = zw.finish();
    }
    let bytes = cursor.into_inner();
    let file_name = format!("{}.zip", safe_file_stem(&note.display_title()));
    if let Ok(tmp) = storage::write_bridge_out(&file_name, &bytes) {
        let id = register_request(FilePurpose::ExportNoteZip {
            note_id: note_id.to_string(),
        });
        platform::save_document(id, &file_name, "application/zip", &tmp);
    }
}

pub fn safe_file_stem(title: &str) -> String {
    let t: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = t.trim().trim_matches('_').to_string();
    if trimmed.is_empty() {
        "ملاحظة".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

pub fn find_note_by_id(id: &str) -> Option<Note> {
    storage::store().get_note(id).ok().flatten()
}

// ----------------------------------------------------------------------
// Formatting helpers (Arabic)
// ----------------------------------------------------------------------

const AR_MONTHS: [&str; 12] = [
    "يناير",
    "فبراير",
    "مارس",
    "أبريل",
    "مايو",
    "يونيو",
    "يوليو",
    "أغسطس",
    "سبتمبر",
    "أكتوبر",
    "نوفمبر",
    "ديسمبر",
];
const AR_WEEKDAYS: [&str; 7] = [
    "الاثنين",
    "الثلاثاء",
    "الأربعاء",
    "الخميس",
    "الجمعة",
    "السبت",
    "الأحد",
];

use chrono::Timelike;

/// Arabic month name for a 1-based month number.
pub fn month_name_ar(month: u32) -> &'static str {
    AR_MONTHS[(month.clamp(1, 12) as usize) - 1]
}

pub fn fmt_date(ms: i64) -> String {
    let dt = rnotes_core::alarm::local_from_ms(ms);
    format!(
        "{} {} {}",
        dt.day(),
        AR_MONTHS[(dt.month() as usize).saturating_sub(1)],
        dt.year()
    )
}

pub fn fmt_date_short(ms: i64) -> String {
    let dt = rnotes_core::alarm::local_from_ms(ms);
    format!("{:02}/{:02}/{}", dt.day(), dt.month(), dt.year())
}

pub fn fmt_time(ms: i64) -> String {
    let dt = rnotes_core::alarm::local_from_ms(ms);
    let h = dt.hour();
    let m = dt.minute();
    let suffix = if h < 12 { "ص" } else { "م" };
    let h12 = match h % 12 {
        0 => 12,
        x => x,
    };
    format!("{}:{:02} {suffix}", h12, m)
}

pub fn fmt_dt(ms: i64) -> String {
    format!("{}، {}", fmt_date(ms), fmt_time(ms))
}

pub fn weekday_ar(ms: i64) -> &'static str {
    let dt = rnotes_core::alarm::local_from_ms(ms);
    AR_WEEKDAYS[dt.weekday().num_days_from_monday() as usize]
}

use chrono::Datelike;

pub fn fmt_relative(ms: i64, now: i64) -> String {
    let diff = now - ms;
    if diff < 0 {
        return fmt_dt(ms);
    }
    let mins = diff / 60_000;
    if mins < 1 {
        return "الآن".to_string();
    }
    if mins < 60 {
        return format!("قبل {mins} دقيقة");
    }
    let hours = mins / 60;
    if hours < 24 {
        return format!("قبل {hours} ساعة");
    }
    let days = hours / 24;
    if days == 1 {
        return "أمس".to_string();
    }
    if days < 7 {
        return format!("قبل {days} أيام");
    }
    fmt_date_short(ms)
}

pub fn fmt_countdown(target_ms: i64, now: i64) -> String {
    let diff = target_ms - now;
    if diff <= 0 {
        return "الآن".to_string();
    }
    let mins = diff / 60_000;
    if mins < 60 {
        return format!("بعد {mins} دقيقة");
    }
    let hours = mins / 60;
    if hours < 24 {
        let rem = mins % 60;
        if rem == 0 {
            return format!("بعد {hours} ساعة");
        }
        return format!("بعد {hours} ساعة و{rem} دقيقة");
    }
    let days = hours / 24;
    if days < 30 {
        return format!("بعد {days} يوم");
    }
    fmt_date_short(target_ms)
}

// ----------------------------------------------------------------------
// Refreshing data from the store
// ----------------------------------------------------------------------

pub fn refresh_notes(mut app: App) {
    let store = storage::store();
    let notes = store.list_notes().unwrap_or_default();
    let labels = store.all_labels().unwrap_or_default();
    let stats = store.stats().unwrap_or_default();
    app.notes.set(notes);
    app.labels.set(labels);
    app.stats.set(stats);
}

pub fn refresh_backups(mut app: App) {
    let files = backup::list_snapshot_files(&storage::backups_dir()).unwrap_or_default();
    app.backup_files.set(files);
}

pub fn refresh_templates(mut app: App) {
    let t = storage::store().all_templates().unwrap_or_default();
    app.templates.set(t);
}

pub fn refresh_upcoming(mut app: App) {
    let up = storage::store().upcoming_alarms(now()).unwrap_or_default();
    app.upcoming.set(up);
}

pub fn refresh_all(mut app: App) {
    refresh_notes(app);
    refresh_backups(app);
    refresh_templates(app);
    refresh_upcoming(app);
    if let Ok(s) = storage::store().load_settings() {
        app.settings.set(s);
    }
}

/// Called once at startup.
pub fn boot(mut app: App) {
    if app.booted() {
        return;
    }
    app.booted.set(true);
    storage::cleanup_bridge_dirs();
    refresh_all(app);
    let now = now();
    let settings = app.settings();
    // Purge expired trash (30 days by default).
    if let Ok(n) = storage::run_trash_purge(now) {
        if n > 0 {
            refresh_notes(app);
        }
    }
    // Catch-up automatic backup if one is due (e.g. device was off at the
    // scheduled time).
    if is_backup_due(&settings.backup, now) {
        if let Some(kind) = kind_for_frequency(settings.backup.frequency) {
            if storage::create_snapshot(kind, now).is_ok() {
                refresh_all(app);
            }
        }
    }
    storage::reschedule_os_alarms();
    if let Ok(configured) = storage::store().vault_configured() {
        if !configured {
            app.vault_note_count.set(0);
        }
    }
}

pub fn save_settings(mut app: App, new_settings: AppSettings) {
    if storage::store().save_settings(&new_settings).is_ok() {
        app.settings.set(new_settings);
        storage::reschedule_os_alarms();
    }
}

// ----------------------------------------------------------------------
// Editor actions
// ----------------------------------------------------------------------

pub fn open_editor_new(mut app: App, in_vault: bool) {
    if in_vault && app.vault_session().is_none() {
        toast(app, "افتح الخزنة أولاً");
        return;
    }
    let now = now();
    let pos = storage::store().next_position().unwrap_or(1.0);
    let mut n = Note::new(now, pos);
    n.vault = in_vault;
    let original_json = serde_json::to_string(&n).unwrap_or_default();
    app.editor.set(Some(EditorState {
        note: n,
        is_new: true,
        in_vault,
        dirty: false,
        view: EditorView::Write,
        alarm_draft: None,
        new_label: String::new(),
        original_json,
    }));
    app.sheet.set(Sheet::None);
    app.lightbox.set(None);
}

pub fn open_editor_from_template(mut app: App, template_id: &str, in_vault: bool) {
    if app.editor().is_some() {
        save_editor(app);
    }
    let tpl = app.templates().into_iter().find(|t| t.id == template_id);
    let now = now();
    let pos = storage::store().next_position().unwrap_or(1.0);
    let mut n = Note::new(now, pos);
    n.vault = in_vault;
    if let Some(t) = tpl {
        let date_label = fmt_date(now);
        n.title = rnotes_core::templates::apply_placeholders(&t.title, &date_label);
        n.body = rnotes_core::templates::apply_placeholders(&t.body, &date_label);
        n.labels = t.labels.clone();
        n.color = t.color.clone();
    }
    let original_json = serde_json::to_string(&n).unwrap_or_default();
    app.editor.set(Some(EditorState {
        note: n,
        is_new: true,
        in_vault,
        dirty: true,
        view: EditorView::Write,
        alarm_draft: None,
        new_label: String::new(),
        original_json,
    }));
    app.sheet.set(Sheet::None);
}

/// Open an existing note (from live notes or unlocked vault) in the editor.
pub fn open_editor_existing(mut app: App, note_id: &str) {
    if app.editor().is_some() {
        save_editor(app);
    }
    // Live notes
    if let Some(note) = storage::store().get_note(note_id).ok().flatten() {
        let original_json = serde_json::to_string(&note).unwrap_or_default();
        app.editor.set(Some(EditorState {
            note,
            is_new: false,
            in_vault: false,
            dirty: false,
            // Existing notes open directly in the interactive rendered preview;
            // editing happens only after pressing the "Edit / تحرير" button.
            view: EditorView::Preview,
            alarm_draft: None,
            new_label: String::new(),
            original_json,
        }));
        return;
    }
    // Vault notes (only when unlocked)
    if let Some(session) = app.vault_session().as_ref().map(|s| s.clone()) {
        if let Some(note) = session.content.notes.iter().find(|n| n.id == note_id) {
            let original_json = serde_json::to_string(note).unwrap_or_default();
            app.editor.set(Some(EditorState {
                note: note.clone(),
                is_new: false,
                in_vault: true,
                dirty: false,
                view: EditorView::Preview,
                alarm_draft: None,
                new_label: String::new(),
                original_json,
            }));
        }
    }
}

/// Mark the editor as dirty and update the note copy inside the signal.
pub fn editor_update(mut app: App, f: impl FnOnce(&mut Note)) {
    let mut ed_sig = app.editor;
    let mut guard = ed_sig.write();
    if let Some(ed) = guard.as_mut() {
        f(&mut ed.note);
        ed.dirty = true;
    }
}

/// Persist the currently open editor note (if dirty). Returns true on change.
pub fn save_editor(mut app: App) -> bool {
    let Some(ed) = app.editor() else { return false };
    if !ed.dirty && !ed.is_new {
        return false;
    }
    let is_blank = ed.note.title.trim().is_empty()
        && ed.note.body.trim().is_empty()
        && ed.note.attachments.is_empty()
        && ed.note.alarms.is_empty();
    if ed.is_new && is_blank {
        // Nothing worth saving yet.
        return false;
    }
    let mut ed = ed;
    let now = now();
    ed.note.updated_at = now;
    ed.note.vault = ed.in_vault;
    if ed.in_vault {
        let Some(mut session) = app.vault_session().map(|s| (*s).clone()) else {
            return false;
        };
        if let Some(existing) = session
            .content
            .notes
            .iter_mut()
            .find(|n| n.id == ed.note.id)
        {
            *existing = ed.note.clone();
        } else {
            session.content.notes.push(ed.note.clone());
        }
        if save_vault_content(app, &session.content).is_err() {
            toast(app, "تعذّر حفظ الخزنة");
            return false;
        }
        session.content = session.content.clone();
        let notes_len = session.content.notes.len();
        app.vault_session.set(Some(Rc::new(session)));
        app.vault_note_count.set(notes_len);
        // Keep alarm index in sync for vault alarms.
        let _ = storage::store().put_note(&ed.note);
    } else {
        if storage::store().put_note(&ed.note).is_err() {
            toast(app, "تعذّر حفظ الملاحظة");
            return false;
        }
    }
    ed.is_new = false;
    ed.dirty = false;
    ed.original_json = serde_json::to_string(&ed.note).unwrap_or_default();
    app.editor.set(Some(ed));
    refresh_notes(app);
    refresh_upcoming(app);
    storage::reschedule_os_alarms();
    true
}

/// Close the editor (saving first). Empty new notes are simply discarded.
pub fn close_editor(mut app: App) {
    save_editor(app);
    // Discard a purely empty new note that was never saved.
    if let Some(ed) = app.editor() {
        let is_blank = ed.note.title.trim().is_empty()
            && ed.note.body.trim().is_empty()
            && ed.note.attachments.is_empty()
            && ed.note.alarms.is_empty();
        if is_blank && ed.is_new {
            let _ = storage::store().delete_note(&ed.note.id);
        }
    }
    app.editor.set(None);
    app.sheet.set(Sheet::None);
    app.lightbox.set(None);
    refresh_all(app);
}

/// Toggle a checklist item of a note (live notes or vault notes).
pub fn toggle_task_live(mut app: App, note_id: &str, index: usize, in_vault: bool) {
    let now = now();
    if !in_vault {
        if let Ok(Some(updated)) = storage::store().toggle_task(note_id, index, now) {
            refresh_notes(app);
            refresh_upcoming(app);
            // If the editor shows this note, keep it in sync.
            if let Some(ed) = app.editor() {
                if ed.note.id == updated.id {
                    let mut ed = ed;
                    ed.note = updated;
                    ed.original_json = serde_json::to_string(&ed.note).unwrap_or_default();
                    app.editor.set(Some(ed));
                }
            }
        }
        return;
    }
    let Some(mut session) = app.vault_session().map(|s| (*s).clone()) else {
        return;
    };
    let mut changed: Option<Note> = None;
    for n in session.content.notes.iter_mut() {
        if n.id == note_id {
            if let Some(new_body) = markup::toggle_checklist_item(&n.body, index) {
                n.body = new_body;
                n.updated_at = now;
                changed = Some(n.clone());
            }
            break;
        }
    }
    if let Some(n) = changed {
        if save_vault_content(app, &session.content).is_ok() {
            app.vault_session.set(Some(Rc::new(session)));
            if let Some(ed) = app.editor() {
                if ed.note.id == n.id {
                    let mut ed = ed;
                    ed.note = n;
                    ed.original_json = serde_json::to_string(&ed.note).unwrap_or_default();
                    app.editor.set(Some(ed));
                }
            }
        }
    }
}

/// Delete a note permanently (from trash or direct delete).
pub fn delete_note_forever(mut app: App, note_id: &str) {
    let _ = storage::store().delete_note(note_id);
    refresh_notes(app);
    refresh_upcoming(app);
    storage::reschedule_os_alarms();
    storage::gc_media();
}

/// Move note to trash / restore from trash.
pub fn set_trashed(mut app: App, note_id: &str, trashed: bool) {
    let _ = storage::store().set_trashed(note_id, trashed, now());
    if !trashed {
        // Restoring a note also un-archives nothing; it goes back to active.
    }
    refresh_notes(app);
    refresh_upcoming(app);
}

pub fn set_archived(mut app: App, note_id: &str, archived: bool) {
    let _ = storage::store().set_archived(note_id, archived, now());
    refresh_notes(app);
    storage::reschedule_os_alarms();
}

pub fn set_pinned(mut app: App, note_id: &str, pinned: bool) {
    let _ = storage::store().set_pinned(note_id, pinned, now());
    refresh_notes(app);
}

pub fn duplicate_note(mut app: App, note_id: &str) {
    let _ = storage::store().duplicate_note(note_id, now());
    refresh_notes(app);
    storage::reschedule_os_alarms();
    toast(app, "تم نسخ الملاحظة");
}

pub fn empty_trash(mut app: App) {
    let notes = storage::store().list_notes().unwrap_or_default();
    for n in notes.iter().filter(|n| n.is_trashed()) {
        let _ = storage::store().delete_note(&n.id);
    }
    refresh_notes(app);
    storage::gc_media();
    toast(app, "تم إفراغ المهملات");
}

// ----------------------------------------------------------------------
// Vault
// ----------------------------------------------------------------------

pub fn vault_blob() -> Option<EncryptedBlob> {
    storage::store().vault_blob().ok().flatten()
}

pub fn vault_configured() -> bool {
    vault_blob().is_some()
}

/// Encrypt `content` with the session key and store it.
pub fn save_vault_content(mut app: App, content: &VaultContent) -> Result<(), String> {
    let Some(session) = app.vault_session().map(|s| (*s).clone()) else {
        return Err("vault_locked".to_string());
    };
    let json = serde_json::to_vec(content).map_err(|e| e.to_string())?;
    let blob =
        rnotes_core::crypto::encrypt_with_key(&session.key, &json, VAULT_AAD, session.kdf.clone())
            .map_err(|e| e.to_string())?;
    storage::store()
        .set_vault_blob(&blob)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Create a brand-new vault protected by `pin`.
pub fn vault_setup(mut app: App, pin: &str) -> Result<(), String> {
    validate_pin(pin).map_err(|_| "يجب أن يتكون الرمز من 9 أرقام على الأقل".to_string())?;
    let content = VaultContent::default();
    let json = serde_json::to_vec(&content).map_err(|e| e.to_string())?;
    let blob = encrypt_with_pin(pin, &json, VAULT_AAD).map_err(|e| e.to_string())?;
    storage::store()
        .set_vault_blob(&blob)
        .map_err(|e| e.to_string())?;
    let key = derive_key(pin, &blob.kdf).map_err(|e| e.to_string())?;
    app.vault_session.set(Some(Rc::new(VaultSession {
        key,
        kdf: blob.kdf.clone(),
        content,
    })));
    app.vault_note_count.set(0);
    Ok(())
}

/// Unlock the vault with the PIN. `Err` carries a user-facing message.
pub fn vault_unlock_pin(mut app: App, pin: &str) -> Result<(), String> {
    let Some(blob) = vault_blob() else {
        return Err("الخزنة غير مهيأة".to_string());
    };
    // Throttle after repeated failures.
    let mut settings = app.settings();
    let now = now();
    if let Some(until) = settings.vault.locked_until {
        if until > now {
            let wait = ((until - now) / 1000).max(1);
            return Err(format!("محاولات كثيرة خاطئة — انتظر {wait} ثانية"));
        }
    }
    let key = derive_key(pin, &blob.kdf).map_err(|e| e.to_string())?;
    match decrypt_with_key(&blob, &key, VAULT_AAD) {
        Ok(json) => {
            let content: VaultContent =
                serde_json::from_slice(&json).map_err(|_| "محتوى الخزنة تالف".to_string())?;
            settings.vault.failed_attempts = 0;
            settings.vault.locked_until = None;
            save_settings(app, settings);
            app.vault_note_count.set(content.notes.len());
            app.vault_session.set(Some(Rc::new(VaultSession {
                key,
                kdf: blob.kdf.clone(),
                content,
            })));
            app.vault_unlock_prompt.set(false);
            Ok(())
        }
        Err(_) => {
            settings.vault.failed_attempts += 1;
            if settings.vault.failed_attempts >= 3 {
                let extra = (settings.vault.failed_attempts - 2) as i64 * 5;
                let delay = (extra * 1000).min(60_000);
                settings.vault.locked_until = Some(now + delay);
                save_settings(app, settings);
                Err(format!("رمز خاطئ — انتظر {} ثانية", delay / 1000))
            } else {
                save_settings(app, settings);
                Err("رمز غير صحيح".to_string())
            }
        }
    }
}

/// Read the biometric-wrapped vault key (if enabled).
pub fn biometric_available() -> bool {
    storage::vault_bio_path().exists()
}

/// Request the biometric prompt; the result is handled in `process_events`.
pub fn vault_request_biometric(mut app: App, for_preview: bool) {
    if !biometric_available() {
        app.vault_unlock_prompt.set(true);
        return;
    }
    let id = next_request_id();
    let purpose = if for_preview { 1 } else { 0 };
    // encode purpose in the low bits via a side map
    BIOMETRIC_REQUESTS
        .lock()
        .unwrap()
        .get_or_insert_with(HashMap::new)
        .insert(id, purpose);
    let prompt = if app.settings().locale == "en" {
        "Unlock the vault in RustyNotes"
    } else {
        "افتح الخزنة في ملاحظات"
    };
    platform::request_biometric(id, prompt);
}

static BIOMETRIC_REQUESTS: Mutex<Option<HashMap<i64, i64>>> = Mutex::new(None);

fn take_biometric_purpose(id: i64) -> i64 {
    let mut g = BIOMETRIC_REQUESTS.lock().unwrap();
    let map = g.get_or_insert_with(HashMap::new);
    map.remove(&id).unwrap_or(0)
}

fn handle_biometric(mut app: App, id: i64, ok: bool) {
    let purpose = take_biometric_purpose(id);
    if !ok {
        // Fingerprint failed/cancelled → always fall back to the PIN prompt.
        app.vault_unlock_prompt.set(true);
        return;
    }
    let Ok(wrapped_b64) = std::fs::read_to_string(storage::vault_bio_path()) else {
        app.vault_unlock_prompt.set(true);
        return;
    };
    let Some(key_b64) = platform::keystore_unwrap(wrapped_b64.trim()) else {
        app.vault_unlock_prompt.set(true);
        return;
    };
    let Some(key_vec) = storage::b64_decode(&key_b64) else {
        app.vault_unlock_prompt.set(true);
        return;
    };
    if key_vec.len() != 32 {
        app.vault_unlock_prompt.set(true);
        return;
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&key_vec);
    let Some(blob) = vault_blob() else {
        app.vault_unlock_prompt.set(true);
        return;
    };
    let Ok(json) = decrypt_with_key(&blob, &key, VAULT_AAD) else {
        app.vault_unlock_prompt.set(true);
        return;
    };
    let Ok(content) = serde_json::from_slice::<VaultContent>(&json) else {
        app.vault_unlock_prompt.set(true);
        return;
    };
    if purpose == 1 {
        // Preview snapshot vault
        if let Some(mut p) = app.preview() {
            p.vault = Some(Rc::new(content));
            app.preview.set(Some(p));
        }
    } else {
        app.vault_note_count.set(content.notes.len());
        app.vault_session.set(Some(Rc::new(VaultSession {
            key,
            kdf: blob.kdf.clone(),
            content,
        })));
        app.vault_unlock_prompt.set(false);
    }
}

/// Enable biometric quick-unlock for the currently unlocked vault.
pub fn vault_enable_biometric(mut app: App) -> Result<(), String> {
    let Some(session) = app.vault_session() else {
        return Err("الخزنة مقفلة".to_string());
    };
    let key_b64 = storage::b64_encode(&session.key);
    let Some(wrapped) = platform::keystore_wrap(&key_b64) else {
        return Err("البصمة غير مدعومة على هذا الجهاز".to_string());
    };
    std::fs::write(storage::vault_bio_path(), wrapped).map_err(|e| e.to_string())?;
    let mut s = app.settings();
    s.vault.biometric_enabled = true;
    save_settings(app, s);
    Ok(())
}

pub fn vault_disable_biometric(mut app: App) {
    let _ = std::fs::remove_file(storage::vault_bio_path());
    let mut s = app.settings();
    s.vault.biometric_enabled = false;
    save_settings(app, s);
}

/// Lock the vault: drop the decrypted session from memory.
pub fn vault_lock(mut app: App) {
    app.vault_session.set(None);
    app.vault_unlock_prompt.set(false);
    if let Some(ed) = app.editor() {
        if ed.in_vault {
            // Save what we can, then close the vault editor.
            save_editor(app);
            app.editor.set(None);
        }
    }
}

/// Change the vault PIN (requires the vault to be unlocked).
pub fn vault_change_pin(mut app: App, old_pin: &str, new_pin: &str) -> Result<(), String> {
    validate_pin(new_pin)
        .map_err(|_| "يجب أن يتكون الرمز الجديد من 9 أرقام على الأقل".to_string())?;
    let Some(blob) = vault_blob() else {
        return Err("الخزنة غير مهيأة".to_string());
    };
    let new_blob = reencrypt_with_pin(&blob, old_pin, new_pin, VAULT_AAD)
        .map_err(|_| "الرمز الحالي غير صحيح".to_string())?;
    storage::store()
        .set_vault_blob(&new_blob)
        .map_err(|e| e.to_string())?;
    // Re-derive the session key with the new PIN.
    if let Some(session) = app.vault_session() {
        let key = derive_key(new_pin, &new_blob.kdf).map_err(|e| e.to_string())?;
        let mut s = (*session).clone();
        s.key = key;
        s.kdf = new_blob.kdf.clone();
        app.vault_session.set(Some(Rc::new(s)));
        // Biometric wrapper must be refreshed with the new key.
        if app.settings().vault.biometric_enabled {
            if vault_enable_biometric(app).is_err() {
                vault_disable_biometric(app);
            }
        }
    }
    Ok(())
}

/// Move a live note into the vault.
pub fn move_note_to_vault(mut app: App, note_id: &str) {
    let Some(mut session) = app.vault_session().map(|s| (*s).clone()) else {
        app.vault_unlock_prompt.set(true);
        toast(app, "افتح الخزنة أولاً");
        return;
    };
    let Some(mut note) = storage::store().get_note(note_id).ok().flatten() else {
        return;
    };
    // Move each attachment's bytes into the encrypted vault.
    for a in &note.attachments {
        let mpath = storage::media_dir().join(a.file_name());
        if let Ok(data) = std::fs::read(&mpath) {
            if !session.content.media.iter().any(|m| m.meta.hash == a.hash) {
                session
                    .content
                    .media
                    .push(VaultMedia::from_bytes(a.clone(), &data));
            }
        }
    }
    let _ = storage::store().delete_note(note_id);
    note.vault = true;
    note.updated_at = now();
    // Remove plain attachments from media pool; they now live encrypted.
    for a in &note.attachments {
        let _ = std::fs::remove_file(storage::media_dir().join(a.file_name()));
        let _ = std::fs::remove_file(storage::display_dir().join(format!("{}.jpg", a.hash)));
        let _ = std::fs::remove_file(storage::thumbs_dir().join(format!("{}.jpg", a.hash)));
    }
    session.content.notes.push(note);
    if save_vault_content(app, &session.content).is_ok() {
        // Keep alarm index entry for the vaulted note.
        let note_copy = session.content.notes.last().cloned();
        app.vault_note_count.set(session.content.notes.len());
        app.vault_session.set(Some(Rc::new(session)));
        if let Some(n) = note_copy {
            let _ = storage::store().put_note(&n);
        }
        refresh_notes(app);
        refresh_upcoming(app);
        storage::reschedule_os_alarms();
        toast(app, "نُقلت الملاحظة إلى الخزنة 🔐");
    } else {
        toast(app, "تعذّر النقل إلى الخزنة");
    }
}

/// Remove a note from the vault (back to normal notes).
pub fn move_note_out_of_vault(mut app: App, note_id: &str) {
    let Some(mut session) = app.vault_session().map(|s| (*s).clone()) else {
        return;
    };
    let Some(idx) = session.content.notes.iter().position(|n| n.id == note_id) else {
        return;
    };
    let mut note = session.content.notes.remove(idx);
    note.vault = false;
    note.updated_at = now();
    // Move its media back to the plain pool.
    let mut still_used: Vec<String> = Vec::new();
    for n in &session.content.notes {
        for a in &n.attachments {
            if !still_used.contains(&a.hash) {
                still_used.push(a.hash.clone());
            }
        }
    }
    for a in &note.attachments {
        if !still_used.contains(&a.hash) {
            if let Some(pos) = session
                .content
                .media
                .iter()
                .position(|m| m.meta.hash == a.hash)
            {
                let vm = session.content.media.remove(pos);
                if let Ok(bytes) = vm.bytes() {
                    let _ = std::fs::create_dir_all(storage::media_dir());
                    let _ = std::fs::write(storage::media_dir().join(a.file_name()), &bytes);
                    if a.kind == MediaKind::Image {
                        if let Ok(img) = image::load_from_memory(&bytes) {
                            // create thumbnails/display via re-import helper
                            let _ = storage::import_media(
                                &storage::media_dir().join(a.file_name()),
                                &a.name,
                            );
                        }
                    } else {
                        let thumb = storage::thumbs_dir().join(format!("{}.jpg", a.hash));
                        let _ = std::fs::create_dir_all(storage::thumbs_dir());
                        let _ = platform::video_thumbnail(
                            &storage::media_dir().join(a.file_name()).to_string_lossy(),
                            &thumb.to_string_lossy(),
                        );
                    }
                }
            }
        }
    }
    if save_vault_content(app, &session.content).is_ok() {
        app.vault_session.set(Some(Rc::new(session)));
        let _ = storage::store().put_note(&note);
        refresh_notes(app);
        refresh_upcoming(app);
        storage::reschedule_os_alarms();
        toast(app, "أُخرجت الملاحظة من الخزنة");
    }
}

/// Permanently delete a vault note.
pub fn delete_vault_note(mut app: App, note_id: &str) {
    let Some(mut session) = app.vault_session().map(|s| (*s).clone()) else {
        return;
    };
    let Some(idx) = session.content.notes.iter().position(|n| n.id == note_id) else {
        return;
    };
    let removed = session.content.notes.remove(idx);
    // Drop media no longer referenced.
    let mut used: Vec<String> = Vec::new();
    for n in &session.content.notes {
        for a in &n.attachments {
            used.push(a.hash.clone());
        }
    }
    session
        .content
        .media
        .retain(|m| used.contains(&m.meta.hash));
    if save_vault_content(app, &session.content).is_ok() {
        let _ = storage::store().delete_note(&removed.id);
        app.vault_note_count.set(session.content.notes.len());
        app.vault_session.set(Some(Rc::new(session)));
        refresh_upcoming(app);
        storage::reschedule_os_alarms();
    }
}

// ----------------------------------------------------------------------
// Media attachments
// ----------------------------------------------------------------------

/// Append a media embed line to the editor note body.
pub fn append_media_embed(mut app: App, m: &MediaRef) {
    let label = if m.kind == MediaKind::Video {
        "فيديو"
    } else {
        "صورة"
    };
    let embed = format!("\n![{label}](rnotes://media/{})\n", m.file_name());
    editor_update(app, |note| {
        note.body.push_str(&embed);
        if !note.attachments.iter().any(|a| a.hash == m.hash) {
            note.attachments.push(m.clone());
        }
        if note.cover.is_none() && m.kind == MediaKind::Image {
            note.cover = Some(m.hash.clone());
        }
    });
}

/// Import one picked media file into the open editor.
pub fn attach_media_file(mut app: App, path: &str, name: &str) {
    let Some(ed) = app.editor() else { return };
    match storage::import_media(&PathBuf::from(path), name) {
        Ok(m) => {
            if ed.in_vault {
                // Encrypt into the vault: keep media bytes inside VaultMedia and
                // remove the plain copies from the pool.
                let mpath = storage::media_dir().join(m.file_name());
                let data = std::fs::read(&mpath).unwrap_or_default();
                if let Some(mut session) = app.vault_session().map(|s| (*s).clone()) {
                    if !session.content.media.iter().any(|x| x.meta.hash == m.hash) {
                        session
                            .content
                            .media
                            .push(VaultMedia::from_bytes(m.clone(), &data));
                    }
                    if save_vault_content(app, &session.content).is_ok() {
                        app.vault_session.set(Some(Rc::new(session)));
                    }
                }
                let _ = std::fs::remove_file(&mpath);
                let _ =
                    std::fs::remove_file(storage::display_dir().join(format!("{}.jpg", m.hash)));
                let _ = std::fs::remove_file(storage::thumbs_dir().join(format!("{}.jpg", m.hash)));
            }
            append_media_embed(app, &m);
            save_editor(app);
            toast(app, "أُرفق الوسيط بالملاحظة");
        }
        Err(_) => toast(app, "صيغة غير مدعومة أو ملف تالف"),
    }
}

/// Remove an attachment from the open editor note (body embeds stay as
/// missing-media chips until removed by the user).
pub fn remove_attachment_from_editor(mut app: App, hash: &str) {
    editor_update(app, |note| {
        note.attachments.retain(|a| a.hash != hash);
        if note.cover.as_deref() == Some(hash) {
            note.cover = note
                .attachments
                .iter()
                .find(|a| a.kind == MediaKind::Image)
                .map(|a| a.hash.clone());
        }
    });
}

// ----------------------------------------------------------------------
// Alarms (per-note)
// ----------------------------------------------------------------------

/// Apply the alarm draft (in editor) to the editor note.
pub fn save_alarm_draft(mut app: App) {
    let Some(ed) = app.editor() else { return };
    let Some(mut draft) = ed.alarm_draft.clone() else {
        app.sheet.set(Sheet::None);
        return;
    };
    draft.note_id = ed.note.id.clone();
    draft.enabled = true;
    editor_update(app, |note| {
        if let Some(existing) = note.alarms.iter_mut().find(|a| a.id == draft.id) {
            *existing = draft.clone();
        } else {
            note.alarms.push(draft.clone());
        }
    });
    app.sheet.set(Sheet::None);
    save_editor(app);
    storage::reschedule_os_alarms();
}

pub fn delete_alarm_from_editor(mut app: App, alarm_id: &str) {
    editor_update(app, |note| {
        note.alarms.retain(|a| a.id != alarm_id);
    });
    app.sheet.set(Sheet::None);
    save_editor(app);
    storage::reschedule_os_alarms();
}

// ----------------------------------------------------------------------
// Backups
// ----------------------------------------------------------------------

pub fn create_manual_backup(mut app: App) -> Option<SnapshotFileInfo> {
    match storage::create_snapshot(SnapshotKind::Manual, now()) {
        Ok(info) => {
            refresh_backups(app);
            refresh_all(app);
            let size = info.header.as_ref().map(|h| h.note_count).unwrap_or(0);
            toast(app, format!("تم إنشاء نسخة يدوية ({size} ملاحظة)"));
            Some(info)
        }
        Err(_) => {
            toast(app, "تعذّر إنشاء النسخة الاحتياطية");
            None
        }
    }
}

pub fn create_auto_backup_now(mut app: App, kind: SnapshotKind) -> bool {
    match storage::create_snapshot(kind, now()) {
        Ok(_) => {
            refresh_backups(app);
            refresh_all(app);
            true
        }
        Err(_) => false,
    }
}

pub fn delete_backup(mut app: App, file_name: &str) {
    let path = storage::backups_dir().join(file_name);
    let _ = std::fs::remove_file(path);
    storage::gc_media();
    refresh_backups(app);
    toast(app, "تم حذف النسخة");
}

pub fn open_preview_local(mut app: App, file_name: &str) {
    let path = storage::backups_dir().join(file_name);
    match backup::read_snapshot_file(&path) {
        Ok(dec) => {
            app.preview.set(Some(PreviewState {
                decoded: Rc::new(dec),
                source: PreviewSource::Local(file_name.to_string()),
                open_note: None,
                view: EditorView::Preview,
                vault: None,
                query: String::new(),
                scope: NoteScope::Active,
            }));
        }
        Err(_) => toast(app, "تعذّر قراءة ملف النسخة"),
    }
}

pub fn open_preview_decoded(mut app: App, dec: DecodedSnapshot, file_name: &str, imported: bool) {
    app.preview.set(Some(PreviewState {
        decoded: Rc::new(dec),
        source: if imported {
            PreviewSource::Imported(file_name.to_string())
        } else {
            PreviewSource::Local(file_name.to_string())
        },
        open_note: None,
        view: EditorView::Preview,
        vault: None,
        query: String::new(),
        scope: NoteScope::Active,
    }));
}

pub fn close_preview(mut app: App) {
    app.preview.set(None);
}

/// Restore the full snapshot being previewed. Takes a Safety snapshot first.
pub fn restore_previewed_snapshot(mut app: App) -> Result<(), String> {
    let Some(p) = app.preview() else {
        return Err("لا توجد نسخة مفتوحة".to_string());
    };
    // Safety snapshot of the current state first.
    let _ = storage::create_snapshot(SnapshotKind::Safety, now());
    storage::restore_snapshot(&p.decoded).map_err(|e| e.to_string())?;
    // Vault blob changed → lock the session.
    app.vault_session.set(None);
    app.vault_unlock_prompt.set(false);
    app.preview.set(None);
    app.editor.set(None);
    refresh_all(app);
    storage::reschedule_os_alarms();
    Ok(())
}

/// Restore one non-vault note from the previewed snapshot.
pub fn restore_note_from_preview(mut app: App, note_id: &str) -> Result<(), String> {
    let Some(p) = app.preview() else {
        return Err("لا توجد نسخة مفتوحة".to_string());
    };
    let now = now();
    let res = storage::restore_single_note(&p.decoded, note_id, now).map_err(|e| e.to_string())?;
    if res.is_none() {
        return Err("الملاحظة غير موجودة في هذه النسخة".to_string());
    }
    refresh_notes(app);
    refresh_upcoming(app);
    Ok(())
}

/// Restore a vault note from the decrypted preview vault into the live vault.
pub fn restore_vault_note_from_preview(mut app: App, note: &Note) -> Result<(), String> {
    let Some(mut session) = app.vault_session().map(|s| (*s).clone()) else {
        return Err("افتح خزنتك أولاً لاستعادة ملاحظة إليها".to_string());
    };
    let Some(preview) = app.preview() else {
        return Err("لا توجد نسخة مفتوحة".to_string());
    };
    let Some(pv) = preview.vault.clone() else {
        return Err("افتح قفل خزنة النسخة أولاً".to_string());
    };
    let mut copy = note.clone();
    copy.id = new_id();
    copy.vault = true;
    copy.trashed_at = None;
    copy.archived = false;
    copy.created_at = now();
    copy.updated_at = now();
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
    // Copy media bytes from the preview vault.
    for a in &copy.attachments {
        if let Some(vm) = pv.media.iter().find(|m| m.meta.hash == a.hash) {
            if !session.content.media.iter().any(|m| m.meta.hash == a.hash) {
                session.content.media.push(vm.clone());
            }
        }
    }
    session.content.notes.push(copy.clone());
    save_vault_content(app, &session.content)?;
    app.vault_note_count.set(session.content.notes.len());
    app.vault_session.set(Some(Rc::new(session)));
    let _ = storage::store().put_note(&copy);
    refresh_upcoming(app);
    storage::reschedule_os_alarms();
    Ok(())
}

/// Unlock the vault embedded in the previewed snapshot with the PIN.
pub fn preview_unlock_vault(mut app: App, pin: &str) -> Result<(), String> {
    let Some(mut p) = app.preview() else {
        return Err("لا توجد نسخة مفتوحة".to_string());
    };
    let Some(blob) = p.decoded.payload.vault.clone() else {
        return Err("هذه النسخة لا تحتوي خزنة".to_string());
    };
    let key = derive_key(pin, &blob.kdf).map_err(|e| e.to_string())?;
    let json =
        decrypt_with_key(&blob, &key, VAULT_AAD).map_err(|_| "رمز الخزنة غير صحيح".to_string())?;
    let content: VaultContent =
        serde_json::from_slice(&json).map_err(|_| "محتوى الخزنة تالف".to_string())?;
    p.vault = Some(Rc::new(content));
    app.preview.set(Some(p));
    Ok(())
}

// ----------------------------------------------------------------------
// Event pump (called periodically by the ticker)
// ----------------------------------------------------------------------

pub fn process_events(mut app: App) {
    // Toast expiry
    if let Some((_, ts)) = app.toast() {
        if now() - ts > 2600 {
            app.toast.set(None);
        }
    }
    // Auto-save dirty editor
    if let Some(ed) = app.editor() {
        if ed.dirty {
            save_editor(app);
        }
    }
    // File results
    for ev in platform::take_file_events() {
        handle_file_event(app, ev);
    }
    // Biometric results
    for (id, ok) in platform::take_biometric_results() {
        handle_biometric(app, id, ok);
    }
    // Permission results
    for ev in platform::take_permission_events() {
        if let PermissionEvent::Notifications { granted } = ev {
            if !granted {
                toast(app, "لن تظهر إشعارات المنبهات بدون إذن الإشعارات");
            }
        }
    }
    // Intent actions
    for act in platform::take_intent_actions() {
        handle_intent_action(app, act);
    }
}

fn handle_file_event(mut app: App, ev: FileEvent) {
    match ev {
        FileEvent::Picked {
            request_id,
            ok,
            paths,
            names,
        } => {
            let Some(purpose) = take_request(request_id) else {
                return;
            };
            if !ok || paths.is_empty() {
                return;
            }
            match purpose {
                FilePurpose::ImportSnapshot => {
                    let path = &paths[0];
                    match std::fs::read(path) {
                        Ok(bytes) => match storage::import_snapshot_bytes(&bytes) {
                            Ok(dec) => {
                                let name = names
                                    .first()
                                    .cloned()
                                    .unwrap_or_else(|| "نسخة مستوردة".to_string());
                                open_preview_decoded(app, dec, &name, true);
                                toast(app, "فُتحت النسخة — تصفّحها أو استعدها");
                            }
                            Err(_) => toast(app, "الملف ليس نسخة احتياطية صالحة"),
                        },
                        Err(_) => toast(app, "تعذّر قراءة الملف"),
                    }
                }
                FilePurpose::ImportKeepZip => {
                    let path = &paths[0];
                    match storage::import_keep_zip_file(&PathBuf::from(path)) {
                        Ok(sum) => {
                            refresh_notes(app);
                            refresh_templates(app);
                            refresh_upcoming(app);
                            toast(
                                app,
                                format!(
                                    "تم استيراد {} ملاحظة ({} وسائط) من Google Keep",
                                    sum.imported, sum.media_imported
                                ),
                            );
                        }
                        Err(_) => toast(app, "تعذّر استيراد الملف — تأكد أنه ملف Takeout ZIP"),
                    }
                }
                FilePurpose::AttachMedia => {
                    for (p, n) in paths.iter().zip(names.iter()) {
                        attach_media_file(app, p, n);
                    }
                }
                FilePurpose::PickRingtone => {
                    let path = &paths[0];
                    let name = names.first().cloned().unwrap_or_else(|| "نغمة".to_string());
                    if let Ok(bytes) = std::fs::read(path) {
                        let hash = backup::blake3_hex(&bytes);
                        let ext = name
                            .rsplit_once('.')
                            .map(|(_, e)| e.to_ascii_lowercase())
                            .unwrap_or_else(|| "mp3".to_string());
                        let _ = std::fs::create_dir_all(storage::sounds_dir());
                        let file = format!("{hash}.{ext}");
                        if std::fs::write(storage::sounds_dir().join(&file), &bytes).is_ok() {
                            if let Some(mut ed) = app.editor() {
                                if let Some(mut draft) = ed.alarm_draft.clone() {
                                    draft.sound = rnotes_core::model::AlarmSound::Custom {
                                        hash: file,
                                        name: name.clone(),
                                    };
                                    ed.alarm_draft = Some(draft);
                                    app.editor.set(Some(ed));
                                    toast(app, format!("النغمة: {name}"));
                                }
                            }
                        }
                    }
                }
                FilePurpose::ExportSnapshotBundle { .. } => {
                    // handled by Saved event
                }
                FilePurpose::ExportNoteMd { .. } | FilePurpose::ExportNoteZip { .. } => {}
            }
        }
        FileEvent::Saved {
            request_id,
            ok,
            path,
        } => {
            let Some(purpose) = take_request(request_id) else {
                return;
            };
            if !ok {
                toast(app, "أُلغي الحفظ");
                return;
            }
            let where_ = path.unwrap_or_default();
            match purpose {
                FilePurpose::ExportSnapshotBundle { .. } => {
                    toast(app, "تم تصدير النسخة الكاملة ✓");
                    let _ = where_;
                }
                FilePurpose::ExportNoteMd { .. } | FilePurpose::ExportNoteZip { .. } => {
                    toast(app, "تم تصدير الملاحظة ✓");
                }
                _ => {}
            }
        }
    }
}

fn handle_intent_action(mut app: App, act: IntentAction) {
    match act {
        IntentAction::OpenNote(id) => {
            refresh_all(app);
            open_editor_existing(app, &id);
        }
        IntentAction::NewNoteFromShare { text } => {
            refresh_all(app);
            open_editor_new(app, false);
            editor_update(app, |n| {
                n.body = text.clone();
            });
            save_editor(app);
        }
        IntentAction::IncomingFiles { paths, names } => {
            for (p, n) in paths.iter().zip(names.iter()) {
                let lower = n.to_ascii_lowercase();
                if lower.ends_with(".rnotes") {
                    if let Ok(bytes) = std::fs::read(p) {
                        if let Ok(dec) = storage::import_snapshot_bytes(&bytes) {
                            open_preview_decoded(app, dec, n, true);
                        } else {
                            toast(app, "ملف النسخة غير صالح");
                        }
                    }
                } else if lower.ends_with(".zip") {
                    if let Ok(sum) = storage::import_keep_zip_file(&PathBuf::from(p)) {
                        refresh_notes(app);
                        toast(app, format!("تم استيراد {} ملاحظة", sum.imported));
                    }
                } else if storage::media_kind_for_name(n).is_some() {
                    // Attach shared media to a new note.
                    if app.editor().is_none() {
                        open_editor_new(app, false);
                    }
                    attach_media_file(app, p, n);
                }
            }
        }
        IntentAction::OpenScreen(s) => {
            if let Some(msg) = s.strip_prefix("toast:") {
                toast(app, msg);
            } else {
                match s.as_str() {
                    "backups" => app.screen.set(Screen::Backups),
                    "vault" => app.screen.set(Screen::Vault),
                    "settings" => app.screen.set(Screen::Settings),
                    "upcoming" => app.screen.set(Screen::Upcoming),
                    _ => app.screen.set(Screen::Home),
                }
            }
        }
        IntentAction::BackPressed => back_navigation(app),
    }
}

/// Whether the UI is at its root (Home, nothing open). The hardware back
/// button exits the app only from here.
pub fn is_at_root(app: App) -> bool {
    let onboarding = !app.settings().onboarding_done;
    if onboarding {
        return false;
    }
    if app.lightbox.read().is_some() {
        return false;
    }
    if app.template_edit.read().is_some() {
        return false;
    }
    if app.sheet() != Sheet::None {
        return false;
    }
    if app.editor.read().is_some() {
        return false;
    }
    if app.preview.read().is_some() {
        return false;
    }
    app.screen() == Screen::Home
}

/// Handle a back press: close the topmost overlay, go back inside the
/// preview, return to the Home tab, or (at root) do nothing (Kotlin finishes
/// the activity in that case).
pub fn back_navigation(mut app: App) {
    if app.lightbox.read().is_some() {
        app.lightbox.set(None);
        return;
    }
    if app.template_edit.read().is_some() {
        app.template_edit.set(None);
        return;
    }
    if app.sheet.read().clone() != Sheet::None {
        app.sheet.set(Sheet::None);
        return;
    }
    if app.editor.read().is_some() {
        close_editor(app);
        return;
    }
    if let Some(mut p) = app.preview() {
        if p.open_note.is_some() {
            p.open_note = None;
            app.preview.set(Some(p));
            return;
        }
        if !p.query.is_empty() {
            p.query = String::new();
            app.preview.set(Some(p));
            return;
        }
        app.preview.set(None);
        return;
    }
    if app.screen() != Screen::Home {
        app.screen.set(Screen::Home);
    }
}

/// Persist a new UI language (`ar` or `en`).
pub fn set_locale(app: App, locale: &str) {
    let mut s = app.settings();
    s.locale = if locale == "en" {
        "en".to_string()
    } else {
        "ar".to_string()
    };
    save_settings(app, s);
}
