//! Decision-log export (JSON and CSV).
//!
//! Port of `reference/qcaa_word_count/output/export.py`. Field names, nesting
//! and ordering match the Python payload exactly. Span decisions are the
//! resolved overlay the count used, resolved the same way `src-tauri`'s
//! `view.rs` does.

use qcaa_core::citations::citation_ranges;
use qcaa_core::count::{block_decision, effective_span};
use qcaa_core::model::{
    Block, Citation, CountResult, Decision, DecisionRecord, Decisions, Document, Footnote,
    NoteSuggestion, Span, SpanType, Table,
};
use qcaa_core::pipeline::table_answer_for;
use qcaa_core::regions::region_name;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
struct JsonPayload<'a> {
    filename: Option<&'a str>,
    total: u32,
    buckets: &'a BTreeMap<String, u32>,
    blocks: Vec<BlockOut<'a>>,
    tables: Vec<TableOut>,
    citations: Vec<CitationOut<'a>>,
    footnotes: Vec<FootnoteOut<'a>>,
}

#[derive(Serialize)]
struct BlockOut<'a> {
    index: u32,
    #[serde(rename = "type")]
    block_type: &'static str,
    region: &'static str,
    region_decision: &'static str,
    region_rule: Option<String>,
    text: String,
    spans: Vec<SpanOut<'a>>,
}

#[derive(Serialize)]
struct SpanOut<'a> {
    text: &'a str,
    #[serde(rename = "type")]
    span_type: &'static str,
    decision: &'static str,
    rule: Option<String>,
    reason: Option<String>,
    tags: Vec<String>,
}

#[derive(Serialize)]
struct TableOut {
    index: usize,
    suggestion: &'static str,
    answer: Option<&'static str>,
    header_row: usize,
}

#[derive(Serialize)]
struct CitationOut<'a> {
    text: &'a str,
    occurrences: u32,
    source: &'static str,
    pattern: Option<&'a str>,
}

#[derive(Serialize)]
struct FootnoteOut<'a> {
    uid: String,
    id: &'a str,
    kind: &'static str,
    text: &'a str,
    suggestion: &'static str,
    answer: Option<&'static str>,
}

fn decision_name(decision: Decision) -> &'static str {
    match decision {
        Decision::Count => "count",
        Decision::Exclude => "exclude",
        Decision::Flag => "flag",
        Decision::Undecided => "undecided",
    }
}

fn span_type_name(span_type: SpanType) -> &'static str {
    match span_type {
        SpanType::Word => "word",
        SpanType::Abbreviation => "abbreviation",
        SpanType::Number => "number",
        SpanType::Unit => "unit",
        SpanType::Symbol => "symbol",
        SpanType::Equation => "equation",
        SpanType::Calculation => "calculation",
        SpanType::Citation => "citation",
        SpanType::Quotation => "quotation",
        SpanType::Punctuation => "punctuation",
        SpanType::Whitespace => "whitespace",
        SpanType::Unknown => "unknown",
    }
}

fn source_name(source: qcaa_core::model::Source) -> &'static str {
    match source {
        qcaa_core::model::Source::Auto => "auto",
        qcaa_core::model::Source::Manual => "manual",
        qcaa_core::model::Source::Default => "default",
    }
}

fn note_suggestion_name(suggestion: NoteSuggestion) -> &'static str {
    match suggestion {
        NoteSuggestion::Bibliographic => "bibliographic",
        NoteSuggestion::Commentary => "commentary",
        NoteSuggestion::Ambiguous => "ambiguous",
    }
}

/// Python's `Block.text` property: raw text if non-empty, else the spans
/// concatenated with no separator.
fn block_text(block: &Block) -> String {
    if !block.raw_text.is_empty() {
        block.raw_text.clone()
    } else {
        block.spans.iter().map(|span| span.text.as_str()).collect()
    }
}

/// Resolve one block span exactly as `view.rs` does: manual span choice
/// first, then a whole-block decision (flag/undecided or fully excluded),
/// then the shared effective-span overlay.
struct SpanResolver<'a> {
    document: &'a Document,
    decisions: &'a Decisions,
    ranges: &'a BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    block: &'a Block,
    record: &'a DecisionRecord,
    flagged: bool,
    whole_excluded: bool,
}

impl SpanResolver<'_> {
    fn resolve(&self, span: &Span) -> DecisionRecord {
        match self.decisions.spans.get(&span.id()) {
            Some(choice) => choice.as_record(),
            None => {
                let resolved = effective_span(
                    self.document,
                    self.decisions,
                    self.ranges,
                    span,
                    Some(self.block),
                    None,
                );
                // A whole-block exclusion or flag overrides a span that would
                // otherwise count, but not one the classifier already dropped
                // (a number in a title page is still a number).
                if (self.flagged || self.whole_excluded) && resolved.decision == Decision::Count {
                    self.record.clone()
                } else {
                    resolved
                }
            }
        }
    }
}

fn span_resolver<'a>(
    document: &'a Document,
    decisions: &'a Decisions,
    ranges: &'a BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    block: &'a Block,
    record: &'a DecisionRecord,
) -> SpanResolver<'a> {
    let flagged = matches!(record.decision, Decision::Flag | Decision::Undecided);
    let whole_excluded = record.decision == Decision::Exclude
        && !block.spans.iter().any(|span| {
            decisions
                .spans
                .get(&span.id())
                .is_some_and(|choice| choice.decision == Decision::Count)
        });
    SpanResolver {
        document,
        decisions,
        ranges,
        block,
        record,
        flagged,
        whole_excluded,
    }
}

