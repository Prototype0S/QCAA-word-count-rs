//! Port of the Python decision-log export behaviour.

use qcaa_core::model::{
    Block, BlockType, Citation, DecisionRecord, Decisions, Document, Footnote, NoteKind,
    NoteSuggestion, Region, Source, Span, Table, TableClass,
};
use qcaa_core::pipeline::{apply, classify_all_spans, suggested_decisions};
use qcaa_core::text::make_spans;
use qcaa_export::{decisions_csv, decisions_json};
use serde_json::Value;

fn record(decision: qcaa_core::model::Decision, rule: &str, reason: &str) -> DecisionRecord {
    DecisionRecord::new(decision, rule, 1.0, reason, Source::Auto)
}

fn make_block(index: u32, text: &str) -> Block {
    Block {
        block_type: BlockType::Paragraph,
        spans: make_spans(text, index),
        region: Region::Body,
        region_record: record(qcaa_core::model::Decision::Count, "R-BODY", "Body text"),
        block_index: index,
        style_name: None,
        math_object_count: 0,
        raw_text: text.to_string(),
        is_visual: false,
    }
}

fn cell(index: u32, text: &str) -> Block {
    Block {
        block_type: BlockType::TableCell,
        spans: make_spans(text, index),
        region: Region::Body,
        region_record: record(qcaa_core::model::Decision::Count, "T-CELL", "Table cell"),
        block_index: index,
        style_name: None,
        math_object_count: 0,
        raw_text: text.to_string(),
        is_visual: false,
    }
}

fn sample() -> (Document, Decisions, qcaa_core::model::CountResult) {
    let mut document = Document {
        filename: Some("essay.docx".into()),
        ..Default::default()
    };
    document
        .blocks
        .push(make_block(0, "This is body text (Smith, 2020)."));
    document.tables.push(Table {
        rows: vec![vec![cell(1, "Cell one"), cell(2, "Cell two")]],
        table_index: 0,
        block_index: 3,
        region: Region::Body,
        suggestion: TableClass::Information,
        suggestion_confidence: 0.9,
        evidence: None,
        answer: None,
        answer_record: DecisionRecord::default(),
        header_row_index: 0,
    });
    document.footnotes.push(Footnote {
        footnote_id: "1".into(),
        text: "A commentary footnote.".into(),
        kind: NoteKind::Footnote,
        suggestion: NoteSuggestion::Commentary,
        suggestion_confidence: 0.8,
    });
    document.citations.push(Citation {
        text: "(Smith, 2020)".into(),
        occurrences: 1,
        source: Source::Auto,
        pattern_name: Some("apa".into()),
    });

    classify_all_spans(&mut document);
    let decisions = suggested_decisions(&document);
    let result = apply(&document, &decisions);
    (document, decisions, result)
}

#[test]
fn json_matches_python_payload_shape() {
    let (document, decisions, result) = sample();
    let json = decisions_json(&document, &decisions, &result);
    let value: Value = serde_json::from_str(&json).expect("valid JSON");

    assert_eq!(value["filename"], "essay.docx");
    assert_eq!(value["total"], result.total);
    assert_eq!(
        value["buckets"],
        serde_json::to_value(&result.buckets).unwrap()
    );

    let blocks = value["blocks"].as_array().expect("blocks array");
    assert_eq!(blocks.len(), document.blocks.len());
    assert_eq!(blocks[0]["index"], 0);
    assert_eq!(blocks[0]["type"], "paragraph");
    assert_eq!(blocks[0]["region"], "body");

    let spans = blocks[0]["spans"].as_array().expect("spans array");
    assert_eq!(spans.len(), document.blocks[0].spans.len());
    for (span, raw) in spans.iter().zip(&document.blocks[0].spans) {
        assert_eq!(span["text"], raw.text);
        assert!(span["decision"].is_string(), "every span has a decision");
        assert!(span["rule"].is_string() || span["rule"].is_null());
        assert!(span["reason"].is_string() || span["reason"].is_null());
        assert!(span["tags"].is_array());
    }

    let tables = value["tables"].as_array().expect("tables array");
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0]["index"], 1, "Python writes table_index + 1");
    assert_eq!(tables[0]["suggestion"], "information");
    assert_eq!(tables[0]["answer"], "count_all");
    assert_eq!(tables[0]["header_row"], 0);

    let citations = value["citations"].as_array().expect("citations array");
    assert_eq!(citations.len(), 1);
    assert_eq!(citations[0]["text"], "(Smith, 2020)");
    assert_eq!(citations[0]["occurrences"], 1);
    assert_eq!(citations[0]["source"], "auto");
    assert_eq!(citations[0]["pattern"], "apa");

    let footnotes = value["footnotes"].as_array().expect("footnotes array");
    assert_eq!(footnotes.len(), 1);
    assert_eq!(footnotes[0]["uid"], "footnote:1");
    assert_eq!(footnotes[0]["id"], "1");
    assert_eq!(footnotes[0]["kind"], "footnote");
    assert_eq!(footnotes[0]["suggestion"], "commentary");
    assert_eq!(footnotes[0]["answer"], "count");
}

