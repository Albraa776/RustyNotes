//! Markdown → HTML renderer with Rust-only syntax highlighting.
//!
//! * Parsing: `pulldown-cmark` (GFM tables, strikethrough, task lists).
//! * Highlighting: `syntect` with the pure-Rust `fancy-regex` engine.
//! * Every piece of raw HTML in the source is escaped (never passed through).
//! * Code blocks are rendered as `.code-card` elements with a copy button;
//!   code text is HTML-escaped and never altered.
//! * Interactive task checkboxes carry `data-task-index="N"` matching the
//!   order of [`crate::markup::checklist_items`].

use std::sync::OnceLock;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use syntect::highlighting::{Theme, ThemeSet};
use syntect::html::highlighted_html_for_string;
use syntect::parsing::SyntaxSet;

use crate::markup;
use crate::model::MediaKind;

/// Which syntax-highlighting theme to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeTheme {
    Dark,
    Light,
}

/// Supplies display URLs (and kinds) for `rnotes://media/<name>` references.
pub trait MediaResolver {
    /// A URL that the WebView can load for `<img src>` / `<video src>`.
    fn src(&self, name: &str) -> Option<String>;
    /// The kind of the referenced media.
    fn kind(&self, name: &str) -> Option<MediaKind>;
}

/// A resolver that never resolves anything.
pub struct NoMedia;

impl MediaResolver for NoMedia {
    fn src(&self, _name: &str) -> Option<String> {
        None
    }
    fn kind(&self, _name: &str) -> Option<MediaKind> {
        None
    }
}

fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn theme_set() -> &'static ThemeSet {
    static SET: OnceLock<ThemeSet> = OnceLock::new();
    SET.get_or_init(ThemeSet::load_defaults)
}

fn pick_theme(theme: CodeTheme) -> &'static Theme {
    let set = theme_set();
    let key = match theme {
        CodeTheme::Dark => "base16-ocean.dark",
        CodeTheme::Light => "InspiredGitHub",
    };
    set.themes
        .get(key)
        .or_else(|| set.themes.values().next())
        .expect("syntect ships default themes")
}

/// Escape text for safe inclusion in HTML.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn escape_attr(s: &str) -> String {
    escape_html(s)
}

/// Highlight `code` and return inner HTML (without any `<pre>` wrapper).
/// Unknown languages and errors fall back to plain escaped text.
pub fn highlight_code(code: &str, lang: &str, theme: CodeTheme) -> String {
    let ss = syntax_set();
    let lang_clean = lang.trim().to_ascii_lowercase();
    let syntax = if lang_clean.is_empty() {
        None
    } else {
        ss.find_syntax_by_token(&lang_clean)
            .or_else(|| ss.find_syntax_by_extension(&lang_clean))
            .or_else(|| ss.find_syntax_by_name(&lang_clean))
    };
    let Some(syntax) = syntax else {
        return escape_html(code);
    };
    match highlighted_html_for_string(code, ss, syntax, pick_theme(theme)) {
        Ok(html) => strip_pre_wrapper(&html),
        Err(_) => escape_html(code),
    }
}

/// syntect returns `<pre ...>...</pre>` (or with `<code>` inside). Keep only
/// the inner part so we can wrap it in our own theme-aware `<pre>`.
fn strip_pre_wrapper(html: &str) -> String {
    let s = html.trim();
    let after_pre = if let Some(rest) = s.strip_prefix("<pre") {
        match rest.find('>') {
            Some(i) => &rest[i + 1..],
            None => return escape_html(s),
        }
    } else {
        s
    };
    let without_end = after_pre.strip_suffix("</pre>").unwrap_or(after_pre);
    let trimmed = without_end.trim();
    let inner = if let Some(rest) = trimmed.strip_prefix("<code>") {
        rest.strip_suffix("</code>").unwrap_or(rest)
    } else {
        trimmed
    };
    inner.to_string()
}

