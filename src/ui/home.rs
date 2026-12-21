//! Home screen (notes list with 5 view modes), note cards and the Upcoming tab.

use dioxus::prelude::*;
use rnotes_core::markup;
use rnotes_core::model::{MediaKind, Note};
use rnotes_core::search::{self, NoteScope};
use rnotes_core::settings::ViewMode;

use crate::state::{self, App, EditorView, Screen, Sheet};
use crate::storage;
use crate::ui::{Icon, APP_LOGO};

/// Card colors for the picker (order matches Keep).
pub const COLOR_KEYS: [(&str, &str); 13] = [
    ("default", "افتراضي"),
    ("red", "أحمر"),
    ("orange", "برتقالي"),
    ("yellow", "أصفر"),
    ("green", "أخضر"),
    ("teal", "تركواز"),
    ("blue", "أزرق"),
    ("darkblue", "أزرق داكن"),
    ("purple", "بنفسجي"),
    ("pink", "وردي"),
    ("brown", "بني"),
    ("gray", "رمادي"),
    ("mint", "نعناعي"),
];

#[component]
pub fn HomeView() -> Element {
    let mut app = use_context::<App>();
    let settings = app.settings();
    let is_en = settings.locale == "en";
    let scope = app.scope();
    let query = app.query();
    let filter = app.filter();
    let notes = app.notes();

    let mut f = filter.clone();
    f.scope = scope;
    let list: Vec<Note> = search::search_notes(&notes, &query, &f, settings.sort)
        .into_iter()
        .cloned()
        .collect();

    let active_count = notes
        .iter()
        .filter(|n| !n.is_trashed() && !n.archived)
        .count();
    let archived_count = notes
        .iter()
        .filter(|n| !n.is_trashed() && n.archived)
        .count();
    let trash_count = notes.iter().filter(|n| n.is_trashed()).count();

    let mode = settings.view_mode;
    let mode_next = match mode {
        ViewMode::Masonry => ViewMode::Comfortable,
        ViewMode::Comfortable => ViewMode::Compact,
        ViewMode::Compact => ViewMode::Gallery,
        ViewMode::Gallery => ViewMode::Notebook,
        ViewMode::Notebook => ViewMode::Masonry,
    };
    let mode_label = view_mode_label(mode);

    let cols: usize = if settings.grid_columns == 0 {
        2
    } else {
        (settings.grid_columns as usize).clamp(1, 3)
    };
    let mut columns: Vec<Vec<Note>> = vec![Vec::new(); cols];
    if matches!(mode, ViewMode::Masonry | ViewMode::Gallery) {
        for (i, n) in list.iter().enumerate() {
            columns[i % cols].push(n.clone());
        }
    }

    let has_filters = filter.label.is_some()
        || filter.color.is_some()
        || filter.has_image
        || filter.has_video
        || filter.has_media
        || filter.has_alarm
        || filter.has_checklist
        || filter.has_link;

    let empty_msg = if !query.trim().is_empty() || has_filters {
        "لا توجد نتائج مطابقة"
    } else {
        match scope {
            NoteScope::Active => "لا توجد ملاحظات بعد — اضغط + لإنشاء أول ملاحظة",
            NoteScope::Archived => "لا توجد ملاحظات مؤرشفة",
            NoteScope::Trash => "المهملات فارغة",
            NoteScope::All => "لا توجد ملاحظات",
        }
    };

    let purge_days = settings.purge_days;
    let purge_note = format!("تُحذف الملاحظات في المهملات نهائياً تلقائياً بعد {purge_days} يوماً.");
    let confirm_deletes = settings.confirm_deletes;
    let mut trash_confirm = use_signal(|| false);

    rsx! {
        div { class: "screen home",
            header { class: "topbar",
                div { class: "brand",
                    img { class: "brand-logo", src: APP_LOGO.to_string(), alt: "" }
                    if is_en {
                        span { class: "brand-title brand-wordmark",
                            span { class: "bw-r", "R" }
                            span { class: "bw-usty", "usty" }
                            span { class: "bw-notes", "Notes" }
                        }
                    } else {
                        span { class: "brand-title brand-wordmark brand-ar", "ملاحظات" }
                    }
                }
                div { class: "topbar-actions",
                    button {
                        class: "icon-btn",
                        title: "تبديل طريقة العرض",
                        onclick: move |_| {
                            let mut s = app.settings();
                            s.view_mode = mode_next;
                            state::save_settings(app, s);
                        },
                        Icon { name: view_mode_icon(mode), size: 21 }
                        span { class: "icon-btn-caption", "{mode_label}" }
                    }
                    button {
                        class: if has_filters { "icon-btn badge" } else { "icon-btn" },
                        title: "ترتيب وتصفية",
                        onclick: move |_| app.sheet.set(Sheet::SortFilter),
                        Icon { name: "sort", size: 21 }
                    }
                }
            }

            div { class: "search-wrap",
                div { class: "search-box",
                    Icon { name: "search", size: 18 }
                    input {
                        r#type: "search",
                        class: "search-input",
                        placeholder: "ابحث في الملاحظات…",
                        value: "{query}",
                        enterkeyhint: "search",
                        oninput: move |e| app.query.set(e.value()),
                    }
                    if !query.is_empty() {
                        button { class: "search-clear", onclick: move |_| app.query.set(String::new()), Icon { name: "close", size: 16 } }
                    }
                }
            }

            div { class: "scope-tabs",
                button {
                    class: if scope == NoteScope::Active { "scope-pill active" } else { "scope-pill" },
                    onclick: move |_| app.scope.set(NoteScope::Active),
                    Icon { name: "notebook", size: 15 }
                    "الملاحظات"
                    span { class: "pill-count", "{active_count}" }
                }
                button {
                    class: if scope == NoteScope::Archived { "scope-pill active" } else { "scope-pill" },
                    onclick: move |_| app.scope.set(NoteScope::Archived),
                    Icon { name: "archive", size: 15 }
                    "الأرشيف"
                    span { class: "pill-count", "{archived_count}" }
                }
                button {
                    class: if scope == NoteScope::Trash { "scope-pill active" } else { "scope-pill" },
                    onclick: move |_| app.scope.set(NoteScope::Trash),
                    Icon { name: "trash", size: 15 }
                    "المهملات"
                    span { class: "pill-count", "{trash_count}" }
                }
            }

            if has_filters {
                ActiveFilters {}
            }

            if scope == NoteScope::Trash && !list.is_empty() {
                div { class: "trash-banner",
                    Icon { name: "info", size: 16 }
                    span { "{purge_note}" }
                    if trash_confirm() {
                        button {
                            class: "link-btn danger-link",
                            onclick: move |_| {
                                trash_confirm.set(false);
                                state::empty_trash(app);
                            },
                            "تأكيد الإفراغ"
                        }
                        button {
                            class: "link-btn",
                            onclick: move |_| trash_confirm.set(false),
                            "إلغاء"
                        }
                    } else {
                        button {
                            class: "link-btn",
                            onclick: move |_| {
                                if confirm_deletes {
                                    trash_confirm.set(true);
                                } else {
                                    state::empty_trash(app);
                                }
                            },
                            "إفراغ المهملات"
                        }
                    }
                }
            }

            div { class: "notes-scroll",
                if list.is_empty() {
                    div { class: "empty-state",
                        div { class: "empty-icon", Icon { name: "notebook", size: 44 } }
                        p { class: "empty-title", "{empty_msg}" }
                        if scope == NoteScope::Active && query.is_empty() && !has_filters {
                            p { class: "empty-sub", "كل ما تكتبه يبقى على جهازك، خاصاً وآمناً." }
                        }
                    }
                } else if matches!(mode, ViewMode::Masonry | ViewMode::Gallery) {
                    div { class: if mode == ViewMode::Gallery { "grid gallery" } else { "grid masonry" },
                        for (ci, col) in columns.iter().enumerate() {
                            div { class: "grid-col", key: "col-{ci}",
                                for n in col.iter() {
                                    NoteCard {
                                        key: "{n.id}",
                                        note: n.clone(),
                                        mode,
                                        trash: scope == NoteScope::Trash,
                                    }
                                }
                            }
                        }
                    }
                } else {
                    div { class: "list mode-{view_mode_key(mode)}",
                        for n in list.iter() {
                            NoteCard {
                                key: "{n.id}",
                                note: n.clone(),
                                mode,
                                trash: scope == NoteScope::Trash,
                            }
                        }
                    }
                }
                div { class: "scroll-spacer" }
            }

            if scope != NoteScope::Trash {
                div { class: "fab-stack",
                    button {
                        class: "fab fab-mini",
                        title: "قوالب الملاحظات",
                        onclick: move |_| {
                            app.action_note.set(None);
                            app.sheet.set(Sheet::Templates);
                        },
                        Icon { name: "template", size: 20 }
                    }
                    button {
                        class: "fab",
                        title: "ملاحظة جديدة",
                        onclick: move |_| state::open_editor_new(app, false),
                        Icon { name: "plus", size: 28 }
                    }
                }
            }
        }
    }
}

