//! Lightweight Markdown-aware scanning helpers.
//!
//! Everything here is designed around one rule: **code is sacred**. Hashtags,
//! links, mentions and checklist items are only recognised outside fenced code
//! blocks and inline code spans.

use serde::{Deserialize, Serialize};

use crate::model::ChecklistItem;

/// Kind of a text segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegKind {
    /// Regular Markdown text.
    Text,
    /// Fenced code block (including its opening/closing fence lines).
    Fence,
    /// Inline code span (including the backticks).
    InlineCode,
}

/// A contiguous slice of the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seg {
    pub start: usize,
    pub end: usize,
    pub kind: SegKind,
}

/// Returns the fence character (` or ~) and run length when `s` starts with a
/// code fence.
fn leading_fence(s: &str) -> Option<(u8, usize)> {
    let bytes = s.as_bytes();
    let first = *bytes.first()?;
    if first != b'`' && first != b'~' {
        return None;
    }
    let count = bytes.iter().take_while(|&&b| b == first).count();
    if count >= 3 {
        Some((first, count))
    } else {
        None
    }
}

fn is_closing_fence(line_trimmed: &str, ch: u8, min_count: usize) -> bool {
    let bytes = line_trimmed.as_bytes();
    let count = bytes.iter().take_while(|&&b| b == ch).count();
    count >= min_count && line_trimmed[count..].trim().is_empty()
}

/// Split `text` into text / fenced-code / inline-code segments covering the
/// whole input contiguously.
pub fn segments(text: &str) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    let mut pos = 0usize;
    let mut text_start = 0usize;
    let mut fence: Option<(usize, u8, usize)> = None; // (start_offset, char, count)

    while pos < text.len() {
        let line_end = text[pos..]
            .find('\n')
            .map(|i| pos + i)
            .unwrap_or(text.len());
        let line = &text[pos..line_end];
        let trimmed = line.trim_start_matches([' ', '\t']);
        if let Some((fstart, fch, fcount)) = fence {
            if is_closing_fence(trimmed, fch, fcount) {
                // Include the trailing newline in the fence segment so the
                // segments stay contiguous.
                let seg_end = if line_end < text.len() {
                    line_end + 1
                } else {
                    line_end
                };
                out.push(Seg {
                    start: fstart,
                    end: seg_end,
                    kind: SegKind::Fence,
                });
                fence = None;
                text_start = seg_end;
            }
        } else if let Some((fch, fcount)) = leading_fence(trimmed) {
            // Opening fence. Flush the preceding text region first.
            if pos > text_start {
                push_text_with_inline_code(text, text_start, pos, &mut out);
            }
            fence = Some((pos, fch, fcount));
        }
        pos = if line_end < text.len() {
            line_end + 1
        } else {
            text.len()
        };
    }

    match fence {
        Some((fstart, _, _)) => {
            // Unclosed fence runs until the end of the document.
            out.push(Seg {
                start: fstart,
                end: text.len(),
                kind: SegKind::Fence,
            });
        }
        None => {
            if text.len() > text_start {
                push_text_with_inline_code(text, text_start, text.len(), &mut out);
            }
        }
    }
    out
}

/// Split a region known to be outside fenced code into `Text` and `InlineCode`
/// segments using backtick runs.
fn push_text_with_inline_code(text: &str, start: usize, end: usize, out: &mut Vec<Seg>) {
    let region = &text[start..end];
    let bytes = region.as_bytes();
    let mut cursor = 0usize;
    let mut text_from = 0usize;
    while cursor < bytes.len() {
        if bytes[cursor] == b'`' {
            let run = bytes[cursor..].iter().take_while(|&&b| b == b'`').count();
            // Find a closing run of exactly `run` backticks.
            let mut search = cursor + run;
            let mut close: Option<usize> = None;
            while search < bytes.len() {
                if bytes[search] == b'`' {
                    let r2 = bytes[search..].iter().take_while(|&&b| b == b'`').count();
                    if r2 == run {
                        close = Some(search);
                        break;
                    }
                    search += r2;
                } else {
                    search += 1;
                }
            }
            if let Some(c) = close {
                if start + cursor > start + text_from {
                    out.push(Seg {
                        start: start + text_from,
                        end: start + cursor,
                        kind: SegKind::Text,
                    });
                }
                out.push(Seg {
                    start: start + cursor,
                    end: start + c + run,
                    kind: SegKind::InlineCode,
                });
                cursor = c + run;
                text_from = cursor;
                continue;
            } else {
                // Unmatched backticks are plain text.
                cursor += run;
                continue;
            }
        }
        cursor += 1;
    }
    if end > start + text_from {
        out.push(Seg {
            start: start + text_from,
            end,
            kind: SegKind::Text,
        });
    }
}