/// Render a plain text event: escape HTML, then linkify bare URLs and wrap
/// hashtags — unless we are already inside a link.
fn render_text(text: &str, in_link: bool) -> String {
    // First find link spans (byte ranges) so escaping doesn't break offsets.
    #[derive(Clone, Copy)]
    enum Span {
        Url(usize, usize),
        Tag(usize, usize),
    }
    let bytes = text.as_bytes();
    let mut spans: Vec<Span> = Vec::new();
    if !in_link {
        let mut i = 0usize;
        while i < bytes.len() {
            let rest = &text[i..];
            let rb = rest.as_bytes();
            let lower_ok = rb.len() >= 7
                && (rb[..7].eq_ignore_ascii_case(b"http://")
                    || (rb.len() >= 8 && rb[..8].eq_ignore_ascii_case(b"https://")));
            let www_ok = rb.len() >= 4 && rb[..4].eq_ignore_ascii_case(b"www.");
            if lower_ok || www_ok {
                let prev_ok = i == 0
                    || !text[..i]
                        .chars()
                        .next_back()
                        .map(|c| c.is_alphanumeric() || c == '/' || c == ':' || c == '@')
                        .unwrap_or(false);
                if prev_ok {
                    let mut end = i;
                    for (off, c) in rest.char_indices() {
                        if c.is_whitespace()
                            || matches!(c, '<' | '>' | '"' | '`' | '«' | '»' | '\u{060C}')
                        {
                            break;
                        }
                        end = i + off + c.len_utf8();
                    }
                    let mut cand_end = end;
                    while cand_end > i {
                        let last = text[i..cand_end].chars().next_back().unwrap();
                        if matches!(
                            last,
                            '.' | ','
                                | ';'
                                | ':'
                                | '!'
                                | '?'
                                | ')'
                                | ']'
                                | '}'
                                | '\''
                                | '…'
                                | '،'
                                | '؛'
                        ) {
                            if last == ')'
                                && text[i..cand_end].matches('(').count()
                                    > text[i..cand_end].matches(')').count()
                            {
                                break;
                            }
                            cand_end -= last.len_utf8();
                        } else {
                            break;
                        }
                    }
                    if cand_end > i + 8 && text[i..cand_end].contains('.') {
                        spans.push(Span::Url(i, cand_end));
                        i = end.max(i + 1);
                        continue;
                    }
                }
            }
            let c = rest.chars().next().unwrap();
            i += c.len_utf8();
        }
    }
    // Hashtags (outside links).
    if !in_link {
        let chars: Vec<(usize, char)> = text.char_indices().collect();
        let mut k = 0usize;
        while k < chars.len() {
            let (byte_idx, c) = chars[k];
            if c == '#' {
                // Already part of a URL span?
                let in_url = spans
                    .iter()
                    .any(|s| matches!(s, Span::Url(a, b) if byte_idx >= *a && byte_idx < *b));
                let prev_ok = if k == 0 {
                    true
                } else {
                    let p = chars[k - 1].1;
                    !(p.is_alphanumeric() || p == '_' || p == '&' || p == '/')
                };
                if !in_url && prev_ok {
                    let mut j = k + 1;
                    while j < chars.len() && (chars[j].1.is_alphanumeric() || chars[j].1 == '_') {
                        j += 1;
                    }
                    let tag: String = chars[k + 1..j].iter().map(|(_, ch)| *ch).collect();
                    if !tag.is_empty() && tag.chars().any(|ch| ch.is_alphabetic()) {
                        let end_byte = if j < chars.len() {
                            chars[j].0
                        } else {
                            text.len()
                        };
                        spans.push(Span::Tag(byte_idx, end_byte));
                        k = j;
                        continue;
                    }
                }
            }
            k += 1;
        }
    }
    spans.sort_by_key(|s| match s {
        Span::Url(a, _) | Span::Tag(a, _) => *a,
    });
    let mut out = String::with_capacity(text.len() + 16);
    let mut cursor = 0usize;
    for span in spans {
        let (start, end) = match span {
            Span::Url(a, b) | Span::Tag(a, b) => (a, b),
        };
        if start < cursor || end > text.len() {
            continue;
        }
        out.push_str(&escape_html(&text[cursor..start]));
        match span {
            Span::Url(a, b) => {
                let raw = &text[a..b];
                let href = if raw.to_ascii_lowercase().starts_with("http://")
                    || raw.to_ascii_lowercase().starts_with("https://")
                {
                    raw.to_string()
                } else {
                    format!("https://{raw}")
                };
                out.push_str(&format!(
                    "<a class=\"rn-link\" href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">{}</a>",
                    escape_attr(&href),
                    escape_html(raw)
                ));
            }
            Span::Tag(a, b) => {
                let raw = &text[a..b];
                let tag = markup::normalize_tag(raw);
                out.push_str(&format!(
                    "<span class=\"rn-tag\" data-tag=\"{}\">{}</span>",
                    escape_attr(&tag),
                    escape_html(raw)
                ));
            }
        }
        cursor = end;
    }
    out.push_str(&escape_html(&text[cursor..]));
    out
}

