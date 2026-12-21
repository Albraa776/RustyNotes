//! Settings screen and first-run onboarding overlay.

use dioxus::prelude::*;
use rnotes_core::backup::is_backup_due;
use rnotes_core::settings::{BackupFrequency, CardSize, DarkMode, FontSize, ThemeId, ViewMode};

use crate::platform;
use crate::state::{self, App, Sheet};
use crate::storage;
use crate::ui::home::{view_mode_icon, view_mode_label};
use crate::ui::{Icon, Toggle};

const ACCENTS: [(&str, &str); 16] = [
    ("#ffb74d", "كهرماني"),
    ("#ff8a65", "مرجاني"),
    ("#ef5350", "أحمر"),
    ("#f06292", "وردي"),
    ("#d946ef", "أرجواني"),
    ("#ab47bc", "بنفسجي"),
    ("#7c6cf6", "نيلي"),
    ("#5c6bc0", "أزرق داكن"),
    ("#4fc3f7", "سماوي"),
    ("#38bdf8", "أزرق"),
    ("#26a69a", "تركواز"),
    ("#34d399", "زمردي"),
    ("#81c784", "أخضر"),
    ("#a3e635", "ليموني"),
    ("#a1887f", "بني"),
    ("#78909c", "رمادي"),
];

#[component]
pub fn SettingsView() -> Element {
    let mut app = use_context::<App>();
    let s = app.settings();
    let stats = app.stats();
    let backup_files = app.backup_files();
    let total_backup_size: u64 = backup_files.iter().map(|f| f.size).sum();

    let theme = s.theme;
    let dark_mode = s.dark_mode;
    let font_size = s.font_size;
    let view_mode = s.view_mode;
    let grid_columns = s.grid_columns;
    let card_size = s.card_size;
    let backup_on = s.backup.enabled;
    let freq = s.backup.frequency;
    let backup_time = format!("{:02}:{:02}", s.backup.hour, s.backup.minute);
    let weekday = s.backup.weekday;
    let day_of_month = s.backup.day_of_month;
    let bmonth = s.backup.month;
    let bmonth_day = s.backup.month_day;
    let quiet_on = s.quiet_hours.enabled;
    let quiet_start = format!(
        "{:02}:{:02}",
        s.quiet_hours.start_minute / 60,
        s.quiet_hours.start_minute % 60
    );
    let quiet_end = format!(
        "{:02}:{:02}",
        s.quiet_hours.end_minute / 60,
        s.quiet_hours.end_minute % 60
    );
    let relative_time = s.relative_time;
    let confirm_deletes = s.confirm_deletes;
    let link_previews = s.link_previews;
    let accent = s.accent.clone().unwrap_or_default();
    let locale = s.locale.clone();
    let is_en = locale == "en";
    let accent_input = if accent.is_empty() {
        "#ffb74d".to_string()
    } else {
        accent.clone()
    };
    let notif_ok = platform::notifications_enabled();
    let version = rnotes_core::version();
    let backup_off = freq == BackupFrequency::Off;
    let is_weekly = freq == BackupFrequency::Weekly;
    let is_monthly = freq == BackupFrequency::Monthly;
    let is_yearly = freq == BackupFrequency::Yearly;
    let vault_configured = state::vault_configured();
    let yearly_retention_label: String = if s.backup.retention_yearly == 0 {
        "كله".to_string()
    } else {
        s.backup.retention_yearly.to_string()
    };
    // Build composed sentences as single strings so the whole sentence is one
    // DOM text node (keeps live language switching reliable).
    let backup_help = format!(
        "يعمل المنبّه في الخلفية دون أي إشعار أو صوت، ويعوّض أي نسخة فائتة عند فتح التطبيق. الاحتفاظ: يومي {} • أسبوعي {} • شهري {} • سنوي {}.",
        s.backup.retention_daily,
        s.backup.retention_weekly,
        s.backup.retention_monthly,
        yearly_retention_label
    );
    let backup_count_label = format!("{} نسخة احتياطية محلية", backup_files.len());
    let manage_backups_label = format!("إدارة النسخ ({})", backup_files.len());

    rsx! {
        div { class: "screen settings-screen",
            header { class: "topbar",
                div { class: "brand",
                    Icon { name: "settings", size: 20 }
                    span { class: "brand-title", "الإعدادات" }
                }
            }
            div { class: "notes-scroll",
                // ── Language ────────────────────────────────────────
                section { class: "set-section",
                    h3 { class: "set-title", Icon { name: "language", size: 17 } " اللغة" }
                    div { class: "set-row",
                        span { class: "set-label", Icon { name: "language", size: 16 } " لغة الواجهة" }
                        div { class: "seg-row lang-seg",
                            LangBtn { label: "العربية".to_string(), code: "ar".to_string(), active: locale == "ar" }
                            LangBtn { label: "English".to_string(), code: "en".to_string(), active: is_en }
                        }
                    }
                    p { class: "muted-note",
                        if is_en { "English interface (left to right) with full mixed-text support." } else { "الواجهة بالعربية (RTL) مع دعم كامل للنصوص المختلطة." }
                    }
                }

                // ── Appearance ───────────────────────────────────────
                section { class: "set-section",
                    h3 { class: "set-title", Icon { name: "palette", size: 17 } " المظهر والثيمات" }
                    div { class: "theme-grid",
                        for t in ThemeId::ALL.iter() {
                            ThemeCard { key: "{t.key()}", theme: *t, active: theme == *t }
                        }
                    }
                    div { class: "set-row",
                        span { class: "set-label", Icon { name: "moon", size: 16 } " الوضع الليلي" }
                        div { class: "seg-row",
                            DarkModeBtn { label: "تلقائي".to_string(), value: DarkMode::System, active: dark_mode == DarkMode::System }
                            DarkModeBtn { label: "فاتح".to_string(), value: DarkMode::Light, active: dark_mode == DarkMode::Light }
                            DarkModeBtn { label: "داكن".to_string(), value: DarkMode::Dark, active: dark_mode == DarkMode::Dark }
                        }
                    }
                    p { class: "muted-note", "كل الثيمات تعمل بالوضع الفاتح والداكن." }
                    div { class: "set-row accent-block",
                        span { class: "set-label", Icon { name: "sparkle", size: 16 } " لون التمييز" }
                        div { class: "accent-controls",
                            div { class: "accent-custom-row",
                                label { class: "accent-custom", title: "لون مخصص",
                                    input {
                                        r#type: "color",
                                        class: "accent-input",
                                        value: "{accent_input}",
                                        oninput: move |e| {
                                            let mut x = app.settings();
                                            x.accent = Some(e.value());
                                            state::save_settings(app, x);
                                        },
                                    }
                                    span { class: "accent-custom-label", Icon { name: "palette", size: 15 } " لون مخصص…" }
                                }
                                if !accent.is_empty() {
                                    button {
                                        class: "btn btn-small accent-reset",
                                        onclick: move |_| {
                                            let mut x = app.settings();
                                            x.accent = None;
                                            state::save_settings(app, x);
                                        },
                                        "إعادة التعيين"
                                    }
                                }
                            }
                            div { class: "accent-row",
                                for (hex, name) in ACCENTS.iter() {
                                    AccentDot { key: "{hex}", hex: (*hex).to_string(), name: (*name).to_string(), active: accent == *hex }
                                }
                            }
                        }
                    }
                    div { class: "set-row",
                        span { class: "set-label", Icon { name: "heading", size: 16 } " حجم الخط" }
                        div { class: "seg-row font-seg",
                            FontSizeBtn { label: "صغير".to_string(), value: FontSize::Small, active: font_size == FontSize::Small }
                            FontSizeBtn { label: "متوسط".to_string(), value: FontSize::Medium, active: font_size == FontSize::Medium }
                            FontSizeBtn { label: "كبير".to_string(), value: FontSize::Large, active: font_size == FontSize::Large }
                            FontSizeBtn { label: "أكبر".to_string(), value: FontSize::XLarge, active: font_size == FontSize::XLarge }
                        }
                    }
                }

                // ── Layout defaults ─────────────────────────────────
                section { class: "set-section",
                    h3 { class: "set-title", Icon { name: "grid", size: 17 } " طريقة عرض الملاحظات" }
                    div { class: "view-choice-row",
                        for m in [ViewMode::Masonry, ViewMode::Comfortable, ViewMode::Compact, ViewMode::Gallery, ViewMode::Notebook] {
                            ViewModeBtn { key: "{view_mode_key(m)}", mode: m, active: view_mode == m }
                        }
                    }
                    div { class: "set-row",
                        span { class: "set-label", "عدد الأعمدة (الشبكة)" }
                        div { class: "seg-row",
                            ColumnsOpt { label: "تلقائي".to_string(), value: 0, active: grid_columns == 0 }
                            ColumnsOpt { label: "1".to_string(), value: 1, active: grid_columns == 1 }
                            ColumnsOpt { label: "2".to_string(), value: 2, active: grid_columns == 2 }
                            ColumnsOpt { label: "3".to_string(), value: 3, active: grid_columns == 3 }
                        }
                    }
                    div { class: "set-row",
                        span { class: "set-label", "حجم البطاقات" }
                        div { class: "seg-row",
                            CardSizeOpt { label: "صغير".to_string(), value: CardSize::Small, active: card_size == CardSize::Small }
                            CardSizeOpt { label: "متوسط".to_string(), value: CardSize::Medium, active: card_size == CardSize::Medium }
                            CardSizeOpt { label: "كبير".to_string(), value: CardSize::Large, active: card_size == CardSize::Large }
                        }
                    }
                    div { class: "set-row",
                        span { class: "set-label", "عرض الوقت النسبي (قبل 5 دقائق)" }
                        Toggle { checked: relative_time, onchange: move |on: bool| { let mut x = app.settings(); x.relative_time = on; state::save_settings(app, x); } }
                    }
                    div { class: "set-row",
                        span { class: "set-label", "تأكيد الحذف النهائي" }
                        Toggle { checked: confirm_deletes, onchange: move |on: bool| { let mut x = app.settings(); x.confirm_deletes = on; state::save_settings(app, x); } }
                    }
                    div { class: "set-row",
                        span { class: "set-label", "بطاقات معاينة الروابط والوسائط" }
                        Toggle { checked: link_previews, onchange: move |on: bool| { let mut x = app.settings(); x.link_previews = on; state::save_settings(app, x); } }
                    }
                }

                // ── Automatic backups ───────────────────────────────
                section { class: "set-section",
                    h3 { class: "set-title", Icon { name: "save", size: 17 } " النسخ الاحتياطي التلقائي" }
                    div { class: "set-row",
                        span { class: "set-label", "تشغيل النسخ التلقائي (بمنبّه صامت في الخلفية)" }
                        Toggle {
                            checked: backup_on,
                            onchange: move |on: bool| {
                                let mut x = app.settings();
                                x.backup.enabled = on;
                                if on && x.backup.frequency == BackupFrequency::Off {
                                    x.backup.frequency = BackupFrequency::Daily;
                                }
                                state::save_settings(app, x);
                                state::toast(app, if on { "فُعّل النسخ التلقائي ✓" } else { "أُوقف النسخ التلقائي" });
                            },
                        }
                    }
                    if backup_on {
                        div { class: "set-row",
                            span { class: "set-label", "الدورية" }
                            div { class: "chip-wrap",
                                FreqChip { label: "يومي".to_string(), value: BackupFrequency::Daily, active: freq == BackupFrequency::Daily }
                                FreqChip { label: "أسبوعي".to_string(), value: BackupFrequency::Weekly, active: freq == BackupFrequency::Weekly }
                                FreqChip { label: "شهري".to_string(), value: BackupFrequency::Monthly, active: freq == BackupFrequency::Monthly }
                                FreqChip { label: "سنوي".to_string(), value: BackupFrequency::Yearly, active: freq == BackupFrequency::Yearly }
                            }
                        }
                        div { class: "set-row",
                            span { class: "set-label", "وقت النسخ" }
                            input {
                                r#type: "time",
                                class: "text-input small",
                                value: "{backup_time}",
                                onchange: move |e| {
                                    let v = e.value();
                                    let mut parts = v.split(':');
                                    let h: u8 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(2).min(23);
                                    let m: u8 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0).min(59);
                                    let mut x = app.settings();
                                    x.backup.hour = h;
                                    x.backup.minute = m;
                                    state::save_settings(app, x);
                                },
                            }
                        }
                        if is_weekly {
                            div { class: "set-row",
                                span { class: "set-label", "يوم الأسبوع" }
                                select {
                                    class: "text-input small",
                                    value: "{weekday}",
                                    onchange: move |e| {
                                        let mut x = app.settings();
                                        x.backup.weekday = e.value().parse::<u8>().unwrap_or(4).min(6);
                                        state::save_settings(app, x);
                                    },
                                    option { value: "0", "الاثنين" }
                                    option { value: "1", "الثلاثاء" }
                                    option { value: "2", "الأربعاء" }
                                    option { value: "3", "الخميس" }
                                    option { value: "4", "الجمعة" }
                                    option { value: "5", "السبت" }
                                    option { value: "6", "الأحد" }
                                }
                            }
                        }
                        if is_monthly {
                            div { class: "set-row",
                                span { class: "set-label", "يوم الشهر (1–31)" }
                                input {
                                    r#type: "number",
                                    class: "text-input small num-input",
                                    min: "1",
                                    max: "31",
                                    value: "{day_of_month}",
                                    onchange: move |e| {
                                        let mut x = app.settings();
                                        x.backup.day_of_month = e.value().parse::<u8>().unwrap_or(1).clamp(1, 31);
                                        state::save_settings(app, x);
                                    },
                                }
                            }
                        }
                        if is_yearly {
                            div { class: "set-row",
                                span { class: "set-label", "الشهر / اليوم" }
                                div { class: "inline-pair",
                                    input {
                                        r#type: "number",
                                        class: "text-input small num-input",
                                        min: "1",
                                        max: "12",
                                        value: "{bmonth}",
                                        onchange: move |e| {
                                            let mut x = app.settings();
                                            x.backup.month = e.value().parse::<u8>().unwrap_or(1).clamp(1, 12);
                                            state::save_settings(app, x);
                                        },
                                    }
                                    input {
                                        r#type: "number",
                                        class: "text-input small num-input",
                                        min: "1",
                                        max: "31",
                                        value: "{bmonth_day}",
                                        onchange: move |e| {
                                            let mut x = app.settings();
                                            x.backup.month_day = e.value().parse::<u8>().unwrap_or(1).clamp(1, 31);
                                            state::save_settings(app, x);
                                        },
                                    }
                                }
                            }
                        }
                        p { class: "muted-note", "{backup_help}" }
                        if is_backup_due(&s.backup, state::now()) {
                            button {
                                class: "btn btn-small",
                                onclick: move |_| {
                                    if let Some(k) = rnotes_core::backup::kind_for_frequency(app.settings().backup.frequency) {
                                        if state::create_auto_backup_now(app, k) { state::toast(app, "أُنشئت النسخة المستحقة الآن ✓"); }
                                    }
                                },
                                Icon { name: "save", size: 15 }
                                "إنشاء النسخة المستحقة الآن"
                            }
                        }
                    }
                }

                // ── Quiet hours & notifications ─────────────────────
                section { class: "set-section",
                    h3 { class: "set-title", Icon { name: "bell", size: 17 } " الإشعارات وساعات الهدوء" }
                    if !notif_ok {
                        div { class: "set-row",
                            span { class: "set-label", "إذن الإشعارات غير مفعّل" }
                            button { class: "btn btn-small", onclick: move |_| platform::request_notification_permission(), "السماح بالإشعارات" }
                        }
                    }
                    div { class: "set-row",
                        span { class: "set-label", "ساعات الهدوء (تنبيهات صامتة)" }
                        Toggle { checked: quiet_on, onchange: move |on: bool| { let mut x = app.settings(); x.quiet_hours.enabled = on; state::save_settings(app, x); } }
                    }
                    if quiet_on {
                        div { class: "set-row",
                            span { class: "set-label", "من / إلى" }
                            div { class: "inline-pair",
                                QuietTime { key: "qs", value: quiet_start.clone(), is_start: true }
                                QuietTime { key: "qe", value: quiet_end.clone(), is_start: false }
                            }
                        }
                    }
                    p { class: "muted-note", "لا يتجاوز التطبيق الوضع الصامت إلا إذا سمحت له بذلك من إعدادات النظام." }
                }

                // ── Data & stats ────────────────────────────────────
                section { class: "set-section",
                    h3 { class: "set-title", Icon { name: "save", size: 17 } " البيانات والإحصاءات" }
                    div { class: "stat-grid",
                        div { class: "stat-box", strong { "{stats.active_notes}" } span { "ملاحظة نشطة" } }
                        div { class: "stat-box", strong { "{stats.archived_notes}" } span { "مؤرشفة" } }
                        div { class: "stat-box", strong { "{stats.trashed_notes}" } span { "في المهملات" } }
                        div { class: "stat-box", strong { "{stats.labels}" } span { "تصنيف" } }
                        div { class: "stat-box", strong { "{stats.checklists}" } span { "قائمة تحقق" } }
                        div { class: "stat-box", strong { "{stats.total_words}" } span { "كلمة" } }
                        div { class: "stat-box", strong { "{stats.notes_with_media}" } span { "بها وسائط" } }
                        div { class: "stat-box", strong { "{stats.active_alarms}" } span { "منبه نشط" } }
                        div { class: "stat-box wide", strong { "{storage::human_size(total_backup_size)}" } span { "{backup_count_label}" } }
                    }
                    div { class: "set-actions",
                        button {
                            class: "btn btn-small",
                            onclick: move |_| {
                                state::start_import_keep_zip();
                                state::toast(app, "اختر ملف Google Takeout ZIP");
                            },
                            Icon { name: "import", size: 15 }
                            "استيراد من Google Keep"
                        }
                        button {
                            class: "btn btn-small",
                            onclick: move |_| app.sheet.set(Sheet::BackupExport),
                            Icon { name: "export", size: 15 }
                            "تصدير نسخة كاملة"
                        }
                        button {
                            class: "btn btn-small",
                            onclick: move |_| state::start_import_snapshot(),
                            Icon { name: "import", size: 15 }
                            "فتح ملف نسخة (.rnotes)"
                        }
                        button {
                            class: "btn btn-small",
                            onclick: move |_| app.screen.set(state::Screen::Backups),
                            Icon { name: "save", size: 15 }
                            "{manage_backups_label}"
                        }
                    }
                }

                // ── Vault ──────────────────────────────────────────
                section { class: "set-section",
                    h3 { class: "set-title", Icon { name: "shield", size: 17 } " الخزنة" }
                    div { class: "set-row",
                        span { class: "set-label",
                            if vault_configured { "الخزنة مهيأة ومشفّرة (Argon2id + XChaCha20-Poly1305)" } else { "لم تُنشئ الخزنة بعد" }
                        }
                        button {
                            class: "btn btn-small",
                            onclick: move |_| app.screen.set(state::Screen::Vault),
                            Icon { name: "shield", size: 15 }
                            if vault_configured { "فتح الخزنة" } else { "إنشاء الخزنة" }
                        }
                    }
                }

                // ── About ───────────────────────────────────────────
                section { class: "set-section about",
                    h3 { class: "set-title", Icon { name: "info", size: 17 } " حول التطبيق" }
                    p { class: "about-name", "RustyNotes v{version}" }
                    p { class: "muted-note", "تطبيق ملاحظات خاص يعمل دون إنترنت، مكتوب بلغة Rust 100% (Dioxus + redb)، مفتوح المصدر بالكامل تحت رخصة GPL-3.0." }
                    p { class: "muted-note", "يعمل على أندرويد 7.0 (API 24) فأحدث الإصدارات. بدون تتبّع، بدون حسابات، بدون سحابة." }
                    div { class: "set-actions",
                        button {
                            class: "btn btn-small",
                            onclick: move |_| platform::open_url("https://github.com/Albraa776/RustyNotes"),
                            Icon { name: "link", size: 15 }
                            "المستودع على GitHub"
                        }
                        button {
                            class: "btn btn-small",
                            onclick: move |_| platform::open_url("https://www.gnu.org/licenses/gpl-3.0.html"),
                            Icon { name: "info", size: 15 }
                            "رخصة GPL-3.0"
                        }
                    }
                }
                div { class: "scroll-spacer" }
            }
        }
    }
}