fn block_out<'a>(
    document: &Document,
    decisions: &Decisions,
    ranges: &BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    block: &'a Block,
) -> BlockOut<'a> {
    let record = block_decision(document, decisions, block);
    let resolver = span_resolver(document, decisions, ranges, block, &record);

    let spans = block
        .spans
        .iter()
        .map(|span| {
            let effective = resolver.resolve(span);
            // Python re-types a citation span and tags where the match came
            // from; the immutable base span cannot carry that, so it is
            // derived here from the effective rule.
            let is_citation = effective.rule_id.as_deref() == Some("I-CITATION");
            let mut tags: Vec<String> = span.tags.iter().cloned().collect();
            if is_citation {
                tags.retain(|tag| tag != "citation:auto" && tag != "citation:manual");
                tags.push(format!("citation:{}", source_name(effective.source)));
                tags.sort();
            }
            SpanOut {
                text: &span.text,
                span_type: if is_citation {
                    "citation"
                } else {
                    span_type_name(span.span_type)
                },
                decision: decision_name(effective.decision),
                rule: effective.rule_id,
                reason: effective.reason.map(|reason| reason.into_owned()),
                tags,
            }
        })
        .collect();

    BlockOut {
        index: block.block_index,
        block_type: block_type_name(block.block_type),
        region: region_name(block.region),
        region_decision: decision_name(record.decision),
        region_rule: record.rule_id,
        text: block_text(block),
        spans,
    }
}

fn block_type_name(block_type: qcaa_core::model::BlockType) -> &'static str {
    use qcaa_core::model::BlockType;
    match block_type {
        BlockType::Paragraph => "paragraph",
        BlockType::Heading => "heading",
        BlockType::ListItem => "list_item",
        BlockType::TableCell => "table_cell",
        BlockType::Footnote => "footnote",
        BlockType::Endnote => "endnote",
        BlockType::Caption => "caption",
        BlockType::Drawing => "drawing",
        BlockType::TextBox => "text_box",
    }
}

fn table_out(decisions: &Decisions, table: &Table) -> TableOut {
    TableOut {
        index: table.table_index + 1,
        suggestion: table.suggestion.as_str(),
        answer: Some(table_answer_for(decisions, table).as_str()),
        header_row: table.header_row_index,
    }
}

/// The answer the count used for a footnote. `count_words` defaults a note
/// with no explicit choice to exclude when bibliographic, else count.
fn footnote_answer(decisions: &Decisions, footnote: &Footnote) -> Option<&'static str> {
    let decision = match decisions.notes.get(&footnote.uid()) {
        Some(choice) => choice.decision,
        None => match footnote.suggestion {
            NoteSuggestion::Bibliographic => Decision::Exclude,
            _ => Decision::Count,
        },
    };
    match decision {
        Decision::Count => Some("count"),
        Decision::Exclude => Some("exclude"),
        Decision::Flag | Decision::Undecided => None,
    }
}

fn citation_out(citation: &Citation) -> CitationOut<'_> {
    CitationOut {
        text: &citation.text,
        occurrences: citation.occurrences,
        source: source_name(citation.source),
        pattern: citation.pattern_name.as_deref(),
    }
}

fn footnote_out<'a>(footnote: &'a Footnote, decisions: &Decisions) -> FootnoteOut<'a> {
    FootnoteOut {
        uid: footnote.uid(),
        id: &footnote.footnote_id,
        kind: footnote.kind.as_str(),
        text: &footnote.text,
        suggestion: note_suggestion_name(footnote.suggestion),
        answer: footnote_answer(decisions, footnote),
    }
}

fn payload<'a>(
    document: &'a Document,
    decisions: &'a Decisions,
    result: &'a CountResult,
) -> JsonPayload<'a> {
    let ranges = citation_ranges(document);
    JsonPayload {
        filename: document.filename.as_deref(),
        total: result.total,
        buckets: &result.buckets,
        blocks: document
            .blocks
            .iter()
            .map(|block| block_out(document, decisions, &ranges, block))
            .collect(),
        tables: document
            .tables
            .iter()
            .map(|table| table_out(decisions, table))
            .collect(),
        citations: document.citations.iter().map(citation_out).collect(),
        footnotes: document
            .footnotes
            .iter()
            .map(|footnote| footnote_out(footnote, decisions))
            .collect(),
    }
}

pub fn decisions_json(document: &Document, decisions: &Decisions, result: &CountResult) -> String {
    serde_json::to_string_pretty(&payload(document, decisions, result))
        .expect("decision log is always serialisable")
}

/// Quote one CSV field the way Python's `csv` module does (QUOTE_MINIMAL):
/// quote only when the field contains a comma, quote, CR or LF; double any
/// embedded quotes.
fn csv_field(value: &str) -> String {
    if value.contains([',', '"', '\r', '\n']) {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

fn push_row(out: &mut String, fields: &[String]) {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&csv_field(field));
    }
    out.push_str("\r\n");
}

pub fn decisions_csv(document: &Document, decisions: &Decisions, result: &CountResult) -> String {
    let _ = result;
    let ranges = citation_ranges(document);
    let mut out = String::new();
    push_row(
        &mut out,
        &[
            "block_index".to_string(),
            "span_text".to_string(),
            "span_type".to_string(),
            "decision".to_string(),
            "rule".to_string(),
            "reason".to_string(),
        ],
    );
    for block in &document.blocks {
        let record = block_decision(document, decisions, block);
        let resolver = span_resolver(document, decisions, &ranges, block, &record);
        for span in &block.spans {
            let effective = resolver.resolve(span);
            push_row(
                &mut out,
                &[
                    block.block_index.to_string(),
                    span.text.clone(),
                    span_type_name(span.span_type).to_string(),
                    decision_name(effective.decision).to_string(),
                    effective.rule_id.unwrap_or_default(),
                    effective.reason.unwrap_or_default().into_owned(),
                ],
            );
        }
    }
    out
}