#[component]
fn ActiveFilters() -> Element {
    let mut app = use_context::<App>();
    let filter = app.filter();
    let has_color = filter.color.is_some();
    let color = filter.color.clone().unwrap_or_default();
    let color_cls = format!("dot color-dot-{color}");
    rsx! {
        div { class: "filter-row",
            if let Some(l) = filter.label.clone() {
                button {
                    class: "filter-chip",
                    onclick: move |_| {
                        let mut fl = app.filter();
                        fl.label = None;
                        app.filter.set(fl);
                    },
                    Icon { name: "label", size: 13 }
                    "#{l}"
                    Icon { name: "close", size: 12 }
                }
            }
            if has_color {
                button {
                    class: "filter-chip",
                    onclick: move |_| {
                        let mut fl = app.filter();
                        fl.color = None;
                        app.filter.set(fl);
                    },
                    span { class: "{color_cls}" }
                    "لون"
                    Icon { name: "close", size: 12 }
                }
            }
            if filter.has_media {
                button { class: "filter-chip", onclick: move |_| { let mut fl = app.filter(); fl.has_media = false; app.filter.set(fl); }, Icon { name: "image", size: 13 } "فيه وسائط" Icon { name: "close", size: 12 } }
            }
            if filter.has_image {
                button { class: "filter-chip", onclick: move |_| { let mut fl = app.filter(); fl.has_image = false; app.filter.set(fl); }, Icon { name: "image", size: 13 } "فيه صور" Icon { name: "close", size: 12 } }
            }
            if filter.has_video {
                button { class: "filter-chip", onclick: move |_| { let mut fl = app.filter(); fl.has_video = false; app.filter.set(fl); }, Icon { name: "video", size: 13 } "فيه فيديو" Icon { name: "close", size: 12 } }
            }
            if filter.has_alarm {
                button { class: "filter-chip", onclick: move |_| { let mut fl = app.filter(); fl.has_alarm = false; app.filter.set(fl); }, Icon { name: "bell", size: 13 } "عليه منبه" Icon { name: "close", size: 12 } }
            }
            if filter.has_checklist {
                button { class: "filter-chip", onclick: move |_| { let mut fl = app.filter(); fl.has_checklist = false; app.filter.set(fl); }, Icon { name: "checklist", size: 13 } "قائمة تحقق" Icon { name: "close", size: 12 } }
            }
            if filter.has_link {
                button { class: "filter-chip", onclick: move |_| { let mut fl = app.filter(); fl.has_link = false; app.filter.set(fl); }, Icon { name: "link", size: 13 } "فيه رابط" Icon { name: "close", size: 12 } }
            }
        }
    }
}

