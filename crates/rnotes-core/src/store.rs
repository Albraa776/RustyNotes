//! Persistent storage backed by [`redb`] (pure-Rust embedded ACID database).
//!
//! All non-vault notes, settings, templates, the alarm index and the encrypted
//! vault blob are stored in a single `rnotes.redb` file.

use std::path::{Path, PathBuf};

use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::alarm::{next_trigger, AlarmIndexEntry};
use crate::crypto::EncryptedBlob;
use crate::error::{CoreError, Result};
use crate::markup;
use crate::model::{now_ms, Alarm, Note, Template};
use crate::settings::AppSettings;
use crate::templates::builtin_templates;

type BytesTable = TableDefinition<'static, &'static str, &'static [u8]>;

const NOTES: BytesTable = TableDefinition::new("notes");
const META: BytesTable = TableDefinition::new("meta");
const TEMPLATES: BytesTable = TableDefinition::new("templates");
const ALARMS: BytesTable = TableDefinition::new("alarms");
const VAULT: BytesTable = TableDefinition::new("vault");

const KEY_SETTINGS: &str = "settings";
const KEY_SCHEMA: &str = "schema_version";
const VAULT_KEY: &str = "blob";

/// An alarm whose note exists in the store, together with its next trigger.
#[derive(Clone, Debug, PartialEq)]
pub struct UpcomingAlarm {
    pub alarm: Alarm,
    pub vault: bool,
    /// Next trigger time strictly after the requested `now`.
    pub trigger_ms: i64,
}

/// Aggregate statistics for the stats screen.
#[derive(Clone, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct StoreStats {
    pub active_notes: usize,
    pub archived_notes: usize,
    pub trashed_notes: usize,
    pub pinned_notes: usize,
    pub labels: usize,
    pub checklists: usize,
    pub notes_with_media: usize,
    pub total_words: usize,
    pub active_alarms: usize,
}

/// The main RustyNotes store.
pub struct Store {
    db: Database,
    path: PathBuf,
}