fn view_mode_key(m: ViewMode) -> &'static str {
    crate::ui::home::view_mode_key(m)
}

#[component]
fn ThemeCard(theme: ThemeId, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = format!(
        "theme-card theme-prev-{}{}",
        theme.key(),
        if active { " active" } else { "" }
    );
    let name = theme.name_ar();
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                let mut s = app.settings();
                s.theme = theme;
                state::save_settings(app, s);
            },
            div { class: "theme-preview",
                span { class: "tp-bg" }
                span { class: "tp-card tp-card-a" }
                span { class: "tp-card tp-card-b" }
                span { class: "tp-accent" }
            }
            span { class: "theme-name", "{name}" }
            if active {
                span { class: "theme-check", Icon { name: "check", size: 13 } }
            }
        }
    }
}

#[component]
fn LangBtn(label: String, code: String, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "seg-btn active" } else { "seg-btn" };
    let _ = &mut app;
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| state::set_locale(app, &code),
            "{label}"
        }
    }
}

#[component]
fn DarkModeBtn(label: String, value: DarkMode, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "seg-btn active" } else { "seg-btn" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| { let mut s = app.settings(); s.dark_mode = value; state::save_settings(app, s); },
            "{label}"
        }
    }
}

#[component]
fn FontSizeBtn(label: String, value: FontSize, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "seg-btn active" } else { "seg-btn" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| { let mut s = app.settings(); s.font_size = value; state::save_settings(app, s); },
            "{label}"
        }
    }
}