pub fn view_mode_key(m: ViewMode) -> &'static str {
    match m {
        ViewMode::Masonry => "masonry",
        ViewMode::Comfortable => "comfortable",
        ViewMode::Compact => "compact",
        ViewMode::Gallery => "gallery",
        ViewMode::Notebook => "notebook",
    }
}

pub fn view_mode_label(m: ViewMode) -> &'static str {
    match m {
        ViewMode::Masonry => "شبكة",
        ViewMode::Comfortable => "مريح",
        ViewMode::Compact => "مضغوط",
        ViewMode::Gallery => "معرض",
        ViewMode::Notebook => "دفتر",
    }
}

pub fn view_mode_icon(m: ViewMode) -> &'static str {
    match m {
        ViewMode::Masonry => "grid",
        ViewMode::Comfortable => "row",
        ViewMode::Compact => "list",
        ViewMode::Gallery => "gallery",
        ViewMode::Notebook => "notebook",
    }
}

// ----------------------------------------------------------------------
// Card sub-components (one per interactive element)
// ----------------------------------------------------------------------

#[component]
fn TaskRow(
    note_id: String,
    index: usize,
    checked: bool,
    text: String,
    vault: bool,
    preview: bool,
) -> Element {
    let mut app = use_context::<App>();
    let cls = if checked {
        "card-task done"
    } else {
        "card-task"
    };
    rsx! {
        div {
            class: "{cls}",
            onclick: move |e| {
                e.stop_propagation();
                if preview {
                    if let Some(mut p) = app.preview() {
                        p.open_note = Some(note_id.clone());
                        p.view = EditorView::Preview;
                        app.preview.set(Some(p));
                    }
                } else {
                    state::toggle_task_live(app, &note_id, index, vault);
                }
            },
            span { class: if checked { "task-glyph on" } else { "task-glyph" },
                if checked { Icon { name: "check", size: 12 } }
            }
            span { class: "task-text", "{text}" }
        }
    }
}

