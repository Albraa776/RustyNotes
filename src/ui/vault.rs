//! Vault screen: setup (PIN ≥ 9 digits), lock/unlock (biometric → PIN
//! fallback), unlocked notes list and vault options.

use dioxus::prelude::*;
use rnotes_core::crypto::MIN_PIN_DIGITS;
use rnotes_core::settings::ViewMode;

use crate::state::{self, App, Screen};
use crate::ui::home::NoteCard;
use crate::ui::{Icon, Toggle};

#[component]
pub fn VaultView() -> Element {
    let mut app = use_context::<App>();
    let session = app.vault_session();
    let configured = state::vault_configured();
    let unlocked = session.is_some();

    if !configured {
        return rsx! { VaultSetup {} };
    }
    if !unlocked {
        return rsx! { VaultLocked {} };
    }
    rsx! { VaultUnlocked {} }
}

#[component]
fn VaultSetup() -> Element {
    let mut app = use_context::<App>();
    let mut pin = use_signal(String::new);
    let mut pin2 = use_signal(String::new);
    let mut error = use_signal(String::new);
    let pin_len = pin().chars().count();
    let err = error();
    let valid_len = pin_len >= MIN_PIN_DIGITS;
    let matches = !pin().is_empty() && pin() == pin2();
    let ready = valid_len && matches;
    let pin_label = format!("رمز الخزنة (أرقام فقط، {MIN_PIN_DIGITS} على الأقل)");
    let pin_len_label = format!("{pin_len} رقماً");

    rsx! {
        div { class: "screen vault-screen",
            header { class: "topbar",
                div { class: "brand", span { class: "brand-title", "الخزنة" } }
            }
            div { class: "notes-scroll",
                div { class: "vault-hero",
                    div { class: "vault-hero-icon", Icon { name: "shield", size: 44 } }
                    h2 { "خزنة RustyNotes" }
                    p { class: "muted-note", "ملاحظاتك الحسّاسة تُشفَّر على جهازك (Argon2id + XChaCha20-Poly1305) ولا يفتحها إلا رمزك السري." }
                }
                div { class: "vault-form",
                    label { class: "field-label", "{pin_label}" }
                    input {
                        r#type: "password",
                        class: "text-input pin-input",
                        placeholder: "•••••••••",
                        inputmode: "numeric",
                        autocomplete: "off",
                        value: "{pin}",
                        oninput: move |e| pin.set(e.value().chars().filter(|c| c.is_ascii_digit()).collect::<String>()),
                    }
                    div { class: "pin-meter",
                        span { class: if valid_len { "meter-seg on" } else { "meter-seg" } }
                        span { class: if pin_len >= 11 { "meter-seg on" } else { "meter-seg" } }
                        span { class: if pin_len >= 13 { "meter-seg on" } else { "meter-seg" } }
                        span { class: "pin-len", "{pin_len_label}" }
                    }
                    label { class: "field-label", "تأكيد الرمز" }
                    input {
                        r#type: "password",
                        class: "text-input pin-input",
                        placeholder: "أعد كتابة الرمز",
                        inputmode: "numeric",
                        autocomplete: "off",
                        value: "{pin2}",
                        oninput: move |e| pin2.set(e.value().chars().filter(|c| c.is_ascii_digit()).collect::<String>()),
                    }
                    if !err.is_empty() {
                        p { class: "error-text", "{err}" }
                    }
                    div { class: "warn-box",
                        Icon { name: "info", size: 16 }
                        span { "تنبيه مهم: لا يوجد «نسيت الرمز». إن نسيته فلن تتمكن من فتح الخزنة نهائياً — ولا حتى من النسخ الاحتياطية. احفظ رمزك في مكان آمن." }
                    }
                    button {
                        class: "btn btn-primary btn-wide",
                        disabled: !ready,
                        onclick: move |_| {
                            match state::vault_setup(app, &pin()) {
                                Ok(_) => {
                                    error.set(String::new());
                                    pin.set(String::new());
                                    pin2.set(String::new());
                                    state::toast(app, "أُنشئت الخزنة 🔐");
                                }
                                Err(e) => error.set(e),
                            }
                        },
                        Icon { name: "lock", size: 18 }
                        "إنشاء الخزنة"
                    }
                }
                div { class: "scroll-spacer" }
            }
        }
    }
}

