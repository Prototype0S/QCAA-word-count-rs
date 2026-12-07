//! Caption / by-line / source detection. Prose that merely names a figure
//! is not a caption.

use crate::model::{Block, BlockType, Decision, DecisionRecord, Document, Region, Source};
use regex::Regex;
use std::sync::OnceLock;

fn caption_label_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^\s*(?:figure|fig\.?|table|tbl\.?|chart|graph|diagram|image|photo|map|exhibit|plate)\s*[\dIVXivx]+(?:[.\-–][\d]+)?[a-z]?\b",
        )
        .unwrap()
    })
}

fn source_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^\s*source\s*[:.–—\-]\s*\S").unwrap())
}

fn byline_lead_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^\s*(?:by|words by|written by|illustration by|illustrated by|photo by|images? by)\s+(\S+)",
        )
        .unwrap()
    })
}

fn byline_stop_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(?:19|20)\d{2}\b|^\d|^[a-z]+ing\b").unwrap())
}

const CONTINUATION_VERBS: &[&str] = &[
    "shows",
    "illustrates",
    "indicates",
    "demonstrates",
    "depicts",
    "compares",
    "summarises",
    "summarizes",
    "presents",
    "outlines",
    "explains",
    "details",
    "sets out",
];

fn is_byline(text: &str) -> bool {
    if text.split_whitespace().count() > 8 {
        return false;
    }
    let Some(caps) = byline_lead_re().captures(text) else {
        return false;
    };
    let Some(first) = caps.get(1).map(|m| m.as_str()) else {
        return false;
    };
    if byline_stop_re().is_match(first) {
        return false;
    }
    first
        .chars()
        .next()
        .is_some_and(|c| c.is_uppercase() || "\"'(".contains(c))
}

fn caption_sep_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(?::|[–—])\s*\S").unwrap())
}

/// Returns (is_caption, kind).
pub fn looks_like_caption(block: &Block) -> (bool, &'static str) {
    let text = block.text().trim();
    if text.is_empty() {
        return (false, "");
    }
    if block
        .style_name
        .as_deref()
        .is_some_and(|s| s.to_lowercase().starts_with("caption"))
    {
        return (true, "caption");
    }
    if source_re().is_match(text) {
        return (true, "source");
    }
    if is_byline(text) {
        return (true, "by-line");
    }
    let Some(label) = caption_label_re().find(text) else {
        return (false, "");
    };
    let rest = &text[label.end()..];
    if caption_sep_re().is_match(rest) {
        if text.split_whitespace().count() > 25 {
            return (false, "");
        }
        return (true, "caption");
    }
    let rest_words: Vec<String> = rest
        .to_lowercase()
        .split_whitespace()
        .take(3)
        .map(|w| w.trim_matches(|c| ",.;:".contains(c)).to_string())
        .collect();
    if rest_words
        .iter()
        .any(|w| CONTINUATION_VERBS.contains(&w.as_str()))
    {
        return (false, "");
    }
    let first_word = rest.split_whitespace().next().unwrap_or("");
    if first_word.chars().next().is_some_and(|c| c.is_lowercase())
        && matches!(text.chars().last(), Some('.' | '!' | '?'))
    {
        return (false, "");
    }
    if text.split_whitespace().count() > 25 {
        return (false, "");
    }
    (true, "caption")
}

pub fn detect_captions(document: &mut Document) {
    for block in &mut document.blocks {
        if block.region_record.decision == Decision::Exclude {
            continue;
        }
        if matches!(
            block.region,
            Region::TitlePage | Region::Contents | Region::Abstract | Region::References
        ) {
            continue;
        }
        if matches!(block.block_type, BlockType::Heading | BlockType::TextBox) {
            continue;
        }
        let (is_caption, kind) = looks_like_caption(block);
        if is_caption {
            block.is_visual = true;
            block.region_record = DecisionRecord::new(
                Decision::Undecided,
                format!("R-{}", kind.to_uppercase().replace('-', "_")),
                0.6,
                format!("Possible {kind}: QCAA treats visual elements as excluded"),
                Source::Auto,
            );
        }
    }
}