#[component]
fn LabelChip(note_id: String, label: String, preview: bool) -> Element {
    let mut app = use_context::<App>();
    let label_click = label.clone();
    let _ = note_id;
    let onclick = move |e: MouseEvent| {
        e.stop_propagation();
        if preview {
            if let Some(mut p) = app.preview() {
                p.query = label_click.clone();
                app.preview.set(Some(p));
            }
        } else {
            app.scope.set(NoteScope::Active);
            let mut fl = app.filter();
            fl.label = Some(label_click.clone());
            app.filter.set(fl);
        }
    };
    rsx! {
        button { class: "chip chip-label", onclick: onclick,
            Icon { name: "label", size: 11 }
            span { "{label}" }
        }
    }
}

#[component]
fn TagChip(tag: String, preview: bool) -> Element {
    let mut app = use_context::<App>();
    let tag_click = tag.clone();
    let onclick = move |e: MouseEvent| {
        e.stop_propagation();
        if preview {
            if let Some(mut p) = app.preview() {
                p.query = tag_click.clone();
                app.preview.set(Some(p));
            }
        } else {
            app.scope.set(NoteScope::Active);
            app.query.set(tag_click.clone());
        }
    };
    rsx! {
        button { class: "chip chip-tag", onclick: onclick, span { "#{tag}" } }
    }
}

