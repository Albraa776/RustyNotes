//! Note editor overlay: title, Markdown body (write/preview), formatting
//! toolbar, metadata chips, attachments, alarms, export menu.

use crate::state::{self, App, EditorView, Sheet};
use crate::storage;
use crate::ui::{DateField, Icon, MarkdownView, SheetShell, TimeField, Toggle};
use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use dioxus::prelude::*;
use rnotes_core::alarm::{local_from_ms, ms_from_local};
use rnotes_core::markdown::MediaResolver;
use rnotes_core::markup;
use rnotes_core::model::{Alarm, AlarmSound, MediaKind, RepeatRule, RepeatUnit, VibrationPattern};

/// Resolver for media when the editor belongs to a vault note.
struct EditorVaultMedia<'a> {
    content: &'a rnotes_core::vault::VaultContent,
}

impl MediaResolver for EditorVaultMedia<'_> {
    fn src(&self, name: &str) -> Option<String> {
        let hash = name.split('.').next().unwrap_or(name);
        let vm = self.content.media.iter().find(|m| m.meta.hash == hash)?;
        Some(format!(
            "data:{};base64,{}",
            storage::mime_for_name(name),
            vm.data_b64
        ))
    }
    fn kind(&self, name: &str) -> Option<MediaKind> {
        storage::media_kind_for_name(name)
    }
}

#[component]
pub fn EditorOverlay() -> Element {
    let mut app = use_context::<App>();
    let Some(ed) = app.editor() else {
        return rsx! {};
    };
    let settings = app.settings();
    let is_en = settings.locale == "en";
    let text_dir = if is_en { "ltr" } else { "rtl" };
    let system_dark = app.system_dark();
    let code_theme = crate::ui::code_theme(&settings, system_dark);
    let note = ed.note.clone();
    let in_vault = ed.in_vault;
    let view = ed.view;
    let body = note.body.clone();
    let title = note.title.clone();
    let color = note.color.clone();
    let pinned = note.pinned;
    let labels = note.labels.clone();
    let attachments = note.attachments.clone();
    let alarm_chip = crate::ui::alarm_chip_label(&note, state::now());
    let alarm_count = note.alarms.iter().filter(|a| a.enabled).count();

    let preview_html = if body.trim().is_empty() {
        String::new()
    } else if in_vault {
        match app.vault_session() {
            Some(session) => {
                let resolver = EditorVaultMedia {
                    content: &session.content,
                };
                rnotes_core::markdown::render_markdown(&body, code_theme, &resolver)
            }
            None => String::new(),
        }
    } else {
        crate::ui::render_live_markdown(&body, &settings, system_dark)
    };

    // Thumbnails for attachments (data URLs for vault notes, server URLs otherwise).
    let vault_content = if in_vault {
        app.vault_session().map(|s| s.content.clone())
    } else {
        None
    };
    let mut att_rows: Vec<(String, String, String, bool)> = Vec::new(); // hash, src, name, is_video
    for a in &attachments {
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
        att_rows.push((
            a.hash.clone(),
            src,
            a.name.clone(),
            a.kind == MediaKind::Video,
        ));
    }

    let is_new = ed.is_new;
    let original_json = ed.original_json.clone();
    let now_json = serde_json::to_string(&note).unwrap_or_default();
    let has_changes = is_new || original_json != now_json || ed.dirty;
    let status = if ed.dirty {
        "يحفظ…"
    } else if has_changes {
        "لم يُحفظ"
    } else {
        "محفوظ ✓"
    };
    let is_empty_note = title.trim().is_empty() && body.trim().is_empty() && attachments.is_empty();
    let pin_cls: &'static str = if pinned {
        "icon-btn active"
    } else {
        "icon-btn"
    };
    let alarm_cls: &'static str = if alarm_count > 0 {
        "icon-btn active"
    } else {
        "icon-btn"
    };
    let mode_icon: &'static str = if view == EditorView::Write {
        "eye"
    } else {
        "edit"
    };
    let mode_label: &'static str = if view == EditorView::Write {
        "معاينة"
    } else {
        "تحرير"
    };
    let labels_chip_text = if labels.is_empty() {
        "تصنيفات".to_string()
    } else {
        format!("{} تصنيفات", labels.len())
    };

    rsx! {
        div { class: "overlay editor-overlay",
            header { class: "editor-top",
                button { class: "icon-btn", title: "رجوع", onclick: move |_| state::close_editor(app), Icon { name: "back", size: 24 } }
                span { class: "editor-status", "{status}" }
                div { class: "editor-actions",
                    button {
                        class: "{pin_cls}",
                        title: "تثبيت",
                        onclick: move |_| {
                            state::editor_update(app, |n| n.pinned = !n.pinned);
                            state::save_editor(app);
                        },
                        Icon { name: "pin", size: 20 }
                    }
                    button {
                        class: "icon-btn",
                        title: "لون",
                        onclick: move |_| app.sheet.set(Sheet::Colors),
                        span { class: "color-dot-view color-{color}" }
                    }
                    button {
                        class: "{alarm_cls}",
                        title: "منبه الملاحظة",
                        onclick: move |_| open_alarm_sheet(app),
                        Icon { name: "bell", size: 20 }
                    }
                    button {
                        class: "icon-btn",
                        title: "المزيد",
                        onclick: move |_| app.sheet.set(Sheet::ExportNote),
                        Icon { name: "more", size: 20 }
                    }
                }
            }

            if in_vault {
                div { class: "vault-banner",
                    Icon { name: "lock", size: 15 }
                    span { "هذه الملاحظة داخل الخزنة المشفّرة — تُحفظ مشفّرة في النسخ الاحتياطية." }
                }
            }

            div { class: "editor-scroll",
                if view == EditorView::Write {
                    input {
                        r#type: "text",
                        class: "editor-title",
                        placeholder: "العنوان",
                        dir: "{text_dir}",
                        value: "{title}",
                        oninput: move |e| state::editor_update(app, |n| n.title = e.value()),
                    }
                    textarea {
                        id: "rn-body",
                        class: "editor-body",
                        placeholder: "اكتب هنا… يدعم Markdown ‎# عنوان، **عريض**، `كود`، - [ ] مهمة",
                        dir: "{text_dir}",
                        wrap: "soft",
                        value: "{body}",
                        rows: "12",
                        spellcheck: "false",
                        autocapitalize: "off",
                        autocomplete: "off",
                        oninput: move |e| state::editor_update(app, |n| n.body = e.value()),
                    }
                } else {
                    if !title.trim().is_empty() {
                        div { class: "editor-title-view", "{title}" }
                    } else if body.trim().is_empty() {
                        div { class: "editor-title-view empty", "ملاحظة بدون عنوان" }
                    }
                    if preview_html.trim().is_empty() || body.trim().is_empty() {
                        p { class: "editor-preview-empty", "لا يوجد محتوى للمعاينة بعد." }
                    } else {
                        MarkdownView { html: preview_html.clone(), note_id: note.id.clone(), vault: in_vault, class: "editor-preview".to_string() }
                    }
                }

                // Attachments strip
                if !att_rows.is_empty() {
                    div { class: "att-strip",
                        for (hash, src, name, is_video) in att_rows.iter() {
                            AttThumb {
                                key: "{hash}",
                                hash: hash.clone(),
                                src: src.clone(),
                                name: name.clone(),
                                is_video: *is_video,
                            }
                        }
                    }
                }

            }

            // Bottom bar: quick note actions merged in, plus the formatting
            // toolbar (write mode) or the single Edit button (preview mode).
            div {
                class: if view == EditorView::Write { "editor-bottom" } else { "editor-bottom preview-only" },
                div { class: "editor-meta",
                    button {
                        class: "meta-btn",
                        title: "التصنيفات",
                        onclick: move |_| app.sheet.set(Sheet::Labels),
                        Icon { name: "label", size: 18 }
                        span { "{labels_chip_text}" }
                    }
                    if let Some(al) = alarm_chip.clone() {
                        button {
                            class: "meta-btn accent",
                            title: "منبه الملاحظة",
                            onclick: move |_| open_alarm_sheet(app),
                            Icon { name: "bell", size: 18 }
                            span { "{al}" }
                        }
                    }
                    button {
                        class: "meta-btn",
                        title: "إرفاق",
                        onclick: move |_| app.sheet.set(Sheet::Attachments),
                        Icon { name: "add_photo", size: 18 }
                    }
                }
                if view == EditorView::Write {
                    FormatToolbar {}
                }
                button {
                    class: "mode-switch",
                    onclick: move |_| {
                        let mut e = app.editor();
                        if let Some(x) = e.as_mut() {
                            x.view = if x.view == EditorView::Write { EditorView::Preview } else { EditorView::Write };
                        }
                        app.editor.set(e);
                    },
                    Icon { name: mode_icon, size: 18 }
                    "{mode_label}"
                }
            }

            if is_empty_note && is_new {
                div { class: "editor-hint", "ابدأ الكتابة وسيُحفظ تلقائياً" }
            }
        }
    }
}

