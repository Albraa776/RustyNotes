//! Bottom sheets: colors, labels, templates, sort/filter and note actions.

use std::rc::Rc;

use dioxus::prelude::*;
use rnotes_core::model::Template;
use rnotes_core::settings::{CardSize, SortMode};
use rnotes_core::templates::apply_placeholders;

use crate::platform;
use crate::state::{self, App, Sheet};
use crate::storage;
use crate::ui::home::COLOR_KEYS;
use crate::ui::{Icon, SheetRow, SheetShell, Toggle};

/// Read the note targeted by metadata sheets (editor note first, else the
/// note chosen from a card menu).
pub fn target_note(app: App) -> Option<(rnotes_core::model::Note, bool, bool)> {
    if let Some(ed) = app.editor() {
        return Some((ed.note, ed.in_vault, true));
    }
    let (id, vault) = app.action_note()?;
    if !vault {
        state::find_note_by_id(&id).map(|n| (n, false, false))
    } else {
        let s = app.vault_session()?;
        s.content
            .notes
            .iter()
            .find(|n| n.id == id)
            .cloned()
            .map(|n| (n, true, false))
    }
}

/// Apply a mutation to the targeted note (editor draft or stored note).
pub fn with_target_note(mut app: App, f: impl FnOnce(&mut rnotes_core::model::Note)) {
    if app.editor().is_some() {
        state::editor_update(app, f);
        state::save_editor(app);
        return;
    }
    let Some((id, vault)) = app.action_note() else {
        return;
    };
    if !vault {
        if let Some(mut n) = state::find_note_by_id(&id) {
            f(&mut n);
            n.updated_at = state::now();
            let _ = storage::store().put_note(&n);
            state::refresh_notes(app);
            state::refresh_upcoming(app);
            state::refresh_templates(app);
        }
    } else if let Some(mut session) = app.vault_session().map(|s| (*s).clone()) {
        if let Some(n) = session.content.notes.iter_mut().find(|n| n.id == id) {
            f(n);
            n.updated_at = state::now();
            if state::save_vault_content(app, &session.content).is_ok() {
                app.vault_session.set(Some(Rc::new(session)));
            }
        }
    }
}

// ----------------------------------------------------------------------
// Colors
// ----------------------------------------------------------------------

#[component]
pub fn ColorsSheet() -> Element {
    let mut app = use_context::<App>();
    let current = target_note(app)
        .map(|(n, _, _)| n.color)
        .unwrap_or_default();
    rsx! {
        SheetShell {
            title: "لون البطاقة".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),
            div { class: "color-grid",
                for (key, name) in COLOR_KEYS.iter() {
                    ColorSwatch {
                        key: "{key}",
                        color_key: key.to_string(),
                        name: name.to_string(),
                        selected: current == *key,
                    }
                }
            }
            div { class: "sheet-actions",
                button { class: "btn btn-primary", onclick: move |_| app.sheet.set(Sheet::None), "تم" }
            }
        }
    }
}

