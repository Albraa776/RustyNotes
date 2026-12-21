//! RustyNotes — application entry point.
//!
//! A private, offline, open-source notes app for Android written in Rust.
//! The UI is built with Dioxus 0.7 (native Rust driven WebView renderer),
//! the core logic lives in `rnotes-core` (redb storage, backup engine,
//! vault crypto, Markdown) and a small Kotlin bridge handles OS integration.

mod media_server;
mod platform;
mod state;
mod storage;
mod ui;

use dioxus::prelude::*;

use state::{App, Screen, Sheet};
use ui::Icon;

const MAIN_CSS: Asset = asset!("/assets/main.css");
const APP_CSS: Asset = asset!("/assets/app.css");

fn main() {
    // Serve user media (images / thumbnails / videos) to the WebView from a
    // loopback-only HTTP server.
    if let Some(url) = media_server::start() {
        platform::set_media_base_url(url);
    }
    dioxus::launch(Root);
}

/// JavaScript bridge, part 1: click delegation inside rendered Markdown
/// (task checkboxes, copy buttons, hashtags, mentions, links, images), the
/// system color scheme and textarea insertion helpers for the toolbar.
const BRIDGE_HEAD_JS: &str = r#"
(function () {
  if (window.__rnBridgeInstalled) { return; }
  window.__rnBridgeInstalled = true;
  const q = [];
  let wake = null;
  const push = (m) => {
    q.push(m);
    if (wake) { const w = wake; wake = null; w(); }
  };
  window.__rnPush = push;

  // System color scheme
  try {
    const mq = window.matchMedia('(prefers-color-scheme: dark)');
    push({ t: 'system_theme', dark: mq.matches });
    mq.addEventListener('change', (e) => push({ t: 'system_theme', dark: e.matches }));
  } catch (e) {}

  document.addEventListener('click', (e) => {
    const t = e.target;
    if (!t || !t.closest) { return; }

    const box = t.closest('.task-box');
    if (box) {
      e.preventDefault(); e.stopPropagation();
      const host = box.closest('[data-note-id]');
      push({
        t: 'task',
        i: parseInt(box.getAttribute('data-task-index') || '0', 10),
        note: host ? (host.getAttribute('data-note-id') || '') : '',
        vault: host ? host.getAttribute('data-vault') === '1' : false
      });
      return;
    }

    const copy = t.closest('[data-copy-code]');
    if (copy) {
      e.preventDefault(); e.stopPropagation();
      const card = copy.closest('.code-card');
      const code = card ? card.querySelector('.code-body') : null;
      const text = code ? code.innerText.replace(/\n$/, '') : '';
      const done = () => {
        copy.textContent = (window.__rnLang === 'en') ? '✓ Copied' : '✓ تم';
        push({ t: 'copied' });
        setTimeout(() => { copy.textContent = (window.__rnLang === 'en') ? 'Copy' : 'نسخ'; }, 1400);
      };
      const fallback = () => {
        const ta = document.createElement('textarea');
        ta.value = text;
        ta.style.position = 'fixed'; ta.style.opacity = '0';
        document.body.appendChild(ta); ta.select();
        try { document.execCommand('copy'); } catch (_) {}
        document.body.removeChild(ta);
        done();
      };
      if (navigator.clipboard && navigator.clipboard.writeText) {
        navigator.clipboard.writeText(text).then(done).catch(fallback);
      } else { fallback(); }
      return;
    }

    const tag = t.closest('.rn-tag');
    if (tag) {
      e.preventDefault(); e.stopPropagation();
      push({ t: 'tag', tag: tag.getAttribute('data-tag') || '' });
      return;
    }

    const men = t.closest('.mention');
    if (men) {
      e.preventDefault(); e.stopPropagation();
      push({ t: 'note', id: men.getAttribute('data-note-id') || '' });
      return;
    }

    const link = t.closest('a.rn-link');
    if (link) {
      e.preventDefault(); e.stopPropagation();
      const href = link.getAttribute('href') || '';
      if (href && href !== '#') { push({ t: 'link', url: href }); }
      return;
    }

    const img = t.closest('img.md-img');
    if (img) {
      e.preventDefault(); e.stopPropagation();
      push({ t: 'media', name: img.getAttribute('data-media') || '', src: img.getAttribute('src') || '' });
      return;
    }
  }, true);

  // Formatting toolbar helpers (operate on the live textarea and notify Dioxus).
  const rnTa = () => document.getElementById('rn-body');
  const rnFire = (ta) => { ta.dispatchEvent(new Event('input', { bubbles: true })); };
  window.rnInsertInline = function (before, after, ph) {
    const ta = rnTa(); if (!ta) { return; }
    const s = ta.selectionStart || 0, e = ta.selectionEnd || 0;
    const v = ta.value;
    const sel = v.slice(s, e) || ph;
    ta.value = v.slice(0, s) + before + sel + after + v.slice(e);
    const ns = s + before.length, ne = ns + sel.length;
    ta.focus(); ta.selectionStart = ns; ta.selectionEnd = ne; rnFire(ta);
  };
  window.rnInsertLine = function (prefix) {
    const ta = rnTa(); if (!ta) { return; }
    const s = ta.selectionStart || 0, e = ta.selectionEnd || 0;
    const v = ta.value;
    const ls = v.lastIndexOf('\n', s - 1) + 1;
    let le = v.indexOf('\n', e); if (le === -1) { le = v.length; }
    const block = v.slice(ls, le);
    if (block.startsWith(prefix)) { return; }
    const lines = block.split('\n').map((l) => prefix + l).join('\n');
    ta.value = v.slice(0, ls) + lines + v.slice(le);
    const pos = ls + lines.length;
    ta.focus(); ta.selectionStart = pos; ta.selectionEnd = pos; rnFire(ta);
  };
  window.rnInsertBlock = function (before, after) {
    const ta = rnTa(); if (!ta) { return; }
    const s = ta.selectionStart || 0, e = ta.selectionEnd || 0;
    const v = ta.value;
    const sel = v.slice(s, e);
    const pre = (s > 0 && v[s - 1] !== '\n') ? '\n' : '';
    const ins = pre + before + sel + after + '\n';
    ta.value = v.slice(0, s) + ins + v.slice(e);
    const pos = s + pre.length + before.length + sel.length;
    ta.focus(); ta.selectionStart = pos; ta.selectionEnd = pos; rnFire(ta);
  };
"#;

/// JavaScript bridge, part 3: deliver queued messages to Rust.
const BRIDGE_TAIL_JS: &str = r#"
  // Deliver queued messages to Rust.
  (async () => {
    for (;;) {
      while (q.length) { dioxus.send(q.shift()); }
      await new Promise((resolve) => {
        if (q.length) { resolve(); return; }
        wake = resolve;
      });
    }
  })();
})();
"#;

