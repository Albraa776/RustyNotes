//! Shared UI helpers and components.

pub mod backups;
pub mod editor;
pub mod home;
pub mod pickers;
pub mod settings;
pub mod sheets;
pub mod vault;

pub use pickers::{ColorPickerModal, DateField, TimeField};

use dioxus::prelude::*;
use rnotes_core::markdown::{render_markdown, CodeTheme};
use rnotes_core::model::MediaKind;
use rnotes_core::settings::{AppSettings, DarkMode, ThemeId};

use crate::state::App;
use crate::storage;

/// Official RustyNotes / ملاحظات app logo.
pub const APP_LOGO: Asset = asset!("/assets/logo.png");

// ----------------------------------------------------------------------
// Icons (24x24 outline, single path each)
// ----------------------------------------------------------------------

pub fn icon_path(name: &str) -> &'static str {
    match name {
        "plus" => "M12 5v14M5 12h14",
        "search" => "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4",
        "close" => "M6 6l12 12M18 6L6 18",
        "back" => "M15 5l-7 7 7 7",
        "forward" => "M9 5l7 7-7 7",
        "chevron_down" => "M6 9l6 6 6-6",
        "chevron_up" => "M6 15l6-6 6 6",
        "pin" => "M9 4h6l-1 7 4 3v2H6v-2l4-3-1-7zM12 16v5",
        "archive" => "M3 5h18v4H3zM5 9v10a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V9M10 13h4",
        "trash" => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v6M14 11v6",
        "restore" => "M4 12a8 8 0 1 0 2.3-5.6L4 8M4 4v4h4",
        "palette" => "M12 3a9 9 0 1 0 0 18c1.2 0 2-.8 2-2 0-.5-.2-1-.5-1.3-.3-.4-.5-.8-.5-1.2 0-1 .8-1.5 2-1.5h2a4 4 0 0 0 4-4c0-4.4-4-8-9-8zM7.5 11.5h.01M10.5 8h.01M14.5 8h.01M17 11.5h.01",
        "label" => "M3 12V4h8l10 10-8 8L3 12zM7.5 8.5h.01",
        "bell" => "M6 16V11a6 6 0 0 1 12 0v5l2 2H4l2-2zM10 20a2 2 0 0 0 4 0",
        "bell_off" => "M9 9a6 6 0 0 1 9 5v2M5 5l14 14M6 11v5l-2 2h13M10 20a2 2 0 0 0 4 0",
        "image" => "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15.5 9.5h.01",
        "video" => "M3 6h12v12H3zM15 10l6-3v10l-6-3",
        "check" => "M5 12l5 5 9-10",
        "checklist" => "M4 7l2 2 3-3M4 16l2 2 3-3M13 8h7M13 17h7",
        "bold" => "M7 5h6a3.5 3.5 0 0 1 0 7H7zM7 12h7a3.5 3.5 0 0 1 0 7H7z",
        "italic" => "M10 5h8M6 19h8M14 5l-4 14",
        "heading" => "M6 5v14M18 5v14M6 12h12",
        "code" => "M8 8l-4 4 4 4M16 8l4 4-4 4M13 6l-2 12",
        "quote" => "M5 11h4v5H5zM5 11c0-3 1.5-5 4-6M15 11h4v5h-4zM15 11c0-3 1.5-5 4-6",
        "list" => "M9 6h11M9 12h11M9 18h11M4.5 6h.01M4.5 12h.01M4.5 18h.01",
        "link" => "M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1",
        "more" => "M5 12h.01M12 12h.01M19 12h.01",
        "copy" => "M9 9h11v11H9zM5 15H4V4h11v1",
        "share" => "M12 3v12M8 7l4-4 4 4M5 12v8h14v-8",
        "download" => "M12 4v11M8 11l4 4 4-4M5 20h14",
        "import" => "M12 15V4M8 8l4-4 4 4M5 12v8h14v-8",
        "settings" => "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19 12l2-1-1-3-2 .3-1.5-2 .7-2-2.7-1.5-1.4 1.5h-2.2L9.5 2.8 7 4.3l.7 2-1.5 2-2-.3-1 3 2 1v0l-2 1 1 3 2-.3 1.5 2-.7 2 2.7 1.5 1.4-1.5h2.2l1.4 1.5 2.7-1.5-.7-2 1.5-2 2 .3 1-3-2-1z",
        "shield" => "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6l8-3zM9 12l2 2 4-4",
        "lock" => "M6 11h12v9H6zM8 11V8a4 4 0 0 1 8 0v3M12 15v2",
        "unlock" => "M6 11h12v9H6zM8 11V8a4 4 0 0 1 7.5-2M12 15v2",
        "fingerprint" => "M12 4a8 8 0 0 1 8 8M4 12a8 8 0 0 1 8-8M7 16c1-1.3 1.5-2.8 1.5-4.5a3.5 3.5 0 0 1 7 0c0 2.5-.5 4.5-1.5 6.5M10.5 20c1-2 1.5-4 1.5-6M12 12v3",
        "calendar" => "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4",
        "clock" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 2",
        "repeat" => "M4 11V9a3 3 0 0 1 3-3h12l-3-3M20 13v2a3 3 0 0 1-3 3H5l3 3",
        "volume" => "M4 9v6h4l5 4V5L8 9H4zM16 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11",
        "vibrate" => "M4 8h16v8H4zM2 10v4M22 10v4M8 5l8 14",
        "eye" => "M2 12s4-7 10-7 10 7 10 7-4 7-10 7S2 12 2 12zM12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z",
        "edit" => "M4 20h4L19 9l-4-4L4 16v4zM13 7l4 4",
        "sort" => "M4 6h16M6 12h12M9 18h6",
        "filter" => "M4 5h16l-6 8v6l-4 2v-8L4 5z",
        "grid" => "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z",
        "row" => "M4 5h16v5H4zM4 14h16v5H4z",
        "gallery" => "M4 4h16v16H4zM4 15l5-5 4 4 3-3 4 4M15 8h.01",
        "notebook" => "M5 4h14v16H5zM9 4v16M12 9h4M12 13h4",
        "theme" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 3v18",
        "star" => "M12 3l2.7 5.6 6.1.9-4.4 4.3 1 6.1L12 17l-5.4 2.9 1-6.1L3.2 9.5l6.1-.9L12 3z",
        "sparkle" => "M12 3l1.8 4.7L18.5 9.5l-4.7 1.8L12 16l-1.8-4.7L5.5 9.5l4.7-1.8L12 3zM19 15l.8 2.2L22 18l-2.2.8L19 21l-.8-2.2L16 18l2.2-.8L19 15z",
        "info" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6M12 7.5h.01",
        "save" => "M5 4h11l3 3v13H5zM8 4v5h7V4M8 20v-6h8v6",
        "template" => "M4 4h16v16H4zM4 9h16M9 9v11",
        "add_photo" => "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M17 6.5h.01M19 4v5M21.5 6.5h-5",
        "sun" => "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
        "moon" => "M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z",
        "monitor" => "M3 5h18v11H3zM8 20h8M12 16v4",
        "undo" => "M9 7L4 12l5 5M4 12h10a6 6 0 0 1 0 12h-3",
        "label_off" => "M3 12V4h8l10 10-8 8L3 12zM7.5 8.5h.01M2 2l20 20",
        "done" => "M4 12l5 5L20 6",
        "snooze" => "M12 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM9 8h6l-6 6h6M5 3L2 6M19 3l3 3",
        "quote_box" => "M4 5h16v14H4zM8 10h3v4H8zM8 10c0-1.5.7-2.5 2-3M14 10h3v4h-3zM14 10c0-1.5.7-2.5 2-3",
        "key" => "M14 10a4 4 0 1 0-3.5 4L9 15.5V18H6.5v2.5H4V18l6.5-7.5A4 4 0 0 0 14 10zM16.5 8.5h.01",
        "palette_off" => "M4 4l16 16",
        "refresh" => "M20 11a8 8 0 0 0-14.3-4.9L4 8M4 4v4h4M4 13a8 8 0 0 0 14.3 4.9L20 16M20 20v-4h-4",
        "language" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c2.5 2.7 3.8 5.7 3.8 9s-1.3 6.3-3.8 9c-2.5-2.7-3.8-5.7-3.8-9S9.5 5.7 12 3z",
        _ => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 8v5M12 16h.01",
    }
}

