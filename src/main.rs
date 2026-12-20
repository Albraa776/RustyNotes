//! RustyNotes — application entry point.
//!
//! Phase 0 skeleton: verifies the full cloud build pipeline
//! (Rust + WASM + Dioxus WebView + Android APK).

use dioxus::prelude::*;

const MAIN_CSS: Asset = asset!("/assets/main.css");

fn main() {
    dioxus::launch(App);
}

#[component]
fn App() -> Element {
    rsx! {
        document::Title { "RustyNotes" }
        document::Meta { name: "theme-color", content: "#0b0f14" }
        document::Link { rel: "stylesheet", href: MAIN_CSS }

        div { class: "splash", dir: "rtl",
            div { class: "splash-orb splash-orb-a" }
            div { class: "splash-orb splash-orb-b" }
            div { class: "splash-card",
                div { class: "splash-logo", "R" }
                h1 { class: "splash-title", "RustyNotes" }
                p { class: "splash-tagline", "ملاحظاتك… بخصوصية تامة" }
                p { class: "splash-sub", "مفتوح المصدر • يعمل دون إنترنت • Rust 100%" }
                span { class: "splash-version", "البناء التأسيسي • v{rnotes_core::version()}" }
            }
        }
    }
}
