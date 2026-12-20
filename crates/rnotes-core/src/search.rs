//! Full-text search, filters and sorting for notes.

use serde::{Deserialize, Serialize};

use crate::markup;
use crate::model::Note;
use crate::settings::SortMode;

/// Which group of notes to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NoteScope {
    /// Neither trashed nor archived.
    #[default]
    Active,
    /// Archived and not trashed.
    Archived,
    /// In the trash.
    Trash,
    /// Everything.
    All,
}

/// Structured filters applied on top of the text query.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteFilter {
    pub scope: NoteScope,
    /// Normalized label name.
    pub label: Option<String>,
    /// Color key (e.g. `red`).
    pub color: Option<String>,
    pub has_image: bool,
    pub has_video: bool,
    pub has_media: bool,
    pub has_alarm: bool,
    pub has_checklist: bool,
    pub has_link: bool,
    pub pinned_only: bool,
    /// Only notes that reference `note_id` through a mention link.
    pub mentions_note: Option<String>,
}

/// Normalize text for search: lower-case, strip Arabic diacritics/tatweel and
/// unify common letter variants, replace punctuation with spaces.
pub fn normalize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' | '\u{06D6}'..='\u{06ED}' => continue,
            'أ' | 'إ' | 'آ' | 'ٱ' => out.push('ا'),
            'ى' => out.push('ي'),
            'ة' => out.push('ه'),
            'ؤ' => out.push('و'),
            'ئ' => out.push('ي'),
            'ء' => continue,
            _ => {
                if ch.is_alphanumeric() {
                    for lc in ch.to_lowercase() {
                        out.push(lc);
                    }
                } else {
                    out.push(' ');
                }
            }
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Split a user query into normalized tokens.
pub fn tokenize(query: &str) -> Vec<String> {
    normalize(query)
        .split_whitespace()
        .map(|s| s.to_string())
        .collect()
}

/// Check whether a note passes the structured filter (ignoring text query).
pub fn note_matches_filter(note: &Note, filter: &NoteFilter) -> bool {
    let trashed = note.is_trashed();
    let scope_ok = match filter.scope {
        NoteScope::Active => !trashed && !note.archived,
        NoteScope::Archived => !trashed && note.archived,
        NoteScope::Trash => trashed,
        NoteScope::All => true,
    };
    if !scope_ok {
        return false;
    }
    if let Some(label) = &filter.label {
        let want = normalize(label);
        if !note.labels.iter().any(|l| normalize(l) == want) {
            return false;
        }
    }
    if let Some(color) = &filter.color {
        if note.color != *color {
            return false;
        }
    }
    let has_image = note
        .attachments
        .iter()
        .any(|a| a.kind == crate::model::MediaKind::Image);
    let has_video = note
        .attachments
        .iter()
        .any(|a| a.kind == crate::model::MediaKind::Video);
    if filter.has_image && !has_image {
        return false;
    }
    if filter.has_video && !has_video {
        return false;
    }
    if filter.has_media && !(has_image || has_video) {
        return false;
    }
    if filter.has_alarm && !note.has_active_alarm() {
        return false;
    }
    if filter.has_checklist && !markup::has_checklist(&note.body) {
        return false;
    }
    if filter.has_link && markup::extract_links(&note.body).is_empty() {
        return false;
    }
    if filter.pinned_only && !note.pinned {
        return false;
    }
    if let Some(target) = &filter.mentions_note {
        if !markup::extract_note_refs(&note.body)
            .iter()
            .any(|r| r == target)
        {
            return false;
        }
    }
    true
}

fn field_score(field: &str, token: &str, weight: i64) -> Option<i64> {
    if field.is_empty() {
        return None;
    }
    if field == token {
        return Some(weight + 6);
    }
    let mut score: Option<i64> = None;
    if field.starts_with(token) {
        score = Some(weight + 4);
    } else if field.split_whitespace().any(|w| w.starts_with(token)) {
        score = Some(weight + 2);
    } else if field.contains(token) {
        score = Some(weight);
    }
    score
}