#[component]
fn AttThumb(hash: String, src: String, name: String, is_video: bool) -> Element {
    let mut app = use_context::<App>();
    let h_remove = hash.clone();
    let src_click = src.clone();
    rsx! {
        div { class: "att-thumb",
            img {
                src: "{src}",
                alt: "{name}",
                onclick: move |_| {
                    if !is_video {
                        app.lightbox.set(Some(src_click.clone()));
                    }
                },
            }
            if is_video {
                span { class: "att-video-badge", Icon { name: "video", size: 14 } }
            }
            button {
                class: "att-remove",
                title: "إزالة من الملاحظة",
                onclick: move |_| state::remove_attachment_from_editor(app, &h_remove),
                Icon { name: "close", size: 12 }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Formatting toolbar
// ----------------------------------------------------------------------

#[component]
fn FormatToolbar() -> Element {
    let mut app = use_context::<App>();
    rsx! {
        div { class: "fmt-bar",
            FmtBtn { icon: "heading", label: "عنوان", action: "line".to_string(), arg: "## ".to_string() }
            FmtBtn { icon: "bold", label: "عريض", action: "inline".to_string(), arg: "**|**|نص عريض".to_string() }
            FmtBtn { icon: "italic", label: "مائل", action: "inline".to_string(), arg: "*|*|نص مائل".to_string() }
            FmtBtn { icon: "text", label: "تسطير", action: "inline".to_string(), arg: "~~|~~|نص".to_string() }
            FmtBtn { icon: "checklist", label: "تحقق", action: "line".to_string(), arg: "- [ ] ".to_string() }
            FmtBtn { icon: "list", label: "قائمة", action: "line".to_string(), arg: "- ".to_string() }
            FmtBtn { icon: "quote", label: "اقتباس", action: "line".to_string(), arg: "> ".to_string() }
            FmtBtn { icon: "code", label: "كود", action: "inline".to_string(), arg: "`|`|كود".to_string() }
            FmtBtn { icon: "code", label: "بلوك كود", action: "block".to_string(), arg: "```rust\n|```|// اكتب الكود هنا".to_string() }
            FmtBtn { icon: "link", label: "رابط", action: "inline".to_string(), arg: "[|](https://)|نص الرابط".to_string() }
            FmtBtn { icon: "grid", label: "جدول", action: "block".to_string(), arg: "| عمود 1 | عمود 2 |\n| --- | --- |\n| | |".to_string() }
            FmtBtn { icon: "row", label: "فاصل", action: "block".to_string(), arg: "---".to_string() }
        }
    }
}

#[component]
fn FmtBtn(icon: &'static str, label: String, action: String, arg: String) -> Element {
    rsx! {
        button {
            class: "fmt-btn",
            title: "{label}",
            onmousedown: move |e| {
                // Keep focus inside the textarea so the selection is preserved.
                e.prevent_default();
            },
            onclick: move |_| {
                let js = if action == "line" {
                    format!("window.rnInsertLine({})", json_str(&arg))
                } else if action == "inline" {
                    let parts: Vec<&str> = arg.split('|').collect();
                    let before = parts.first().copied().unwrap_or("");
                    let after = parts.get(1).copied().unwrap_or("");
                    let ph = parts.get(2).copied().unwrap_or("نص");
                    format!(
                        "window.rnInsertInline({}, {}, {})",
                        json_str(before),
                        json_str(after),
                        json_str(ph)
                    )
                } else {
                    let parts: Vec<&str> = arg.split('|').collect();
                    let before = parts.first().copied().unwrap_or("");
                    let after = parts.get(1).copied().unwrap_or("");
                    format!(
                        "window.rnInsertBlock({}, {})",
                        json_str(before),
                        json_str(after)
                    )
                };
                spawn(async move {
                    let _ = document::eval(&js).await;
                });
            },
            Icon { name: icon, size: 18 }
        }
    }
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

// ----------------------------------------------------------------------
// Alarm sheet (per-note alarm editor)
// ----------------------------------------------------------------------

/// Open the alarm sheet, creating a draft alarm when needed.
pub fn open_alarm_sheet(mut app: App) {
    let Some(mut ed) = app.editor() else { return };
    if ed.alarm_draft.is_none() {
        let now = state::now();
        // Default: next hour, zero minutes.
        let cur = local_from_ms(now);
        let base = cur
            .with_minute(0)
            .and_then(|d| d.with_second(0))
            .and_then(|d| d.with_nanosecond(0))
            .unwrap_or(cur)
            + chrono::Duration::hours(1);
        let anchor = ms_from_local(base.naive_local()).unwrap_or(now + 3_600_000);
        let mut draft = Alarm::once(ed.note.id.clone(), anchor);
        if let Some(existing) = ed.note.alarms.first() {
            draft = existing.clone();
        }
        ed.alarm_draft = Some(draft);
        app.editor.set(Some(ed));
    }
    app.sheet.set(Sheet::Alarm);
}

fn anchor_date_value(ms: i64) -> String {
    let d = local_from_ms(ms);
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

fn with_anchor_time_ms(ms: i64, date_str: &str) -> Option<i64> {
    let cur = local_from_ms(ms);
    let time = NaiveTime::from_hms_opt(cur.hour(), cur.minute(), 0)?;
    let d = NaiveDate::parse_from_str(date_str, "%Y-%m-%d").ok()?;
    ms_from_local(d.and_time(time))
}

fn update_draft(mut app: App, f: impl FnOnce(&mut Alarm)) {
    let mut ed = app.editor();
    if let Some(x) = ed.as_mut() {
        if let Some(d) = x.alarm_draft.as_mut() {
            f(d);
        }
    }
    app.editor.set(ed);
}

#[component]
pub fn AlarmSheet() -> Element {
    let mut app = use_context::<App>();
    let Some(ed) = app.editor() else {
        return rsx! {};
    };
    let Some(draft) = ed.alarm_draft.clone() else {
        return rsx! {};
    };
    let exists = ed.note.alarms.iter().any(|a| a.id == draft.id);
    let anchor = draft.anchor;
    let date_str = anchor_date_value(anchor);
    let anchor_local = local_from_ms(anchor);
    let anchor_hour = anchor_local.hour() as u8;
    let anchor_min = anchor_local.minute() as u8;
    let repeat = draft.repeat.clone();
    let now = state::now();
    let quiet = app.settings().quiet_hours;

    // Repeat kind labels
    let is_once = matches!(repeat, RepeatRule::Once);
    let is_interval = matches!(repeat, RepeatRule::Interval { .. });
    let is_weekly = matches!(repeat, RepeatRule::Weekly { .. });
    let is_monthly = matches!(repeat, RepeatRule::Monthly { .. });
    let is_last = matches!(repeat, RepeatRule::LastDayOfMonth);
    let is_yearly = matches!(repeat, RepeatRule::Yearly { .. });
    let (int_unit, int_every) = match &repeat {
        RepeatRule::Interval { unit, every } => (*unit, *every),
        _ => (RepeatUnit::Day, 1),
    };
    let weekly_days: Vec<u8> = match &repeat {
        RepeatRule::Weekly { days } => days.clone(),
        _ => vec![],
    };
    let monthly_day: u8 = match &repeat {
        RepeatRule::Monthly { days } => days.first().copied().unwrap_or(1),
        _ => 1,
    };
    let (y_month, y_day) = match &repeat {
        RepeatRule::Yearly { month, day } => (*month as u32, *day as u32),
        _ => (1u32, 1u32),
    };
    let sound_name = match &draft.sound {
        AlarmSound::Default => "نغمة الجهاز الافتراضية".to_string(),
        AlarmSound::Silent => "صامت".to_string(),
        AlarmSound::Device { name, .. } => format!("من الجهاز: {name}"),
        AlarmSound::Custom { name, .. } => format!("ملف: {name}"),
    };
    let is_custom_sound = matches!(draft.sound, AlarmSound::Custom { .. });
    let ring = draft.ring_until_stopped;
    let realert_on = draft.realert_every_minutes.is_some();
    let realert_min = draft.realert_every_minutes.unwrap_or(10);
    let realert_label = format!("إعادة التنبيه كل {realert_min} دقيقة حتى التأكيد");
    let pre_alert = draft.pre_alert_minutes;
    let stop_on_done = draft.stop_on_checklist_done;
    let snooze = draft.snooze_minutes;
    let label = draft.label.clone();
    let vibration = draft.vibration;
    let next_fire = rnotes_core::alarm::next_trigger(&draft, now - 1);
    let next_fire_label = next_fire
        .map(|t| {
            format!(
                "أول تنبيه: {} ({})",
                state::fmt_dt(t),
                state::fmt_countdown(t, now)
            )
        })
        .unwrap_or_else(|| "الوقت المحدد في الماضي — اختر وقتاً قادماً".to_string());

    // Closure helpers (all capture `app` which is Copy).
    let anchor_date = date_str.clone();

    rsx! {
        SheetShell {
            title: "منبّه الملاحظة".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),

            // Quick presets
            div { class: "preset-row",
                button { class: "chip chip-btn", onclick: move |_| apply_preset(app, Preset::In10Min), "بعد 10 دقائق" }
                button { class: "chip chip-btn", onclick: move |_| apply_preset(app, Preset::In1Hour), "بعد ساعة" }
                button { class: "chip chip-btn", onclick: move |_| apply_preset(app, Preset::Tonight), "الليلة 9 م" }
                button { class: "chip chip-btn", onclick: move |_| apply_preset(app, Preset::Tomorrow8), "غداً 8 ص" }
                button { class: "chip chip-btn", onclick: move |_| apply_preset(app, Preset::Daily8), "يومياً 8 ص" }
                button { class: "chip chip-btn", onclick: move |_| apply_preset(app, Preset::Weekdays8), "أيام العمل 8 ص" }
            }

            div { class: "alarm-section",
                div { class: "alarm-row two",
                    div { class: "alarm-field",
                        label { class: "field-label", "التاريخ" }
                        DateField {
                            date: anchor_date.clone(),
                            on_change: move |v: String| {
                                let cur = app.editor().and_then(|x| x.alarm_draft.map(|d| d.anchor)).unwrap_or(0);
                                if let Some(ms) = with_anchor_time_ms(cur, &v) {
                                    update_draft(app, move |d| d.anchor = ms);
                                }
                            },
                        }
                    }
                    div { class: "alarm-field",
                        label { class: "field-label", "الوقت" }
                        TimeField {
                            hour: anchor_hour,
                            minute: anchor_min,
                            on_change: move |(h, m): (u8, u8)| {
                                let cur = app.editor().and_then(|x| x.alarm_draft.map(|d| d.anchor)).unwrap_or(0);
                                let date = local_from_ms(cur).date_naive();
                                if let Some(t) = NaiveTime::from_hms_opt(h as u32, m as u32, 0) {
                                    if let Some(ms) = ms_from_local(date.and_time(t)) {
                                        update_draft(app, move |d| d.anchor = ms);
                                    }
                                }
                            },
                        }
                    }
                }
                p { class: "muted-note", "{next_fire_label}" }
            }

            div { class: "alarm-section",
                div { class: "field-label", "التكرار" }
                div { class: "chip-wrap",
                    RepeatChip { key: "once", label: "مرة واحدة".to_string(), active: is_once, rule: RepeatRule::Once }
                    RepeatChip { key: "interval", label: "كل فترة".to_string(), active: is_interval, rule: RepeatRule::Interval { unit: int_unit.max_day_default(), every: int_every.max(1) } }
                    RepeatChip { key: "weekly", label: "أيام الأسبوع".to_string(), active: is_weekly, rule: RepeatRule::Weekly { days: if weekly_days.is_empty() { vec![local_weekday(anchor)] } else { weekly_days.clone() } } }
                    RepeatChip { key: "monthly", label: "يوم من الشهر".to_string(), active: is_monthly, rule: RepeatRule::Monthly { days: vec![monthly_day.max(1)] } }
                    RepeatChip { key: "last", label: "آخر يوم بالشهر".to_string(), active: is_last, rule: RepeatRule::LastDayOfMonth }
                    RepeatChip { key: "yearly", label: "سنوياً".to_string(), active: is_yearly, rule: RepeatRule::Yearly { month: (y_month as u8).clamp(1, 12), day: (y_day as u8).clamp(1, 31) } }
                }

                if is_interval {
                    div { class: "alarm-row",
                        span { class: "inline-label", "كل" }
                        input {
                            r#type: "number",
                            class: "text-input num-input",
                            min: "1",
                            max: "999",
                            value: "{int_every}",
                            onchange: move |e| {
                                let n = e.value().parse::<u32>().unwrap_or(1).max(1);
                                let unit = match app.editor().and_then(|x| x.alarm_draft.map(|d| d.repeat)) {
                                    Some(RepeatRule::Interval { unit, .. }) => unit,
                                    _ => RepeatUnit::Day,
                                };
                                update_draft(app, move |d| d.repeat = RepeatRule::Interval { unit, every: n });
                            },
                        }
                        div { class: "chip-wrap",
                            UnitChip { key: "u-minute", label: "دقيقة".to_string(), unit: RepeatUnit::Minute, active: int_unit == RepeatUnit::Minute }
                            UnitChip { key: "u-hour", label: "ساعة".to_string(), unit: RepeatUnit::Hour, active: int_unit == RepeatUnit::Hour }
                            UnitChip { key: "u-day", label: "يوم".to_string(), unit: RepeatUnit::Day, active: int_unit == RepeatUnit::Day }
                            UnitChip { key: "u-week", label: "أسبوع".to_string(), unit: RepeatUnit::Week, active: int_unit == RepeatUnit::Week }
                            UnitChip { key: "u-month", label: "شهر".to_string(), unit: RepeatUnit::Month, active: int_unit == RepeatUnit::Month }
                            UnitChip { key: "u-year", label: "سنة".to_string(), unit: RepeatUnit::Year, active: int_unit == RepeatUnit::Year }
                        }
                    }
                }
                if is_weekly {
                    div { class: "day-row",
                        for d in 0u8..7 {
                            DayToggle { key: "wd-{d}", day: d, active: weekly_days.contains(&d) }
                        }
                    }
                }
                if is_monthly {
                    div { class: "alarm-row",
                        span { class: "inline-label", "يوم" }
                        input {
                            r#type: "number",
                            class: "text-input num-input",
                            min: "1",
                            max: "31",
                            value: "{monthly_day}",
                            onchange: move |e| {
                                let n = e.value().parse::<u8>().unwrap_or(1).clamp(1, 31);
                                update_draft(app, move |d| d.repeat = RepeatRule::Monthly { days: vec![n] });
                            },
                        }
                        span { class: "inline-label muted", "من كل شهر (يُضبط لآخر يوم في الأشهر الأقصر)" }
                    }
                }
                if is_yearly {
                    div { class: "alarm-row",
                        span { class: "inline-label", "الشهر" }
                        input {
                            r#type: "number",
                            class: "text-input num-input",
                            min: "1",
                            max: "12",
                            value: "{y_month}",
                            onchange: move |e| {
                                let m = e.value().parse::<u8>().unwrap_or(1).clamp(1, 12);
                                let cur_day = match app.editor().and_then(|x| x.alarm_draft.map(|d| d.repeat)) {
                                    Some(RepeatRule::Yearly { day, .. }) => day,
                                    _ => 1,
                                };
                                update_draft(app, move |d| d.repeat = RepeatRule::Yearly { month: m, day: cur_day });
                            },
                        }
                        span { class: "inline-label", "اليوم" }
                        input {
                            r#type: "number",
                            class: "text-input num-input",
                            min: "1",
                            max: "31",
                            value: "{y_day}",
                            onchange: move |e| {
                                let day = e.value().parse::<u8>().unwrap_or(1).clamp(1, 31);
                                let cur_month = match app.editor().and_then(|x| x.alarm_draft.map(|d| d.repeat)) {
                                    Some(RepeatRule::Yearly { month, .. }) => month,
                                    _ => 1,
                                };
                                update_draft(app, move |d| d.repeat = RepeatRule::Yearly { month: cur_month, day });
                            },
                        }
                    }
                }
            }

            div { class: "alarm-section",
                div { class: "field-label", "نغمة التنبيه" }
                div { class: "sound-row",
                    span { class: "sound-name", Icon { name: "volume", size: 16 } " {sound_name}" }
                    button {
                        class: "btn btn-small",
                        onclick: move |_| {
                            state::start_pick_ringtone();
                            state::toast(app, "اختر ملفاً صوتياً من الجهاز");
                        },
                        "اختيار ملف صوتي"
                    }
                }
                div { class: "chip-wrap",
                    SoundChip { label: "افتراضية".to_string(), active: matches!(draft.sound, AlarmSound::Default), sound: AlarmSound::Default }
                    SoundChip { label: "صامت".to_string(), active: matches!(draft.sound, AlarmSound::Silent), sound: AlarmSound::Silent }
                }
                if is_custom_sound {
                    p { class: "muted-note", "سيُستخدم الملف الصوتي المحلي الذي اخترته لهذا المنبه." }
                }
            }

            div { class: "alarm-section",
                div { class: "field-label", "نمط الاهتزاز" }
                div { class: "chip-wrap",
                    VibChip { label: "افتراضي".to_string(), active: vibration == VibrationPattern::Default, pattern: VibrationPattern::Default }
                    VibChip { label: "خفيف".to_string(), active: vibration == VibrationPattern::Light, pattern: VibrationPattern::Light }
                    VibChip { label: "قوي".to_string(), active: vibration == VibrationPattern::Strong, pattern: VibrationPattern::Strong }
                    VibChip { label: "نبض".to_string(), active: vibration == VibrationPattern::Pulse, pattern: VibrationPattern::Pulse }
                    VibChip { label: "قلب".to_string(), active: vibration == VibrationPattern::Heartbeat, pattern: VibrationPattern::Heartbeat }
                    VibChip { label: "طرق".to_string(), active: vibration == VibrationPattern::Knock, pattern: VibrationPattern::Knock }
                    VibChip { label: "صامت".to_string(), active: vibration == VibrationPattern::Silent, pattern: VibrationPattern::Silent }
                }
            }

            div { class: "alarm-section",
                div { class: "field-label", "خيارات ذكية" }
                div { class: "option-block",
                    span { class: "option-label", "مدة الغفوة" }
                    div { class: "chip-wrap",
                        NumChip { key: "sn-5", label: "5 دقائق".to_string(), value: 5, active: snooze == 5, on_pick: move |v: u32| update_draft(app, move |d| d.snooze_minutes = v) }
                        NumChip { key: "sn-10", label: "10 دقائق".to_string(), value: 10, active: snooze == 10, on_pick: move |v: u32| update_draft(app, move |d| d.snooze_minutes = v) }
                        NumChip { key: "sn-15", label: "15 دقيقة".to_string(), value: 15, active: snooze == 15, on_pick: move |v: u32| update_draft(app, move |d| d.snooze_minutes = v) }
                        NumChip { key: "sn-30", label: "30 دقيقة".to_string(), value: 30, active: snooze == 30, on_pick: move |v: u32| update_draft(app, move |d| d.snooze_minutes = v) }
                        NumChip { key: "sn-60", label: "ساعة".to_string(), value: 60, active: snooze == 60, on_pick: move |v: u32| update_draft(app, move |d| d.snooze_minutes = v) }
                    }
                }
                div { class: "option-block",
                    span { class: "option-label", "تنبيه مسبق" }
                    div { class: "chip-wrap",
                        button {
                            class: if pre_alert.is_none() { "chip chip-btn active" } else { "chip chip-btn" },
                            onclick: move |_| update_draft(app, |d| d.pre_alert_minutes = None),
                            "بدون"
                        }
                        NumChip { key: "pa-5", label: "قبل 5 دقائق".to_string(), value: 5, active: pre_alert == Some(5), on_pick: move |v: u32| update_draft(app, move |d| d.pre_alert_minutes = Some(v)) }
                        NumChip { key: "pa-15", label: "قبل 15 دقيقة".to_string(), value: 15, active: pre_alert == Some(15), on_pick: move |v: u32| update_draft(app, move |d| d.pre_alert_minutes = Some(v)) }
                        NumChip { key: "pa-30", label: "قبل 30 دقيقة".to_string(), value: 30, active: pre_alert == Some(30), on_pick: move |v: u32| update_draft(app, move |d| d.pre_alert_minutes = Some(v)) }
                        NumChip { key: "pa-60", label: "قبل ساعة".to_string(), value: 60, active: pre_alert == Some(60), on_pick: move |v: u32| update_draft(app, move |d| d.pre_alert_minutes = Some(v)) }
                    }
                }
                div { class: "option-row",
                    span { class: "option-label", "وضع المنبه: يرن حتى الإيقاف" }
                    Toggle { checked: ring, onchange: move |on: bool| update_draft(app, move |d| d.ring_until_stopped = on) }
                }
                div { class: "option-row",
                    span { class: "option-label", "{realert_label}" }
                    Toggle {
                        checked: realert_on,
                        onchange: move |on: bool| update_draft(app, move |d| d.realert_every_minutes = if on { Some(10) } else { None }),
                    }
                }
                if realert_on {
                    div { class: "chip-wrap",
                        NumChip { key: "ra-5", label: "كل 5 دقائق".to_string(), value: 5, active: realert_min == 5, on_pick: move |v: u32| update_draft(app, move |d| d.realert_every_minutes = Some(v)) }
                        NumChip { key: "ra-10", label: "كل 10 دقائق".to_string(), value: 10, active: realert_min == 10, on_pick: move |v: u32| update_draft(app, move |d| d.realert_every_minutes = Some(v)) }
                        NumChip { key: "ra-15", label: "كل 15 دقيقة".to_string(), value: 15, active: realert_min == 15, on_pick: move |v: u32| update_draft(app, move |d| d.realert_every_minutes = Some(v)) }
                        NumChip { key: "ra-30", label: "كل 30 دقيقة".to_string(), value: 30, active: realert_min == 30, on_pick: move |v: u32| update_draft(app, move |d| d.realert_every_minutes = Some(v)) }
                    }
                }
                div { class: "option-row",
                    span { class: "option-label", "التوقف عند إكمال كل عناصر قائمة التحقق" }
                    Toggle { checked: stop_on_done, onchange: move |on: bool| update_draft(app, move |d| d.stop_on_checklist_done = on) }
                }
                input {
                    r#type: "text",
                    class: "text-input",
                    placeholder: "عنوان مختصر للمنبه (اختياري) — مثال: اتصل بأحمد",
                    value: "{label}",
                    oninput: move |e| update_draft(app, move |d| d.label = e.value()),
                }
                if quiet.enabled {
                    p { class: "muted-note", "ساعات الهدوء مفعّلة: سيصل التنبيه صامتاً خلال ساعات الهدوء." }
                }
            }

            div { class: "sheet-actions two",
                if exists {
                    button {
                        class: "btn btn-danger",
                        onclick: move |_| {
                            if let Some(d) = app.editor().and_then(|x| x.alarm_draft) {
                                state::delete_alarm_from_editor(app, &d.id);
                            }
                        },
                        Icon { name: "trash", size: 16 }
                        "حذف المنبه"
                    }
                } else {
                    button { class: "btn", onclick: move |_| app.sheet.set(Sheet::None), "إلغاء" }
                }
                button {
                    class: "btn btn-primary",
                    onclick: move |_| {
                        // Re-arm a finished one-shot alarm when the user saves it.
                        let now = state::now();
                        update_draft(app, move |d| {
                            if matches!(d.repeat, RepeatRule::Once) && d.anchor <= now {
                                // keep as-is; next_trigger returns None (shown in hint)
                            }
                            d.enabled = true;
                        });
                        state::save_alarm_draft(app);
                        state::toast(app, "تم حفظ المنبه");
                    },
                    Icon { name: "bell", size: 16 }
                    "حفظ المنبه"
                }
            }
        }
    }
}

fn local_weekday(ms: i64) -> u8 {
    local_from_ms(ms).weekday().num_days_from_monday() as u8
}

trait UnitExt {
    fn max_day_default(self) -> RepeatUnit;
}
impl UnitExt for RepeatUnit {
    fn max_day_default(self) -> RepeatUnit {
        self
    }
}

#[component]
fn UnitChip(label: String, unit: RepeatUnit, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "chip chip-btn active"
    } else {
        "chip chip-btn"
    };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let every = match app.editor().and_then(|x| x.alarm_draft.map(|d| d.repeat)) {
                    Some(RepeatRule::Interval { every, .. }) => every,
                    _ => 1,
                };
                update_draft(app, move |d| d.repeat = RepeatRule::Interval { unit, every });
            },
            "{label}"
        }
    }
}

#[component]
fn NumChip(label: String, value: u32, active: bool, on_pick: EventHandler<u32>) -> Element {
    let cls = if active {
        "chip chip-btn active"
    } else {
        "chip chip-btn"
    };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| on_pick.call(value),
            "{label}"
        }
    }
}

