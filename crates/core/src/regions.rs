//! Structure detection. Transliterated from `regions.py`; do not
//! "simplify" the title-page window without a parity fixture.

use crate::model::{Block, Decision, DecisionRecord, Document, Region, Source};
use crate::stated::looks_like_stated_line;
use regex::Regex;
use std::sync::OnceLock;

const SECTION_TRIGGERS: &[(&str, Region)] = &[
    ("contents", Region::Contents),
    ("table of contents", Region::Contents),
    ("list of figures", Region::Contents),
    ("list of tables", Region::Contents),
    ("abstract", Region::Abstract),
    ("bibliography", Region::References),
    ("reference list", Region::References),
    ("references", Region::References),
    ("list of references", Region::References),
    ("works cited", Region::References),
    ("appendix", Region::Appendix),
    ("appendices", Region::Appendix),
    ("annex", Region::Appendix),
    ("annexure", Region::Appendix),
    ("attachment", Region::Appendix),
];

const BODY_START_HEADINGS: &[&str] = &[
    "introduction",
    "aim",
    "aims",
    "hypothesis",
    "rationale",
    "background",
    "method",
    "methods",
    "methodology",
    "procedure",
    "materials",
    "results",
    "analysis",
    "analysis of data",
    "discussion",
    "evaluation",
    "conclusion",
    "conclusions",
    "summary",
    "recommendations",
    "literature review",
    "investigation",
    "design",
    "testing",
];

fn appendix_heading_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)^(?:appendix|appendices|annex|annexes|annexure|annexures|attachment|attachments)\b",
        )
        .unwrap()
    })
}

fn heading_number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*(?:\d+(?:\.\d+)*|[IVXLC]+|[ivxlc]+)[.)]?\s+").unwrap())
}

fn parenthetical_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\s*\([^)]*\)").unwrap())
}

fn apa_author_start_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"^\s*[A-Z][A-Za-z'’\-]+(?:\s*,\s*[A-Z]\.?)+\s*\(\s*(?:19|20)\d{2}[a-z]?\s*\)")
            .unwrap()
    })
}

fn reference_author_year_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"^\s*[A-Z][A-Za-z'’\-]+(?:\s*,\s*[A-Z]\.?)?(?:\s*,?\s*(?:&|and)\s+[A-Z][A-Za-z'’\-]+(?:\s*,\s*[A-Z]\.?)?)?(?:\s+(?:[A-Z][A-Za-z'’\-]+|of|the|and|for|in|on|at|to|de|van|von)){0,6}\s*\(\s*(?:19|20)\d{2}[a-z]?\s*\)\s*\.",
        )
        .unwrap()
    })
}

fn url_like_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:https?://|www\.|<https?://|doi\.org/|doi:\s*10\.)|\.(?:org|com|edu|gov|net|ac\.uk|edu\.au)\b")
            .unwrap()
    })
}

fn url_start_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)https?://|www\.").unwrap())
}

fn reference_hint_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)\b(?:Retrieved|Accessed|Available\s+(?:at|from)|Published|Press|Journal|Vol\.?|Vols?\.?|Ed\.?|Eds?\.?|Trans\.?|doi|ISBN|ISSN|Reprinted|Revised)\b|https?://|www\.|doi\.org/",
        )
        .unwrap()
    })
}

fn strong_reference_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)retrieved|accessed|available\s+(?:at|from)|doi|isbn|issn|reprinted|revised",
        )
        .unwrap()
    })
}

fn prose_opener_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(?:I|We|My|Our|It|This|That|They)\b").unwrap())
}