/// Score a note against the normalized query tokens (AND semantics).
/// Returns `None` when any token is missing.
pub fn score_note(note: &Note, tokens: &[String]) -> Option<i64> {
    if tokens.is_empty() {
        return Some(0);
    }
    let title = normalize(&note.display_title());
    let body = normalize(&markup::strip_markdown(&note.body));
    let labels: Vec<String> = note.labels.iter().map(|l| normalize(l)).collect();
    let media: Vec<String> = note
        .attachments
        .iter()
        .map(|a| normalize(&a.name))
        .collect();
    let alarm_labels: Vec<String> = note.alarms.iter().map(|a| normalize(&a.label)).collect();

    let mut total = 0i64;
    for token in tokens {
        let mut best: Option<i64> = None;
        let mut bump = |s: Option<i64>| {
            if let Some(v) = s {
                best = Some(best.map_or(v, |b: i64| b.max(v)));
            }
        };
        bump(field_score(&title, token, 12));
        bump(field_score(&body, token, 5));
        for l in &labels {
            bump(field_score(l, token, 10));
        }
        for m in &media {
            bump(field_score(m, token, 3));
        }
        for a in &alarm_labels {
            bump(field_score(a, token, 4));
        }
        // Hashtags typed as "#tag" become token "tag" after normalization.
        total += best?;
    }
    Some(total)
}

/// Compare two notes by the given sort mode (without pins/search score).
pub fn cmp_notes(a: &Note, b: &Note, sort: SortMode) -> std::cmp::Ordering {
    match sort {
        SortMode::UpdatedDesc => b.updated_at.cmp(&a.updated_at),
        SortMode::UpdatedAsc => a.updated_at.cmp(&b.updated_at),
        SortMode::CreatedDesc => b.created_at.cmp(&a.created_at),
        SortMode::CreatedAsc => a.created_at.cmp(&b.created_at),
        SortMode::TitleAsc => a
            .display_title()
            .to_lowercase()
            .cmp(&b.display_title().to_lowercase()),
    }
}

/// Search and sort notes. Pinned notes come first (except in trash scope),
/// then by text relevance when a query is present, then by the chosen sort.
pub fn search_notes<'a>(
    notes: &'a [Note],
    query: &str,
    filter: &NoteFilter,
    sort: SortMode,
) -> Vec<&'a Note> {
    let tokens = tokenize(query);
    let mut hits: Vec<(i64, &'a Note)> = Vec::new();
    for note in notes {
        if !note_matches_filter(note, filter) {
            continue;
        }
        if let Some(score) = score_note(note, &tokens) {
            hits.push((score, note));
        }
    }
    let pin_first = filter.scope != NoteScope::Trash;
    hits.sort_by(|a, b| {
        use std::cmp::Ordering;
        if pin_first && a.1.pinned != b.1.pinned {
            return if a.1.pinned {
                Ordering::Less
            } else {
                Ordering::Greater
            };
        }
        if !tokens.is_empty() && a.0 != b.0 {
            return b.0.cmp(&a.0);
        }
        cmp_notes(a.1, b.1, sort).then_with(|| a.1.id.cmp(&b.1.id))
    });
    hits.into_iter().map(|(_, n)| n).collect()
}

/// Counts per scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScopeCounts {
    pub active: usize,
    pub archived: usize,
    pub trash: usize,
    pub pinned: usize,
    pub with_alarms: usize,
}