#[component]
fn RepeatChip(label: String, active: bool, rule: RepeatRule) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "chip chip-btn active"
    } else {
        "chip chip-btn"
    };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let rule = rule.clone();
                update_draft(app, move |d| d.repeat = rule.clone());
            },
            "{label}"
        }
    }
}

#[component]
fn DayToggle(day: u8, active: bool) -> Element {
    let mut app = use_context::<App>();
    let names = ["ن", "ث", "ر", "خ", "ج", "س", "ح"];
    let label = names[(day as usize).min(6)];
    let cls = if active { "day-btn active" } else { "day-btn" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                update_draft(app, move |d| {
                    let mut days = match &d.repeat {
                        RepeatRule::Weekly { days } => days.clone(),
                        _ => Vec::new(),
                    };
                    if days.contains(&day) {
                        days.retain(|x| *x != day);
                    } else {
                        days.push(day);
                        days.sort_unstable();
                    }
                    if days.is_empty() {
                        days.push(day);
                    }
                    d.repeat = RepeatRule::Weekly { days };
                });
            },
            "{label}"
        }
    }
}

#[component]
fn SoundChip(label: String, active: bool, sound: AlarmSound) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "chip chip-btn active"
    } else {
        "chip chip-btn"
    };
    let sound_click = sound.clone();
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let s = sound_click.clone();
                update_draft(app, move |d| d.sound = s);
            },
            "{label}"
        }
    }
}