pub fn normalize_heading(text: &str) -> String {
    let no_paren = parenthetical_re().replace_all(text, "");
    let lower = no_paren.trim().to_lowercase();
    let no_number = heading_number_re().replace(&lower, "");
    let trimmed = no_number.trim_end_matches(&[':', '.', '-', '–', '—', ' '][..]);
    trimmed.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn region_for_heading(text: &str) -> Option<Region> {
    let key = normalize_heading(text);
    if key.is_empty() {
        return None;
    }
    if let Some((_, region)) = SECTION_TRIGGERS.iter().find(|(k, _)| *k == key) {
        return Some(*region);
    }
    if appendix_heading_re().is_match(&key) {
        return Some(Region::Appendix);
    }
    None
}

fn is_cover_line(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if looks_like_stated_line(t) {
        return true;
    }
    t.split_whitespace().count() <= 12 && !matches!(t.chars().last(), Some('.' | '!' | '?' | ':'))
}

fn sentence_end_count(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .filter(|(i, c)| {
            matches!(c, '.' | '!' | '?') && (*i + 1 == chars.len() || chars[i + 1].is_whitespace())
        })
        .count()
}

fn ref_sentence_count(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut count = 0;
    for (i, c) in chars.iter().enumerate() {
        if !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let rest = &chars[i + 1..];
        let mut j = 0;
        while j < rest.len() && rest[j].is_whitespace() {
            j += 1;
        }
        if j == rest.len() || (j > 0 && rest[j].is_uppercase()) {
            count += 1;
        }
    }
    count
}

pub fn looks_like_body_prose(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || looks_like_stated_line(t) {
        return false;
    }
    let sentences = sentence_end_count(t);
    let words = t.split_whitespace().count();
    sentences >= 2 || (sentences >= 1 && words >= 15)
}

fn next_content_block(blocks: &[Block], idx: usize) -> Option<usize> {
    ((idx + 1)..blocks.len()).find(|&j| !blocks[j].text().trim().is_empty())
}

pub fn detect_regions(document: &mut Document) {
    let n = document.blocks.len();
    if n == 0 {
        return;
    }
    let prose_flags: Vec<bool> = document
        .blocks
        .iter()
        .map(|b| looks_like_body_prose(b.text()))
        .collect();
    let first_content = document
        .blocks
        .iter()
        .position(|b| !b.text().trim().is_empty());
    let has_body_heading = first_content.is_some_and(|first| {
        document.blocks.iter().enumerate().any(|(i, b)| {
            i != first
                && b.block_type == crate::model::BlockType::Heading
                && (region_for_heading(b.text()).is_some()
                    || BODY_START_HEADINGS.contains(&normalize_heading(b.text()).as_str()))
        })
    });

    let mut current_region = Region::Body;
    let mut current_level: Option<u32> = None;
    let mut in_title_page = true;

    for idx in 0..n {
        let (text, block_type, style_name) = {
            let b = &document.blocks[idx];
            (
                b.text().trim().to_string(),
                b.block_type,
                b.style_name.clone(),
            )
        };

        if in_title_page {
            if looks_like_stated_line(&text) {
                document.blocks[idx].region = Region::TitlePage;
                continue;
            }
            if block_type == crate::model::BlockType::Heading {
                let key = normalize_heading(&text);
                let starts_body = region_for_heading(&text).is_some()
                    || BODY_START_HEADINGS.contains(&key.as_str());
                let next_block = next_content_block(&document.blocks, idx);
                if !starts_body
                    && first_content == Some(idx)
                    && has_body_heading
                    && next_block.is_some_and(|j| is_cover_line(document.blocks[j].text()))
                {
                    document.blocks[idx].region = Region::TitlePage;
                    continue;
                }
                in_title_page = false;
            } else if prose_flags[idx] {
                in_title_page = false;
                document.blocks[idx].region = Region::Body;
                current_region = Region::Body;
                continue;
            } else {
                if looks_like_stated_line(&text) {
                    document.blocks[idx].region = Region::TitlePage;
                    continue;
                }
                let words = text.split_whitespace().count();
                let ends_sentence = matches!(text.chars().last(), Some('.' | '!' | '?' | ':'));
                if words <= 12 && !ends_sentence {
                    document.blocks[idx].region = Region::TitlePage;
                    continue;
                }
                let next_is_prose = idx + 1 < n
                    && document.blocks[idx + 1].block_type != crate::model::BlockType::Heading
                    && prose_flags[idx + 1];
                if next_is_prose && text.chars().any(|c| c.is_alphabetic()) {
                    in_title_page = false;
                    document.blocks[idx].region = Region::Body;
                    current_region = Region::Body;
                    continue;
                }
                document.blocks[idx].region = Region::TitlePage;
                continue;
            }
        }

        if block_type == crate::model::BlockType::Heading {
            let level = crate::ingest::heading_level_from_style(style_name.as_deref()).unwrap_or(1);
            if let Some(heading_region) = region_for_heading(&text) {
                if current_region == Region::Appendix && current_level.is_some_and(|l| level > l) {
                    document.blocks[idx].region = Region::Appendix;
                } else {
                    current_region = heading_region;
                    current_level = Some(level);
                    document.blocks[idx].region = current_region;
                }
            } else {
                if current_region != Region::Body
                    && current_region != Region::TitlePage
                    && current_level.is_some_and(|l| level <= l)
                {
                    current_region = Region::Body;
                    current_level = None;
                }
                document.blocks[idx].region = current_region;
            }
        } else {
            let short = text.split_whitespace().count() <= 5;
            let key = normalize_heading(&text);
            if short {
                if let Some(region) = region_for_heading(&text) {
                    current_region = region;
                    current_level = Some(1);
                    document.blocks[idx].region = current_region;
                    continue;
                }
            }
            if short
                && BODY_START_HEADINGS.contains(&key.as_str())
                && current_region != Region::Body
                && current_region != Region::TitlePage
            {
                current_region = Region::Body;
                current_level = None;
            }
            document.blocks[idx].region = current_region;
        }
    }

    rescue_untitled_document(document);
    detect_trailing_references(document);
}

fn rescue_untitled_document(document: &mut Document) {
    let nonempty: Vec<usize> = document
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.text().trim().is_empty())
        .map(|(i, _)| i)
        .collect();
    if nonempty.is_empty() {
        return;
    }
    if nonempty
        .iter()
        .any(|&i| document.blocks[i].region != Region::TitlePage)
    {
        return;
    }
    if nonempty
        .iter()
        .any(|&i| looks_like_stated_line(document.blocks[i].text()))
    {
        return;
    }
    document.title_page_promoted = true;
    for i in nonempty {
        document.blocks[i].region = Region::Body;
    }
}

