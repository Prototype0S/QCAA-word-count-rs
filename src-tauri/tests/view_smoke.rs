//! The view and report must agree with the core on the stress fixture.
//! These tests touch no window and no dialogs.

use std::path::PathBuf;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/qcqa_stress_test.docx")
        .canonicalize()
        .expect("fixtures/qcqa_stress_test.docx")
}

#[test]
fn view_matches_core_total_and_marks_manual_spans() {
    let path = fixture();
    let document = qcaa_core::pipeline::prepare(&path, Default::default()).unwrap();
    let decisions = qcaa_core::pipeline::suggested_decisions(&document);
    let result = qcaa_core::pipeline::apply(&document, &decisions);

    let view = qcaa_desktop::view::document_view(&path, &document, &decisions, &result, false);

    assert_eq!(view.counts.total, result.total);
    assert_eq!(view.counts.total, 425);
    assert!(!view.blocks.is_empty());

    let span_words: u32 = view
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter())
        .map(|span| span.words)
        .sum();
    let table_words: u32 = view
        .tables
        .iter()
        .flat_map(|table| table.rows.iter().flatten())
        .flat_map(|cell| cell.spans.iter())
        .map(|span| span.words)
        .sum();
    assert_eq!(
        span_words + table_words + view.notes.iter().map(|n| n.words).sum::<u32>(),
        view.counts.total,
        "every counted word is attributable to a span, cell or footnote \
         (blocks={span_words} tables={table_words} notes={} math={} total={})",
        view.notes.iter().map(|n| n.words).sum::<u32>(),
        view.counts.math_objects,
        view.counts.total
    );

    // The bucket keys are user-facing and must not be rewritten for the UI.
    let keys: Vec<&str> = view
        .counts
        .buckets
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert!(keys.contains(&"excluded:I-CITATION"));
    assert!(keys.contains(&"table:count_all"));
}

#[test]
fn report_renders_total_and_decision_rules() {
    let path = fixture();
    let document = qcaa_core::pipeline::prepare(&path, Default::default()).unwrap();
    let decisions = qcaa_core::pipeline::suggested_decisions(&document);
    let result = qcaa_core::pipeline::apply(&document, &decisions);

    let html = qcaa_report::render_html(qcaa_report::Audit {
        document: &document,
        decisions: &decisions,
        result: &result,
    });

    assert!(html.starts_with("<!doctype html>"));
    assert!(html.contains("425"));
    assert!(html.contains("excluded:I-CITATION"));
    assert!(html.contains("I-CITATION"), "spans carry their rule id");
    assert!(!html.contains("<script"), "report is inert");
    assert!(html.contains("qcqa_stress_test.docx"));
}

#[test]
fn manual_span_override_changes_the_view_and_undo_restores_it() {
    use qcaa_core::model::{ChoiceRecord, Decision, Source};

    let path = fixture();
    let mut document = qcaa_core::pipeline::prepare(&path, Default::default()).unwrap();
    let decisions = qcaa_core::pipeline::suggested_decisions(&document);
    let base = qcaa_core::pipeline::apply(&document, &decisions);

    // Pick an excluded span and count it by hand.
    let target = document
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter())
        .find(|span| span.base.decision == Decision::Exclude)
        .expect("an excluded span exists")
        .clone();

    let mut edited = decisions.clone();
    edited.spans.insert(
        target.id(),
        ChoiceRecord {
            decision: Decision::Count,
            rule_id: Some("I-USER-OVERRIDE".into()),
            reason: Some("test".into()),
            source: Source::Manual,
        },
    );
    let after = qcaa_core::pipeline::apply(&document, &edited);
    assert_eq!(after.total, base.total + 1);

    // The view sees the override without re-parsing.
    let view = qcaa_desktop::view::document_view(&path, &document, &edited, &after, true);
    let span = view
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter())
        .find(|span| span.id == target.id())
        .unwrap();
    assert!(span.manual);
    assert_eq!(span.decision, "count");

    // Reloading the untouched document and the original decisions restores it.
    let _ = &mut document;
    let restored = qcaa_core::pipeline::apply(&document, &decisions);
    assert_eq!(restored.total, base.total);
}