#[component]
fn VibChip(label: String, active: bool, pattern: VibrationPattern) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "chip chip-btn active"
    } else {
        "chip chip-btn"
    };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| update_draft(app, move |d| d.vibration = pattern),
            "{label}"
        }
    }
}

#[derive(Clone, Copy)]
enum Preset {
    In10Min,
    In1Hour,
    Tonight,
    Tomorrow8,
    Daily8,
    Weekdays8,
}

fn apply_preset(app: App, preset: Preset) {
    let now = state::now();
    let cur = local_from_ms(now);
    let today = cur.date_naive();
    let build = |date: NaiveDate, h: u32, m: u32| -> i64 {
        ms_from_local(date.and_hms_opt(h, m, 0).unwrap()).unwrap_or(now + 3_600_000)
    };
    let anchor: i64;
    let rule: RepeatRule;
    match preset {
        Preset::In10Min => {
            anchor = now + 600_000;
            rule = RepeatRule::Once;
        }
        Preset::In1Hour => {
            anchor = now + 3_600_000;
            rule = RepeatRule::Once;
        }
        Preset::Tonight => {
            let t = build(today, 21, 0);
            if t > now {
                anchor = t;
            } else {
                anchor = build(today + chrono::Duration::days(1), 21, 0);
            }
            rule = RepeatRule::Once;
        }
        Preset::Tomorrow8 => {
            anchor = build(today + chrono::Duration::days(1), 8, 0);
            rule = RepeatRule::Once;
        }
        Preset::Daily8 => {
            let mut t = build(today, 8, 0);
            if t <= now {
                t = build(today + chrono::Duration::days(1), 8, 0);
            }
            anchor = t;
            rule = RepeatRule::Interval {
                unit: RepeatUnit::Day,
                every: 1,
            };
        }
        Preset::Weekdays8 => {
            let mut d = today;
            for _ in 0..8 {
                let wd = d.weekday().num_days_from_monday();
                let t = build(d, 8, 0);
                if wd <= 4 && t > now {
                    break;
                }
                d += chrono::Duration::days(1);
            }
            anchor = build(d, 8, 0);
            rule = RepeatRule::Weekly {
                days: vec![0, 1, 2, 3, 4],
            };
        }
    }
    update_draft(app, move |d| {
        d.anchor = anchor;
        d.repeat = rule;
    });
}