impl Store {
    /// Open (or create) the database file at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let db = Database::create(&path)?;
        // Ensure all tables exist.
        let wtx = db.begin_write()?;
        {
            let _ = wtx.open_table(NOTES)?;
            let mut meta = wtx.open_table(META)?;
            if meta.get(KEY_SCHEMA)?.is_none() {
                let v = serde_json::to_vec(&crate::DB_SCHEMA_VERSION)?;
                meta.insert(KEY_SCHEMA, v.as_slice())?;
            }
            let _ = wtx.open_table(TEMPLATES)?;
            let _ = wtx.open_table(ALARMS)?;
            let _ = wtx.open_table(VAULT)?;
        }
        wtx.commit()?;
        Ok(Self { db, path })
    }

    /// Path of the underlying database file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    // ------------------------------------------------------------------
    // Low-level helpers
    // ------------------------------------------------------------------

    fn put_raw(&self, table: BytesTable, key: &str, value: &[u8]) -> Result<()> {
        let wtx = self.db.begin_write()?;
        {
            let mut t = wtx.open_table(table)?;
            t.insert(key, value)?;
        }
        wtx.commit()?;
        Ok(())
    }

    fn get_raw(&self, table: BytesTable, key: &str) -> Result<Option<Vec<u8>>> {
        let rtx = self.db.begin_read()?;
        let t = rtx.open_table(table)?;
        let out = t.get(key)?.map(|v| v.value().to_vec());
        Ok(out)
    }

    fn remove_raw(&self, table: BytesTable, key: &str) -> Result<bool> {
        let wtx = self.db.begin_write()?;
        let existed;
        {
            let mut t = wtx.open_table(table)?;
            existed = t.remove(key)?.is_some();
        }
        wtx.commit()?;
        Ok(existed)
    }

    fn list_raw(&self, table: BytesTable) -> Result<Vec<(String, Vec<u8>)>> {
        let rtx = self.db.begin_read()?;
        let t = rtx.open_table(table)?;
        let mut out = Vec::new();
        for item in t.iter()? {
            let (k, v) = item?;
            out.push((k.value().to_string(), v.value().to_vec()));
        }
        Ok(out)
    }

    fn put_json<T: Serialize>(&self, table: BytesTable, key: &str, value: &T) -> Result<()> {
        let bytes = serde_json::to_vec(value)?;
        self.put_raw(table, key, &bytes)
    }

    fn get_json<T: DeserializeOwned>(&self, table: BytesTable, key: &str) -> Result<Option<T>> {
        match self.get_raw(table, key)? {
            Some(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            None => Ok(None),
        }
    }

    // ------------------------------------------------------------------
    // Settings
    // ------------------------------------------------------------------

    /// Load application settings (returns defaults when nothing is stored).
    pub fn load_settings(&self) -> Result<AppSettings> {
        Ok(self
            .get_json::<AppSettings>(META, KEY_SETTINGS)?
            .unwrap_or_default())
    }

    /// Persist application settings.
    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        self.put_json(META, KEY_SETTINGS, settings)
    }

    // ------------------------------------------------------------------
    // Notes
    // ------------------------------------------------------------------

    /// List every note (active, archived and trashed; never vault notes).
    pub fn list_notes(&self) -> Result<Vec<Note>> {
        let mut notes = Vec::new();
        for (_, bytes) in self.list_raw(NOTES)? {
            let note: Note = serde_json::from_slice(&bytes)?;
            notes.push(note);
        }
        Ok(notes)
    }

    /// Fetch a single note by id.
    pub fn get_note(&self, id: &str) -> Result<Option<Note>> {
        self.get_json::<Note>(NOTES, id)
    }

    /// Insert or update a note and refresh its entries in the alarm index.
    pub fn put_note(&self, note: &Note) -> Result<()> {
        let bytes = serde_json::to_vec(note)?;
        let wtx = self.db.begin_write()?;
        {
            let mut notes = wtx.open_table(NOTES)?;
            notes.insert(note.id.as_str(), bytes.as_slice())?;
            let mut alarms = wtx.open_table(ALARMS)?;
            // Remove stale alarm-index entries of this note.
            let mut to_remove: Vec<String> = Vec::new();
            for item in alarms.iter()? {
                let (k, v) = item?;
                if let Ok(entry) = serde_json::from_slice::<AlarmIndexEntry>(v.value()) {
                    if entry.alarm.note_id == note.id {
                        to_remove.push(k.value().to_string());
                    }
                }
            }
            for k in to_remove {
                alarms.remove(k.as_str())?;
            }
            // Re-insert current alarms.
            for alarm in &note.alarms {
                let entry = AlarmIndexEntry {
                    alarm: alarm.clone(),
                    vault: note.vault,
                    next_trigger_ms: None,
                };
                let v = serde_json::to_vec(&entry)?;
                alarms.insert(alarm.id.as_str(), v.as_slice())?;
            }
        }
        wtx.commit()?;
        Ok(())
    }

    /// Permanently delete a note (and its alarm index entries).
    pub fn delete_note(&self, id: &str) -> Result<Option<Note>> {
        let existing = self.get_note(id)?;
        let wtx = self.db.begin_write()?;
        {
            let mut notes = wtx.open_table(NOTES)?;
            notes.remove(id)?;
            let mut alarms = wtx.open_table(ALARMS)?;
            let mut to_remove: Vec<String> = Vec::new();
            for item in alarms.iter()? {
                let (k, v) = item?;
                if let Ok(entry) = serde_json::from_slice::<AlarmIndexEntry>(v.value()) {
                    if entry.alarm.note_id == id {
                        to_remove.push(k.value().to_string());
                    }
                }
            }
            for k in to_remove {
                alarms.remove(k.as_str())?;
            }
        }
        wtx.commit()?;
        Ok(existing)
    }

    /// Next free manual-sort position (places new notes on top).
    pub fn next_position(&self) -> Result<f64> {
        let notes = self.list_notes()?;
        let max = notes.iter().map(|n| n.position).fold(0.0f64, f64::max);
        Ok(max + 1.0)
    }

    /// Move a note to the trash (`trashed = true`) or restore it.
    pub fn set_trashed(&self, id: &str, trashed: bool, now: i64) -> Result<Option<Note>> {
        let Some(mut note) = self.get_note(id)? else {
            return Ok(None);
        };
        note.trashed_at = if trashed { Some(now) } else { None };
        note.updated_at = now;
        self.put_note(&note)?;
        Ok(Some(note))
    }

    /// Archive or unarchive a note.
    pub fn set_archived(&self, id: &str, archived: bool, now: i64) -> Result<Option<Note>> {
        let Some(mut note) = self.get_note(id)? else {
            return Ok(None);
        };
        note.archived = archived;
        note.updated_at = now;
        self.put_note(&note)?;
        Ok(Some(note))
    }

    /// Pin or unpin a note.
    pub fn set_pinned(&self, id: &str, pinned: bool, now: i64) -> Result<Option<Note>> {
        let Some(mut note) = self.get_note(id)? else {
            return Ok(None);
        };
        note.pinned = pinned;
        note.updated_at = now;
        self.put_note(&note)?;
        Ok(Some(note))
    }

    /// Toggle the `index`-th checklist item of a note's Markdown body.
    pub fn toggle_task(&self, id: &str, index: usize, now: i64) -> Result<Option<Note>> {
        let Some(mut note) = self.get_note(id)? else {
            return Ok(None);
        };
        let Some(new_body) = markup::toggle_checklist_item(&note.body, index) else {
            return Ok(Some(note));
        };
        note.body = new_body;
        note.updated_at = now;
        self.put_note(&note)?;
        Ok(Some(note))
    }

    /// Duplicate a note; the copy is placed on top and marked as newest.
    pub fn duplicate_note(&self, id: &str, now: i64) -> Result<Option<Note>> {
        let Some(src) = self.get_note(id)? else {
            return Ok(None);
        };
        let mut copy = src.clone();
        copy.id = crate::model::new_id();
        copy.position = self.next_position()?;
        copy.created_at = now;
        copy.updated_at = now;
        copy.trashed_at = None;
        copy.archived = false;
        // Fresh alarm ids so both notes can have independent alarms.
        copy.alarms = src
            .alarms
            .iter()
            .map(|a| {
                let mut na = a.clone();
                na.id = crate::model::new_id();
                na.note_id = copy.id.clone();
                na
            })
            .collect();
        self.put_note(&copy)?;
        Ok(Some(copy))
    }

    /// Permanently delete all trashed notes whose `trashed_at <= cutoff_ms`.
    /// Returns the deleted notes (so the caller can garbage-collect media).
    pub fn purge_trash(&self, cutoff_ms: i64) -> Result<Vec<Note>> {
        let notes = self.list_notes()?;
        let mut purged = Vec::new();
        for n in notes {
            if let Some(t) = n.trashed_at {
                if t <= cutoff_ms {
                    if let Some(removed) = self.delete_note(&n.id)? {
                        purged.push(removed);
                    }
                }
            }
        }
        Ok(purged)
    }

    /// All labels with their usage counts (active + archived notes), sorted by
    /// count descending then name.
    pub fn all_labels(&self) -> Result<Vec<(String, usize)>> {
        let notes = self.list_notes()?;
        let mut counts: Vec<(String, usize)> = Vec::new();
        for n in &notes {
            if n.is_trashed() {
                continue;
            }
            for l in &n.labels {
                let key = l.trim();
                if key.is_empty() {
                    continue;
                }
                if let Some(e) = counts.iter_mut().find(|(name, _)| name == key) {
                    e.1 += 1;
                } else {
                    counts.push((key.to_string(), 1));
                }
            }
        }
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(counts)
    }

    // ------------------------------------------------------------------
    // Templates
    // ------------------------------------------------------------------

    /// Built-in templates followed by custom templates.
    pub fn all_templates(&self) -> Result<Vec<Template>> {
        let mut out = builtin_templates();
        let mut custom = self.list_custom_templates()?;
        custom.sort_by(|a, b| {
            a.position
                .cmp(&b.position)
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
        out.extend(custom);
        Ok(out)
    }

    /// Only user-created templates.
    pub fn list_custom_templates(&self) -> Result<Vec<Template>> {
        let mut out = Vec::new();
        for (_, bytes) in self.list_raw(TEMPLATES)? {
            let t: Template = serde_json::from_slice(&bytes)?;
            out.push(t);
        }
        Ok(out)
    }

    /// Insert or update a custom template. Built-in templates cannot be
    /// overwritten.
    pub fn put_template(&self, template: &Template) -> Result<()> {
        if template.builtin {
            return Err(CoreError::InvalidInput(
                "cannot_modify_builtin_template".to_string(),
            ));
        }
        self.put_json(TEMPLATES, &template.id, template)
    }

    /// Delete a custom template.
    pub fn delete_template(&self, id: &str) -> Result<bool> {
        self.remove_raw(TEMPLATES, id)
    }

    // ------------------------------------------------------------------
    // Alarms
    // ------------------------------------------------------------------

    /// All alarm index entries (plaintext: alarm scheduling info only).
    pub fn list_alarm_index(&self) -> Result<Vec<AlarmIndexEntry>> {
        let mut out = Vec::new();
        for (_, bytes) in self.list_raw(ALARMS)? {
            let e: AlarmIndexEntry = serde_json::from_slice(&bytes)?;
            out.push(e);
        }
        Ok(out)
    }

    /// Upcoming alarm triggers strictly after `now_ms`, sorted ascending.
    pub fn upcoming_alarms(&self, now_ms: i64) -> Result<Vec<UpcomingAlarm>> {
        let mut out = Vec::new();
        for entry in self.list_alarm_index()? {
            if !entry.alarm.enabled {
                continue;
            }
            if let Some(trigger_ms) = next_trigger(&entry.alarm, now_ms) {
                out.push(UpcomingAlarm {
                    alarm: entry.alarm,
                    vault: entry.vault,
                    trigger_ms,
                });
            }
        }
        out.sort_by_key(|a| a.trigger_ms);
        Ok(out)
    }

    // ------------------------------------------------------------------
    // Vault
    // ------------------------------------------------------------------

    /// The encrypted vault blob, if the vault has been configured.
    pub fn vault_blob(&self) -> Result<Option<EncryptedBlob>> {
        self.get_json::<EncryptedBlob>(VAULT, VAULT_KEY)
    }

    /// Whether a vault PIN has been set up.
    pub fn vault_configured(&self) -> Result<bool> {
        Ok(self.vault_blob()?.is_some())
    }

    /// Store the encrypted vault blob.
    pub fn set_vault_blob(&self, blob: &EncryptedBlob) -> Result<()> {
        self.put_json(VAULT, VAULT_KEY, blob)
    }

    /// Remove the vault blob entirely (used when restoring a snapshot without
    /// a vault, after a safety snapshot has been taken).
    pub fn clear_vault(&self) -> Result<()> {
        self.remove_raw(VAULT, VAULT_KEY)?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Bulk operations (restore / import)
    // ------------------------------------------------------------------

    /// Replace all content (notes, alarms, templates, vault) in one atomic
    /// transaction. Settings are left untouched.
    pub fn replace_content(
        &self,
        notes: &[Note],
        vault_blob: Option<&EncryptedBlob>,
        templates: &[Template],
    ) -> Result<()> {
        let wtx = self.db.begin_write()?;
        {
            // notes + alarms
            {
                let mut t = wtx.open_table(NOTES)?;
                let keys: Vec<String> = t
                    .iter()?
                    .filter_map(|i| i.ok().map(|(k, _)| k.value().to_string()))
                    .collect();
                for k in keys {
                    t.remove(k.as_str())?;
                }
                for n in notes {
                    let bytes = serde_json::to_vec(n)?;
                    t.insert(n.id.as_str(), bytes.as_slice())?;
                }
            }
            {
                let mut t = wtx.open_table(ALARMS)?;
                let keys: Vec<String> = t
                    .iter()?
                    .filter_map(|i| i.ok().map(|(k, _)| k.value().to_string()))
                    .collect();
                for k in keys {
                    t.remove(k.as_str())?;
                }
                for n in notes {
                    for a in &n.alarms {
                        let entry = AlarmIndexEntry {
                            alarm: a.clone(),
                            vault: n.vault,
                            next_trigger_ms: None,
                        };
                        let v = serde_json::to_vec(&entry)?;
                        t.insert(a.id.as_str(), v.as_slice())?;
                    }
                }
            }
            // templates
            {
                let mut t = wtx.open_table(TEMPLATES)?;
                let keys: Vec<String> = t
                    .iter()?
                    .filter_map(|i| i.ok().map(|(k, _)| k.value().to_string()))
                    .collect();
                for k in keys {
                    t.remove(k.as_str())?;
                }
                for tpl in templates {
                    if tpl.builtin {
                        continue;
                    }
                    let bytes = serde_json::to_vec(tpl)?;
                    t.insert(tpl.id.as_str(), bytes.as_slice())?;
                }
            }
            // vault
            {
                let mut t = wtx.open_table(VAULT)?;
                t.remove(VAULT_KEY)?;
                if let Some(blob) = vault_blob {
                    let bytes = serde_json::to_vec(blob)?;
                    t.insert(VAULT_KEY, bytes.as_slice())?;
                }
            }
        }
        wtx.commit()?;
        Ok(())
    }

    /// Insert notes without deleting existing ones (used by importers).
    /// Existing notes with the same id are overwritten. Returns the number of
    /// notes written.
    pub fn import_notes(&self, notes: &[Note]) -> Result<usize> {
        for n in notes {
            self.put_note(n)?;
        }
        Ok(notes.len())
    }

    // ------------------------------------------------------------------
    // Stats
    // ------------------------------------------------------------------

    /// Compute aggregate statistics over the stored notes.
    pub fn stats(&self) -> Result<StoreStats> {
        let notes = self.list_notes()?;
        let now = now_ms();
        let mut s = StoreStats::default();
        let mut labels: Vec<String> = Vec::new();
        for n in &notes {
            if n.is_trashed() {
                s.trashed_notes += 1;
            } else if n.archived {
                s.archived_notes += 1;
            } else {
                s.active_notes += 1;
                if n.pinned {
                    s.pinned_notes += 1;
                }
            }
            if !n.is_trashed() {
                for l in &n.labels {
                    if !labels.contains(l) {
                        labels.push(l.clone());
                    }
                }
                if markup::has_checklist(&n.body) {
                    s.checklists += 1;
                }
                if !n.attachments.is_empty() {
                    s.notes_with_media += 1;
                }
                s.total_words += markup::word_count(&n.body) + markup::word_count(&n.title);
                s.active_alarms += n
                    .alarms
                    .iter()
                    .filter(|a| a.enabled && next_trigger(a, now).is_some())
                    .count();
            }
        }
        s.labels = labels.len();
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Alarm;
    use crate::settings::{BackupFrequency, ThemeId};
    use tempfile::tempdir;

    fn open_temp() -> (Store, tempfile::TempDir) {
        let dir = tempdir().unwrap();
        let store = Store::open(dir.path().join("rnotes.redb")).unwrap();
        (store, dir)
    }

    fn sample_note(title: &str) -> Note {
        let mut n = Note::new(1000, 1.0);
        n.title = title.to_string();
        n.body = format!("محتوى {title}");
        n
    }

    #[test]
    fn notes_crud_roundtrip() {
        let (store, _dir) = open_temp();
        let mut n = sample_note("الأولى");
        n.labels.push("عمل".into());
        n.alarms.push(Alarm::once(&n.id, 9_999_999_999_999));
        store.put_note(&n).unwrap();

        assert_eq!(store.list_notes().unwrap().len(), 1);
        let got = store.get_note(&n.id).unwrap().unwrap();
        assert_eq!(got, n);

        // update
        let mut n2 = got.clone();
        n2.body = "محتوى جديد".into();
        store.put_note(&n2).unwrap();
        assert_eq!(store.get_note(&n.id).unwrap().unwrap().body, "محتوى جديد");

        // delete
        let removed = store.delete_note(&n.id).unwrap().unwrap();
        assert_eq!(removed.id, n.id);
        assert!(store.get_note(&n.id).unwrap().is_none());
        assert!(store.list_alarm_index().unwrap().is_empty());
    }

    #[test]
    fn reopen_persists_data() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("rnotes.redb");
        {
            let store = Store::open(&path).unwrap();
            let mut s = store.load_settings().unwrap();
            s.theme = ThemeId::Paper;
            store.save_settings(&s).unwrap();
            store.put_note(&sample_note("دائمة")).unwrap();
        }
        let store = Store::open(&path).unwrap();
        assert_eq!(store.load_settings().unwrap().theme, ThemeId::Paper);
        assert_eq!(store.list_notes().unwrap().len(), 1);
    }

    #[test]
    fn trash_archive_pin_and_purge() {
        let (store, _dir) = open_temp();
        let a = sample_note("أ");
        store.put_note(&a).unwrap();

        store.set_trashed(&a.id, true, 500).unwrap();
        assert!(store.get_note(&a.id).unwrap().unwrap().is_trashed());
        // Purge only removes notes trashed before the cutoff.
        assert!(store.purge_trash(499).unwrap().is_empty());
        let purged = store.purge_trash(500).unwrap();
        assert_eq!(purged.len(), 1);
        assert!(store.list_notes().unwrap().is_empty());

        let b = sample_note("ب");
        store.put_note(&b).unwrap();
        store.set_archived(&b.id, true, 600).unwrap();
        store.set_pinned(&b.id, true, 601).unwrap();
        let nb = store.get_note(&b.id).unwrap().unwrap();
        assert!(nb.archived && nb.pinned);
    }

    #[test]
    fn duplicate_note_gives_new_ids() {
        let (store, _dir) = open_temp();
        let mut n = sample_note("أصلية");
        n.alarms.push(Alarm::once(n.id.clone(), 12345));
        store.put_note(&n).unwrap();
        let copy = store.duplicate_note(&n.id, 2000).unwrap().unwrap();
        assert_ne!(copy.id, n.id);
        assert_ne!(copy.alarms[0].id, n.alarms[0].id);
        assert_eq!(copy.alarms[0].note_id, copy.id);
        assert_eq!(copy.position, n.position + 1.0);
        assert_eq!(store.list_notes().unwrap().len(), 2);
    }

    #[test]
    fn toggle_task_updates_body_in_store() {
        let (store, _dir) = open_temp();
        let mut n = sample_note("مهام");
        n.body = "- [ ] واحد\n- [ ] اثنان".into();
        store.put_note(&n).unwrap();
        let updated = store.toggle_task(&n.id, 1, 5000).unwrap().unwrap();
        assert!(updated.body.contains("- [x] اثنان"));
        assert_eq!(store.get_note(&n.id).unwrap().unwrap().body, updated.body);
    }

    #[test]
    fn labels_counted_excluding_trash() {
        let (store, _dir) = open_temp();
        let mut a = sample_note("a");
        a.labels = vec!["عمل".into(), "مهم".into()];
        let mut b = sample_note("b");
        b.labels = vec!["عمل".into()];
        let mut c = sample_note("c");
        c.labels = vec!["عمل".into()];
        c.trashed_at = Some(1);
        store.put_note(&a).unwrap();
        store.put_note(&b).unwrap();
        store.put_note(&c).unwrap();
        let labels = store.all_labels().unwrap();
        assert_eq!(labels[0], ("عمل".to_string(), 2));
    }

    #[test]
    fn templates_builtin_and_custom() {
        let (store, _dir) = open_temp();
        let all = store.all_templates().unwrap();
        assert_eq!(all.len(), 8);
        let now = now_ms();
        let t = Template {
            id: "custom-1".into(),
            name: "قالبي".into(),
            icon: "⭐".into(),
            body: "- [ ] مهمة".into(),
            title: "عنوان".into(),
            labels: vec!["شخصي".into()],
            color: "blue".into(),
            builtin: false,
            position: 100,
            created_at: now,
            updated_at: now,
        };
        store.put_template(&t).unwrap();
        assert_eq!(store.all_templates().unwrap().len(), 9);
        assert_eq!(
            store.all_templates().unwrap().last().unwrap().id,
            "custom-1"
        );

        // Built-in templates cannot be modified.
        let mut builtin = builtin_templates().remove(0);
        assert!(store.put_template(&builtin).is_err());
        builtin.builtin = false;
        store.put_template(&builtin).unwrap();
        assert_eq!(store.all_templates().unwrap().len(), 10);
        assert!(store.delete_template(&builtin.id).unwrap());

        assert!(store.delete_template("custom-1").unwrap());
        assert_eq!(store.all_templates().unwrap().len(), 8);
    }

    #[test]
    fn upcoming_alarms_sorted() {
        let (store, _dir) = open_temp();
        let now = now_ms();
        let mut a = sample_note("a");
        a.alarms.push(Alarm::once(&a.id, now + 60_000));
        let mut b = sample_note("b");
        b.alarms.push(Alarm::once(&b.id, now + 30_000));
        let mut off = Alarm::once("c", now + 10_000);
        off.enabled = false;
        let mut c = sample_note("c");
        c.alarms.push(off);
        store.put_note(&a).unwrap();
        store.put_note(&b).unwrap();
        store.put_note(&c).unwrap();
        let up = store.upcoming_alarms(now).unwrap();
        assert_eq!(up.len(), 2);
        assert!(up[0].trigger_ms < up[1].trigger_ms);
        assert_eq!(up[0].alarm.note_id, b.id);
    }

    #[test]
    fn vault_blob_and_replace_content() {
        let (store, _dir) = open_temp();
        let content = crate::vault::VaultContent::default();
        let blob = content.encrypt("123456789").unwrap();
        store.set_vault_blob(&blob).unwrap();
        assert!(store.vault_configured().unwrap());
        assert_eq!(store.vault_blob().unwrap().unwrap(), blob);

        let n = sample_note("مستعادة");
        let now = now_ms();
        let tpl = Template {
            id: "t1".into(),
            name: "ق".into(),
            icon: "".into(),
            body: "".into(),
            title: "".into(),
            labels: vec![],
            color: "default".into(),
            builtin: false,
            position: 1,
            created_at: now,
            updated_at: now,
        };
        store
            .replace_content(std::slice::from_ref(&n), None, std::slice::from_ref(&tpl))
            .unwrap();
        let notes = store.list_notes().unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].id, n.id);
        assert!(store.vault_blob().unwrap().is_none());
        let custom = store.list_custom_templates().unwrap();
        assert_eq!(custom.len(), 1);
        assert_eq!(custom[0].id, "t1");
    }

    #[test]
    fn stats_are_consistent() {
        let (store, _dir) = open_temp();
        let mut a = sample_note("a");
        a.body = "- [ ] مهمة\nكلمات إضافية".into();
        a.labels = vec!["عمل".into()];
        a.pinned = true;
        a.alarms.push(Alarm::once(&a.id, now_ms() + 100_000));
        let mut b = sample_note("b");
        b.archived = true;
        let mut c = sample_note("c");
        c.trashed_at = Some(1);
        store.put_note(&a).unwrap();
        store.put_note(&b).unwrap();
        store.put_note(&c).unwrap();
        let s = store.stats().unwrap();
        assert_eq!(s.active_notes, 1);
        assert_eq!(s.archived_notes, 1);
        assert_eq!(s.trashed_notes, 1);
        assert_eq!(s.pinned_notes, 1);
        assert_eq!(s.labels, 1);
        assert_eq!(s.checklists, 1);
        assert_eq!(s.active_alarms, 1);
        assert!(s.total_words >= 2);
    }

    #[test]
    fn backup_settings_roundtrip() {
        let (store, _dir) = open_temp();
        let mut s = store.load_settings().unwrap();
        s.backup.enabled = true;
        s.backup.frequency = BackupFrequency::Weekly;
        store.save_settings(&s).unwrap();
        let back = store.load_settings().unwrap();
        assert_eq!(back.backup.frequency, BackupFrequency::Weekly);
    }
}