/// Iterate over the plain-text segments (outside any code).
pub fn text_segments(text: &str) -> impl Iterator<Item = &str> {
    segments(text)
        .into_iter()
        .filter(|s| s.kind == SegKind::Text)
        .map(move |s| &text[s.start..s.end])
}

fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn has_letter(s: &str) -> bool {
    s.chars().any(|c| c.is_alphabetic())
}

/// Normalize a tag: trim, strip a leading `#`, lower-case Latin letters.
pub fn normalize_tag(raw: &str) -> String {
    let t = raw.trim().trim_start_matches('#');
    t.to_lowercase()
}

/// Extract unique hashtags (`#وسم`, `#tag_1`) from the Markdown source,
/// ignoring code. Pure numbers (`#123`) are not treated as tags.
pub fn extract_hashtags(text: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for seg in text_segments(text) {
        let chars: Vec<(usize, char)> = seg.char_indices().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let (_, c) = chars[i];
            if c == '#' {
                // Must not be preceded by a word char / & (e.g. URL fragments).
                let prev_ok = if i == 0 {
                    true
                } else {
                    let p = chars[i - 1].1;
                    !(p.is_alphanumeric() || p == '_' || p == '&' || p == '/')
                };
                if prev_ok {
                    let mut j = i + 1;
                    while j < chars.len() && is_tag_char(chars[j].1) {
                        j += 1;
                    }
                    if j > i + 1 {
                        let tag: String = chars[i + 1..j].iter().map(|(_, c)| *c).collect();
                        if has_letter(&tag) {
                            let norm = normalize_tag(&tag);
                            if !tags.contains(&norm) {
                                tags.push(norm);
                            }
                        }
                        i = j;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }
    tags
}

/// A detected web link.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkInfo {
    /// The URL as written (may lack a scheme for `www.` links).
    pub raw: String,
    /// Clickable URL (always has a scheme).
    pub url: String,
    /// Detected kind (page, image, video, youtube).
    pub kind: LinkKind,
    /// For YouTube links: the video id.
    #[serde(default)]
    pub youtube_id: Option<String>,
}

/// Classification of a detected link.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    Page,
    Image,
    Video,
    YouTube,
    Audio,
}

/// ASCII case-insensitive prefix check that never slices inside a UTF-8 char.
fn starts_with_ignore_case(s: &str, prefix: &str) -> bool {
    let sb = s.as_bytes();
    let pb = prefix.as_bytes();
    sb.len() >= pb.len() && sb[..pb.len()].eq_ignore_ascii_case(pb)
}

fn classify_url(url: &str) -> (LinkKind, Option<String>) {
    let lower = url.to_ascii_lowercase();
    // YouTube detection (the id keeps its original case).
    if let Some(id) = youtube_id(url) {
        return (LinkKind::YouTube, Some(id));
    }
    // Strip query / fragment for the extension check.
    let path = lower.split(['?', '#']).next().unwrap_or(&lower);
    let ext = path.rsplit('.').next().unwrap_or("");
    let kind = match ext {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "avif" | "heic" => {
            LinkKind::Image
        }
        "mp4" | "webm" | "mov" | "mkv" | "m4v" | "avi" => LinkKind::Video,
        "mp3" | "ogg" | "wav" | "m4a" | "flac" | "opus" => LinkKind::Audio,
        _ => LinkKind::Page,
    };
    (kind, None)
}

fn youtube_id(url: &str) -> Option<String> {
    // Lower-casing ASCII keeps byte offsets identical, so positions found in
    // `lower` can be used to slice the original `url` (preserving id case).
    let lower = url.to_ascii_lowercase();
    let is_yt = lower.contains("youtube.com/") || lower.contains("youtu.be/");
    if !is_yt {
        return None;
    }
    let cut = |start: usize| -> String {
        url[start.min(url.len())..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect()
    };
    if let Some(p) = lower.find("youtu.be/") {
        let id = cut(p + "youtu.be/".len());
        if id.len() >= 6 {
            return Some(id);
        }
    }
    if let Some(p) = lower.find("v=") {
        let id = cut(p + 2);
        if id.len() >= 6 {
            return Some(id);
        }
    }
    if let Some(p) = lower.find("/shorts/") {
        let id = cut(p + "/shorts/".len());
        if id.len() >= 6 {
            return Some(id);
        }
    }
    None
}

/// Extract unique web links (http/https/www) from the Markdown source,
/// ignoring code.
pub fn extract_links(text: &str) -> Vec<LinkInfo> {
    let mut links: Vec<LinkInfo> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for seg in text_segments(text) {
        let bytes = seg.as_bytes();
        let mut i = 0usize;
        while i < bytes.len() {
            let rest = &seg[i..];
            let starts_http = starts_with_ignore_case(rest, "http://")
                || starts_with_ignore_case(rest, "https://");
            let starts_www = starts_with_ignore_case(rest, "www.");
            if starts_http || starts_www {
                // The byte before must not be alphanumeric (avoid matching inside words).
                let prev_ok = i == 0
                    || !seg[..i]
                        .chars()
                        .next_back()
                        .map(|c| c.is_alphanumeric())
                        .unwrap_or(false);
                if prev_ok {
                    let mut end = i;
                    for (off, c) in rest.char_indices() {
                        if c.is_whitespace()
                            || matches!(c, '<' | '>' | '"' | '`' | '«' | '»' | '，')
                        {
                            break;
                        }
                        end = i + off + c.len_utf8();
                    }
                    // Trim trailing punctuation that is likely sentence punctuation.
                    let mut candidate = &seg[i..end];
                    while let Some(last) = candidate.chars().next_back() {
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
                            // Keep ')' if there is a matching '(' inside the URL (e.g. Wikipedia).
                            if last == ')'
                                && candidate.matches('(').count() > candidate.matches(')').count()
                            {
                                break;
                            }
                            candidate = &candidate[..candidate.len() - last.len_utf8()];
                        } else {
                            break;
                        }
                    }
                    if candidate.len() > 8 && candidate.contains('.') {
                        let url = if candidate.to_ascii_lowercase().starts_with("http://")
                            || candidate.to_ascii_lowercase().starts_with("https://")
                        {
                            candidate.to_string()
                        } else {
                            format!("https://{candidate}")
                        };
                        let (kind, yt_id) = classify_url(&url);
                        if !seen.contains(&url) {
                            seen.push(url.clone());
                            links.push(LinkInfo {
                                raw: candidate.to_string(),
                                url,
                                kind,
                                youtube_id: yt_id,
                            });
                        }
                    }
                    i = end.max(i + 1);
                    continue;
                }
            }
            // Advance one char.
            let c = rest.chars().next().unwrap();
            i += c.len_utf8();
        }
    }
    links
}

/// Extract note ids referenced through `](note:<id>)` mention links.
pub fn extract_note_refs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for seg in text_segments(text) {
        let mut rest = seg;
        while let Some(idx) = rest.find("](note:") {
            let after = &rest[idx + 7..];
            if let Some(close) = after.find(')') {
                let id = after[..close].trim();
                if !id.is_empty() && !out.iter().any(|x| x == id) {
                    out.push(id.to_string());
                }
                rest = &after[close + 1..];
            } else {
                break;
            }
        }
    }
    out
}