fn attempt_unlock(app: App, mut pin: Signal<String>, mut error: Signal<String>) {
    let v = pin();
    if v.is_empty() {
        error.set("أدخل الرمز".to_string());
        return;
    }
    match state::vault_unlock_pin(app, &v) {
        Ok(_) => {
            error.set(String::new());
            pin.set(String::new());
        }
        Err(e) => error.set(e),
    }
}

#[component]
fn VaultLocked() -> Element {
    let mut app = use_context::<App>();
    let _tick = app.tick();
    let mut pin = use_signal(String::new);
    let mut error = use_signal(String::new);
    let _ = app.vault_unlock_prompt(); // reactive dependency
    let err = error();
    let bio = state::biometric_available();
    let biometric_enabled = app.settings().vault.biometric_enabled && bio;
    let pin_val = pin();

    rsx! {
        div { class: "screen vault-screen",
            header { class: "topbar",
                div { class: "brand", span { class: "brand-title", "الخزنة" } }
            }
            div { class: "notes-scroll",
                div { class: "vault-hero",
                    div { class: "vault-hero-icon locked", Icon { name: "lock", size: 44 } }
                    h2 { "الخزنة مقفلة" }
                    p { class: "muted-note", "أدخل رمز الخزنة لفتح ملاحظاتها." }
                }
                div { class: "vault-form",
                    if biometric_enabled {
                        button {
                            class: "btn btn-primary btn-wide",
                            onclick: move |_| {
                                error.set(String::new());
                                state::vault_request_biometric(app, false);
                            },
                            Icon { name: "fingerprint", size: 22 }
                            "فتح بالبصمة / قفل الهاتف"
                        }
                        div { class: "divider-text", "أو أدخل الرمز" }
                    }
                    input {
                        r#type: "password",
                        class: "text-input pin-input",
                        placeholder: "رمز الخزنة",
                        inputmode: "numeric",
                        autocomplete: "off",
                        value: "{pin_val}",
                        oninput: move |e| pin.set(e.value().chars().filter(|c| c.is_ascii_digit()).collect::<String>()),
                        onkeydown: move |e| {
                            if e.key() == Key::Enter {
                                attempt_unlock(app, pin, error);
                            }
                        },
                    }
                    if !err.is_empty() {
                        p { class: "error-text", "{err}" }
                    }
                    button {
                        class: "btn btn-wide",
                        disabled: pin_val.is_empty(),
                        onclick: move |_| attempt_unlock(app, pin, error),
                        Icon { name: "unlock", size: 18 }
                        "فتح الخزنة"
                    }
                    button {
                        class: "link-btn muted-link",
                        onclick: move |_| state::toast(app, "لا يمكن استعادة الرمز — هذه هي حماية الخزنة. إن نسيته فقدت محتوى الخزنة نهائياً."),
                        "نسيت الرمز؟"
                    }
                }
                div { class: "scroll-spacer" }
            }
        }
    }
}

