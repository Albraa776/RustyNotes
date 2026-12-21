//! Backups screen, full-UI snapshot preview, and backup export sheet.

use dioxus::prelude::*;
use rnotes_core::backup::{SnapshotHeader, SnapshotKind};
use rnotes_core::markup;
use rnotes_core::model::Note;
use rnotes_core::search::NoteScope;

use crate::state::{self, App, EditorView, PreviewState, Sheet};
use crate::storage;
use crate::ui::home::NoteCard;
use crate::ui::{Icon, MarkdownView, SheetShell};

#[component]
pub fn BackupsView() -> Element {
    let mut app = use_context::<App>();
    let _tick = app.tick();
    let files = app.backup_files();
    let settings = app.settings();
    let now = state::now();
    let next = storage::next_backup_time(&settings, now);
    let total_size: u64 = files.iter().map(|f| f.size).sum();
    let freq = storage::frequency_label_ar(settings.backup.frequency);
    let enabled = settings.backup.enabled;
    let auto_label = if enabled {
        format!("النسخ التلقائي: {freq}")
    } else {
        "النسخ التلقائي متوقف".to_string()
    };
    let last_auto = settings
        .backup
        .last_auto_at
        .map(state::fmt_dt)
        .unwrap_or_else(|| "لم تتم بعد".to_string());
    let next_label = next
        .map(|t| format!("{} ({})", state::fmt_dt(t), state::fmt_countdown(t, now)))
        .unwrap_or_else(|| "غير مجدولة".to_string());
    let total_label = storage::human_size(total_size);
    let count = files.len();

    rsx! {
        div { class: "screen backups",
            header { class: "topbar",
                div { class: "brand", span { class: "brand-title", "النسخ الاحتياطي" } }
                div { class: "topbar-actions",
                    button {
                        class: "icon-btn",
                        title: "استيراد ملف نسخة",
                        onclick: move |_| {
                            state::start_import_snapshot();
                            state::toast(app, "اختر ملف ‎.rnotes‎");
                        },
                        Icon { name: "import", size: 21 }
                    }
                    button {
                        class: "icon-btn accent",
                        title: "إنشاء نسخة الآن",
                        onclick: move |_| {
                            state::create_manual_backup(app);
                        },
                        Icon { name: "plus", size: 22 }
                    }
                }
            }

            div { class: "notes-scroll",
                // Summary card
                div { class: "backup-card",
                    div { class: "backup-card-head",
                        span { class: if enabled { "status-dot on" } else { "status-dot" } }
                        strong { "{auto_label}" }
                        button { class: "link-btn", onclick: move |_| app.screen.set(state::Screen::Settings), "تعديل الجدول" }
                    }
                    div { class: "backup-stats",
                        div { class: "bstat", span { class: "bstat-label", "آخر نسخة" } span { class: "bstat-value", "{last_auto}" } }
                        div { class: "bstat", span { class: "bstat-label", "النسخة القادمة" } span { class: "bstat-value", "{next_label}" } }
                        div { class: "bstat", span { class: "bstat-label", "عدد النسخ" } span { class: "bstat-value", "{count}" } }
                        div { class: "bstat", span { class: "bstat-label", "إجمالي الحجم" } span { class: "bstat-value", "{total_label}" } }
                    }
                    div { class: "backup-card-actions",
                        button {
                            class: "btn btn-primary btn-small",
                            onclick: move |_| app.sheet.set(Sheet::BackupExport),
                            Icon { name: "export", size: 15 }
                            "تصدير نسخة كاملة"
                        }
                        button {
                            class: "btn btn-small",
                            onclick: move |_| {
                                state::start_import_keep_zip();
                                state::toast(app, "اختر ملف Google Takeout ZIP");
                            },
                            Icon { name: "import", size: 15 }
                            "استيراد من Google Keep"
                        }
                    }
                }

                div { class: "info-strip",
                    Icon { name: "info", size: 15 }
                    span { "كل نسخة ملف ‎.rnotes‎ مستقل يحتوي كل ملاحظاتك (وخزنتك مشفّرة). الوسائط تُحفظ مرة واحدة فقط، وزر «تصدير نسخة كاملة» يجمعها في ملف واحد للنقل لأي جهاز." }
                }

                if files.is_empty() {
                    div { class: "empty-state",
                        div { class: "empty-icon", Icon { name: "save", size: 42 } }
                        p { class: "empty-title", "لا توجد نسخ احتياطية بعد" }
                        p { class: "empty-sub", "اضغط + لإنشاء أول نسخة، أو فعّل النسخ التلقائي من الإعدادات." }
                    }
                } else {
                    div { class: "backup-list",
                        for f in files.iter() {
                            BackupRow {
                                key: "{f.file_name}",
                                file_name: f.file_name.clone(),
                                size: f.size,
                                header: f.header.clone(),
                                exists: matches!(f.header, Some(_)),
                            }
                        }
                    }
                }
                div { class: "scroll-spacer" }
            }
        }
    }
}