/// Parse a single line as a task-list item, returning `(checked, text)`.
fn parse_task_line(line: &str) -> Option<(bool, String)> {
    let trimmed = line.trim_start();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let marker = bytes[0];
    if marker != b'-' && marker != b'*' && marker != b'+' {
        return None;
    }
    let rest = &trimmed[1..];
    if !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let rest = rest.trim_start();
    let rb = rest.as_bytes();
    if rb.len() < 3 || rb[0] != b'[' || rb[2] != b']' {
        return None;
    }
    let mark = rb[1];
    if mark != b' ' && mark != b'x' && mark != b'X' {
        return None;
    }
    let after = &rest[3..];
    if !after.is_empty() && !after.starts_with(' ') && !after.starts_with('\t') {
        return None;
    }
    Some((mark != b' ', after.trim().to_string()))
}

/// Byte ranges of lines that belong to fenced code blocks, so line-based
/// scanners can skip them.
fn fenced_line_ranges(text: &str) -> Vec<(usize, usize)> {
    segments(text)
        .into_iter()
        .filter(|s| s.kind == SegKind::Fence)
        .map(|s| (s.start, s.end))
        .collect()
}

fn in_ranges(pos: usize, ranges: &[(usize, usize)]) -> bool {
    ranges.iter().any(|&(a, b)| pos >= a && pos < b)
}