/// Compute scope counts for a list of notes.
pub fn scope_counts(notes: &[Note]) -> ScopeCounts {
    let mut c = ScopeCounts::default();
    for n in notes {
        if n.is_trashed() {
            c.trash += 1;
        } else if n.archived {
            c.archived += 1;
        } else {
            c.active += 1;
            if n.pinned {
                c.pinned += 1;
            }
        }
        if !n.is_trashed() && n.has_active_alarm() {
            c.with_alarms += 1;
        }
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Alarm, MediaKind, MediaRef, Note};

    fn note(title: &str, body: &str) -> Note {
        let mut n = Note::new(1000, 0.0);
        n.id = format!("id-{title}");
        n.title = title.to_string();
        n.body = body.to_string();
        n
    }

    #[test]
    fn arabic_normalization() {
        assert_eq!(normalize("الإِسْلامِيَّة"), "الاسلاميه");
        assert_eq!(normalize("مُذَكَّرَةٌ  دراسية"), "مذكره دراسيه");
        assert_eq!(normalize("إبراهيم / أحمد"), "ابراهيم احمد");
        assert_eq!(normalize("Hello, WORLD!"), "hello world");
    }

    #[test]
    fn search_arabic_with_diacritics() {
        let notes = vec![
            note("خطة العمل", "مُهِمَّةٌ جديدة عن #الدراسة"),
            note("تسوق", "حليب وخبز"),
        ];
        let f = NoteFilter::default();
        let res = search_notes(&notes, "مهمة", &f, SortMode::UpdatedDesc);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].title, "خطة العمل");

        let res2 = search_notes(&notes, "دراسة", &f, SortMode::UpdatedDesc);
        assert_eq!(res2.len(), 1);

        let res3 = search_notes(&notes, "حليب", &f, SortMode::UpdatedDesc);
        assert_eq!(res3.len(), 1);
        assert_eq!(res3[0].title, "تسوق");

        assert!(search_notes(&notes, "غير موجود", &f, SortMode::UpdatedDesc).is_empty());
    }

    #[test]
    fn multi_token_and_semantics() {
        let notes = vec![note("خطة العمل", "مهمة جديدة"), note("خطة السفر", "مهمة")];
        let f = NoteFilter::default();
        let res = search_notes(&notes, "خطة جديدة", &f, SortMode::UpdatedDesc);
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].title, "خطة العمل");
    }

    #[test]
    fn filters_scope_and_flags() {
        let mut a = note("نشطة", "نص");
        a.pinned = true;
        let mut b = note("مؤرشفة", "نص");
        b.archived = true;
        let mut c = note("محذوفة", "نص");
        c.trashed_at = Some(500);
        let mut d = note("بصورة", "نص");
        d.attachments.push(MediaRef {
            hash: "h".into(),
            ext: "jpg".into(),
            kind: MediaKind::Image,
            name: "صورة.jpg".into(),
            size: 1,
            width: None,
            height: None,
            duration_ms: None,
            added_at: 0,
        });
        d.alarms.push(Alarm::once(&d.id, 9999));
        let mut e = note("بقائمة", "- [ ] مهمة");
        e.body = "- [ ] مهمة".into();
        let notes = vec![a, b, c, d, e];

        let active = search_notes(&notes, "", &NoteFilter::default(), SortMode::UpdatedDesc);
        assert_eq!(active.len(), 3);
        // pinned first
        assert_eq!(active[0].title, "نشطة");

        let f = NoteFilter {
            scope: NoteScope::Archived,
            ..Default::default()
        };
        assert_eq!(search_notes(&notes, "", &f, SortMode::UpdatedDesc).len(), 1);

        let f = NoteFilter {
            scope: NoteScope::Trash,
            ..Default::default()
        };
        assert_eq!(search_notes(&notes, "", &f, SortMode::UpdatedDesc).len(), 1);

        let f = NoteFilter {
            has_image: true,
            ..Default::default()
        };
        let r = search_notes(&notes, "", &f, SortMode::UpdatedDesc);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].title, "بصورة");

        let f = NoteFilter {
            has_alarm: true,
            ..Default::default()
        };
        assert_eq!(search_notes(&notes, "", &f, SortMode::UpdatedDesc).len(), 1);

        let f = NoteFilter {
            has_checklist: true,
            ..Default::default()
        };
        assert_eq!(search_notes(&notes, "", &f, SortMode::UpdatedDesc).len(), 1);
    }

    #[test]
    fn mentions_filter() {
        let mut target = Note::new(1, 0.0);
        target.id = "target-id".into();
        let mut src = note("مصدر", "انظر @[الهدف](note:target-id)");
        src.title = "مصدر".into();
        let notes = vec![target, src];
        let f = NoteFilter {
            mentions_note: Some("target-id".into()),
            ..Default::default()
        };
        let r = search_notes(&notes, "", &f, SortMode::UpdatedDesc);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].title, "مصدر");
    }

    #[test]
    fn scope_counts_sum() {
        let mut a = note("a", "");
        a.pinned = true;
        a.alarms.push(Alarm::once("a", 5));
        let mut b = note("b", "");
        b.archived = true;
        let mut c = note("c", "");
        c.trashed_at = Some(1);
        let counts = scope_counts(&[a, b, c]);
        assert_eq!(counts.active, 1);
        assert_eq!(counts.archived, 1);
        assert_eq!(counts.trash, 1);
        assert_eq!(counts.pinned, 1);
        assert_eq!(counts.with_alarms, 1);
    }
}