/// A single note card. Works in live mode and in read-only snapshot preview.
#[component]
pub fn NoteCard(
    note: Note,
    mode: ViewMode,
    #[props(default = false)] vault: bool,
    #[props(default = false)] preview: bool,
    #[props(default = false)] trash: bool,
) -> Element {
    let mut app = use_context::<App>();
    let settings = app.settings();
    let confirm_deletes = settings.confirm_deletes;
    let mut confirm_del = use_signal(|| false);
    let now = state::now();

    let note_id = note.id.clone();
    let title = note.display_title();
    let title_display = if title.trim().is_empty() {
        if note.attachments.is_empty() {
            "ملاحظة بدون عنوان".to_string()
        } else {
            "وسائط".to_string()
        }
    } else {
        title.clone()
    };
    let items = markup::checklist_items(&note.body);
    let has_items = !items.is_empty();
    let excerpt_limit = match mode {
        ViewMode::Compact => 70,
        ViewMode::Notebook => 420,
        ViewMode::Gallery => 80,
        _ => 190,
    };
    let excerpt = ui_excerpt(&note, excerpt_limit);
    let tags = markup::extract_hashtags(&note.body);
    let links = markup::extract_links(&note.body);
    let alarm_label = crate::ui::alarm_chip_label(&note, now);
    let relative = settings.relative_time;
    let updated_label = if relative {
        state::fmt_relative(note.updated_at, now)
    } else {
        format!(
            "{}، {}",
            state::fmt_date_short(note.updated_at),
            state::fmt_time(note.updated_at)
        )
    };
    let color = note.color.clone();
    let pinned = note.pinned;
    let is_trashed = note.is_trashed();
    let is_archived = note.archived;

    // Media content for vault notes (data URLs).
    let vault_content = if vault {
        if preview {
            app.preview()
                .and_then(|p| p.vault.as_ref().map(|v| (**v).clone()))
        } else {
            app.vault_session().map(|s| s.content.clone())
        }
    } else {
        None
    };

    let cover_att: Option<rnotes_core::model::MediaRef> = note
        .cover
        .clone()
        .and_then(|h| note.attachments.iter().find(|a| a.hash == h).cloned())
        .or_else(|| note.attachments.first().cloned());
    let cover_src: Option<String> = cover_att.as_ref().and_then(|a| {
        if let Some(content) = &vault_content {
            content
                .media
                .iter()
                .find(|m| m.meta.hash == a.hash)
                .map(|m| {
                    format!(
                        "data:{};base64,{}",
                        storage::mime_for_name(&a.file_name()),
                        m.data_b64
                    )
                })
        } else {
            storage::thumb_url(&a.hash)
        }
    });

    let mut thumbs: Vec<String> = Vec::new();
    for a in note.attachments.iter().take(3) {
        let src = if let Some(content) = &vault_content {
            content
                .media
                .iter()
                .find(|m| m.meta.hash == a.hash)
                .map(|m| {
                    format!(
                        "data:{};base64,{}",
                        storage::mime_for_name(&a.file_name()),
                        m.data_b64
                    )
                })
                .unwrap_or_default()
        } else {
            storage::thumb_url(&a.hash).unwrap_or_default()
        };
        thumbs.push(src);
    }

    let media_link = links.iter().find(|l| {
        matches!(
            l.kind,
            markup::LinkKind::YouTube | markup::LinkKind::Image | markup::LinkKind::Video
        )
    });
    let media_link_thumb: Option<String> = media_link.and_then(|l| match l.kind {
        markup::LinkKind::YouTube => l
            .youtube_id
            .as_ref()
            .map(|id| format!("https://img.youtube.com/vi/{id}/hqdefault.jpg")),
        markup::LinkKind::Image => Some(l.url.clone()),
        _ => None,
    });
    let media_link_label = media_link
        .map(|l| match l.kind {
            markup::LinkKind::YouTube => "يوتيوب".to_string(),
            markup::LinkKind::Image => "صورة".to_string(),
            markup::LinkKind::Video => "فيديو".to_string(),
            _ => crate::ui::url_domain(&l.url),
        })
        .unwrap_or_default();
    let media_link_domain = media_link
        .map(|l| crate::ui::url_domain(&l.url))
        .unwrap_or_default();
    let media_link_is_play = media_link
        .map(|l| matches!(l.kind, markup::LinkKind::YouTube | markup::LinkKind::Video))
        .unwrap_or(false);

    let card_mode_class = match mode {
        ViewMode::Masonry => "card masonry-card",
        ViewMode::Comfortable => "card row-card",
        ViewMode::Compact => "card compact-card",
        ViewMode::Gallery => "card gallery-card",
        ViewMode::Notebook => "card notebook-card",
    };
    let has_gallery_cover = mode == ViewMode::Gallery && cover_src.is_some();
    let cls = format!(
        "{card_mode_class} color-{color}{}{}{}",
        if pinned { " pinned" } else { "" },
        if is_trashed { " trashed" } else { "" },
        if has_gallery_cover { " has-cover" } else { "" }
    );

    let task_limit = if mode == ViewMode::Notebook { 30 } else { 6 };
    let tasks: Vec<rnotes_core::model::ChecklistItem> =
        items.iter().take(task_limit).cloned().collect();
    let more_tasks = items.len().saturating_sub(task_limit);
    let more_tasks_label = format!("+{more_tasks} عناصر أخرى");

    let show_body = mode != ViewMode::Compact;
    let show_media = mode != ViewMode::Compact && mode != ViewMode::Notebook;
    let show_strip = show_media && !thumbs.is_empty() && !has_gallery_cover;
    let open_preview_note = preview;
    let could_open = !(preview && vault);
    let _ = could_open;
    let id_for_open = note.id.clone();
    let id_for_more = note.id.clone();
    let id_for_restore = note.id.clone();
    let id_for_restore2 = note.id.clone();
    let id_for_delete_yes = note.id.clone();
    let id_for_archive = note.id.clone();
    let pin_class = if pinned {
        "pin-mark"
    } else {
        "pin-mark hidden"
    };

    rsx! {
        article {
            class: "{cls}",
            onclick: move |_| {
                if open_preview_note {
                    if let Some(mut p) = app.preview() {
                        p.open_note = Some(id_for_open.clone());
                        p.view = EditorView::Preview;
                        app.preview.set(Some(p));
                    }
                } else {
                    state::open_editor_existing(app, &id_for_open);
                }
            },

            if has_gallery_cover {
                if let Some(src) = cover_src.clone() {
                    div { class: "gallery-cover",
                        img { src: "{src}", loading: "lazy", alt: "" }
                        div { class: "gallery-shade" }
                    }
                }
            }

            div { class: "card-body",
                div { class: "card-head",
                    h3 { class: "card-title", "{title_display}" }
                    span { class: "{pin_class}", Icon { name: "pin", size: 15 } }
                    if !preview {
                        button {
                            class: "card-more",
                            title: "خيارات",
                            onclick: move |e| {
                                e.stop_propagation();
                                app.action_note.set(Some((id_for_more.clone(), vault)));
                                app.sheet.set(Sheet::NoteActions);
                            },
                            Icon { name: "more", size: 18 }
                        }
                    }
                }

                if mode == ViewMode::Compact {
                    div { class: "compact-meta",
                        if has_items {
                            span { class: "meta-item",
                                Icon { name: "checklist", size: 13 }
                                "{items.iter().filter(|i| i.checked).count()}/{items.len()}"
                            }
                        }
                        if alarm_label.is_some() {
                            span { class: "meta-item accent-text", Icon { name: "bell", size: 13 } }
                        }
                        if !tags.is_empty() || !note.labels.is_empty() {
                            span { class: "meta-item", Icon { name: "label", size: 13 } }
                        }
                        span { class: "meta-date", "{updated_label}" }
                    }
                }

                if show_body {
                    if has_items {
                        div { class: "card-checklist",
                            for item in tasks.iter() {
                                TaskRow {
                                    key: "task-{item.index}",
                                    note_id: note_id.clone(),
                                    index: item.index,
                                    checked: item.checked,
                                    text: item.text.clone(),
                                    vault,
                                    preview,
                                }
                            }
                            if more_tasks > 0 {
                                span { class: "more-count", "{more_tasks_label}" }
                            }
                        }
                    } else if !excerpt.trim().is_empty() {
                        p { class: "card-excerpt", "{excerpt}" }
                    }
                }

                if show_strip {
                    div { class: "card-media-strip",
                        for (ti, turl) in thumbs.iter().enumerate() {
                            if !turl.is_empty() {
                                div { key: "thumb-{ti}", class: "card-thumb",
                                    img { src: "{turl}", loading: "lazy", alt: "" }
                                }
                            }
                        }
                    }
                }

                if show_body && media_link.is_some() {
                    div { class: "link-card",
                        if let Some(thumb) = media_link_thumb.clone() {
                            div { class: "link-thumb",
                                img { src: "{thumb}", loading: "lazy", alt: "" }
                                if media_link_is_play {
                                    span { class: "play-badge", Icon { name: "video", size: 18 } }
                                }
                            }
                        }
                        div { class: "link-meta",
                            span { class: "link-kind", "{media_link_label}" }
                            span { class: "link-domain", "{media_link_domain}" }
                        }
                    }
                }

                if show_body && (!note.labels.is_empty() || !tags.is_empty() || alarm_label.is_some() || mode == ViewMode::Notebook) {
                    div { class: "card-foot",
                        if let Some(al) = alarm_label.clone() {
                            span { class: "chip chip-accent",
                                Icon { name: "bell", size: 12 }
                                span { "{al}" }
                            }
                        }
                        for l in note.labels.iter().take(2) {
                            LabelChip { key: "lbl-{l}", note_id: note_id.clone(), label: l.clone(), preview }
                        }
                        for t in tags.iter().take(2) {
                            TagChip { key: "tag-{t}", tag: t.clone(), preview }
                        }
                        span { class: "card-date", "{updated_label}" }
                    }
                }
            }

            if trash && !preview {
                div { class: "card-quick",
                    button {
                        class: "quick-btn",
                        onclick: move |e| {
                            e.stop_propagation();
                            state::set_trashed(app, &id_for_restore, false);
                        },
                        Icon { name: "restore", size: 16 }
                        "استعادة"
                    }
                    if confirm_del() {
                        button {
                            class: "quick-btn danger",
                            onclick: move |e| {
                                e.stop_propagation();
                                state::delete_note_forever(app, &id_for_delete_yes);
                            },
                            Icon { name: "trash", size: 16 }
                            "تأكيد الحذف"
                        }
                        button {
                            class: "quick-btn",
                            onclick: move |e| {
                                e.stop_propagation();
                                confirm_del.set(false);
                            },
                            "إلغاء"
                        }
                    } else {
                        button {
                            class: "quick-btn danger",
                            onclick: move |e| {
                                e.stop_propagation();
                                if confirm_deletes {
                                    confirm_del.set(true);
                                } else {
                                    state::delete_note_forever(app, &id_for_restore2);
                                }
                            },
                            Icon { name: "trash", size: 16 }
                            "حذف نهائي"
                        }
                    }
                }
            }
            if !trash && !preview && is_archived {
                div { class: "card-quick",
                    button {
                        class: "quick-btn",
                        onclick: move |e| {
                            e.stop_propagation();
                            state::set_archived(app, &id_for_archive, false);
                        },
                        Icon { name: "restore", size: 16 }
                        "إلغاء الأرشفة"
                    }
                }
            }
        }
    }
}