/// Extract checklist items (`- [ ] text`, `- [x] text`) outside code blocks.
pub fn checklist_items(text: &str) -> Vec<ChecklistItem> {
    let fences = fenced_line_ranges(text);
    let mut items = Vec::new();
    let mut pos = 0usize;
    let mut line_no = 0usize;
    while pos <= text.len() {
        let line_end = text[pos..]
            .find('\n')
            .map(|i| pos + i)
            .unwrap_or(text.len());
        let line = &text[pos..line_end];
        line_no += 1;
        if !in_ranges(pos, &fences) {
            if let Some((checked, item_text)) = parse_task_line(line) {
                items.push(ChecklistItem {
                    index: items.len(),
                    line: line_no,
                    checked,
                    text: item_text,
                });
            }
        }
        if line_end >= text.len() {
            break;
        }
        pos = line_end + 1;
    }
    items
}

/// Toggle the checkbox of the `index`-th task item. Returns the new body, or
/// `None` when the index is out of range.
pub fn toggle_checklist_item(text: &str, index: usize) -> Option<String> {
    let fences = fenced_line_ranges(text);
    let mut pos = 0usize;
    let mut count = 0usize;
    while pos <= text.len() {
        let line_end = text[pos..]
            .find('\n')
            .map(|i| pos + i)
            .unwrap_or(text.len());
        let line = &text[pos..line_end];
        if !in_ranges(pos, &fences) && parse_task_line(line).is_some() {
            if count == index {
                // Find the marker byte inside `line`.
                let bytes = line.as_bytes();
                let mut k = 0;
                while k + 3 < bytes.len() {
                    if bytes[k] == b'[' && bytes[k + 2] == b']' {
                        let is_checked = bytes[k + 1] != b' ';
                        let mut new_line = String::with_capacity(line.len());
                        new_line.push_str(&line[..k + 1]);
                        new_line.push(if is_checked { ' ' } else { 'x' });
                        new_line.push_str(&line[k + 2..]);
                        let mut out = String::with_capacity(text.len());
                        out.push_str(&text[..pos]);
                        out.push_str(&new_line);
                        out.push_str(&text[line_end..]);
                        return Some(out);
                    }
                    k += 1;
                }
            }
            count += 1;
        }
        if line_end >= text.len() {
            break;
        }
        pos = line_end + 1;
    }
    None
}

/// True when the note has at least one checklist item and all are checked.
pub fn checklist_all_done(text: &str) -> bool {
    let items = checklist_items(text);
    !items.is_empty() && items.iter().all(|i| i.checked)
}

/// True when the note contains at least one checklist item.
pub fn has_checklist(text: &str) -> bool {
    !checklist_items(text).is_empty()
}