#[test]
fn csv_has_one_header_row_and_expected_columns() {
    let (document, decisions, result) = sample();
    let csv = decisions_csv(&document, &decisions, &result);

    const HEADER: &str = "block_index,span_text,span_type,decision,rule,reason";
    assert_eq!(csv.matches(HEADER).count(), 1, "exactly one header row");

    let mut lines = csv.split("\r\n");
    assert_eq!(lines.next(), Some(HEADER));
    let rows: Vec<&str> = lines.filter(|line| !line.is_empty()).collect();
    let expected = document
        .blocks
        .iter()
        .map(|block| block.spans.len())
        .sum::<usize>();
    assert_eq!(rows.len(), expected);
    for row in &rows {
        assert_eq!(split_csv_row(row).len(), 6, "row: {row}");
    }
    assert!(csv.ends_with("\r\n"), "Python csv writes CRLF");
}

/// Split one CSV record on unquoted commas (quoted fields do not occur in
/// the sample rows, but the helper keeps the count honest).
fn split_csv_row(row: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = row.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut current)),
            _ => current.push(ch),
        }
    }
    fields.push(current);
    fields
}

#[test]
fn csv_quotes_comma_quote_and_newline() {
    let text = "a,b\"c\nd";
    let mut document = Document {
        filename: Some("quoting.docx".into()),
        ..Default::default()
    };
    document.blocks.push(Block {
        block_type: BlockType::Paragraph,
        spans: vec![Span {
            text: text.into(),
            block_index: 0,
            char_start: 0,
            char_end: text.chars().count() as u32,
            span_type: qcaa_core::model::SpanType::Unknown,
            base: DecisionRecord::default(),
            tags: Default::default(),
        }],
        region: Region::Body,
        region_record: record(qcaa_core::model::Decision::Count, "R-BODY", "Body text"),
        block_index: 0,
        style_name: None,
        math_object_count: 0,
        raw_text: text.into(),
        is_visual: false,
    });
    let decisions = Decisions::default();
    let result = apply(&document, &decisions);

    let csv = decisions_csv(&document, &decisions, &result);
    assert!(csv.contains("\"a,b\"\"c\nd\""), "quoted and doubled: {csv}");
    // Header plus the one quoted row (whose newline is inside quotes).
    assert_eq!(csv.matches("\r\n").count(), 2);
}

#[test]
fn markup_in_text_stays_valid_json_and_csv() {
    let text = "<script>alert('x')</script>";
    let mut document = Document {
        filename: Some("escape.docx".into()),
        ..Default::default()
    };
    document.blocks.push(make_block(0, text));
    let decisions = Decisions::default();
    let result = apply(&document, &decisions);

    let json = decisions_json(&document, &decisions, &result);
    let value: Value = serde_json::from_str(&json).expect("valid JSON");
    assert_eq!(value["blocks"][0]["spans"][0]["text"], text);

    let csv = decisions_csv(&document, &decisions, &result);
    assert!(csv.contains(text));
    let rows: Vec<&str> = csv.split("\r\n").filter(|l| !l.is_empty()).collect();
    assert_eq!(rows.len(), 2, "header + one span");
    assert_eq!(rows[1].split(',').count(), 6);
}
