//! The one tokenizer. `make_spans` mirrors Python `make_spans_for_text`
//! (`re.findall(r"\S+")`); `tokenize` drops punctuation-only tokens.

use crate::model::{DecisionRecord, Span, SpanType};

/// All whitespace-delimited tokens, including punctuation-only ones.
pub fn make_spans(text: &str, block_index: u32) -> Vec<Span> {
    // One allocation per block instead of repeated growth: on a 62k-span
    // report the old doubling left ~3 MB of spare capacity in the vectors.
    let mut spans = Vec::with_capacity(text.split_whitespace().count());
    let mut char_index: u32 = 0;
    let mut current: Option<(u32, usize)> = None; // (char start, byte start)

    for (byte, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some((start, byte_start)) = current.take() {
                spans.push(Span {
                    text: text[byte_start..byte].to_string(),
                    block_index,
                    char_start: start,
                    char_end: char_index,
                    span_type: SpanType::Unknown,
                    base: DecisionRecord::default(),
                    tags: Default::default(),
                });
            }
        } else if current.is_none() {
            current = Some((char_index, byte));
        }
        char_index += 1;
    }
    if let Some((start, byte_start)) = current {
        spans.push(Span {
            text: text[byte_start..].to_string(),
            block_index,
            char_start: start,
            char_end: char_index,
            span_type: SpanType::Unknown,
            base: DecisionRecord::default(),
            tags: Default::default(),
        });
    }
    spans
}

/// Tokens that contain at least one alphanumeric character.
pub fn tokenize(text: &str) -> Vec<&str> {
    text.split_whitespace()
        .filter(|t| t.chars().any(|c| c.is_alphanumeric()))
        .collect()
}

/// Slice by character offsets, matching Python string indexing.
pub fn char_slice(text: &str, start: u32, end: u32) -> String {
    text.chars()
        .skip(start as usize)
        .take(end.saturating_sub(start) as usize)
        .collect()
}

/// Byte range -> character range for a text.
pub fn byte_to_char(text: &str, byte: usize) -> u32 {
    text[..byte].chars().count() as u32
}
