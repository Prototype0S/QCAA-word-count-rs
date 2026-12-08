//! APA 7 in-text citation detection. Same patterns as `citations.py`;
//! the one lookahead is rewritten as an explicit lead-word check.

use crate::model::{Citation, Decision, Document, Region, Source, Span};
use crate::text::byte_to_char;
use regex::Regex;
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;

const NARRATIVE_LEAD_BLACKLIST: &[&str] = &[
    "According",
    "As",
    "However",
    "Therefore",
    "Thus",
    "Moreover",
    "Furthermore",
    "Additionally",
    "Although",
    "While",
    "When",
    "Where",
    "Since",
    "Because",
    "Despite",
    "Besides",
    "Also",
    "In",
    "Of",
    "On",
    "At",
    "By",
    "For",
    "From",
    "With",
    "This",
    "These",
    "That",
    "Those",
    "It",
];

const NON_AUTHOR_WORDS: &[&str] = &[
    "figure",
    "fig",
    "figs",
    "table",
    "tbl",
    "tables",
    "section",
    "sect",
    "chapter",
    "ch",
    "part",
    "appendix",
    "app",
    "page",
    "pages",
    "p",
    "pp",
    "vol",
    "volume",
    "vols",
    "issue",
    "no",
    "number",
    "note",
    "notes",
    "see",
    "cf",
    "exhibit",
    "graph",
    "chart",
    "diagram",
    "image",
    "photo",
    "map",
    "plate",
    "equation",
    "eq",
    "eqs",
    "formula",
    "example",
    "ex",
    "source",
    "case",
    "step",
    "phase",
    "in",
    "of",
    "the",
    "a",
    "an",
    "and",
    "or",
    "by",
    "after",
    "before",
    "during",
    "since",
    "until",
    "between",
    "around",
    "about",
    "because",
    "although",
    "while",
    "when",
    "where",
    "here",
    "there",
    "this",
    "that",
    "these",
    "those",
    "however",
    "moreover",
    "furthermore",
    "therefore",
    "thus",
    "according",
    "stated",
    "noted",
    "reported",
    "says",
    "said",
    "argued",
    "argues",
    "noting",
    "stating",
    "arguing",
    "mentioned",
    "mentions",
    "discussed",
    "discusses",
    "refer",
    "note",
    "compare",
    "compared",
    "shown",
    "showing",
    "based",
    "used",
    "using",
    "data",
    "results",
    "result",
    "group",
    "groups",
    "trial",
    "trials",
    "students",
    "student",
    "year",
    "years",
    "week",
    "weeks",
    "day",
    "days",
    "month",
    "months",
    "term",
    "terms",
    "aim",
    "hypothesis",
    "method",
    "methods",
];

const PRODUCT_WORDS: &[&str] = &[
    "excel",
    "word",
    "powerpoint",
    "python",
    "micropython",
    "fusion",
    "autodesk",
    "simflow",
    "paraview",
    "cura",
    "windows",
    "macos",
    "ios",
    "google",
    "microsoft",
    "github",
    "arduino",
    "esp32",
    "matlab",
    "origin",
    "thingiverse",
    "youtube",
    "onedrive",
    "bambu",
    "opencv",
    "canva",
    "chatgpt",
    "claude",
    "gemini",
];