/// Strip common inline Markdown syntax from a single line of text.
pub fn strip_inline(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        // Image: ![alt](url) → alt text (or a media placeholder)
        if c == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some((alt, next)) = parse_bracket_link(&chars, i + 1) {
                if !alt.trim().is_empty() {
                    out.push_str(alt.trim());
                } else {
                    out.push('▣');
                }
                i = next;
                continue;
            }
        }
        // Link: [text](url) or mention
        if c == '[' {
            if let Some((label, next)) = parse_bracket_link(&chars, i) {
                out.push_str(&strip_inline(&label));
                i = next;
                continue;
            }
        }
        // Wiki link [[target|label]]
        if c == '[' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(rel) = src_close_wiki(&chars[i + 2..]) {
                let inner: String = chars[i + 2..i + 2 + rel].iter().collect();
                let label = inner.split('|').next_back().unwrap_or(&inner);
                out.push_str(label.trim());
                i = i + 2 + rel + 2;
                continue;
            }
        }
        // Inline emphasis markers are dropped.
        if matches!(c, '*' | '_' | '~' | '`' | '=') {
            // Keep underscores inside words (snake_case) intact.
            if c == '_' {
                let prev_alnum = i > 0 && chars[i - 1].is_alphanumeric();
                let next_alnum = i + 1 < chars.len() && chars[i + 1].is_alphanumeric();
                if prev_alnum && next_alnum {
                    out.push(c);
                    i += 1;
                    continue;
                }
            }
            i += 1;
            continue;
        }
        // Autolink <https://...>
        if c == '<' {
            if let Some(close) = chars[i + 1..].iter().position(|&x| x == '>') {
                let inner: String = chars[i + 1..i + 1 + close].iter().collect();
                if inner.starts_with("http://") || inner.starts_with("https://") {
                    out.push_str(&inner);
                    i = i + 1 + close + 1;
                    continue;
                }
            }
        }
        // Escape backslash
        if c == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

fn src_close_wiki(chars: &[char]) -> Option<usize> {
    let mut k = 0;
    while k + 1 < chars.len() {
        if chars[k] == ']' && chars[k + 1] == ']' {
            return Some(k);
        }
        k += 1;
    }
    None
}

/// Given `chars[i] == '['`, parse `[label](dest)` and return `(label, next_index)`
/// where `next_index` is the index right after `)`.
fn parse_bracket_link(chars: &[char], i: usize) -> Option<(String, usize)> {
    // Find the matching closing bracket on the same line.
    let mut depth = 0usize;
    let mut j = i;
    let mut close_br: Option<usize> = None;
    while j < chars.len() {
        match chars[j] {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close_br = Some(j);
                    break;
                }
            }
            '\n' => return None,
            _ => {}
        }
        j += 1;
    }
    let close_br = close_br?;
    if close_br + 1 >= chars.len() || chars[close_br + 1] != '(' {
        return None;
    }
    // Find the closing paren (allow balanced parens inside URLs).
    let mut pdepth = 0usize;
    let mut k = close_br + 1;
    let mut close_par: Option<usize> = None;
    while k < chars.len() {
        match chars[k] {
            '(' => pdepth += 1,
            ')' => {
                pdepth -= 1;
                if pdepth == 0 {
                    close_par = Some(k);
                    break;
                }
            }
            '\n' => return None,
            _ => {}
        }
        k += 1;
    }
    let close_par = close_par?;
    let label: String = chars[i + 1..close_br].iter().collect();
    Some((label, close_par + 1))
}

/// Strip block-level Markdown syntax from one line.
fn strip_block_prefix(line: &str) -> String {
    let mut s = line.trim_start();
    // Horizontal rule
    let hr: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if hr.len() >= 3
        && (hr.chars().all(|c| c == '-')
            || hr.chars().all(|c| c == '*')
            || hr.chars().all(|c| c == '_'))
    {
        return String::new();
    }
    // Blockquote markers
    while let Some(rest) = s.strip_prefix('>') {
        s = rest.trim_start();
    }
    // Headings
    let hashes = s.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &s[hashes..];
        if rest.starts_with(' ') || rest.is_empty() {
            s = rest.trim_start();
        }
    }
    // Task list / list markers
    if let Some((_, text)) = parse_task_line(s) {
        return text;
    }
    let bytes = s.as_bytes();
    if bytes.len() >= 2
        && (bytes[0] == b'-' || bytes[0] == b'*' || bytes[0] == b'+')
        && (bytes[1] == b' ' || bytes[1] == b'\t')
    {
        s = s[1..].trim_start();
    } else {
        // Ordered list: "1. " or "1) "
        let digits = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
        if digits > 0 && digits <= 9 && bytes.len() > digits + 1 {
            let sep = bytes[digits];
            if (sep == b'.' || sep == b')') && bytes[digits + 1] == b' ' {
                s = s[digits + 2..].trim_start();
            }
        }
    }
    // Table: drop separator rows and convert pipes to spaces.
    if s.contains('|') {
        let cells: Vec<&str> = s.split('|').map(|c| c.trim()).collect();
        if !cells.is_empty()
            && cells
                .iter()
                .all(|c| c.is_empty() || c.chars().all(|ch| ch == '-' || ch == ':'))
        {
            return String::new();
        }
        let joined = cells
            .into_iter()
            .filter(|c| !c.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        return strip_inline(&joined);
    }
    strip_inline(s)
}