/// Full bridge script: click delegation + formatting helpers, the UI language
/// engine and sliding indicators (`assets/bridge_i18n.js`), and the messaging loop.
fn bridge_script() -> String {
    format!(
        "{}\n{}\n{}",
        BRIDGE_HEAD_JS,
        include_str!("../assets/bridge_i18n.js"),
        BRIDGE_TAIL_JS
    )
}

#[component]
fn Root() -> Element {
    let mut app = use_context_provider(App::new);

    // Boot once: load data, purge expired trash, catch-up backups.
    use_future(move || async move {
        state::boot(app);
    });

    // Ticker + native event pump (~3 times per second).
    use_future(move || async move {
        loop {
            let res = document::eval("await new Promise(r => setTimeout(r, 320)); return 1;").await;
            if res.is_err() {
                continue;
            }
            state::process_events(app);
            app.tick.set(app.tick().wrapping_add(1));
        }
    });

    // DOM event bridge.
    use_future(move || async move {
        let script = bridge_script();
        let mut eval = document::eval(&script);
        loop {
            match eval.recv::<serde_json::Value>().await {
                Ok(v) => handle_dom_event(app, v),
                Err(_) => break,
            }
        }
    });

    let settings = app.settings();
    let system_dark = app.system_dark();
    let dark = ui::effective_dark(&settings, system_dark);
    let theme = settings.theme.key();
    let mode = if dark { "dark" } else { "light" };
    let font = match settings.font_size {
        rnotes_core::settings::FontSize::Small => "sm",
        rnotes_core::settings::FontSize::Medium => "md",
        rnotes_core::settings::FontSize::Large => "lg",
        rnotes_core::settings::FontSize::XLarge => "xl",
    };
    let locale = settings.locale.clone();
    let is_en = locale == "en";
    let dir = if is_en { "ltr" } else { "rtl" };
    let lang_attr = if is_en { "en" } else { "ar" };
    let accent_style = ui::accent_style(&settings.accent);
    let app_key = locale.clone();
    let doc_title = if is_en {
        "RustyNotes"
    } else {
        "ملاحظات"
    };
    let screen = app.screen();
    let editor_open = app.editor.read().is_some();
    let preview_open = app.preview.read().is_some();
    let sheet = app.sheet();
    let lightbox_src = app.lightbox();
    let onboarding = !settings.onboarding_done;
    let toast_msg = app.toast().map(|(m, _)| m);
    let show_toast = toast_msg.is_some();
    let toast_text = toast_msg.unwrap_or_default();
    let show_nav = !onboarding && !editor_open && !preview_open;
    let template_edit_open = app.template_edit.read().is_some();

    // Back button policy: exit the app only from the Home root.
    platform::set_at_root(state::is_at_root(app));

    // Keep the JavaScript language layer in sync (English translation pass +
    // LTR direction). Runs on mount and whenever the locale changes.
    use_effect(move || {
        let loc = app.settings.read().locale.clone();
        let js_loc = if loc == "en" { "en" } else { "ar" };
        let js = format!("window.rnSetLang ? window.rnSetLang('{js_loc}') : null;");
        spawn(async move {
            let _ = document::eval(&js).await;
        });
    });

    rsx! {
        document::Title { "{doc_title}" }
        document::Meta { name: "theme-color", content: "#0b0f14" }
        document::Meta { name: "viewport", content: "width=device-width, initial-scale=1, viewport-fit=cover" }
        document::Link { rel: "stylesheet", href: MAIN_CSS }
        document::Link { rel: "stylesheet", href: APP_CSS }

        div {
            class: "app",
            "data-theme": "{theme}",
            "data-mode": "{mode}",
            "data-font": "{font}",
            "data-lang": "{lang_attr}",
            dir: "{dir}",
            lang: "{lang_attr}",
            style: "{accent_style}",

            div { class: "app-bg" }
            div { class: "app-shell", key: "{app_key}",
                {screen_view(screen, onboarding, editor_open, preview_open)}
                if show_nav {
                    BottomNav { active: screen }
                }
            }

            if onboarding {
                ui::settings::OnboardingOverlay {}
            }
            if editor_open {
                ui::editor::EditorOverlay {}
            }
            if preview_open {
                ui::backups::PreviewOverlay {}
            }
            {sheet_view(sheet)}
            if template_edit_open {
                ui::sheets::TemplateEditSheet {}
            }
            if let Some(src) = lightbox_src {
                Lightbox { src }
            }
            if show_toast {
                div { class: "toast", "{toast_text}" }
            }
        }
    }
}

