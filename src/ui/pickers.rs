//! In-app pickers (time, date, custom color) used instead of the primitive
//! native WebView dialogs. All widgets are themed with the app's CSS tokens.

use dioxus::prelude::*;

use crate::state;
use crate::ui::Icon;

// ----------------------------------------------------------------------
// Small building blocks
// ----------------------------------------------------------------------

#[component]
fn PickerItem(label: String, active: bool, on_pick: EventHandler<()>) -> Element {
    let cls = if active {
        "picker-item active"
    } else {
        "picker-item"
    };
    rsx! {
        button {
            r#type: "button",
            class: "{cls}",
            onclick: move |_| on_pick.call(()),
            "{label}"
        }
    }
}

// ----------------------------------------------------------------------
// Time picker
// ----------------------------------------------------------------------

fn fmt_time_label(hour: u8, minute: u8) -> String {
    let h = hour.min(23);
    let h12 = match h % 12 {
        0 => 12,
        x => x,
    };
    let suffix = if h >= 12 { "م" } else { "ص" };
    format!("{h12}:{:02} {suffix}", minute.min(59))
}

/// A themed time field: shows the current time in a pill and opens an
/// in-app bottom sheet with hour / minute / AM-PM columns.
#[component]
pub fn TimeField(
    hour: u8,
    minute: u8,
    #[props(default = false)] small: bool,
    on_change: EventHandler<(u8, u8)>,
) -> Element {
    let mut open = use_signal(|| false);
    let mut dh = use_signal(|| 12u8);
    let mut dm = use_signal(|| 0u8);
    let mut dpm = use_signal(|| false);
    let h = hour.min(23);
    let m = minute.min(59);
    let label = fmt_time_label(h, m);
    let cls = if small {
        "picker-field small"
    } else {
        "picker-field"
    };
    rsx! {
        button {
            r#type: "button",
            class: "{cls}",
            onclick: move |_| {
                let hh = hour.min(23);
                dh.set(match hh % 12 { 0 => 12, x => x });
                dm.set(minute.min(59));
                dpm.set(hh >= 12);
                open.set(true);
            },
            Icon { name: "clock", size: 17 }
            span { class: "picker-field-label", "{label}" }
            Icon { name: "chevron_down", size: 15 }
        }
        if open() {
            div {
                class: "picker-backdrop",
                onclick: move |_| open.set(false),
                div {
                    class: "picker-card",
                    onclick: move |e| e.stop_propagation(),
                    div { class: "picker-title", "اختر الوقت" }
                    div { class: "picker-cols",
                        div { class: "picker-col",
                            for hh in 1u8..=12u8 {
                                PickerItem {
                                    key: "h-{hh}",
                                    label: format!("{hh}"),
                                    active: dh() == hh,
                                    on_pick: move |_| dh.set(hh),
                                }
                            }
                        }
                        div { class: "picker-col",
                            for mm in 0u8..60u8 {
                                PickerItem {
                                    key: "m-{mm}",
                                    label: format!("{mm:02}"),
                                    active: dm() == mm,
                                    on_pick: move |_| dm.set(mm),
                                }
                            }
                        }
                        div { class: "picker-col narrow",
                            PickerItem {
                                key: "am",
                                label: "ص".to_string(),
                                active: !dpm(),
                                on_pick: move |_| dpm.set(false),
                            }
                            PickerItem {
                                key: "pm",
                                label: "م".to_string(),
                                active: dpm(),
                                on_pick: move |_| dpm.set(true),
                            }
                        }
                    }
                    div { class: "picker-actions",
                        button {
                            r#type: "button",
                            class: "btn picker-cancel",
                            onclick: move |_| open.set(false),
                            "إلغاء"
                        }
                        button {
                            r#type: "button",
                            class: "btn btn-primary",
                            onclick: move |_| {
                                let h12 = dh();
                                let mut h24 = if h12 == 12 { 0 } else { h12 };
                                if dpm() {
                                    h24 += 12;
                                }
                                on_change.call((h24.min(23), dm().min(59)));
                                open.set(false);
                            },
                            "موافق"
                        }
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Date picker (month calendar)
// ----------------------------------------------------------------------

#[component]
fn CalDay(day: u8, selected: bool, today: bool, on_pick: EventHandler<u8>) -> Element {
    let cls = format!(
        "cal-day{}{}",
        if today { " today" } else { "" },
        if selected { " selected" } else { "" }
    );
    rsx! {
        button {
            r#type: "button",
            class: "{cls}",
            onclick: move |_| on_pick.call(day),
            "{day}"
        }
    }
}

/// A themed date field: shows the selected date in a pill and opens a month
/// calendar sheet for picking a date (`YYYY-MM-DD`).
#[component]
pub fn DateField(date: String, on_change: EventHandler<String>) -> Element {
    use chrono::{Datelike, NaiveDate};

    let mut open = use_signal(|| false);
    let today = rnotes_core::alarm::local_from_ms(state::now()).date_naive();
    let parsed = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").unwrap_or(today);
    let label = format!(
        "{} {} {}",
        parsed.day(),
        state::month_name_ar(parsed.month()),
        parsed.year()
    );
    let mut y = use_signal(move || parsed.year());
    let mut m = use_signal(move || parsed.month());
    let mut d = use_signal(move || parsed.day());

    let yy = y();
    let mm = m();
    let first = NaiveDate::from_ymd_opt(yy, mm, 1).unwrap_or(today);
    let next = if mm == 12 {
        NaiveDate::from_ymd_opt(yy + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(yy, mm + 1, 1)
    }
    .unwrap_or(first);
    let days = (next - first).num_days().clamp(28, 31) as u8;
    let offset = first.weekday().num_days_from_monday() as u8;
    let month_label = format!("{} {}", state::month_name_ar(mm), yy);
    let date_open = date.clone();

    rsx! {
        button {
            r#type: "button",
            class: "picker-field",
            onclick: move |_| {
                let dt = NaiveDate::parse_from_str(date_open.trim(), "%Y-%m-%d").unwrap_or(today);
                y.set(dt.year());
                m.set(dt.month());
                d.set(dt.day());
                open.set(true);
            },
            Icon { name: "calendar", size: 17 }
            span { class: "picker-field-label", "{label}" }
            Icon { name: "chevron_down", size: 15 }
        }
        if open() {
            div {
                class: "picker-backdrop",
                onclick: move |_| open.set(false),
                div {
                    class: "picker-card date-picker",
                    onclick: move |e| e.stop_propagation(),
                    div { class: "picker-title", "اختر التاريخ" }
                    div { class: "cal-nav",
                        button {
                            r#type: "button",
                            class: "icon-btn small",
                            title: "الشهر السابق",
                            onclick: move |_| {
                                let mut mv = m();
                                let mut yv = y();
                                if mv == 1 {
                                    mv = 12;
                                    yv -= 1;
                                } else {
                                    mv -= 1;
                                }
                                m.set(mv);
                                y.set(yv);
                            },
                            Icon { name: "back", size: 20 }
                        }
                        strong { class: "cal-month", "{month_label}" }
                        button {
                            r#type: "button",
                            class: "icon-btn small",
                            title: "الشهر التالي",
                            onclick: move |_| {
                                let mut mv = m();
                                let mut yv = y();
                                if mv == 12 {
                                    mv = 1;
                                    yv += 1;
                                } else {
                                    mv += 1;
                                }
                                m.set(mv);
                                y.set(yv);
                            },
                            Icon { name: "forward", size: 20 }
                        }
                    }
                    div { class: "cal-weekdays",
                        for w in ["ن", "ث", "ر", "خ", "ج", "س", "ح"].iter() {
                            span { key: "w-{w}", class: "cal-weekday", "{w}" }
                        }
                    }
                    div { class: "cal-grid",
                        for i in 0u8..offset {
                            span { key: "e-{i}", class: "cal-day empty" }
                        }
                        for day in 1u8..=days {
                            CalDay {
                                key: "d-{day}",
                                day: day,
                                selected: d() == day as u32,
                                today: today.year() == yy && today.month() == mm && today.day() as u8 == day,
                                on_pick: move |v| d.set(v as u32),
                            }
                        }
                    }
                    div { class: "picker-actions",
                        button {
                            r#type: "button",
                            class: "btn picker-cancel",
                            onclick: move |_| open.set(false),
                            "إلغاء"
                        }
                        button {
                            r#type: "button",
                            class: "btn",
                            onclick: move |_| {
                                y.set(today.year());
                                m.set(today.month());
                                d.set(today.day());
                            },
                            "اليوم"
                        }
                        button {
                            r#type: "button",
                            class: "btn btn-primary",
                            onclick: move |_| {
                                let (yy2, mm2) = (y(), m());
                                let mut dd2 = d();
                                while dd2 > 1 && NaiveDate::from_ymd_opt(yy2, mm2, dd2).is_none() {
                                    dd2 -= 1;
                                }
                                on_change.call(format!("{:04}-{:02}-{:02}", yy2, mm2, dd2));
                                open.set(false);
                            },
                            "موافق"
                        }
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------------
// Custom accent color picker (HSV sliders + hex field)
// ----------------------------------------------------------------------

fn rgb_to_hsv(r: u8, g: u8, b: u8) -> (f64, f64, f64) {
    let rf = r as f64 / 255.0;
    let gf = g as f64 / 255.0;
    let bf = b as f64 / 255.0;
    let max = rf.max(gf).max(bf);
    let min = rf.min(gf).min(bf);
    let delta = max - min;
    let mut h = if delta <= f64::EPSILON {
        0.0
    } else if (max - rf).abs() <= f64::EPSILON {
        60.0 * (((gf - bf) / delta) % 6.0)
    } else if (max - gf).abs() <= f64::EPSILON {
        60.0 * (((bf - rf) / delta) + 2.0)
    } else {
        60.0 * (((rf - gf) / delta) + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    let s = if max <= f64::EPSILON {
        0.0
    } else {
        delta / max
    };
    (h, s, max)
}

fn hsv_to_rgb(h: f64, s: f64, v: f64) -> (u8, u8, u8) {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let s = s.clamp(0.0, 1.0);
    let v = v.clamp(0.0, 1.0);
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    )
}

fn rgb_hex(rgb: (u8, u8, u8)) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2)
}

fn hsv_hex(h: f64, s: f64, v: f64) -> String {
    rgb_hex(hsv_to_rgb(h, s, v))
}

/// Themed custom color picker modal: hue / saturation / brightness sliders,
/// live preview and a hex field. No native color dialog is used.
#[component]
pub fn ColorPickerModal(
    initial: String,
    on_close: EventHandler<()>,
    on_apply: EventHandler<String>,
) -> Element {
    let start_rgb = crate::ui::parse_hex_color(&initial).unwrap_or((255, 183, 77));
    let (ih, is, iv) = rgb_to_hsv(start_rgb.0, start_rgb.1, start_rgb.2);
    let mut h = use_signal(move || ih);
    let mut s = use_signal(move || is);
    let mut v = use_signal(move || iv);
    let mut hex_text = use_signal(move || rgb_hex(start_rgb));

    let hv = h().round() as i32;
    let sv = (s() * 100.0).round() as i32;
    let vv = (v() * 100.0).round() as i32;
    let cur_hex = hsv_hex(h(), s(), v());
    let sat_left = hsv_hex(h(), 0.0, v());
    let sat_right = hsv_hex(h(), 1.0, v());
    let val_right = hsv_hex(h(), s(), 1.0);
    let hue_style = "background: linear-gradient(90deg, #ff0000 0%, #ffff00 17%, #00ff00 33%, #00ffff 50%, #0000ff 67%, #ff00ff 83%, #ff0000 100%);";
    let sat_style = format!("background: linear-gradient(90deg, {sat_left}, {sat_right});");
    let val_style = format!("background: linear-gradient(90deg, #000000, {val_right});");

    rsx! {
        div {
            class: "picker-backdrop",
            onclick: move |_| on_close.call(()),
            div {
                class: "picker-card color-picker",
                onclick: move |e| e.stop_propagation(),
                div { class: "picker-title", "لون مخصص" }
                div { class: "color-preview-row",
                    div {
                        class: "color-preview-swatch",
                        style: "background: {cur_hex};",
                    }
                    div { class: "color-preview-info",
                        span { class: "field-label", "قيمة Hex" }
                        input {
                            r#type: "text",
                            class: "text-input color-hex-input",
                            value: "{hex_text()}",
                            maxlength: 7,
                            spellcheck: "false",
                            autocapitalize: "off",
                            autocomplete: "off",
                            oninput: move |e| {
                                let txt = e.value();
                                hex_text.set(txt.clone());
                                if let Some((r, g, b)) = crate::ui::parse_hex_color(&txt) {
                                    let (nh, ns, nv) = rgb_to_hsv(r, g, b);
                                    h.set(nh);
                                    s.set(ns);
                                    v.set(nv);
                                }
                            },
                        }
                    }
                }
                div { class: "color-slider-row",
                    span { class: "slider-label", "تدرج اللون" }
                    input {
                        r#type: "range",
                        class: "rn-slider",
                        min: "0",
                        max: "360",
                        step: "1",
                        value: "{hv}",
                        style: "{hue_style}",
                        oninput: move |e| {
                            let nv: f64 = e.value().parse().unwrap_or(0.0);
                            h.set(nv);
                            hex_text.set(hsv_hex(nv, s(), v()));
                        },
                    }
                }
                div { class: "color-slider-row",
                    span { class: "slider-label", "التشبع" }
                    input {
                        r#type: "range",
                        class: "rn-slider",
                        min: "0",
                        max: "100",
                        step: "1",
                        value: "{sv}",
                        style: "{sat_style}",
                        oninput: move |e| {
                            let nv: f64 = e.value().parse().unwrap_or(0.0) / 100.0;
                            s.set(nv);
                            hex_text.set(hsv_hex(h(), nv, v()));
                        },
                    }
                }
                div { class: "color-slider-row",
                    span { class: "slider-label", "السطوع" }
                    input {
                        r#type: "range",
                        class: "rn-slider",
                        min: "0",
                        max: "100",
                        step: "1",
                        value: "{vv}",
                        style: "{val_style}",
                        oninput: move |e| {
                            let nv: f64 = e.value().parse().unwrap_or(0.0) / 100.0;
                            v.set(nv);
                            hex_text.set(hsv_hex(h(), s(), nv));
                        },
                    }
                }
                div { class: "picker-actions",
                    button {
                        r#type: "button",
                        class: "btn picker-cancel",
                        onclick: move |_| on_close.call(()),
                        "إلغاء"
                    }
                    button {
                        r#type: "button",
                        class: "btn btn-primary",
                        onclick: move |_| on_apply.call(hsv_hex(h(), s(), v())),
                        "تطبيق"
                    }
                }
            }
        }
    }
}