// ----------------------------------------------------------------------
// Editor attachments sheet + editor "more" sheet
// ----------------------------------------------------------------------

#[component]
pub fn AttachmentsSheet() -> Element {
    let mut app = use_context::<App>();
    let ed = app.editor();
    let (count, rows, in_vault) = match &ed {
        Some(e) => {
            let rows: Vec<(String, String)> = e
                .note
                .attachments
                .iter()
                .map(|a| (a.hash.clone(), a.name.clone()))
                .collect();
            (rows.len(), rows, e.in_vault)
        }
        None => (0, Vec::new(), false),
    };
    rsx! {
        SheetShell {
            title: "إرفاق وسائط".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),
            p { class: "muted-note",
                "تُحفظ الصور والفيديوهات بأصلها الكامل دون إعادة ضغط، وتبقى مرتبطة بالملاحظة."
            }
            if in_vault {
                p { class: "muted-note accent-text", "هذه الملاحظة داخل الخزنة: ستُشفَّر الوسائط المرفقة وتُضمَّن مشفّرة في النسخ الاحتياطية." }
            }
            button {
                class: "btn btn-primary btn-wide",
                onclick: move |_| {
                    app.sheet.set(Sheet::None);
                    state::start_attach_media();
                },
                Icon { name: "add_photo", size: 18 }
                "اختيار صور أو فيديوهات من الجهاز"
            }
            if count > 0 {
                div { class: "att-sheet-list",
                    for (hash, name) in rows.iter() {
                        AttachRow { key: "{hash}", hash: hash.clone(), name: name.clone() }
                    }
                }
            }
        }
    }
}