fn screen_view(screen: Screen, onboarding: bool, editor_open: bool, preview_open: bool) -> Element {
    if onboarding {
        return rsx! {};
    }
    // When an overlay is open we keep rendering the current screen underneath.
    let _ = (editor_open, preview_open);
    match screen {
        Screen::Home => rsx! { ui::home::HomeView {} },
        Screen::Upcoming => rsx! { ui::home::UpcomingView {} },
        Screen::Backups => rsx! { ui::backups::BackupsView {} },
        Screen::Vault => rsx! { ui::vault::VaultView {} },
        Screen::Settings => rsx! { ui::settings::SettingsView {} },
    }
}

fn sheet_view(sheet: Sheet) -> Element {
    match sheet {
        Sheet::None => rsx! {},
        Sheet::Colors => rsx! { ui::sheets::ColorsSheet {} },
        Sheet::Labels => rsx! { ui::sheets::LabelsSheet {} },
        Sheet::Alarm => rsx! { ui::editor::AlarmSheet {} },
        Sheet::Templates => rsx! { ui::sheets::TemplatesSheet {} },
        Sheet::SortFilter => rsx! { ui::sheets::SortFilterSheet {} },
        Sheet::Attachments => rsx! { ui::editor::AttachmentsSheet {} },
        Sheet::ExportNote => rsx! { ui::editor::EditorMenuSheet {} },
        Sheet::BackupExport => rsx! { ui::backups::BackupExportSheet {} },
        Sheet::NoteActions => rsx! { ui::sheets::NoteActionsSheet {} },
        Sheet::VaultMenu => rsx! {},
    }
}