#[component]
fn VaultUnlocked() -> Element {
    let mut app = use_context::<App>();
    let Some(session) = app.vault_session() else {
        return rsx! {};
    };
    let notes = session.content.notes.clone();
    let settings = app.settings();
    let mut cols: Vec<Vec<rnotes_core::model::Note>> = vec![Vec::new(), Vec::new()];
    for (i, n) in notes.iter().enumerate() {
        cols[i % 2].push(n.clone());
    }
    let count = notes.len();
    let mut show_options = use_signal(|| false);
    let mut show_change_pin = use_signal(|| false);
    let mut old_pin = use_signal(String::new);
    let mut new_pin = use_signal(String::new);
    let mut new_pin2 = use_signal(String::new);
    let mut pin_msg = use_signal(String::new);
    let bio_on = settings.vault.biometric_enabled && state::biometric_available();
    let options_open = show_options();
    let change_open = show_change_pin();
    let pin_msg_val = pin_msg();
    let new_pin_val = new_pin();
    let new_pin2_val = new_pin2();
    let change_ready = new_pin_val.len() >= MIN_PIN_DIGITS && new_pin_val == new_pin2_val;

    rsx! {
        div { class: "screen vault-screen",
            header { class: "topbar",
                div { class: "brand",
                    Icon { name: "shield", size: 20 }
                    span { class: "brand-title", "الخزنة" }
                    span { class: "pill-count", "{count}" }
                }
                div { class: "topbar-actions",
                    button { class: "icon-btn", title: "خيارات الخزنة", onclick: move |_| show_options.set(!options_open), Icon { name: "settings", size: 20 } }
                    button { class: "icon-btn", title: "قفل الخزنة", onclick: move |_| { state::vault_lock(app); state::toast(app, "قُفلت الخزنة 🔒"); }, Icon { name: "lock", size: 20 } }
                }
            }
            if options_open {
                div { class: "vault-options",
                    div { class: "option-row",
                        span { class: "option-label", Icon { name: "fingerprint", size: 16 } " فتح سريع بالبصمة / قفل الهاتف" }
                        Toggle {
                            checked: bio_on,
                            onchange: move |on: bool| {
                                if on {
                                    match state::vault_enable_biometric(app) {
                                        Ok(_) => state::toast(app, "فُعّل الفتح بالبصمة — عند عدم التعرف سيُطلب الرمز"),
                                        Err(e) => state::toast(app, e),
                                    }
                                } else {
                                    state::vault_disable_biometric(app);
                                    state::toast(app, "أُوقف الفتح بالبصمة");
                                }
                            },
                        }
                    }
                    if !bio_on && !state::biometric_available() {
                        p { class: "muted-note", "البصمة غير متاحة على هذا الجهاز — يبقى رمز التطبيق (9 أرقام فأكثر) هو الحماية." }
                    }
                    button {
                        class: "btn btn-small",
                        onclick: move |_| show_change_pin.set(!change_open),
                        Icon { name: "key", size: 16 }
                        "تغيير رمز الخزنة"
                    }
                    if change_open {
                        div { class: "vault-form inline",
                            input { r#type: "password", class: "text-input", placeholder: "الرمز الحالي", inputmode: "numeric", value: "{old_pin}", oninput: move |e| old_pin.set(e.value().chars().filter(|c| c.is_ascii_digit()).collect::<String>()) }
                            input { r#type: "password", class: "text-input", placeholder: "الرمز الجديد (9+ أرقام)", inputmode: "numeric", value: "{new_pin_val}", oninput: move |e| new_pin.set(e.value().chars().filter(|c| c.is_ascii_digit()).collect::<String>()) }
                            input { r#type: "password", class: "text-input", placeholder: "تأكيد الرمز الجديد", inputmode: "numeric", value: "{new_pin2_val}", oninput: move |e| new_pin2.set(e.value().chars().filter(|c| c.is_ascii_digit()).collect::<String>()) }
                            if new_pin2_val.len() >= MIN_PIN_DIGITS && new_pin_val != new_pin2_val {
                                p { class: "error-text", "الرمزان الجديدان غير متطابقين" }
                            }
                            if !pin_msg_val.is_empty() {
                                p { class: "error-text", "{pin_msg_val}" }
                            }
                            button {
                                class: "btn btn-primary btn-small",
                                disabled: !change_ready || old_pin().is_empty(),
                                onclick: move |_| {
                                    let o = old_pin();
                                    let n = new_pin();
                                    match state::vault_change_pin(app, &o, &n) {
                                        Ok(_) => {
                                            pin_msg.set(String::new());
                                            old_pin.set(String::new());
                                            new_pin.set(String::new());
                                            new_pin2.set(String::new());
                                            show_change_pin.set(false);
                                            state::toast(app, "تم تغيير رمز الخزنة ✓");
                                        }
                                        Err(e) => pin_msg.set(e),
                                    }
                                },
                                "حفظ الرمز الجديد"
                            }
                        }
                    }
                }
            }

            div { class: "notes-scroll",
                if notes.is_empty() {
                    div { class: "empty-state",
                        div { class: "empty-icon", Icon { name: "shield", size: 42 } }
                        p { class: "empty-title", "الخزنة فارغة" }
                        p { class: "empty-sub", "أنشئ ملاحظة هنا أو انقل ملاحظة موجودة إلى الخزنة من قائمة «⋮» الخاصة بها." }
                    }
                } else {
                    div { class: "grid masonry",
                        for (ci, col) in cols.iter().enumerate() {
                            div { class: "grid-col", key: "vcol-{ci}",
                                for n in col.iter() {
                                    NoteCard { key: "{n.id}", note: n.clone(), mode: ViewMode::Masonry, vault: true }
                                }
                            }
                        }
                    }
                }
                div { class: "scroll-spacer" }
            }

            div { class: "fab-stack",
                button {
                    class: "fab",
                    title: "ملاحظة جديدة في الخزنة",
                    onclick: move |_| state::open_editor_new(app, true),
                    Icon { name: "plus", size: 28 }
                }
            }
        }
    }
}

/// Keep Screen referenced.
#[allow(dead_code)]
fn _screen(_s: Screen) {}