fn patterns() -> &'static Vec<(&'static str, Regex)> {
    static PATTERNS: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        vec![
            ("with page numbers", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s*,\s*[A-Z][A-Za-z'’\-]+)*(?:\s*,?\s*(?:&|and)\s+[A-Z][A-Za-z'’\-]+)?(?:\s+et\s+al\.?)?\s*,\s*(?:19|20)\d{2}[a-z]?\s*,\s*pp?\.?\s*(?:\d+|[ivxlc]+)(?:\s*[-–]\s*(?:\d+|[ivxlc]+))?\s*\)"
            ).unwrap()),
            ("same-author-multi-year", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+\s*,\s*(?:19|20)\d{2}[a-z]?(?:\s*,\s*(?:19|20)\d{2}[a-z]?)+\s*\)"
            ).unwrap()),
            ("multi-citation", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s+(?:&|and)\s+[A-Z][A-Za-z'’\-]+)?(?:\s+et\s+al\.?)?\s*,\s*(?:19|20)\d{2}[a-z]?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?(?:\s*;\s*[A-Z][A-Za-z'’\-]+(?:\s+(?:&|and)\s+[A-Z][A-Za-z'’\-]+)?(?:\s+et\s+al\.?)?\s*,\s*(?:19|20)\d{2}[a-z]?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?)+\s*\)"
            ).unwrap()),
            ("secondary-source", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s*,?\s*(?:&|and)\s+[A-Z][A-Za-z'’\-]+)?\s*,\s*(?:19|20)\d{2}[a-z]?\s*,?\s+as\s+cited\s+in\s+[A-Z][A-Za-z'’\-]+(?:\s*,?\s*(?:&|and)\s+[A-Z][A-Za-z'’\-]+)?\s*,\s*(?:19|20)\d{2}[a-z]?\s*\)"
            ).unwrap()),
            ("multi-author", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s*(?:,|&|and)\s*[A-Z][A-Za-z'’\-]+)+(?:\s*,?\s*&?\s*[A-Z][A-Za-z'’\-]+)?\s*,\s*(?:19|20)\d{2}[a-z]?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\s*\)"
            ).unwrap()),
            ("et-al", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+\s+et\s+al\.?\s*,\s*(?:19|20)\d{2}[a-z]?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\s*\)"
            ).unwrap()),
            ("no-date", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s+(?:&|and)\s+[A-Z][A-Za-z'’\-]+)?(?:\s+et\s+al\.?)?\s*,\s*n\.?\s*d\.?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\s*\)"
            ).unwrap()),
            ("no-date-multiword", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s+[A-Za-z][A-Za-z'’\-]+){1,8}\s*\.?\s*,\s*n\.?\s*d\.?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\s*\)"
            ).unwrap()),
            ("simple", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+\s*,\s*(?:19|20)\d{2}[a-z]?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\s*\)"
            ).unwrap()),
            ("simple-loose", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s+[A-Z][A-Za-z'’\-]+){0,5}\s*\.?\s*,\s*(?:19|20)\d{2}[a-z]?\s*\)"
            ).unwrap()),
            ("corporate-loose", Regex::new(
                r"\(\s*[A-Z][^()]{0,120}?,\s*(?:19|20)\d{2}[a-z]?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\s*\)"
            ).unwrap()),
            ("corporate", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s+[A-Z][A-Za-z'’\-]+){1,6}\s*,\s*(?:19|20)\d{2}[a-z]?\s*\)"
            ).unwrap()),
            ("narrative-multiword", Regex::new(
                r"\b[A-Z][A-Za-z'’\-]+(?:\s+(?:[A-Z][A-Za-z'’\-]+|[A-Z]\.|of|the|to|in|on|at|for|and|by|with|from|a|an)){1,12}\s+\((?:n\.?\s*d\.?|(?:19|20)\d{2}[a-z]?)(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\)"
            ).unwrap()),
            ("narrative", Regex::new(
                r"\b[A-Z][A-Za-z'’\-]+(?:\s+(?:and|&)\s+[A-Z][A-Za-z'’\-]+|\s+et\s+al\.?)?\s+\((?:19|20)\d{2}[a-z]?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\)"
            ).unwrap()),
            ("narrative-no-date", Regex::new(
                r"\b[A-Z][A-Za-z'’\-]+(?:\s+(?:and|&)\s+[A-Z][A-Za-z'’\-]+|\s+et\s+al\.?)?\s+\(n\.?\s*d\.?(?:\s*,\s*pp?\.?\s*\d+(?:\s*[-–]\s*\d+)?)?\)"
            ).unwrap()),
            ("locator", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+(?:\s*,\s*[A-Z][A-Za-z'’\-]+)*(?:\s*,?\s*(?:&|and)\s+[A-Z][A-Za-z'’\-]+)?(?:\s+et\s+al\.?)?\s*,?\s*(?:19|20)\d{2}[a-z]?\s*,?\s*(?:pp?|paras?|figs?|secs?|ch|chap)\.?\s*(?:\d+|[ivxlc]+)(?:\s*[-–]\s*(?:\d+|[ivxlc]+))?\s*\)"
            ).unwrap()),
            ("et-al-loose", Regex::new(
                r"\(\s*[A-Z][A-Za-z'’\-]+\s+et\s+al\.?\s*,?\s*(?:19|20)\d{2}[a-z]?(?:\s*,?\s*(?:pp?|paras?|figs?|secs?|ch|chap)\.?\s*\d+)?\s*\)"
            ).unwrap()),
            ("name-particle", Regex::new(
                r"\(\s*(?:(?:van|von|de|der|den|da|di|del|du|la|le)\s+){1,3}[A-Z][A-Za-z'’\-]+(?:\s*,\s*(?:19|20)\d{2}[a-z]?)?\s*\)"
            ).unwrap()),
        ]
    })
}