/// Render Markdown `source` to HTML.
///
/// `code_theme` selects the syntax-highlighting palette and `media` resolves
/// `rnotes://media/<name>` embeds.
pub fn render_markdown(source: &str, code_theme: CodeTheme, media: &dyn MediaResolver) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let events: Vec<Event> = Parser::new_ext(source, opts).collect();

    let mut out = String::with_capacity(source.len() * 2 + 64);
    let mut in_link = 0usize;
    let mut in_table_head = false;
    let mut code_block: Option<(String, String)> = None; // (lang, buffer)
    let mut image_alt: Option<String> = None;
    let mut task_index = 0usize;
    let mut link_stack: Vec<String> = Vec::new();

    for (idx, ev) in events.iter().enumerate() {
        // Inside a code block: accumulate raw text.
        if let Some((lang, buf)) = code_block.as_mut() {
            match ev {
                Event::Text(t) => buf.push_str(t),
                Event::End(TagEnd::CodeBlock) => {
                    let lang_clean = lang.clone();
                    let code = std::mem::take(buf);
                    let block = render_code_block(&code, &lang_clean, code_theme);
                    out.push_str(&block);
                    code_block = None;
                }
                _ => {}
            }
            continue;
        }
        // Inside an image alt text: accumulate plain alt.
        if let Some(alt) = image_alt.as_mut() {
            match ev {
                Event::Text(t) | Event::Code(t) => alt.push_str(t),
                Event::End(TagEnd::Image) => {
                    let alt_text = std::mem::take(alt);
                    let url = link_stack.pop().unwrap_or_default();
                    out.push_str(&render_image(&url, &alt_text, media));
                    image_alt = None;
                }
                _ => {}
            }
            continue;
        }

        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => out.push_str("<p>"),
                Tag::Heading { level, .. } => {
                    let n = *level as u8;
                    out.push_str(&format!("<h{n} class=\"md-h\">"));
                }
                Tag::BlockQuote(_) => out.push_str("<blockquote>"),
                Tag::CodeBlock(kind) => {
                    let lang = match kind {
                        CodeBlockKind::Fenced(info) => {
                            info.split_whitespace().next().unwrap_or("").to_string()
                        }
                        CodeBlockKind::Indented => String::new(),
                    };
                    code_block = Some((lang, String::new()));
                }
                Tag::List(Some(start)) => out.push_str(&format!("<ol start=\"{start}\">")),
                Tag::List(None) => out.push_str("<ul>"),
                Tag::Item => {
                    // pulldown-cmark emits TaskListMarker near the start of a
                    // task item; scan a few events ahead (skipping whitespace
                    // text nodes) to detect it.
                    let mut is_task = false;
                    for k in idx + 1..events.len().min(idx + 5) {
                        match &events[k] {
                            Event::TaskListMarker(_) => {
                                is_task = true;
                                break;
                            }
                            Event::Text(t) if t.trim().is_empty() => continue,
                            _ => break,
                        }
                    }
                    if is_task {
                        out.push_str("<li class=\"task-item\">");
                    } else {
                        out.push_str("<li>");
                    }
                }
                Tag::Table(_) => {
                    out.push_str("<div class=\"md-table-wrap\"><table class=\"md-table\">")
                }
                Tag::TableHead => {
                    in_table_head = true;
                    out.push_str("<thead><tr>");
                }
                Tag::TableRow => out.push_str("<tr>"),
                Tag::TableCell => {
                    if in_table_head {
                        out.push_str("<th>");
                    } else {
                        out.push_str("<td>");
                    }
                }
                Tag::Emphasis => out.push_str("<em>"),
                Tag::Strong => out.push_str("<strong>"),
                Tag::Strikethrough => out.push_str("<del>"),
                Tag::Link { dest_url, .. } => {
                    let dest = dest_url.as_ref();
                    if let Some(note_id) = dest.strip_prefix("note:") {
                        out.push_str(&format!(
                            "<a class=\"mention\" href=\"#\" data-note-id=\"{}\">",
                            escape_attr(note_id)
                        ));
                        in_link += 1;
                    } else if dest.starts_with("http://")
                        || dest.starts_with("https://")
                        || dest.starts_with("mailto:")
                    {
                        out.push_str(&format!(
                            "<a class=\"rn-link\" href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">",
                            escape_attr(dest)
                        ));
                        in_link += 1;
                    } else if dest.starts_with("www.") {
                        out.push_str(&format!(
                            "<a class=\"rn-link\" href=\"https://{}\" target=\"_blank\" rel=\"noopener noreferrer\">",
                            escape_attr(dest)
                        ));
                        in_link += 1;
                    } else {
                        out.push_str("<a class=\"rn-link\" href=\"#\" data-href=\"");
                        out.push_str(&escape_attr(dest));
                        out.push_str("\">");
                        in_link += 1;
                    }
                }
                Tag::Image { dest_url, .. } => {
                    link_stack.push(dest_url.to_string());
                    image_alt = Some(String::new());
                }
                Tag::HtmlBlock => { /* raw HTML blocks are dropped */ }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => out.push_str("</p>"),
                TagEnd::Heading(level) => {
                    let n = *level as u8;
                    out.push_str(&format!("</h{n}>"));
                }
                TagEnd::BlockQuote(_) => out.push_str("</blockquote>"),
                TagEnd::List(ordered) => out.push_str(if *ordered { "</ol>" } else { "</ul>" }),
                TagEnd::Item => out.push_str("</li>"),
                TagEnd::Table => out.push_str("</table></div>"),
                TagEnd::TableHead => {
                    in_table_head = false;
                    out.push_str("</tr></thead>");
                }
                TagEnd::TableRow => out.push_str("</tr>"),
                TagEnd::TableCell => out.push_str(if in_table_head { "</th>" } else { "</td>" }),
                TagEnd::Emphasis => out.push_str("</em>"),
                TagEnd::Strong => out.push_str("</strong>"),
                TagEnd::Strikethrough => out.push_str("</del>"),
                TagEnd::Link => {
                    out.push_str("</a>");
                    in_link = in_link.saturating_sub(1);
                }
                _ => {}
            },
            Event::Text(t) => out.push_str(&render_text(t, in_link > 0)),
            Event::Code(c) => {
                out.push_str("<code class=\"md-code-inline\">");
                out.push_str(&escape_html(c));
                out.push_str("</code>");
            }
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out.push_str("<br/>"),
            Event::Rule => out.push_str("<hr/>"),
            Event::TaskListMarker(checked) => {
                out.push_str(&format!(
                    "<input type=\"checkbox\" class=\"task-box\" data-task-index=\"{}\"{} />",
                    task_index,
                    if *checked { " checked" } else { "" }
                ));
                task_index += 1;
            }
            Event::Html(h) | Event::InlineHtml(h) => out.push_str(&escape_html(h)),
            _ => {}
        }
    }
    out
}