#[component]
pub fn Icon(name: &'static str, #[props(default = 22)] size: u32) -> Element {
    let d = icon_path(name);
    rsx! {
        svg {
            class: "ic",
            width: "{size}",
            height: "{size}",
            view_box: "0 0 24 24",
            fill: "none",
            stroke: "currentColor",
            stroke_width: "1.8",
            stroke_linecap: "round",
            stroke_linejoin: "round",
            "aria-hidden": "true",
            path { d: "{d}" }
        }
    }
}

// ----------------------------------------------------------------------
// Theme helpers
// ----------------------------------------------------------------------

/// Resolve whether dark mode is active for the given settings. Every theme
/// supports both light and dark palettes, so the mode always follows the
/// user's choice (or the system scheme in "system" mode).
pub fn effective_dark(settings: &AppSettings, system_dark: bool) -> bool {
    match settings.dark_mode {
        DarkMode::Light => false,
        DarkMode::Dark => true,
        DarkMode::System => system_dark,
    }
}

/// Parse `#rrggbb` (or `#rgb`) into `(r, g, b)`.
pub fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let h = hex.trim().trim_start_matches('#');
    let full = if h.len() == 3 {
        h.chars().flat_map(|c| [c, c]).collect::<String>()
    } else if h.len() == 6 {
        h.to_string()
    } else {
        return None;
    };
    let r = u8::from_str_radix(&full[0..2], 16).ok()?;
    let g = u8::from_str_radix(&full[2..4], 16).ok()?;
    let b = u8::from_str_radix(&full[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Build the inline CSS variables for a custom accent color: the accent
/// itself, a readable ink color on top of it, and a translucent soft tint.
pub fn accent_style(accent: &Option<String>) -> String {
    // Always return a non-empty style: an empty string can leave the previous
    // inline accent variables in the DOM, so resetting to a theme accent would
    // not repaint until some other accent was picked.
    let Some(hex) = accent else {
        return "--rn-accent: none;".to_string();
    };
    let Some((r, g, b)) = parse_hex_color(hex) else {
        return "--rn-accent: none;".to_string();
    };
    // Relative luminance (sRGB approximations) to pick black or white ink.
    let lum = 0.2126 * (r as f32 / 255.0).powf(2.2)
        + 0.7152 * (g as f32 / 255.0).powf(2.2)
        + 0.0722 * (b as f32 / 255.0).powf(2.2);
    let ink = if lum > 0.38 { "#141414" } else { "#ffffff" };
    format!(
        "--accent: #{r:02x}{g:02x}{b:02x}; --accent-ink: {ink}; --accent-soft: rgba({r}, {g}, {b}, 0.16);"
    )
}

pub fn code_theme(settings: &AppSettings, system_dark: bool) -> CodeTheme {
    if effective_dark(settings, system_dark) {
        CodeTheme::Dark
    } else {
        CodeTheme::Light
    }
}

// ----------------------------------------------------------------------
// Markdown rendering with media resolution
// ----------------------------------------------------------------------

/// Resolver that serves live media from the media pool / local server.
pub fn render_live_markdown(source: &str, settings: &AppSettings, system_dark: bool) -> String {
    render_markdown(
        source,
        code_theme(settings, system_dark),
        &storage::AppMedia,
    )
}

/// Resolver for vault (decrypted) media: bytes are turned into data URLs.
pub struct VaultMediaResolver<'a> {
    pub content: &'a rnotes_core::vault::VaultContent,
}

impl rnotes_core::markdown::MediaResolver for VaultMediaResolver<'_> {
    fn src(&self, name: &str) -> Option<String> {
        let hash = name.split('.').next().unwrap_or(name);
        let vm = self.content.media.iter().find(|m| m.meta.hash == hash)?;
        let mime = storage::mime_for_name(name);
        Some(format!("data:{mime};base64,{}", vm.data_b64))
    }
    fn kind(&self, name: &str) -> Option<MediaKind> {
        storage::media_kind_for_name(name)
    }
}