#[component]
fn ColorSwatch(color_key: String, name: String, selected: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = format!(
        "color-swatch color-{color_key}{}",
        if selected { " selected" } else { "" }
    );
    let key = color_key.clone();
    rsx! {
        button {
            class: "{cls}",
            title: "{name}",
            onclick: move |_| {
                let k = key.clone();
                with_target_note(app, move |n| n.color = k.clone());
            },
            span { class: "swatch-dot" }
            span { class: "swatch-name", "{name}" }
            if selected {
                span { class: "swatch-check", Icon { name: "check", size: 14 } }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Labels
// ----------------------------------------------------------------------

#[component]
pub fn LabelsSheet() -> Element {
    let mut app = use_context::<App>();
    let (target, labels) = {
        let t = target_note(app);
        let ls = app.labels();
        (t, ls)
    };
    let selected: Vec<String> = target
        .as_ref()
        .map(|(n, _, _)| n.labels.clone())
        .unwrap_or_default();
    let mut new_label = use_signal(String::new);
    let all = labels;

    rsx! {
        SheetShell {
            title: "التصنيفات".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),
            div { class: "label-add-row",
                input {
                    r#type: "text",
                    class: "text-input",
                    placeholder: "تصنيف جديد…",
                    value: "{new_label}",
                    oninput: move |e| new_label.set(e.value()),
                }
                button {
                    class: "btn btn-primary",
                    onclick: move |_| {
                        let v = new_label().trim().to_string();
                        if v.is_empty() { return; }
                        with_target_note(app, move |n| {
                            if !n.labels.iter().any(|l| l == &v) { n.labels.push(v.clone()); }
                        });
                        new_label.set(String::new());
                    },
                    "إضافة"
                }
            }
            div { class: "label-list",
                if all.is_empty() {
                    p { class: "muted-note", "لا توجد تصنيفات بعد. أضف تصنيفاً أو اكتب #وسم داخل الملاحظة." }
                }
                for (name, count) in all.iter() {
                    LabelToggleRow {
                        key: "{name}",
                        name: name.clone(),
                        count: *count,
                        checked: selected.iter().any(|l| l == name),
                    }
                }
            }
            div { class: "sheet-actions",
                button { class: "btn btn-primary", onclick: move |_| app.sheet.set(Sheet::None), "تم" }
            }
        }
    }
}

#[component]
fn LabelToggleRow(name: String, count: usize, checked: bool) -> Element {
    let mut app = use_context::<App>();
    let n = name.clone();
    rsx! {
        div { class: "label-toggle-row",
            span { class: "label-name rn-user", Icon { name: "label", size: 15 } " {name}" }
            span { class: "label-count", "{count}" }
            Toggle {
                checked,
                onchange: move |on: bool| {
                    let n = n.clone();
                    with_target_note(app, move |note| {
                        if on {
                            if !note.labels.iter().any(|l| l == &n) { note.labels.push(n.clone()); }
                        } else {
                            note.labels.retain(|l| l != &n);
                        }
                    });
                },
            }
        }
    }
}

// ----------------------------------------------------------------------
// Templates
// ----------------------------------------------------------------------

#[component]
pub fn TemplatesSheet() -> Element {
    let mut app = use_context::<App>();
    let templates = app.templates();
    let editor_open = app.editor().is_some();

    rsx! {
        SheetShell {
            title: "قوالب الملاحظات".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),
            div { class: "tpl-list",
                for t in templates.iter() {
                    TemplateRow {
                        key: "{t.id}",
                        template: t.clone(),
                        editor_open,
                    }
                }
            }
            div { class: "sheet-actions two",
                button {
                    class: "btn",
                    onclick: move |_| {
                        let now = state::now();
                        app.template_edit.set(Some(Template {
                            id: format!("custom:{}", rnotes_core::model::new_id()),
                            name: String::new(),
                            icon: "⭐".to_string(),
                            body: String::new(),
                            title: String::new(),
                            labels: Vec::new(),
                            color: "default".to_string(),
                            builtin: false,
                            position: 100,
                            created_at: now,
                            updated_at: now,
                        }));
                    },
                    Icon { name: "plus", size: 16 }
                    "قالب جديد"
                }
                button {
                    class: "btn btn-primary",
                    onclick: move |_| state::open_editor_new(app, false),
                    "ملاحظة فارغة"
                }
            }
        }
    }
}

#[component]
fn TemplateRow(template: Template, editor_open: bool) -> Element {
    let mut app = use_context::<App>();
    let t = template.clone();
    let t_use = template.clone();
    let t_edit = template.clone();
    let t_del = template.clone();
    let is_custom = !template.builtin;
    rsx! {
        div { class: "tpl-row",
            button {
                class: "tpl-main",
                onclick: move |_| {
                    if editor_open {
                        // Apply the template into the open editor (replace empty note).
                        let date_label = state::fmt_date(state::now());
                        let title = apply_placeholders(&t_use.title, &date_label);
                        let body = apply_placeholders(&t_use.body, &date_label);
                        let labels = t_use.labels.clone();
                        let color = t_use.color.clone();
                        state::editor_update(app, move |n| {
                            n.title = title.clone();
                            n.body = body.clone();
                            n.labels = labels.clone();
                            if color != "default" { n.color = color.clone(); }
                        });
                        app.sheet.set(Sheet::None);
                    } else {
                        state::open_editor_from_template(app, &t_use.id, false);
                    }
                },
                span { class: "tpl-icon", "{t.icon}" }
                span { class: "tpl-name", "{t.name}" }
                if t.builtin {
                    span { class: "tpl-badge", "جاهز" }
                }
            }
            if is_custom {
                button {
                    class: "icon-btn small",
                    title: "تعديل القالب",
                    onclick: move |_| app.template_edit.set(Some(t_edit.clone())),
                    Icon { name: "edit", size: 17 }
                }
                button {
                    class: "icon-btn small danger-icon",
                    title: "حذف القالب",
                    onclick: move |_| {
                        let _ = storage::store().delete_template(&t_del.id);
                        state::refresh_templates(app);
                    },
                    Icon { name: "trash", size: 17 }
                }
            }
        }
    }
}

#[component]
pub fn TemplateEditSheet() -> Element {
    let mut app = use_context::<App>();
    let Some(tpl) = app.template_edit() else {
        return rsx! {};
    };
    let placeholder_hint = "العنوان المبدئي (يمكن استخدام {{التاريخ}})";
    rsx! {
        SheetShell {
            title: if tpl.name.is_empty() { "قالب جديد".to_string() } else { format!("تعديل: {}", tpl.name) },
            on_close: move |_| app.template_edit.set(None),
            div { class: "form-col",
                label { class: "field-label", "اسم القالب" }
                input {
                    r#type: "text",
                    class: "text-input",
                    placeholder: "مثال: ملخص كتاب",
                    value: "{tpl.name}",
                    oninput: move |e| {
                        let mut t = app.template_edit();
                        if let Some(x) = t.as_mut() { x.name = e.value(); }
                        app.template_edit.set(t);
                    },
                }
                label { class: "field-label", "الأيقونة (رمز تعبيري)" }
                input {
                    r#type: "text",
                    class: "text-input",
                    placeholder: "📘",
                    value: "{tpl.icon}",
                    oninput: move |e| {
                        let mut t = app.template_edit();
                        if let Some(x) = t.as_mut() { x.icon = e.value(); }
                        app.template_edit.set(t);
                    },
                }
                label { class: "field-label", "{placeholder_hint}" }
                input {
                    r#type: "text",
                    class: "text-input",
                    placeholder: "عنوان الملاحظة",
                    value: "{tpl.title}",
                    oninput: move |e| {
                        let mut t = app.template_edit();
                        if let Some(x) = t.as_mut() { x.title = e.value(); }
                        app.template_edit.set(t);
                    },
                }
                label { class: "field-label", "محتوى القالب (Markdown)" }
                textarea {
                    class: "text-area",
                    rows: "8",
                    dir: "auto",
                    placeholder: "## العنوان\n- [ ] مهمة",
                    value: "{tpl.body}",
                    oninput: move |e| {
                        let mut t = app.template_edit();
                        if let Some(x) = t.as_mut() { x.body = e.value(); }
                        app.template_edit.set(t);
                    },
                }
                div { class: "sheet-actions two",
                    button {
                        class: "btn",
                        onclick: move |_| app.template_edit.set(None),
                        "إلغاء"
                    }
                    button {
                        class: "btn btn-primary",
                        onclick: move |_| {
                            let mut t = app.template_edit();
                            if let Some(x) = t.as_mut() {
                                if x.name.trim().is_empty() { x.name = "قالبي".to_string(); }
                                x.updated_at = state::now();
                                x.builtin = false;
                                let _ = storage::store().put_template(x);
                            }
                            app.template_edit.set(None);
                            state::refresh_templates(app);
                            state::toast(app, "تم حفظ القالب");
                        },
                        "حفظ القالب"
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Sort & filter
// ----------------------------------------------------------------------

#[component]
pub fn SortFilterSheet() -> Element {
    let mut app = use_context::<App>();
    let settings = app.settings();
    let filter = app.filter();
    let labels = app.labels();
    let sort = settings.sort;
    let grid_columns = settings.grid_columns;
    let card_size = settings.card_size;

    rsx! {
        SheetShell {
            title: "الترتيب والتصفية".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),
            div { class: "sheet-section-title", "الترتيب" }
            div { class: "sort-list",
                SortRow { label: "الأحدث تعديلاً".to_string(), active: sort == SortMode::UpdatedDesc, mode: SortMode::UpdatedDesc }
                SortRow { label: "الأقدم تعديلاً".to_string(), active: sort == SortMode::UpdatedAsc, mode: SortMode::UpdatedAsc }
                SortRow { label: "الأحدث إنشاءً".to_string(), active: sort == SortMode::CreatedDesc, mode: SortMode::CreatedDesc }
                SortRow { label: "الأقدم إنشاءً".to_string(), active: sort == SortMode::CreatedAsc, mode: SortMode::CreatedAsc }
                SortRow { label: "أبجدياً (أ – ي)".to_string(), active: sort == SortMode::TitleAsc, mode: SortMode::TitleAsc }
            }

            div { class: "sheet-section-title", "عدد الأعمدة" }
            div { class: "seg-row",
                ColumnsBtn { label: "تلقائي".to_string(), value: 0, active: grid_columns == 0 }
                ColumnsBtn { label: "1".to_string(), value: 1, active: grid_columns == 1 }
                ColumnsBtn { label: "2".to_string(), value: 2, active: grid_columns == 2 }
                ColumnsBtn { label: "3".to_string(), value: 3, active: grid_columns == 3 }
            }

            div { class: "sheet-section-title", "حجم البطاقات" }
            div { class: "seg-row",
                CardSizeBtn { label: "صغير".to_string(), value: CardSize::Small, active: card_size == CardSize::Small }
                CardSizeBtn { label: "متوسط".to_string(), value: CardSize::Medium, active: card_size == CardSize::Medium }
                CardSizeBtn { label: "كبير".to_string(), value: CardSize::Large, active: card_size == CardSize::Large }
            }

            div { class: "sheet-section-title", "تصفية حسب النوع" }
            div { class: "filter-toggles",
                FilterToggle { label: "فيه صور".to_string(), icon: "image", kind: FilterKind::Image }
                FilterToggle { label: "فيه فيديو".to_string(), icon: "video", kind: FilterKind::Video }
                FilterToggle { label: "عليه منبه".to_string(), icon: "bell", kind: FilterKind::Alarm }
                FilterToggle { label: "قائمة تحقق".to_string(), icon: "checklist", kind: FilterKind::Checklist }
                FilterToggle { label: "فيه رابط".to_string(), icon: "link", kind: FilterKind::Link }
            }

            if !labels.is_empty() {
                div { class: "sheet-section-title", "تصفية حسب التصنيف" }
                div { class: "chip-wrap",
                    for (name, _count) in labels.iter() {
                        LabelFilterChip {
                            key: "{name}",
                            name: name.clone(),
                            active: filter.label.as_deref() == Some(name.as_str()),
                        }
                    }
                }
            }

            div { class: "sheet-actions two",
                button {
                    class: "btn",
                    onclick: move |_| {
                        app.filter.set(Default::default());
                    },
                    "مسح التصفية"
                }
                button { class: "btn btn-primary", onclick: move |_| app.sheet.set(Sheet::None), "تم" }
            }
        }
    }
}

#[component]
fn SortRow(label: String, active: bool, mode: SortMode) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "sort-row active"
    } else {
        "sort-row"
    };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let mut s = app.settings();
                s.sort = mode;
                state::save_settings(app, s);
            },
            span { "{label}" }
            if active { Icon { name: "check", size: 17 } }
        }
    }
}

#[component]
fn ColumnsBtn(label: String, value: u8, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "seg-btn active" } else { "seg-btn" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let mut s = app.settings();
                s.grid_columns = value;
                state::save_settings(app, s);
            },
            "{label}"
        }
    }
}