fn ui_excerpt(note: &Note, max_chars: usize) -> String {
    crate::ui::card_plain(note, max_chars)
}

// ----------------------------------------------------------------------
// Upcoming tab (alarms + next backup)
// ----------------------------------------------------------------------

#[component]
fn UpcomingRow(
    alarm_id: String,
    note_id: String,
    trigger_ms: i64,
    is_vault: bool,
    label: String,
    repeat_txt: String,
    title: String,
    now: i64,
) -> Element {
    let mut app = use_context::<App>();
    let past = trigger_ms < now;
    let cls = if past {
        "upcoming-row dim"
    } else {
        "upcoming-row"
    };
    let date = state::fmt_date_short(trigger_ms);
    let hm = state::fmt_time(trigger_ms);
    let when = state::fmt_dt(trigger_ms);
    let countdown = state::fmt_countdown(trigger_ms, now);
    let sub = if repeat_txt.is_empty() {
        when
    } else {
        format!("{repeat_txt} • {when}")
    };
    let _ = alarm_id;
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                if is_vault {
                    app.screen.set(Screen::Vault);
                } else {
                    state::open_editor_existing(app, &note_id);
                }
            },
            div { class: "upcoming-time",
                span { class: "upcoming-date", "{date}" }
                strong { class: "upcoming-hm", "{hm}" }
            }
            div { class: "upcoming-info",
                span { class: "upcoming-title", "{title}" }
                if !label.is_empty() {
                    span { class: "upcoming-sub upcoming-label", "{label}" }
                }
                span { class: "upcoming-sub", "{sub}" }
            }
            span { class: "chip chip-accent", "{countdown}" }
        }
    }
}

