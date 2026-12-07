//! The report is the artefact a teacher might email or archive. Document
//! text must never be able to change its structure.

use qcaa_core::model::{Block, BlockType, Decision, DecisionRecord, Document, Region, Source};
use qcaa_core::pipeline;
use qcaa_core::text::make_spans;

fn document_with(text: &str) -> Document {
    let block = Block {
        block_type: BlockType::Paragraph,
        spans: make_spans(text, 0),
        region: Region::Body,
        region_record: DecisionRecord {
            decision: Decision::Count,
            rule_id: Some("R-BODY".into()),
            confidence: Some(1.0),
            reason: None,
            source: Source::Auto,
        },
        block_index: 0,
        style_name: None,
        math_object_count: 0,
        raw_text: text.to_string(),
        is_visual: false,
    };
    Document {
        filename: Some("report.docx".into()),
        blocks: vec![block],
        ..Default::default()
    }
}

#[test]
fn document_text_cannot_inject_html() {
    let document = document_with(r#"Look <img src=x onerror=alert(1)> at me"#);
    let decisions = pipeline::suggested_decisions(&document);
    let result = pipeline::apply(&document, &decisions);
    let html = qcaa_report::render_html(qcaa_report::Audit {
        document: &document,
        decisions: &decisions,
        result: &result,
    });

    assert!(
        !html.contains("<img src=x"),
        "raw markup reached the report"
    );
    assert!(
        html.contains("&lt;img"),
        "markup should be escaped, not dropped"
    );
    assert!(
        !html.contains("onerror=alert(1)>"),
        "raw markup reached the report"
    );
}

#[test]
fn a_closing_script_tag_in_text_cannot_break_out() {
    let document = document_with("</script><script>alert(1)</script>");
    let decisions = pipeline::suggested_decisions(&document);
    let result = pipeline::apply(&document, &decisions);
    let html = qcaa_report::render_html(qcaa_report::Audit {
        document: &document,
        decisions: &decisions,
        result: &result,
    });

    assert!(!html.contains("<script"), "report must stay inert");
    assert!(html.contains("&lt;/script&gt;"));
}

#[test]
fn the_report_needs_nothing_but_itself() {
    let document = document_with("One two three.");
    let decisions = pipeline::suggested_decisions(&document);
    let result = pipeline::apply(&document, &decisions);
    let html = qcaa_report::render_html(qcaa_report::Audit {
        document: &document,
        decisions: &decisions,
        result: &result,
    });

    // Offline means: no external fetches of any kind.
    assert!(!html.contains("http://"), "no external resources");
    assert!(!html.contains("https://"), "no external resources");
    assert!(!html.contains("<link"), "styles are embedded");
    assert!(!html.contains("<script"), "no scripts");
}