#[component]
fn AttachRow(hash: String, name: String) -> Element {
    let mut app = use_context::<App>();
    let h = hash.clone();
    rsx! {
        div { class: "att-sheet-row",
            span { class: "att-sheet-name", Icon { name: "image", size: 16 } " {name}" }
            button {
                class: "icon-btn small danger-icon",
                onclick: move |_| state::remove_attachment_from_editor(app, &h),
                Icon { name: "trash", size: 17 }
            }
        }
    }
}

/// The editor "more" menu (export, duplicate, vault, delete).
#[component]
pub fn EditorMenuSheet() -> Element {
    let mut app = use_context::<App>();
    let Some(ed) = app.editor() else {
        return rsx! {};
    };
    let note = ed.note.clone();
    let in_vault = ed.in_vault;
    let is_new = ed.is_new;
    let id = note.id.clone();
    let id_dup = note.id.clone();
    let id_md = note.id.clone();
    let id_zip = note.id.clone();
    let id_vault = note.id.clone();
    let id_trash = note.id.clone();
    let id_vault_del = note.id.clone();
    let id_vault_del_yes = note.id.clone();
    let confirm_deletes = app.settings().confirm_deletes;
    let mut confirm_del = use_signal(|| false);
    let md = storage::note_to_markdown(&note, false, "");
    let title = note.display_title();
    let tpl_name = if title.trim().is_empty() {
        "قالبي".to_string()
    } else {
        title.clone()
    };
    let tpl_body = note.body.clone();
    let tpl_labels = note.labels.clone();
    let tpl_color = note.color.clone();
    let show_actions = !(is_new && note.title.trim().is_empty() && note.body.trim().is_empty());

    rsx! {
        SheetShell {
            title: "خيارات الملاحظة".to_string(),
            on_close: move |_| app.sheet.set(Sheet::None),
            div { class: "action-list",
                if show_actions && !in_vault {
                    button {
                        class: "sheet-row",
                        onclick: move |_| {
                            app.sheet.set(Sheet::None);
                            state::start_export_note_md(&id, false);
                            state::toast(app, "اختر مكان حفظ ملف MD");
                        },
                        Icon { name: "download", size: 20 }
                        span { class: "sheet-row-label", "تصدير كملف Markdown (.md)" }
                    }
                    button {
                        class: "sheet-row",
                        onclick: move |_| {
                            app.sheet.set(Sheet::None);
                            state::start_export_note_md(&id_zip, true);
                            state::toast(app, "اختر مكان حفظ ملف ZIP");
                        },
                        Icon { name: "download", size: 20 }
                        span { class: "sheet-row-label", "تصدير MD مع الوسائط (ZIP)" }
                    }
                    button {
                        class: "sheet-row",
                        onclick: move |_| {
                            crate::platform::share_text(&md, &title);
                            app.sheet.set(Sheet::None);
                        },
                        Icon { name: "share", size: 20 }
                        span { class: "sheet-row-label", "مشاركة النص" }
                    }
                    if !is_new {
                        button {
                            class: "sheet-row",
                            onclick: move |_| {
                                state::save_editor(app);
                                state::close_editor(app);
                                state::duplicate_note(app, &id_dup);
                            },
                            Icon { name: "copy", size: 20 }
                            span { class: "sheet-row-label", "نسخ الملاحظة" }
                        }
                    }
                }
                if show_actions {
                    button {
                        class: "sheet-row",
                        onclick: move |_| {
                            let now = state::now();
                            let tpl = rnotes_core::model::Template {
                                id: format!("custom:{}", rnotes_core::model::new_id()),
                                name: tpl_name.clone(),
                                icon: "⭐".to_string(),
                                body: tpl_body.clone(),
                                title: String::new(),
                                labels: tpl_labels.clone(),
                                color: tpl_color.clone(),
                                builtin: false,
                                position: 100,
                                created_at: now,
                                updated_at: now,
                            };
                            app.sheet.set(Sheet::None);
                            app.template_edit.set(Some(tpl));
                        },
                        Icon { name: "template", size: 20 }
                        span { class: "sheet-row-label", "حفظ كقالب" }
                    }
                }
                if !in_vault {
                    button {
                        class: "sheet-row",
                        onclick: move |_| {
                            state::save_editor(app);
                            state::close_editor(app);
                            if state::vault_configured() {
                                state::move_note_to_vault(app, &id_vault);
                            } else {
                                app.screen.set(crate::state::Screen::Vault);
                                state::toast(app, "أنشئ رمز الخزنة أولاً");
                            }
                        },
                        Icon { name: "shield", size: 20 }
                        span { class: "sheet-row-label", "نقل إلى الخزنة" }
                        span { class: "sheet-row-hint", "🔐" }
                    }
                    if !is_new {
                        button {
                            class: "sheet-row",
                            onclick: move |_| {
                                state::close_editor(app);
                                state::set_trashed(app, &id_trash, true);
                                state::toast(app, "نُقلت الملاحظة إلى المهملات");
                            },
                            Icon { name: "trash", size: 20 }
                            span { class: "sheet-row-label", "نقل إلى المهملات" }
                        }
                    }
                } else if !is_new {
                    if confirm_del() {
                        button {
                            class: "sheet-row danger",
                            onclick: move |_| {
                                state::close_editor(app);
                                state::delete_vault_note(app, &id_vault_del_yes);
                                state::toast(app, "حُذفت الملاحظة من الخزنة");
                            },
                            Icon { name: "trash", size: 20 }
                            span { class: "sheet-row-label", "تأكيد الحذف نهائياً" }
                        }
                        button {
                            class: "sheet-row",
                            onclick: move |_| confirm_del.set(false),
                            span { class: "sheet-row-label", "إلغاء" }
                        }
                    } else {
                        button {
                            class: "sheet-row danger",
                            onclick: move |_| {
                                if confirm_deletes {
                                    confirm_del.set(true);
                                } else {
                                    state::close_editor(app);
                                    state::delete_vault_note(app, &id_vault_del);
                                    state::toast(app, "حُذفت الملاحظة من الخزنة");
                                }
                            },
                            Icon { name: "trash", size: 20 }
                            span { class: "sheet-row-label", "حذف نهائي" }
                        }
                    }
                }
            }
        }
    }
}