fn render_code_block(code: &str, lang: &str, theme: CodeTheme) -> String {
    // Task checkboxes in Markdown source are not parsed inside code; nothing to do.
    let trimmed_lang = lang.trim();
    let display_lang = if trimmed_lang.is_empty() {
        "نص"
    } else {
        trimmed_lang
    };
    let highlighted = highlight_code(code, trimmed_lang, theme);
    format!(
        "<div class=\"code-card\"><div class=\"code-head\"><span class=\"code-lang\">{}</span><button type=\"button\" class=\"code-copy\" data-copy-code=\"1\">نسخ</button></div><pre class=\"code-body\" data-lang=\"{}\"><code>{}</code></pre></div>",
        escape_html(display_lang),
        escape_attr(trimmed_lang),
        highlighted
    )
}

fn render_image(dest: &str, alt: &str, media: &dyn MediaResolver) -> String {
    if let Some(name) = dest.strip_prefix("rnotes://media/") {
        let kind = media.kind(name);
        let src = media.src(name);
        match (kind, src) {
            (Some(MediaKind::Video), Some(url)) => format!(
                "<div class=\"md-video\" data-media=\"{}\"><video controls preload=\"metadata\" playsinline src=\"{}\"></video></div>",
                escape_attr(name),
                escape_attr(&url)
            ),
            (Some(MediaKind::Image), Some(url)) => format!(
                "<img class=\"md-img\" src=\"{}\" data-media=\"{}\" alt=\"{}\" loading=\"lazy\" />",
                escape_attr(&url),
                escape_attr(name),
                escape_attr(alt)
            ),
            _ => format!(
                "<span class=\"md-media-missing\" data-media=\"{}\">▣ {}</span>",
                escape_attr(name),
                escape_html(if alt.trim().is_empty() { name } else { alt })
            ),
        }
    } else if dest.starts_with("http://") || dest.starts_with("https://") {
        // Remote image: keep it as a link (no silent network fetches).
        format!(
            "<a class=\"rn-link md-img-link\" href=\"{}\" target=\"_blank\" rel=\"noopener noreferrer\">🖼 {}</a>",
            escape_attr(dest),
            escape_html(if alt.trim().is_empty() { dest } else { alt })
        )
    } else {
        escape_html(if alt.trim().is_empty() { dest } else { alt })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct TestMedia(HashMap<String, (MediaKind, String)>);
    impl MediaResolver for TestMedia {
        fn src(&self, name: &str) -> Option<String> {
            self.0.get(name).map(|x| x.1.clone())
        }
        fn kind(&self, name: &str) -> Option<MediaKind> {
            self.0.get(name).map(|x| x.0)
        }
    }

    #[test]
    fn basic_formatting() {
        let html = render_markdown(
            "# عنوان\n\nنص **عريض** و *مائل* و ~~محذوف~~",
            CodeTheme::Dark,
            &NoMedia,
        );
        assert!(html.contains("<h1 class=\"md-h\">عنوان</h1>"));
        assert!(html.contains("<strong>عريض</strong>"));
        assert!(html.contains("<em>مائل</em>"));
        assert!(html.contains("<del>محذوف</del>"));
    }

    #[test]
    fn task_list_checkboxes_are_indexed() {
        let src = "- [ ] أولاً\n- [x] ثانياً\n\n- [ ] ثالثاً";
        let html = render_markdown(src, CodeTheme::Dark, &NoMedia);
        assert!(html.contains("data-task-index=\"0\" />"));
        assert!(html.contains("data-task-index=\"1\" checked"));
        assert!(html.contains("data-task-index=\"2\" />"));
        assert!(html.contains("class=\"task-item\""));
        // index order matches the markup scanner
        let items = markup::checklist_items(src);
        assert_eq!(items.len(), 3);
        assert!(items[1].checked);
    }

    #[test]
    fn code_blocks_are_protected_and_escaped() {
        let src =
            "```rust\nfn main() { let x = \"<b>**not bold**</b>\"; println!(\"#tag\"); }\n```";
        let html = render_markdown(src, CodeTheme::Dark, &NoMedia);
        assert!(html.contains("code-card"));
        assert!(html.contains("data-lang=\"rust\""));
        // Raw HTML inside code must be escaped, not interpreted.
        assert!(html.contains("&lt;") || html.contains("&quot;"));
        assert!(!html.contains("<b>**not bold**</b>"));
        // Hashtags inside code are not wrapped as tags.
        assert!(!html.contains("rn-tag"));
    }

    #[test]
    fn unknown_language_falls_back_to_escaped_text() {
        let html = render_markdown(
            "```unknownlang\nlet a = 1 < 2 && 3 > 2;\n```",
            CodeTheme::Dark,
            &NoMedia,
        );
        assert!(html.contains("1 &lt; 2 &amp;&amp; 3 &gt; 2"));
    }

    #[test]
    fn hashtags_links_and_mentions() {
        let html = render_markdown(
            "نص #مهم ورابط https://example.com/x ومنشن [خطة](note:abc-1)",
            CodeTheme::Dark,
            &NoMedia,
        );
        assert!(html.contains("<span class=\"rn-tag\" data-tag=\"مهم\">#مهم</span>"));
        assert!(html.contains("href=\"https://example.com/x\""));
        assert!(html.contains("class=\"mention\" href=\"#\" data-note-id=\"abc-1\""));
        assert!(html.contains("<a class=\"rn-link\" href=\"https://example.com/x\""));
    }

    #[test]
    fn raw_html_is_escaped_not_passed_through() {
        let html = render_markdown(
            "<script>alert(1)</script>\n\n<b>hi</b>",
            CodeTheme::Dark,
            &NoMedia,
        );
        assert!(!html.contains("<script>"));
        assert!(!html.contains("<b>hi</b>"));
        assert!(html.contains("&lt;script&gt;"));
    }

    #[test]
    fn media_embeds_resolve() {
        let mut map = HashMap::new();
        map.insert(
            "abc.jpg".to_string(),
            (MediaKind::Image, "data:image/jpeg;base64,AAA".to_string()),
        );
        map.insert(
            "vid.mp4".to_string(),
            (MediaKind::Video, "http://127.0.0.1:9/v.mp4".to_string()),
        );
        let resolver = TestMedia(map);
        let src = "![صورة](rnotes://media/abc.jpg)\n\n![فيديو](rnotes://media/vid.mp4)\n\n![x](rnotes://media/missing.png)";
        let html = render_markdown(src, CodeTheme::Dark, &resolver);
        assert!(html.contains("<img class=\"md-img\" src=\"data:image/jpeg;base64,AAA\""));
        assert!(html.contains(
            "<video controls preload=\"metadata\" playsinline src=\"http://127.0.0.1:9/v.mp4\">"
        ));
        assert!(html.contains("md-media-missing"));
    }

    #[test]
    fn tables_render() {
        let src = "| أ | ب |\n| --- | --- |\n| 1 | 2 |";
        let html = render_markdown(src, CodeTheme::Dark, &NoMedia);
        assert!(html.contains("<table class=\"md-table\">"));
        assert!(html.contains("<th>أ</th>"));
        assert!(html.contains("<td>1</td>"));
    }

    #[test]
    fn external_images_become_links() {
        let html = render_markdown(
            "![alt](https://example.com/pic.png)",
            CodeTheme::Dark,
            &NoMedia,
        );
        assert!(html.contains("md-img-link"));
        assert!(!html.contains("<img"));
    }
}