#[component]
fn CardSizeBtn(label: String, value: CardSize, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "seg-btn active" } else { "seg-btn" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let mut s = app.settings();
                s.card_size = value;
                state::save_settings(app, s);
            },
            "{label}"
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    Image,
    Video,
    Alarm,
    Checklist,
    Link,
}

#[component]
fn FilterToggle(label: String, icon: &'static str, kind: FilterKind) -> Element {
    let mut app = use_context::<App>();
    let filter = app.filter();
    let checked = match kind {
        FilterKind::Image => filter.has_image,
        FilterKind::Video => filter.has_video,
        FilterKind::Alarm => filter.has_alarm,
        FilterKind::Checklist => filter.has_checklist,
        FilterKind::Link => filter.has_link,
    };
    rsx! {
        div { class: "filter-toggle-row",
            span { class: "label-name", Icon { name: icon, size: 15 } " {label}" }
            Toggle {
                checked,
                onchange: move |on: bool| {
                    let mut f = app.filter();
                    match kind {
                        FilterKind::Image => f.has_image = on,
                        FilterKind::Video => f.has_video = on,
                        FilterKind::Alarm => f.has_alarm = on,
                        FilterKind::Checklist => f.has_checklist = on,
                        FilterKind::Link => f.has_link = on,
                    }
                    app.filter.set(f);
                },
            }
        }
    }
}