/// Strip Markdown to readable plain text (used for previews and search).
pub fn strip_markdown(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for seg in segments(text) {
        let slice = &text[seg.start..seg.end];
        match seg.kind {
            SegKind::Fence => {
                // Keep the code content, without the fence lines.
                let mut lines = slice.lines().peekable();
                if let Some(first) = lines.peek() {
                    if leading_fence(first.trim_start()).is_some() {
                        lines.next();
                    }
                }
                let rest: Vec<&str> = lines.collect();
                let mut content = rest.join("\n");
                let trimmed = content.trim_end();
                if let Some(last_line) = trimmed.lines().last() {
                    if let Some((ch, n)) = leading_fence(last_line.trim_start()) {
                        if is_closing_fence(last_line.trim_start(), ch, n) {
                            let cut = trimmed.len() - last_line.len();
                            content = trimmed[..cut].trim_end().to_string();
                        }
                    }
                }
                if !content.trim().is_empty() {
                    parts.push(content.trim().to_string());
                }
            }
            SegKind::InlineCode => {
                let inner = slice.trim_matches('`');
                parts.push(inner.to_string());
            }
            SegKind::Text => {
                for line in slice.lines() {
                    let plain = strip_block_prefix(line);
                    let plain = plain.trim();
                    if !plain.is_empty() {
                        parts.push(plain.to_string());
                    }
                }
            }
        }
    }
    collapse_ws(&parts.join(" "))
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut last_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }
    out.trim_end().to_string()
}

/// Truncate to at most `max_chars` characters, adding an ellipsis when cut.
pub fn truncate_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Derive a title from the first meaningful line of a Markdown body.
pub fn derive_title(body: &str) -> String {
    for seg in segments(body) {
        if seg.kind != SegKind::Text {
            continue;
        }
        let slice = &body[seg.start..seg.end];
        for line in slice.lines() {
            let plain = strip_block_prefix(line);
            let plain = plain.trim();
            if !plain.is_empty() {
                return truncate_chars(plain, 80);
            }
        }
    }
    String::new()
}

/// Plain-text preview of the body (excluding an optional explicit title line?).
pub fn plain_preview(body: &str, max_chars: usize) -> String {
    let plain = strip_markdown(body);
    truncate_chars(&plain, max_chars)
}

/// Rough word count of the plain text.
pub fn word_count(body: &str) -> usize {
    strip_markdown(body).split_whitespace().count()
}