#[component]
fn BottomNav(active: Screen) -> Element {
    let app = use_context::<App>();
    let tabs: [(Screen, &'static str, &'static str); 5] = [
        (Screen::Home, "notebook", "الملاحظات"),
        (Screen::Upcoming, "clock", "قريباً"),
        (Screen::Backups, "save", "النسخ"),
        (Screen::Vault, "shield", "الخزنة"),
        (Screen::Settings, "settings", "الإعدادات"),
    ];
    rsx! {
        nav { class: "bottom-nav",
            for (tab, icon, label) in tabs.iter() {
                NavTab { key: "{label}", tab: *tab, icon: *icon, label: *label, active: active == *tab }
            }
        }
    }
}

#[component]
fn NavTab(tab: Screen, icon: &'static str, label: &'static str, active: bool) -> Element {
    let mut app = use_context::<App>();
    let cls = if active { "nav-tab active" } else { "nav-tab" };
    rsx! {
        button {
            class: "{cls}",
            onclick: move |_| {
                // Leaving a screen closes transient sheets.
                app.sheet.set(Sheet::None);
                app.screen.set(tab);
                if tab == Screen::Backups {
                    state::refresh_backups(app);
                }
                if tab == Screen::Upcoming {
                    state::refresh_upcoming(app);
                }
            },
            Icon { name: icon, size: 22 }
            span { class: "nav-label", "{label}" }
        }
    }
}

#[component]
fn Lightbox(src: String) -> Element {
    let mut app = use_context::<App>();
    rsx! {
        div { class: "lightbox", onclick: move |_| app.lightbox.set(None),
            img { src: "{src}", alt: "" }
            button { class: "lightbox-close", onclick: move |_| app.lightbox.set(None), Icon { name: "close", size: 24 } }
        }
    }
}

fn handle_dom_event(mut app: App, v: serde_json::Value) {
    let kind = v.get("t").and_then(|x| x.as_str()).unwrap_or("");
    match kind {
        "task" => {
            let note = v
                .get("note")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let index = v.get("i").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let vault = v.get("vault").and_then(|x| x.as_bool()).unwrap_or(false);
            // Editor open (preview or write): toggle inside the open note.
            if let Some(mut ed) = app.editor() {
                if ed.note.id == note {
                    if let Some(new_body) =
                        rnotes_core::markup::toggle_checklist_item(&ed.note.body, index)
                    {
                        ed.note.body = new_body;
                        ed.dirty = true;
                        app.editor.set(Some(ed));
                    }
                    return;
                }
            }
            if app.preview().is_some() {
                state::toast(app, "وضع المعاينة للقراءة فقط");
                return;
            }
            if !note.is_empty() {
                state::toggle_task_live(app, &note, index, vault);
            }
        }
        "tag" => {
            let tag = v
                .get("tag")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(mut p) = app.preview() {
                p.query = tag;
                p.open_note = None;
                app.preview.set(Some(p));
            } else if app.editor.read().is_some() {
                // Inside the note editor: tags are informational, just toast.
                state::toast(app, format!("#{tag}"));
            } else {
                app.screen.set(Screen::Home);
                app.scope.set(rnotes_core::search::NoteScope::Active);
                app.query.set(tag);
            }
        }
        "note" => {
            let id = v
                .get("id")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if let Some(mut p) = app.preview() {
                p.open_note = Some(id);
                p.view = state::EditorView::Preview;
                app.preview.set(Some(p));
            } else if !id.is_empty() {
                state::open_editor_existing(app, &id);
            }
        }
        "link" => {
            let url = v
                .get("url")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if url.starts_with("http://")
                || url.starts_with("https://")
                || url.starts_with("mailto:")
            {
                platform::open_url(&url);
            }
        }
        "media" => {
            let src = v
                .get("src")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            if !src.is_empty() {
                app.lightbox.set(Some(src));
            }
        }
        "copied" => {
            state::toast(app, "تم نسخ الكود ✓");
        }
        "system_theme" => {
            if let Some(d) = v.get("dark").and_then(|x| x.as_bool()) {
                app.system_dark.set(d);
            }
        }
        _ => {}
    }
}