/// Render markdown for a vault note (or preview vault content) using data URLs.
pub fn render_vault_markdown(
    source: &str,
    content: &rnotes_core::vault::VaultContent,
    settings: &AppSettings,
    system_dark: bool,
) -> String {
    let resolver = VaultMediaResolver { content };
    render_markdown(source, code_theme(settings, system_dark), &resolver)
}

/// Interactive markdown container (clicks are handled by the JS bridge).
#[component]
pub fn MarkdownView(
    html: String,
    #[props(default = String::new())] note_id: String,
    #[props(default = false)] vault: bool,
    #[props(default = String::new())] class: String,
) -> Element {
    rsx! {
        div {
            class: "md md-live {class}",
            "data-note-id": "{note_id}",
            "data-vault": if vault { "1" } else { "0" },
            dangerous_inner_html: "{html}",
        }
    }
}

// ----------------------------------------------------------------------
// Small shared components
// ----------------------------------------------------------------------

/// Bottom-sheet container with backdrop. Clicking the backdrop closes it.
#[component]
pub fn SheetShell(title: String, on_close: EventHandler<()>, children: Element) -> Element {
    rsx! {
        div { class: "sheet-backdrop", onclick: move |_| on_close.call(()),
            div { class: "sheet", onclick: move |e| e.stop_propagation(),
                div { class: "sheet-grab" }
                div { class: "sheet-head",
                    span { class: "sheet-title", "{title}" }
                    button { class: "icon-btn", onclick: move |_| on_close.call(()), Icon { name: "close", size: 20 } }
                }
                div { class: "sheet-body", {children} }
            }
        }
    }
}