#[component]
fn AccentDot(hex: String, name: String, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "accent-dot active"
    } else {
        "accent-dot"
    };
    let style = format!("background:{hex}");
    let h = hex.clone();
    rsx! {
        button {
            class: "{cls}",
            title: "{name}",
            style: "{style}",
            onclick: move |_| {
                let mut s = app.settings();
                s.accent = if active { None } else { Some(h.clone()) };
                state::save_settings(app, s);
            },
        }
    }
}

#[component]
fn ViewModeBtn(mode: ViewMode, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "view-choice active"
    } else {
        "view-choice"
    };
    let label = view_mode_label(mode);
    let ic = view_mode_icon(mode);
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| { let mut s = app.settings(); s.view_mode = mode; state::save_settings(app, s); },
            Icon { name: ic, size: 20 }
            span { "{label}" }
        }
    }
}

#[component]
fn ColumnsOpt(label: String, value: u8, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "seg-btn active" } else { "seg-btn" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| { let mut s = app.settings(); s.grid_columns = value; state::save_settings(app, s); },
            "{label}"
        }
    }
}

#[component]
fn CardSizeOpt(label: String, value: CardSize, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "seg-btn active" } else { "seg-btn" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| { let mut s = app.settings(); s.card_size = value; state::save_settings(app, s); },
            "{label}"
        }
    }
}