/// Find `rnotes://media/<hash>.<ext>` references inside the Markdown body.
pub fn media_refs_in_body(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for seg in text_segments(text) {
        let mut rest = seg;
        while let Some(idx) = rest.find("rnotes://media/") {
            let after = &rest[idx + "rnotes://media/".len()..];
            let end = after
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_alphanumeric() || *c == '.' || *c == '_' || *c == '-'))
                .map(|(i, _)| i)
                .unwrap_or(after.len());
            let name = &after[..end];
            if !name.is_empty() && !out.iter().any(|x| x == name) {
                out.push(name.to_string());
            }
            rest = &after[end..];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashtags_arabic_and_latin() {
        let body = "# عنوان\nنص فيه #مهم و #عمل_اليوم و #Rust\n#مهم مرة أخرى و#123 و # ";
        let tags = extract_hashtags(body);
        assert_eq!(
            tags,
            vec![
                "مهم".to_string(),
                "عمل_اليوم".to_string(),
                "rust".to_string()
            ]
        );
    }

    #[test]
    fn hashtags_ignored_in_code() {
        let body =
            "نص #خارج\n```rust\n// #داخل_الكود\nlet x = \"#داخل\";\n```\nو `#داخل_سطري` ثم #بعد";
        let tags = extract_hashtags(body);
        assert_eq!(tags, vec!["خارج".to_string(), "بعد".to_string()]);
    }

    #[test]
    fn links_basic_classification() {
        let body = "زر https://example.com/a و https://site.com/pic.jpg و https://youtu.be/dQw4w9WgXcQ و www.test.org.";
        let links = extract_links(body);
        assert_eq!(links.len(), 4);
        assert_eq!(links[0].kind, LinkKind::Page);
        assert_eq!(links[1].kind, LinkKind::Image);
        assert_eq!(links[2].kind, LinkKind::YouTube);
        assert_eq!(links[2].youtube_id.as_deref(), Some("dQw4w9WgXcQ"));
        assert_eq!(links[3].url, "https://www.test.org");
    }

    #[test]
    fn links_ignored_in_code() {
        let body = "```\nhttps://inside-code.com\n```\n`https://inline.com` https://outside.com";
        let links = extract_links(body);
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].url, "https://outside.com");
    }

    #[test]
    fn note_refs_extracted() {
        let body = "انظر @[خطة العمل](note:abc-123) ثم @[أخرى](note:def-456)";
        assert_eq!(
            extract_note_refs(body),
            vec!["abc-123".to_string(), "def-456".to_string()]
        );
    }

    #[test]
    fn checklist_parse_and_toggle() {
        let body = "# مهام\n- [ ] أولاً\n- [x] ثانياً\nنص\n- [ ] ثالثاً\n```\n- [ ] ليست مهمة\n```";
        let items = checklist_items(body);
        assert_eq!(items.len(), 3);
        assert!(!items[0].checked);
        assert!(items[1].checked);
        assert_eq!(items[2].text, "ثالثاً");
        let toggled = toggle_checklist_item(body, 0).unwrap();
        assert!(checklist_items(&toggled)[0].checked);
        let toggled2 = toggle_checklist_item(&toggled, 1).unwrap();
        assert!(!checklist_items(&toggled2)[1].checked);
        // Code block content untouched
        assert!(toggled2.contains("- [ ] ليست مهمة"));
        assert!(toggle_checklist_item(body, 9).is_none());
        assert!(!checklist_all_done(&toggled2));
    }

    #[test]
    fn checklist_all_done_works() {
        assert!(checklist_all_done("- [x] a\n- [X] b"));
        assert!(!checklist_all_done("- [x] a\n- [ ] b"));
        assert!(!checklist_all_done("لا توجد عناصر"));
    }

    #[test]
    fn title_and_preview() {
        let body =
            "## مرحباً **بالعالم**\n\nهذا *نص* فيه [رابط](https://example.com) و `كود`.\n- [ ] مهمة";
        assert_eq!(derive_title(body), "مرحباً بالعالم");
        let prev = plain_preview(body, 200);
        assert!(prev.contains("مرحباً بالعالم"));
        assert!(prev.contains("هذا نص فيه رابط و كود"));
        assert!(!prev.contains("https://"));
        assert!(prev.contains("مهمة"));
    }

    #[test]
    fn media_refs_found() {
        let body = "![\"صورة\"](rnotes://media/abc123.jpg) و @[فيديو](rnotes://media/def456.mp4)";
        assert_eq!(
            media_refs_in_body(body),
            vec!["abc123.jpg".to_string(), "def456.mp4".to_string()]
        );
    }

    #[test]
    fn inline_code_and_fences_segments_cover_text() {
        let body = "a `b` c\n```\ncode\n```\nd";
        let segs = segments(body);
        assert!(!segs.is_empty());
        assert_eq!(segs.first().unwrap().start, 0);
        assert_eq!(segs.last().unwrap().end, body.len());
        for w in segs.windows(2) {
            assert_eq!(w[0].end, w[1].start);
        }
    }
}