#[component]
pub fn UpcomingView() -> Element {
    let mut app = use_context::<App>();
    let upcoming = app.upcoming();
    let notes = app.notes();
    let settings = app.settings();
    let _tick = app.tick();
    let now = state::now();
    let next_backup = storage::next_backup_time(&settings, now);
    let any_enabled = upcoming.iter().any(|u| u.trigger_ms >= now);
    let backup_time = next_backup.map(|nb| state::fmt_dt(nb)).unwrap_or_default();
    let backup_countdown = next_backup
        .map(|nb| state::fmt_countdown(nb, now))
        .unwrap_or_default();
    let backup_when_label = format!("{backup_time} • {backup_countdown}");

    let mut rows: Vec<(String, String, i64, bool, String, String, String)> = Vec::new();
    for u in &upcoming {
        let title = if u.vault {
            "ملاحظة في الخزنة 🔒".to_string()
        } else {
            notes
                .iter()
                .find(|n| n.id == u.alarm.note_id)
                .map(|n| {
                    let t = n.display_title();
                    if t.is_empty() {
                        "ملاحظة بدون عنوان".to_string()
                    } else {
                        t
                    }
                })
                .unwrap_or_else(|| "ملاحظة".to_string())
        };
        rows.push((
            u.alarm.id.clone(),
            u.alarm.note_id.clone(),
            u.trigger_ms,
            u.vault,
            u.alarm.label.clone(),
            repeat_summary(&u.alarm.repeat),
            title,
        ));
    }

    rsx! {
        div { class: "screen upcoming",
            header { class: "topbar",
                div { class: "brand", span { class: "brand-title", "قريباً" } }
                button { class: "icon-btn", onclick: move |_| state::refresh_upcoming(app), Icon { name: "refresh", size: 20 } }
            }
            div { class: "notes-scroll",
                div { class: "upcoming-intro",
                    Icon { name: "bell", size: 18 }
                    span { "منبهات ملاحظاتك ونشاط النسخ الاحتياطي القادم." }
                }
                if let Some(_nb) = next_backup {
                    div { class: "upcoming-row backup-row",
                        div { class: "upcoming-time",
                            Icon { name: "save", size: 18 }
                            div { class: "upcoming-when",
                                strong { "النسخة الاحتياطية التلقائية" }
                                span { "{backup_when_label}" }
                            }
                        }
                        span { class: "chip chip-accent", "{backup_countdown}" }
                    }
                } else {
                    div { class: "upcoming-row backup-row dim",
                        div { class: "upcoming-time",
                            Icon { name: "save", size: 18 }
                            div { class: "upcoming-when",
                                strong { "النسخ التلقائي متوقف" }
                                span { "فعّله من الإعدادات لإنشاء نسخ دورية تلقائية" }
                            }
                        }
                    }
                }
                if !any_enabled {
                    div { class: "empty-state",
                        div { class: "empty-icon", Icon { name: "snooze", size: 42 } }
                        p { class: "empty-title", "لا توجد منبهات قادمة" }
                        p { class: "empty-sub", "افتح أي ملاحظة واضغط أيقونة الجرس لضبط منبه خاص بها." }
                    }
                } else {
                    div { class: "upcoming-list",
                        for r in rows.iter() {
                            UpcomingRow {
                                key: "up-{r.0}",
                                alarm_id: r.0.clone(),
                                note_id: r.1.clone(),
                                trigger_ms: r.2,
                                is_vault: r.3,
                                label: r.4.clone(),
                                repeat_txt: r.5.clone(),
                                title: r.6.clone(),
                                now,
                            }
                        }
                    }
                }
                div { class: "scroll-spacer" }
            }
        }
    }
}