#[component]
fn BackupRow(
    file_name: String,
    size: u64,
    header: Option<SnapshotHeader>,
    exists: bool,
) -> Element {
    let mut app = use_context::<App>();
    let _ = exists;
    let mut confirm_del = use_signal(|| false);
    let (kind, when, notes, media, vault, archived, trashed, created) = match &header {
        Some(h) => (
            h.kind,
            state::fmt_dt(h.created_at),
            h.note_count,
            h.media_count,
            h.vault_present,
            h.archived_count,
            h.trashed_count,
            h.created_at,
        ),
        None => (
            SnapshotKind::Manual,
            "ملف تالف أو غير معروف".to_string(),
            0,
            0,
            false,
            0,
            0,
            0,
        ),
    };
    let kind_ar = kind.name_ar();
    let kind_cls = format!("kind-badge kind-{}", kind.key());
    let size_label = storage::human_size(size);
    let notes_label = format!("{notes} ملاحظة");
    let archived_label = format!(" • {archived} مؤرشف");
    let trashed_label = format!(" • {trashed} مهملات");
    let media_label = format!(" • {media} وسائط");
    let fname_open = file_name.clone();
    let fname_del = file_name.clone();
    let valid = header.is_some();
    let _ = (archived, trashed, created);
    let can_restore = valid;
    let del = confirm_del();

    rsx! {
        div { class: "backup-row",
            button {
                class: "backup-main",
                disabled: !can_restore,
                onclick: move |_| state::open_preview_local(app, &fname_open),
                div { class: "backup-row-top",
                    span { class: "{kind_cls}", "{kind_ar}" }
                    span { class: "backup-when", "{when}" }
                    span { class: "backup-size", "{size_label}" }
                }
                div { class: "backup-row-meta",
                    span { "{notes_label}" }
                    if archived > 0 { span { "{archived_label}" } }
                    if trashed > 0 { span { "{trashed_label}" } }
                    if media > 0 { span { "{media_label}" } }
                    if vault { span { " • 🔐 خزنة" } }
                }
            }
            if del {
                button {
                    class: "quick-btn danger",
                    onclick: move |_| {
                        state::delete_backup(app, &fname_del);
                        confirm_del.set(false);
                    },
                    "تأكيد الحذف"
                }
                button { class: "quick-btn", onclick: move |_| confirm_del.set(false), "إلغاء" }
            } else {
                button {
                    class: "icon-btn small",
                    title: "حذف النسخة",
                    onclick: move |_| confirm_del.set(true),
                    Icon { name: "trash", size: 17 }
                }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Backup export sheet
// ----------------------------------------------------------------------

#[component]
pub fn BackupExportSheet() -> Element {
    let mut app = use_context::<App>();
    rsx! {
        SheetShell {
            title: "تصدير نسخة كاملة".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),
            p { class: "muted-note", "سجّل «حفظ باسم» ثم اختر مكاناً (الملفات، Google Drive، أي تطبيق…). الملف الناتج مستقل تماماً ويمكن فتحه على أي هاتف فيه RustyNotes." }
            div { class: "action-list",
                button {
                    class: "sheet-row",
                    onclick: move |_| {
                        app.sheet.set(Sheet::None);
                        state::start_export_snapshot(SnapshotKind::Manual, true);
                        state::toast(app, "اختر مكان حفظ ملف النسخة");
                    },
                    Icon { name: "export", size: 20 }
                    span { class: "sheet-row-label", "النسخة الكاملة (بدون فيديو — الأخف)" }
                }
                button {
                    class: "sheet-row",
                    onclick: move |_| {
                        app.sheet.set(Sheet::None);
                        state::start_export_snapshot(SnapshotKind::Manual, false);
                        state::toast(app, "اختر مكان حفظ ملف النسخة");
                    },
                    Icon { name: "export", size: 20 }
                    span { class: "sheet-row-label", "النسخة الكاملة مع كل الوسائط (بما فيها الفيديو)" }
                }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Full-UI snapshot preview overlay
// ----------------------------------------------------------------------

#[component]
pub fn PreviewOverlay() -> Element {
    let mut app = use_context::<App>();
    let Some(p) = app.preview() else {
        return rsx! {};
    };
    if let Some(note_id) = p.open_note.clone() {
        return rsx! { PreviewNoteView { note_id } };
    }
    let header = p.decoded.header.clone();
    let payload = p.decoded.payload.clone();
    let source_name = match &p.source {
        state::PreviewSource::Local(n) | state::PreviewSource::Imported(n) => n.clone(),
    };
    let scope = p.scope;
    let query = p.query.clone();
    let mut f = rnotes_core::search::NoteFilter::default();
    f.scope = scope;
    let list: Vec<Note> = rnotes_core::search::search_notes(
        &payload.notes,
        &query,
        &f,
        rnotes_core::settings::SortMode::UpdatedDesc,
    )
    .into_iter()
    .cloned()
    .collect();
    let active_count = payload
        .notes
        .iter()
        .filter(|n| !n.is_trashed() && !n.archived)
        .count();
    let archived_count = payload
        .notes
        .iter()
        .filter(|n| !n.is_trashed() && n.archived)
        .count();
    let trash_count = payload.notes.iter().filter(|n| n.is_trashed()).count();
    let count_label = format!("{} ملاحظة", payload.notes.len());
    let when = state::fmt_dt(header.created_at);
    let kind_ar = header.kind.name_ar();
    let preview_eyebrow = format!("معاينة نسخة احتياطية • {kind_ar}");
    let vault_present = payload.vault.is_some();
    let vault_unlocked = p.vault.is_some();
    let vault_notes: Vec<Note> = p
        .vault
        .as_ref()
        .map(|v| {
            let mut vf = rnotes_core::search::NoteFilter::default();
            vf.scope = NoteScope::Active;
            rnotes_core::search::search_notes(
                &v.notes,
                &query,
                &vf,
                rnotes_core::settings::SortMode::UpdatedDesc,
            )
            .into_iter()
            .cloned()
            .collect()
        })
        .unwrap_or_default();
    let mut confirm_restore = use_signal(|| false);
    let restoring = confirm_restore();

    let mut cols: Vec<Vec<Note>> = vec![Vec::new(), Vec::new()];
    for (i, n) in list.iter().enumerate() {
        cols[i % 2].push(n.clone());
    }
    let mut vcols: Vec<Vec<Note>> = vec![Vec::new(), Vec::new()];
    for (i, n) in vault_notes.iter().enumerate() {
        vcols[i % 2].push(n.clone());
    }

    rsx! {
        div { class: "overlay preview-overlay",
            header { class: "preview-banner",
                div { class: "preview-banner-info",
                    span { class: "preview-eyebrow", "{preview_eyebrow}" }
                    strong { class: "preview-title", "{when}" }
                    span { class: "preview-sub", "{source_name} • {count_label} • {storage::human_size(p.decoded.header.payload_compressed_len + 0)}" }
                }
                div { class: "preview-banner-actions",
                    button {
                        class: "btn btn-primary btn-small",
                        onclick: move |_| confirm_restore.set(true),
                        Icon { name: "restore", size: 15 }
                        "استعادة"
                    }
                    button { class: "icon-btn", title: "إغلاق المعاينة", onclick: move |_| state::close_preview(app), Icon { name: "close", size: 22 } }
                }
            }
            if restoring {
                div { class: "confirm-bar",
                    Icon { name: "info", size: 16 }
                    span { "ستُستبدل كل ملاحظاتك الحالية بمحتوى هذه النسخة. سنأخذ نسخة أمان من وضعك الحالي أولاً." }
                    button {
                        class: "btn btn-danger btn-small",
                        onclick: move |_| {
                            confirm_restore.set(false);
                            match state::restore_previewed_snapshot(app) {
                                Ok(_) => state::toast(app, "تمت الاستعادة بنجاح ✓ (نسخة الأمان محفوظة بالنسخ)"),
                                Err(e) => state::toast(app, e),
                            }
                        },
                        "تأكيد الاستعادة"
                    }
                    button { class: "btn btn-small", onclick: move |_| confirm_restore.set(false), "إلغاء" }
                }
            }

            div { class: "search-wrap",
                div { class: "search-box",
                    Icon { name: "search", size: 18 }
                    input {
                        r#type: "search",
                        class: "search-input",
                        placeholder: "ابحث داخل النسخة…",
                        value: "{query}",
                        oninput: move |e| {
                            if let Some(mut p) = app.preview() { p.query = e.value(); app.preview.set(Some(p)); }
                        },
                    }
                }
            }

            div { class: "scope-tabs",
                button {
                    class: if scope == NoteScope::Active { "scope-pill active" } else { "scope-pill" },
                    onclick: move |_| { if let Some(mut p) = app.preview() { p.scope = NoteScope::Active; app.preview.set(Some(p)); } },
                    "الملاحظات"
                    span { class: "pill-count", "{active_count}" }
                }
                button {
                    class: if scope == NoteScope::Archived { "scope-pill active" } else { "scope-pill" },
                    onclick: move |_| { if let Some(mut p) = app.preview() { p.scope = NoteScope::Archived; app.preview.set(Some(p)); } },
                    "الأرشيف"
                    span { class: "pill-count", "{archived_count}" }
                }
                button {
                    class: if scope == NoteScope::Trash { "scope-pill active" } else { "scope-pill" },
                    onclick: move |_| { if let Some(mut p) = app.preview() { p.scope = NoteScope::Trash; app.preview.set(Some(p)); } },
                    "المهملات"
                    span { class: "pill-count", "{trash_count}" }
                }
            }

            div { class: "notes-scroll preview-scroll",
                if vault_present {
                    if vault_unlocked {
                        VaultPreviewSection { notes: vault_notes.clone() }
                    } else {
                        PreviewVaultLock {}
                    }
                }
                if list.is_empty() {
                    div { class: "empty-state small",
                        div { class: "empty-icon", Icon { name: "search", size: 36 } }
                        p { class: "empty-title", "لا توجد ملاحظات في هذا القسم" }
                    }
                } else {
                    div { class: "grid masonry preview-grid",
                        for (ci, col) in cols.iter().enumerate() {
                            div { class: "grid-col", key: "pcol-{ci}",
                                for n in col.iter() {
                                    NoteCard { key: "{n.id}", note: n.clone(), mode: rnotes_core::settings::ViewMode::Masonry, preview: true, trash: scope == NoteScope::Trash }
                                }
                            }
                        }
                    }
                }
                div { class: "scroll-spacer" }
            }
        }
    }
}

#[component]
fn VaultPreviewSection(notes: Vec<Note>) -> Element {
    let settings = use_context::<App>().settings();
    let mut cols: Vec<Vec<Note>> = vec![Vec::new(), Vec::new()];
    for (i, n) in notes.iter().enumerate() {
        cols[i % 2].push(n.clone());
    }
    let _ = settings;
    let vault_count_label = format!("خزنة النسخة (مفكوكة الرمز) — {} ملاحظة", notes.len());
    rsx! {
        div { class: "preview-vault-section",
            div { class: "preview-vault-head",
                Icon { name: "shield", size: 16 }
                span { "{vault_count_label}" }
            }
            div { class: "grid masonry preview-grid",
                for (ci, col) in cols.iter().enumerate() {
                    div { class: "grid-col", key: "vcol-{ci}",
                        for n in col.iter() {
                            NoteCard { key: "{n.id}", note: n.clone(), mode: rnotes_core::settings::ViewMode::Masonry, preview: true, vault: true }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn PreviewVaultLock() -> Element {
    let mut app = use_context::<App>();
    let mut pin = use_signal(String::new);
    let mut error = use_signal(String::new);
    let err = error();
    rsx! {
        div { class: "vault-lock-card",
            div { class: "vault-lock-icon", Icon { name: "shield", size: 30 } }
            strong { "خزنة هذه النسخة مقفلة" }
            p { class: "muted-note", "أدخل رمز الخزنة (9 أرقام على الأقل) لعرض ملاحظات الخزنة داخل هذه النسخة." }
            input {
                r#type: "password",
                class: "text-input pin-input",
                placeholder: "رمز الخزنة",
                inputmode: "numeric",
                value: "{pin}",
                oninput: move |e| pin.set(e.value()),
            }
            if !err.is_empty() {
                p { class: "error-text", "{err}" }
            }
            button {
                class: "btn btn-primary",
                onclick: move |_| {
                    let v = pin();
                    match state::preview_unlock_vault(app, &v) {
                        Ok(_) => { error.set(String::new()); pin.set(String::new()); }
                        Err(e) => error.set(e),
                    }
                },
                Icon { name: "unlock", size: 16 }
                "فتح خزنة النسخة"
            }
        }
    }
}

/// A single note opened inside the snapshot preview (read-only) with a
/// "restore this note" button.
#[component]
fn PreviewNoteView(note_id: String) -> Element {
    let mut app = use_context::<App>();
    let settings = app.settings();
    let system_dark = app.system_dark();
    let code_theme = crate::ui::code_theme(&settings, system_dark);
    let Some(p) = app.preview() else {
        return rsx! {};
    };
    let live = p
        .decoded
        .payload
        .notes
        .iter()
        .find(|n| n.id == note_id)
        .cloned();
    let vault_note = p
        .vault
        .as_ref()
        .and_then(|v| v.notes.iter().find(|n| n.id == note_id).cloned());
    let is_vault = live.is_none() && vault_note.is_some();
    let Some(note) = live.or(vault_note) else {
        return rsx! {
            div { class: "overlay preview-overlay",
                div { class: "confirm-bar",
                    span { "الملاحظة غير موجودة في هذه النسخة." }
                    button { class: "btn btn-small", onclick: move |_| { if let Some(mut p) = app.preview() { p.open_note = None; app.preview.set(Some(p)); } }, "رجوع" }
                }
            }
        };
    };
    let html = if is_vault {
        match &p.vault {
            Some(v) => rnotes_core::markdown::render_markdown(
                &note.body,
                code_theme,
                &crate::ui::VaultMediaResolver { content: v },
            ),
            None => String::new(),
        }
    } else {
        rnotes_core::markdown::render_markdown(&note.body, code_theme, &storage::AppMedia)
    };
    let title = note.display_title();
    let title = if title.trim().is_empty() {
        "ملاحظة بدون عنوان".to_string()
    } else {
        title
    };
    let note_for_restore = note.clone();
    let id_restore = note.id.clone();
    let has_live_vault = app.vault_session().is_some();
    let updated = state::fmt_dt(note.updated_at);
    let labels = note.labels.clone();
    let color = note.color.clone();
    let tasks = markup::checklist_items(&note.body);
    let can_restore_vault = is_vault && has_live_vault;
    let restore_label = if is_vault {
        "استعادة الملاحظة إلى خزنتي"
    } else {
        "استعادة هذه الملاحظة فقط"
    };
    let show_restore = !is_vault || can_restore_vault;
    let _ = tasks;

    rsx! {
        div { class: "overlay preview-overlay note-preview",
            header { class: "editor-top",
                button {
                    class: "icon-btn",
                    title: "رجوع إلى القائمة",
                    onclick: move |_| {
                        if let Some(mut p) = app.preview() { p.open_note = None; app.preview.set(Some(p)); }
                    },
                    Icon { name: "back", size: 24 }
                }
                span { class: "editor-status", "معاينة للقراءة فقط" }
                if show_restore {
                    button {
                        class: "btn btn-primary btn-small",
                        onclick: move |_| {
                            let res = if is_vault {
                                state::restore_vault_note_from_preview(app, &note_for_restore)
                            } else {
                                state::restore_note_from_preview(app, &id_restore)
                            };
                            match res {
                                Ok(_) => {
                                    state::toast(app, "استُعيدت الملاحظة إلى ملاحظاتك الحالية ✓");
                                    if let Some(mut p) = app.preview() { p.open_note = None; app.preview.set(Some(p)); }
                                }
                                Err(e) => state::toast(app, e),
                            }
                        },
                        Icon { name: "restore", size: 15 }
                        "{restore_label}"
                    }
                }
            }
            if is_vault && !has_live_vault {
                div { class: "confirm-bar",
                    Icon { name: "lock", size: 16 }
                    span { "لاستعادة ملاحظة من خزنة النسخة: افتح خزنتك الحالية أولاً (قسم الخزنة) ثم عد إلى هنا." }
                }
            }
            div { class: "editor-scroll",
                div { class: "preview-note-meta",
                    span { class: "chip color-{color}", "ملاحظة" }
                    span { class: "chip", Icon { name: "clock", size: 12 } " {updated}" }
                    for l in labels.iter() {
                        span { key: "pl-{l}", class: "chip chip-label", Icon { name: "label", size: 11 } span { "{l}" } }
                    }
                }
                h2 { class: "preview-note-title", "{title}" }
                if html.trim().is_empty() {
                    p { class: "muted-note", "لا يوجد نص." }
                } else {
                    MarkdownView { html, note_id: note.id.clone(), vault: is_vault, class: "editor-preview".to_string() }
                }
            }
        }
    }
}

/// Keeps EditorView referenced (used by preview logic).
#[allow(dead_code)]
fn _preview_view(_v: EditorView) {}