/// Small labelled action row used inside sheets.
#[component]
pub fn SheetRow(
    icon: &'static str,
    label: String,
    #[props(default = false)] danger: bool,
    #[props(default = false)] active: bool,
    onclick: EventHandler<()>,
    #[props(default = String::new())] hint: String,
) -> Element {
    let cls = format!(
        "sheet-row {}{}",
        if danger { "danger" } else { "" },
        if active { " active" } else { "" }
    );
    rsx! {
        button { class: "{cls}", onclick: move |_| onclick.call(()),
            Icon { name: icon, size: 20 }
            span { class: "sheet-row-label", "{label}" }
            if !hint.is_empty() {
                span { class: "sheet-row-hint", "{hint}" }
            }
        }
    }
}

/// Toggle switch.
#[component]
pub fn Toggle(checked: bool, onchange: EventHandler<bool>) -> Element {
    rsx! {
        button {
            class: if checked { "toggle on" } else { "toggle" },
            onclick: move |_| onchange.call(!checked),
            span { class: "toggle-knob" }
        }
    }
}

/// Plain-text excerpt for a card, skipping the title line when the title is
/// derived from the first line of the body.
pub fn card_plain(note: &rnotes_core::model::Note, max_chars: usize) -> String {
    let body = note.body.as_str();
    let mut slice = body;
    if note.title.trim().is_empty() {
        let mut pos = 0usize;
        while pos <= body.len() {
            let le = body[pos..]
                .find('\n')
                .map(|i| pos + i)
                .unwrap_or(body.len());
            if !body[pos..le].trim().is_empty() {
                slice = &body[le.min(body.len())..];
                break;
            }
            if le >= body.len() {
                slice = "";
                break;
            }
            pos = le + 1;
        }
    }
    rnotes_core::markup::plain_preview(slice, max_chars)
}

/// Nearest upcoming alarm for a note, as a friendly label.
pub fn alarm_chip_label(note: &rnotes_core::model::Note, now: i64) -> Option<String> {
    let mut best: Option<i64> = None;
    for a in &note.alarms {
        if !a.enabled {
            continue;
        }
        if let Some(t) = rnotes_core::alarm::next_trigger(a, now - 1) {
            if best.is_none_or(|b| t < b) {
                best = Some(t);
            }
        }
    }
    best.map(|ms| fmt_alarm_when(ms, now))
}

/// "اليوم 8:30 م" / "غداً 8:30 ص" / "25 ديسمبر 8:00 ص".
pub fn fmt_alarm_when(ms: i64, now: i64) -> String {
    use chrono::Datelike;
    let d = rnotes_core::alarm::local_from_ms(ms);
    let n = rnotes_core::alarm::local_from_ms(now);
    let day_diff = (d.date_naive() - n.date_naive()).num_days();
    let time = crate::state::fmt_time(ms);
    match day_diff {
        0 => format!("اليوم {time}"),
        1 => format!("غداً {time}"),
        _ if d.year() == n.year() => format!(
            "{} {} {time}",
            d.day(),
            crate::state::fmt_date(ms).split(' ').nth(1).unwrap_or("")
        ),
        _ => format!("{} {time}", crate::state::fmt_date_short(ms)),
    }
}

/// Domain of a URL for compact link chips.
pub fn url_domain(url: &str) -> String {
    let no_scheme = url.split("://").nth(1).unwrap_or(url);
    no_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(url)
        .trim_start_matches("www.")
        .to_string()
}

/// Small colored "chip" (label / alarm / tag).
#[component]
pub fn Chip(
    icon: &'static str,
    text: String,
    #[props(default = false)] accent: bool,
    onclick: Option<EventHandler<()>>,
) -> Element {
    let cls = if accent { "chip chip-accent" } else { "chip" };
    rsx! {
        span {
            class: "{cls}",
            onclick: move |e| {
                if let Some(h) = &onclick { e.stop_propagation(); h.call(()); }
            },
            if !icon.is_empty() { Icon { name: icon, size: 13 } }
            span { "{text}" }
        }
    }
}