fn first_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[\(\s]*([A-Za-z'’\-]+)").unwrap())
}

fn rest_word_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^([A-Za-z'’\-]+)").unwrap())
}

fn loose_candidate_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\(\s*[A-Z][A-Za-z'’\-]+[^()]{0,60}?(?:19|20)\d{2}[^()]{0,30}?\)").unwrap()
    })
}

fn author_is_plausible(matched: &str) -> bool {
    let Some(caps) = first_word_re().captures(matched) else {
        return true;
    };
    let first = caps.get(1).unwrap().as_str().to_lowercase();
    if PRODUCT_WORDS.contains(&first.as_str()) {
        return false;
    }
    if !NON_AUTHOR_WORDS.contains(&first.as_str()) {
        return true;
    }
    let m1 = caps.get(1).unwrap();
    let rest = matched[m1.end()..]
        .trim_start_matches(|c: char| c.is_whitespace())
        .trim_start_matches(|c: char| ".,;:-–—".contains(c))
        .trim_start();
    let Some(m2) = rest_word_re().captures(rest) else {
        return false;
    };
    let second = m2.get(1).unwrap().as_str();
    if NON_AUTHOR_WORDS.contains(&second.to_lowercase().as_str()) {
        return false;
    }
    second.starts_with(|c: char| c.is_uppercase())
}

pub fn find_apa_citations(text: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut claimed: Vec<(usize, usize)> = Vec::new();
    for (name, pattern) in patterns() {
        let mut search_start = 0usize;
        while search_start < text.len() {
            let Some(m) = pattern.find_at(text, search_start) else {
                break;
            };
            let (start, end) = (m.start(), m.end());
            let matched = m.as_str();
            let lead_blacklisted = *name == "narrative-multiword" && {
                let lead = matched
                    .trim_start_matches(|c: char| !c.is_alphabetic())
                    .split_whitespace()
                    .next()
                    .unwrap_or("");
                NARRATIVE_LEAD_BLACKLIST.contains(&lead)
            };
            if lead_blacklisted {
                // Python uses a negative lookahead, so the engine retries
                // one character later. Do the same instead of skipping the
                // whole match.
                let step = text[start..]
                    .chars()
                    .next()
                    .map(char::len_utf8)
                    .unwrap_or(1);
                search_start = start + step;
                continue;
            }
            if claimed.iter().any(|&(s, e)| s < end && start < e) {
                search_start = end;
                continue;
            }
            if !author_is_plausible(matched) {
                search_start = end;
                continue;
            }
            claimed.push((start, end));
            found.push((matched.to_string(), (*name).to_string()));
            search_start = end;
        }
    }
    found
}

fn citable_blocks(document: &Document) -> Vec<&crate::model::Block> {
    let mut out = Vec::new();
    for block in &document.blocks {
        if block.region_record.decision == Decision::Exclude {
            continue;
        }
        if matches!(
            block.region,
            Region::TitlePage | Region::Contents | Region::Abstract | Region::References
        ) {
            continue;
        }
        out.push(block);
    }
    for table in &document.tables {
        for cell in table.iter_cells() {
            if cell.spans.is_empty() {
                continue;
            }
            out.push(cell);
        }
    }
    out
}

pub fn collect_citations(document: &Document) -> Vec<Citation> {
    let mut by_text: BTreeMap<String, Citation> = BTreeMap::new();
    for block in citable_blocks(document) {
        for (matched, pattern_name) in find_apa_citations(block.text()) {
            by_text
                .entry(matched.clone())
                .and_modify(|c| c.occurrences += 1)
                .or_insert(Citation {
                    text: matched,
                    occurrences: 1,
                    source: Source::Auto,
                    pattern_name: Some(pattern_name),
                });
        }
    }
    by_text.into_values().collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct CitationRange {
    pub start: u32,
    pub end: u32,
    pub text: String,
    pub source: Source,
}

fn case_insensitive_regex(text: &str) -> Regex {
    Regex::new(&format!("(?i){}", regex::escape(text))).unwrap()
}

/// block index -> citation character ranges. Computed once per apply.
pub fn citation_ranges(document: &Document) -> BTreeMap<u32, Vec<CitationRange>> {
    let mut out: BTreeMap<u32, Vec<CitationRange>> = BTreeMap::new();
    if document.citations.is_empty() {
        return out;
    }
    let regexes: Vec<(Regex, &str, Source)> = document
        .citations
        .iter()
        .filter(|c| !c.text.is_empty())
        .map(|c| (case_insensitive_regex(&c.text), c.text.as_str(), c.source))
        .collect();
    for block in citable_blocks(document) {
        for (re, text, source) in &regexes {
            for m in re.find_iter(block.text()) {
                out.entry(block.block_index)
                    .or_default()
                    .push(CitationRange {
                        start: byte_to_char(block.text(), m.start()),
                        end: byte_to_char(block.text(), m.end()),
                        text: (*text).to_string(),
                        source: *source,
                    });
            }
        }
    }
    out
}

fn trailing_punct(ch: char) -> bool {
    ".,;:!?)]}'\"\u{2019}\u{201d}".contains(ch)
}

/// The citation containing `span`, if any. Pass 2 handles spans that
/// straddle two adjacent citations.
pub fn span_citation<'a>(ranges: &'a [CitationRange], span: &Span) -> Option<&'a CitationRange> {
    if ranges.is_empty() {
        return None;
    }
    // `span.text` is exactly `block_text[char_start..char_end]` because
    // `make_spans` slices the raw block text. Reading it here avoids
    // collecting the whole block into a `Vec<char>` once per span.
    let start = span.char_start as usize;
    let trimmed = span.text.trim_end_matches(trailing_punct);
    let end = start + trimmed.chars().count();
    if end <= start {
        return None;
    }
    for range in ranges {
        if start >= range.start as usize && end <= range.end as usize {
            return Some(range);
        }
    }
    let mut saw_alnum = false;
    let mut first_range: Option<&CitationRange> = None;
    for (offset, ch) in trimmed.chars().enumerate() {
        if !ch.is_alphanumeric() {
            continue;
        }
        saw_alnum = true;
        let i = start + offset;
        let containing = ranges
            .iter()
            .find(|r| (r.start as usize) <= i && i < (r.end as usize))?;
        first_range.get_or_insert(containing);
    }
    first_range.filter(|_| saw_alnum)
}

pub fn find_missed_candidates(document: &Document) -> Vec<String> {
    let already: HashSet<String> = document
        .citations
        .iter()
        .map(|c| c.text.to_lowercase())
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for block in citable_blocks(document) {
        for m in loose_candidate_re().find_iter(block.text()) {
            let matched = m.as_str();
            let key = matched.to_lowercase().trim().to_string();
            if already.contains(&key) || !seen.insert(key) {
                continue;
            }
            if !author_is_plausible(matched) {
                continue;
            }
            out.push(matched.to_string());
        }
    }
    out
}

pub fn count_occurrences_in_body(document: &Document, needle: &str) -> u32 {
    if needle.is_empty() {
        return 0;
    }
    let re = case_insensitive_regex(needle);
    citable_blocks(document)
        .iter()
        .map(|b| re.find_iter(b.text()).count() as u32)
        .sum()
}
