//! "Word count: 1,180" extraction from the title page, text or tables.

use crate::model::{Document, Region};
use regex::Regex;
use std::sync::OnceLock;

fn count_number() -> &'static str {
    r"(?:\d{1,3}(?:[,\u{00A0} ]\d{3})+|\d[\d,]*)"
}

fn patterns() -> &'static Vec<Regex> {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let n = count_number();
        vec![
            Regex::new(&format!(
                r"(?i)word\s*count\s*(?:\([^)]*\))?\s*[:\-–—]?\s*({n})"
            ))
            .unwrap(),
            Regex::new(&format!(
                r"(?i)word\s*length\s*(?:\([^)]*\))?\s*[:\-–—]?\s*({n})"
            ))
            .unwrap(),
            Regex::new(&format!(r"(?i)\b({n})\s*words?\b")).unwrap(),
        ]
    })
}

pub fn looks_like_stated_line(text: &str) -> bool {
    patterns().iter().any(|p| p.is_match(text))
}

fn value(m: &regex::Captures<'_>) -> Option<u32> {
    let digits = m.get(1)?.as_str();
    let cleaned: String = digits
        .chars()
        .filter(|c| *c != ',' && *c != '\u{00A0}' && *c != ' ')
        .collect();
    cleaned.parse().ok()
}

fn match_text(text: &str) -> Option<u32> {
    let mut loose = None;
    for (idx, pattern) in patterns().iter().enumerate() {
        let Some(caps) = pattern.captures(text) else {
            continue;
        };
        let Some(v) = value(&caps) else {
            continue;
        };
        if idx < 2 {
            return Some(v);
        }
        loose = Some(v);
    }
    if text.split_whitespace().count() <= 8 {
        loose
    } else {
        None
    }
}

pub fn extract_stated_count(document: &Document) -> Option<u32> {
    for block in &document.blocks {
        if block.region != Region::TitlePage {
            continue;
        }
        if let Some(v) = match_text(block.text()) {
            return Some(v);
        }
    }
    for table in &document.tables {
        if table.region != Region::TitlePage {
            continue;
        }
        for row in &table.rows {
            let cells: Vec<&str> = row
                .iter()
                .map(|c| c.text())
                .filter(|t| !t.trim().is_empty())
                .collect();
            if cells.len() > 1 {
                if let Some(v) = match_text(&cells.join(" ")) {
                    return Some(v);
                }
            }
            for cell in row {
                if let Some(v) = match_text(cell.text()) {
                    return Some(v);
                }
            }
        }
    }
    None
}