pub fn assign_table_regions(document: &mut Document) {
    let mut items: Vec<(u32, u8, usize, bool)> = Vec::new(); // index, order, i, is_table
    for (i, b) in document.blocks.iter().enumerate() {
        items.push((b.block_index, 1, i, false));
    }
    for (i, t) in document.tables.iter().enumerate() {
        items.push((t.block_index, 0, i, true));
    }
    items.sort_by_key(|x| (x.0, x.1));

    let mut current = Region::Body;
    if let Some((_, _, i, true)) = items.first().copied() {
        if document.tables[i]
            .iter_cells()
            .any(|c| looks_like_stated_line(c.text()))
        {
            current = Region::TitlePage;
        }
    }
    for (_, _, i, is_table) in items {
        if is_table {
            document.tables[i].region = current;
        } else {
            current = document.blocks[i].region;
        }
    }
}

pub fn looks_like_reference(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    if url_like_re().is_match(text) {
        let url_starts = url_start_re().find_iter(text).count();
        let sentences = ref_sentence_count(text);
        return url_starts >= 2 || sentences <= 3;
    }
    if apa_author_start_re().is_match(text) || reference_author_year_re().is_match(text) {
        return true;
    }
    let has_year = Regex::new(r"\(\s*(?:19|20)\d{2}[a-z]?\s*\)")
        .unwrap()
        .is_match(text);
    let has_hint = reference_hint_re().is_match(text);
    if has_year && has_hint {
        return ref_sentence_count(text) <= 4;
    }
    false
}

fn is_strong_reference(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    if apa_author_start_re().is_match(text) || reference_author_year_re().is_match(text) {
        return true;
    }
    if strong_reference_re().is_match(text) {
        return true;
    }
    if !url_like_re().is_match(text) {
        return false;
    }
    if text.split_whitespace().count() > 8 {
        return false;
    }
    !prose_opener_re().is_match(text)
}

fn detect_trailing_references(document: &mut Document) {
    let body: Vec<usize> = document
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.region == Region::Body)
        .map(|(i, _)| i)
        .collect();
    if body.is_empty() {
        return;
    }
    let mut marked: Vec<usize> = Vec::new();
    for &i in body.iter().rev() {
        let text = document.blocks[i].text().trim();
        if text.is_empty() {
            continue;
        }
        if document.blocks[i].block_type == crate::model::BlockType::Heading {
            if !marked.is_empty() {
                break;
            }
            continue;
        }
        if looks_like_reference(text) {
            marked.push(i);
        } else if !marked.is_empty() {
            break;
        }
    }
    if marked.len() < 2 {
        return;
    }
    if !marked
        .iter()
        .any(|&i| is_strong_reference(document.blocks[i].text()))
    {
        return;
    }
    for i in marked {
        document.blocks[i].region = Region::References;
    }
}

pub fn apply_regional_decisions(document: &mut Document) {
    for block in &mut document.blocks {
        block.region_record = match block.region {
            Region::TitlePage | Region::Contents | Region::Abstract | Region::References => {
                DecisionRecord::new(
                    Decision::Exclude,
                    format!("R-{}", region_name(block.region).to_uppercase()),
                    0.9,
                    format!(
                        "Region '{}' is excluded by QCAA rules",
                        region_name(block.region)
                    ),
                    Source::Auto,
                )
            }
            Region::Appendix => DecisionRecord::new(
                Decision::Flag,
                "R-APPENDIX",
                0.6,
                "Appendixes excluded only if supplementary-only",
                Source::Auto,
            ),
            _ if block.block_type == crate::model::BlockType::TextBox => DecisionRecord::new(
                Decision::Flag,
                "R-TEXTBOX",
                0.5,
                "Text box content — confirm whether it's prose or visual",
                Source::Auto,
            ),
            _ => DecisionRecord::new(
                Decision::Count,
                "R-BODY",
                1.0,
                "Body content counts",
                Source::Auto,
            ),
        };
    }
}

pub fn region_name(region: Region) -> &'static str {
    match region {
        Region::Body => "body",
        Region::Title => "title",
        Region::TitlePage => "title_page",
        Region::Contents => "contents",
        Region::Abstract => "abstract",
        Region::References => "references",
        Region::Appendix => "appendix",
        Region::VisualText => "visual_text",
        Region::VisualNonText => "visual_non_text",
        Region::Blank => "blank",
        Region::Unknown => "unknown",
    }
}