/// Arabic summary of a repeat rule.
pub fn repeat_summary(rule: &rnotes_core::model::RepeatRule) -> String {
    use rnotes_core::model::{RepeatRule, RepeatUnit};
    match rule {
        RepeatRule::Once => "مرة واحدة".to_string(),
        RepeatRule::Interval { unit, every } => {
            let u = match unit {
                RepeatUnit::Minute => "دقيقة",
                RepeatUnit::Hour => "ساعة",
                RepeatUnit::Day => "يوم",
                RepeatUnit::Week => "أسبوع",
                RepeatUnit::Month => "شهر",
                RepeatUnit::Year => "سنة",
            };
            if *every == 1 {
                match unit {
                    RepeatUnit::Minute => "كل دقيقة".to_string(),
                    RepeatUnit::Hour => "كل ساعة".to_string(),
                    RepeatUnit::Day => "يومياً".to_string(),
                    RepeatUnit::Week => "أسبوعياً".to_string(),
                    RepeatUnit::Month => "شهرياً".to_string(),
                    RepeatUnit::Year => "سنوياً".to_string(),
                }
            } else {
                format!("كل {every} {u}")
            }
        }
        RepeatRule::Weekly { days } => {
            if days.len() == 5 && [0u8, 1, 2, 3, 4].iter().all(|d| days.contains(d)) {
                "أيام العمل".to_string()
            } else if days.len() == 7 {
                "يومياً".to_string()
            } else {
                let names = ["اثنين", "ثلاثاء", "أربعاء", "خميس", "جمعة", "سبت", "أحد"];
                let list: Vec<&str> = days
                    .iter()
                    .filter(|d| (**d as usize) < 7)
                    .map(|d| names[*d as usize])
                    .collect();
                format!("كل {}", list.join("، "))
            }
        }
        RepeatRule::Monthly { days } => {
            let list: Vec<String> = days.iter().map(|d| d.to_string()).collect();
            format!("يوم {} من كل شهر", list.join("، "))
        }
        RepeatRule::LastDayOfMonth => "آخر يوم من كل شهر".to_string(),
        RepeatRule::Yearly { month, day } => format!("سنوياً في {day}/{month}"),
    }
}