#[component]
fn LabelFilterChip(name: String, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "chip chip-label active"
    } else {
        "chip chip-label"
    };
    let n = name.clone();
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let mut f = app.filter();
                if f.label.as_deref() == Some(n.as_str()) {
                    f.label = None;
                } else {
                    f.label = Some(n.clone());
                }
                app.filter.set(f);
            },
            Icon { name: "label", size: 12 }
            span { "{name}" }
        }
    }
}

// ----------------------------------------------------------------------
// Note actions (from the card "⋮" button)
// ----------------------------------------------------------------------

#[component]
pub fn NoteActionsSheet() -> Element {
    let mut app = use_context::<App>();
    let Some((id, vault)) = app.action_note() else {
        return rsx! {};
    };
    let note = if !vault {
        state::find_note_by_id(&id)
    } else {
        app.vault_session()
            .and_then(|s| s.content.notes.iter().find(|n| n.id == id).cloned())
    };
    let Some(note) = note else {
        return rsx! {};
    };
    let id1 = id.clone();
    let id2 = id.clone();
    let id3 = id.clone();
    let id4 = id.clone();
    let id5 = id.clone();
    let id6 = id.clone();
    let id7 = id.clone();
    let id8 = id.clone();
    let id9 = id.clone();
    let id10 = id.clone();
    let id11 = id.clone();
    let title_for_template = note.display_title();
    let body_for_template = note.body.clone();
    let labels_for_template = note.labels.clone();
    let color_for_template = note.color.clone();
    let md_for_share = storage::note_to_markdown(&note, false, "");
    let title_for_share = note.display_title();

    rsx! {
        SheetShell {
            title: note.display_title(),
            on_close: move |_| app.sheet.set(Sheet::None),
            div { class: "action-list",
                SheetRow {
                    icon: "edit",
                    label: "تعديل".to_string(),
                    onclick: move |_| {
                        app.sheet.set(Sheet::None);
                        state::open_editor_existing(app, &id1);
                    },
                }
                SheetRow {
                    icon: "pin",
                    label: if note.pinned { "إلغاء التثبيت".to_string() } else { "تثبيت".to_string() },
                    onclick: move |_| {
                        state::set_pinned(app, &id2, !note.pinned);
                        app.sheet.set(Sheet::None);
                    },
                }
                SheetRow {
                    icon: "palette",
                    label: "اللون".to_string(),
                    onclick: move |_| app.sheet.set(Sheet::Colors),
                }
                SheetRow {
                    icon: "label",
                    label: "التصنيفات".to_string(),
                    onclick: move |_| app.sheet.set(Sheet::Labels),
                }
                if !vault {
                    SheetRow {
                        icon: "copy",
                        label: "نسخ الملاحظة".to_string(),
                        onclick: move |_| {
                            state::duplicate_note(app, &id3);
                            app.sheet.set(Sheet::None);
                        },
                    }
                    SheetRow {
                        icon: "share",
                        label: "مشاركة النص".to_string(),
                        onclick: move |_| {
                            platform::share_text(&md_for_share, &title_for_share);
                            app.sheet.set(Sheet::None);
                        },
                    }
                    SheetRow {
                        icon: "download",
                        label: "تصدير كملف MD".to_string(),
                        hint: "Markdown".to_string(),
                        onclick: move |_| {
                            state::start_export_note_md(&id4, false);
                            app.sheet.set(Sheet::None);
                            state::toast(app, "اختر مكان الحفظ");
                        },
                    }
                    SheetRow {
                        icon: "download",
                        label: "تصدير MD مع الوسائط".to_string(),
                        hint: "ZIP".to_string(),
                        onclick: move |_| {
                            state::start_export_note_md(&id5, true);
                            app.sheet.set(Sheet::None);
                            state::toast(app, "اختر مكان الحفظ");
                        },
                    }
                }
                SheetRow {
                    icon: "template",
                    label: "حفظ كقالب".to_string(),
                    onclick: move |_| {
                        let now = state::now();
                        let tpl = Template {
                            id: format!("custom:{}", rnotes_core::model::new_id()),
                            name: title_for_template.clone(),
                            icon: "⭐".to_string(),
                            body: body_for_template.clone(),
                            title: String::new(),
                            labels: labels_for_template.clone(),
                            color: color_for_template.clone(),
                            builtin: false,
                            position: 100,
                            created_at: now,
                            updated_at: now,
                        };
                        app.sheet.set(Sheet::None);
                        app.template_edit.set(Some(tpl));
                    },
                }
                if !vault {
                    if note.archived {
                        SheetRow {
                            icon: "restore",
                            label: "إلغاء الأرشفة".to_string(),
                            onclick: move |_| {
                                state::set_archived(app, &id6, false);
                                app.sheet.set(Sheet::None);
                            },
                        }
                    } else {
                        SheetRow {
                            icon: "archive",
                            label: "أرشفة".to_string(),
                            onclick: move |_| {
                                state::set_archived(app, &id7, true);
                                app.sheet.set(Sheet::None);
                            },
                        }
                    }
                    SheetRow {
                        icon: "shield",
                        label: "نقل إلى الخزنة".to_string(),
                        hint: "🔐".to_string(),
                        onclick: move |_| {
                            state::move_note_to_vault(app, &id8);
                            app.sheet.set(Sheet::None);
                        },
                    }
                    SheetRow {
                        icon: "trash",
                        label: "نقل إلى المهملات".to_string(),
                        danger: true,
                        onclick: move |_| {
                            state::set_trashed(app, &id9, true);
                            app.sheet.set(Sheet::None);
                            state::toast(app, "نُقلت إلى المهملات");
                        },
                    }
                } else {
                    SheetRow {
                        icon: "share",
                        label: "إخراج من الخزنة".to_string(),
                        onclick: move |_| {
                            state::move_note_out_of_vault(app, &id10);
                            app.sheet.set(Sheet::None);
                        },
                    }
                    SheetRow {
                        icon: "trash",
                        label: "حذف نهائي".to_string(),
                        danger: true,
                        onclick: move |_| {
                            state::delete_vault_note(app, &id11);
                            app.sheet.set(Sheet::None);
                            state::toast(app, "حُذفت الملاحظة");
                        },
                    }
                }
            }
        }
    }
}

/// Closes any open sheet.
pub fn close_sheet(mut app: App) {
    app.sheet.set(Sheet::None);
}