#[component]
fn FreqChip(label: String, value: BackupFrequency, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active {
        "chip chip-btn active"
    } else {
        "chip chip-btn"
    };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| { let mut s = app.settings(); s.backup.frequency = value; s.backup.enabled = true; state::save_settings(app, s); },
            "{label}"
        }
    }
}

#[component]
fn QuietTime(value: String, is_start: bool) -> Element {
    let mut app = use_context::<App>();
    rsx! {
        input {
            r#type: "time",
            class: "text-input small",
            value: "{value}",
            onchange: move |e| {
                let v = e.value();
                let mut parts = v.split(':');
                let h: u16 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0).min(23);
                let m: u16 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0).min(59);
                let mins = h * 60 + m;
                let mut s = app.settings();
                if is_start { s.quiet_hours.start_minute = mins; } else { s.quiet_hours.end_minute = mins; }
                state::save_settings(app, s);
            },
        }
    }
}

// ----------------------------------------------------------------------
// First-run onboarding
// ----------------------------------------------------------------------

#[component]
pub fn OnboardingOverlay() -> Element {
    let mut app = use_context::<App>();
    let mut step = use_signal(|| 0u8);
    let mut s = app.settings();
    let freq = s.backup.frequency;
    let enabled = s.backup.enabled;
    let time_val = format!("{:02}:{:02}", s.backup.hour, s.backup.minute);
    let weekday = s.backup.weekday;
    let day_of_month = s.backup.day_of_month;
    let st = step();
    let is_weekly = freq == BackupFrequency::Weekly;
    let is_monthly = freq == BackupFrequency::Monthly;

    if st == 0 {
        rsx! {
            div { class: "overlay onboarding",
                div { class: "onboard-card",
                    div { class: "splash-logo", "R" }
                    h1 { class: "onboard-title", "مرحباً بك في RustyNotes" }
                    p { class: "onboard-text", "ملاحظاتك كلها على جهازك: محرر غني بحماية للكود، خزنة مشفّرة، منبهات ذكية، ونسخ احتياطي تلقائي — بدون إنترنت وبدون حسابات." }
                    div { class: "onboard-feats",
                        span { class: "chip", Icon { name: "edit", size: 13 } " محرر Markdown" }
                        span { class: "chip", Icon { name: "shield", size: 13 } " خزنة مشفّرة" }
                        span { class: "chip", Icon { name: "bell", size: 13 } " منبهات لكل ملاحظة" }
                        span { class: "chip", Icon { name: "save", size: 13 } " نسخ تلقائي صامت" }
                        span { class: "chip", Icon { name: "image", size: 13 } " صور وفيديو" }
                        span { class: "chip", Icon { name: "palette", size: 13 } " 15 ثيمات" }
                    }
                    button {
                        class: "btn btn-primary btn-wide btn-big",
                        onclick: move |_| step.set(1),
                        "التالي"
                        Icon { name: "back", size: 18 }
                    }
                }
            }
        }
    } else {
        rsx! {
            div { class: "overlay onboarding",
                div { class: "onboard-card",
                    div { class: "onboard-step", "الخطوة 2 من 2" }
                    h2 { class: "onboard-title small", "متى نأخذ نسخة احتياطية تلقائية؟" }
                    p { class: "onboard-text", "اختر الدورية والوقت. يعمل المنبّه في الخلفية بصمت تام دون أي إشعار أو إزعاج، ويمكنك تغيير ذلك لاحقاً من الإعدادات." }
                    div { class: "chip-wrap center",
                        FreqOpt { label: "يومي".to_string(), value: BackupFrequency::Daily, active: enabled && freq == BackupFrequency::Daily }
                        FreqOpt { label: "أسبوعي".to_string(), value: BackupFrequency::Weekly, active: enabled && freq == BackupFrequency::Weekly }
                        FreqOpt { label: "شهري".to_string(), value: BackupFrequency::Monthly, active: enabled && freq == BackupFrequency::Monthly }
                        FreqOpt { label: "سنوي".to_string(), value: BackupFrequency::Yearly, active: enabled && freq == BackupFrequency::Yearly }
                        FreqOpt { label: "لاحقاً (إيقاف)".to_string(), value: BackupFrequency::Off, active: !enabled || freq == BackupFrequency::Off }
                    }
                    if enabled && freq != BackupFrequency::Off {
                        div { class: "onboard-time-row",
                            label { class: "field-label", "الوقت" }
                            input {
                                r#type: "time",
                                class: "text-input",
                                value: "{time_val}",
                                onchange: move |e| {
                                    let v = e.value();
                                    let mut parts = v.split(':');
                                    let h: u8 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(2).min(23);
                                    let m: u8 = parts.next().and_then(|x| x.parse().ok()).unwrap_or(0).min(59);
                                    let mut cur = app.settings();
                                    cur.backup.hour = h;
                                    cur.backup.minute = m;
                                    state::save_settings(app, cur);
                                },
                            }
                        }
                        if is_weekly {
                            div { class: "onboard-time-row",
                                label { class: "field-label", "يوم الأسبوع" }
                                select {
                                    class: "text-input",
                                    value: "{weekday}",
                                    onchange: move |e| { let mut cur = app.settings(); cur.backup.weekday = e.value().parse::<u8>().unwrap_or(4).min(6); state::save_settings(app, cur); },
                                    option { value: "0", "الاثنين" }
                                    option { value: "1", "الثلاثاء" }
                                    option { value: "2", "الأربعاء" }
                                    option { value: "3", "الخميس" }
                                    option { value: "4", "الجمعة" }
                                    option { value: "5", "السبت" }
                                    option { value: "6", "الأحد" }
                                }
                            }
                        }
                        if is_monthly {
                            div { class: "onboard-time-row",
                                label { class: "field-label", "يوم الشهر" }
                                input {
                                    r#type: "number",
                                    class: "text-input num-input",
                                    min: "1",
                                    max: "31",
                                    value: "{day_of_month}",
                                    onchange: move |e| { let mut cur = app.settings(); cur.backup.day_of_month = e.value().parse::<u8>().unwrap_or(1).clamp(1, 31); state::save_settings(app, cur); },
                                }
                            }
                        }
                    }
                    p { class: "muted-note center", "النسخ محلية على جهازك. يمكنك تصدير أي نسخة كملف واحد ونقلها لأي هاتف فيه RustyNotes." }
                    div { class: "onboard-actions",
                        button { class: "btn", onclick: move |_| step.set(0), "رجوع" }
                        button {
                            class: "btn btn-primary",
                            onclick: move |_| {
                                let mut cur = app.settings();
                                cur.onboarding_done = true;
                                cur.backup.last_auto_at = None;
                                state::save_settings(app, cur);
                                storage::reschedule_os_alarms();
                                state::toast(app, "أهلاً بك في RustyNotes 🎉");
                            },
                            "ابدأ الاستخدام"
                            Icon { name: "sparkle", size: 17 }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn FreqOpt(label: String, value: BackupFrequency, active: bool) -> Element {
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
                let mut cur = app.settings();
                cur.backup.frequency = value;
                cur.backup.enabled = value != BackupFrequency::Off;
                if value == BackupFrequency::Daily && cur.backup.hour == 2 && cur.backup.minute == 0 {
                    cur.backup.hour = 22;
                }
                state::save_settings(app, cur);
            },
            "{label}"
        }
    }
}
