//! Session behaviour: the layer between the window and the core. A bug here
//! would show a number the core never computed.

use qcaa_core::model::{ChoiceRecord, Decision, Source, TableAnswer};
use qcaa_desktop::session::Session;
use std::path::PathBuf;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../fixtures/qcqa_stress_test.docx")
        .canonicalize()
        .expect("fixtures/qcqa_stress_test.docx")
}

fn open_defaults() -> Session {
    let (session, _) = Session::open(&fixture(), false).expect("open");
    session
}

/// The total the core computes for the session's current decisions.
fn core_total(session: &Session) -> u32 {
    qcaa_core::pipeline::apply(&session.document, &session.decisions).total
}

#[test]
fn opening_with_defaults_is_clean_and_matches_the_core() {
    let session = open_defaults();
    assert!(!session.dirty);
    assert!(session.undo.is_empty());
    assert_eq!(session.view().counts.total, core_total(&session));
    // Suggestions 425 + the 3 words in the fixture's excluded table, which
    // the app now counts by default.
    assert_eq!(session.view().counts.total, 428);
}

#[test]
fn an_empty_sidecar_falls_back_to_the_app_defaults() {
    let dir = std::env::temp_dir().join(format!(
        "qcaa-empty-sidecar-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let docx = dir.join("fixture.docx");
    std::fs::copy(fixture(), &docx).unwrap();
    let sidecar = qcaa_core::state::default_save_path(&docx);
    std::fs::write(&sidecar, r#"{"version":3,"blocks":[],"tables":[]}"#).unwrap();

    let (session, stats) = Session::open(&docx, true).expect("open");
    assert!(stats.loaded);
    assert_eq!(
        session.view().counts.total,
        428,
        "an empty sidecar must not leave tables and captions unset"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_manual_override_is_undoable_and_redoable() {
    let mut session = open_defaults();
    let before = session.view().counts.total;

    // Count one span the rules excluded.
    let target = session
        .document
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter())
        .find(|span| span.base.decision == Decision::Exclude)
        .expect("an excluded span")
        .clone();

    let id = target.id();
    let result = session
        .apply(|session| {
            session.decisions.spans.insert(
                id.clone(),
                ChoiceRecord {
                    decision: Decision::Count,
                    rule_id: Some("I-USER-OVERRIDE".into()),
                    reason: Some("test".into()),
                    source: Source::Manual,
                },
            );
            Ok(())
        })
        .expect("apply");

    assert_eq!(result.counts.total, before + 1);
    assert_eq!(session.view().counts.total, core_total(&session));
    assert!(session.dirty, "an edit must mark the document dirty");
    assert_eq!(session.undo.len(), 1);

    session.undo();
    assert_eq!(session.view().counts.total, before);
    session.redo();
    assert_eq!(session.view().counts.total, before + 1);

    // Applying the same decision again records nothing.
    let again = session
        .apply(|session| {
            session.decisions.spans.insert(
                id.clone(),
                ChoiceRecord {
                    decision: Decision::Count,
                    rule_id: Some("I-USER-OVERRIDE".into()),
                    reason: Some("test".into()),
                    source: Source::Manual,
                },
            );
            Ok(())
        })
        .expect("apply");
    assert_eq!(again.counts.total, before + 1);
    assert_eq!(session.undo.len(), 1, "no-op edits must not stack");
}

#[test]
fn a_failed_edit_leaves_the_session_untouched() {
    let mut session = open_defaults();
    let before_total = session.view().counts.total;
    let before_len = session.undo.len();

    let result = session.apply(|_| Err("nope".to_string()));
    assert!(result.is_err());
    assert_eq!(session.view().counts.total, before_total);
    assert_eq!(session.undo.len(), before_len);
    assert!(!session.dirty);
}

#[test]
fn saving_clears_dirty_and_writes_loadable_decisions() {
    let mut session = open_defaults();
    let span = session
        .document
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter())
        .find(|span| span.base.decision == Decision::Exclude)
        .expect("an excluded span")
        .clone();

    session
        .apply(|session| {
            session.decisions.spans.insert(
                span.id(),
                ChoiceRecord {
                    decision: Decision::Count,
                    rule_id: Some("I-USER-OVERRIDE".into()),
                    reason: Some("kept by hand".into()),
                    source: Source::Manual,
                },
            );
            Ok(())
        })
        .expect("apply");
    let edited_total = session.view().counts.total;

    let path = std::env::temp_dir().join(format!("qcaa-session-save-{}.json", std::process::id()));
    let written = session.save(Some(&path)).expect("save");
    assert!(written.is_file());
    assert!(!session.dirty);

    // Reload through the core: the total and the manual span survive.
    let mut document = qcaa_core::pipeline::prepare(&fixture(), Default::default()).unwrap();
    let (decisions, stats) =
        qcaa_core::state::load_decisions(&mut document, &fixture(), Some(&path)).unwrap();
    let result = qcaa_core::pipeline::apply(&document, &decisions);
    assert_eq!(result.total, edited_total);
    assert_eq!(decisions.spans.len(), 1, "one span override");
    assert!(decisions.spans.contains_key(&span.id()));
    assert_eq!(stats.mismatched, 0);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn a_table_decision_changes_the_total_by_the_cells_it_covers() {
    let mut session = open_defaults();
    let before = session.view().counts.total;
    let table = session.document.tables[0].table_index;

    // Exclude a table that the suggestions counted.
    let view = session
        .apply(|session| {
            session
                .decisions
                .tables
                .insert(table.to_string(), TableAnswer::ExcludeAll);
            Ok(())
        })
        .expect("apply");
    assert!(view.counts.total < before);
    assert_eq!(view.counts.total, core_total(&session));

    // Reset to the suggestion and the total returns exactly.
    let view = session
        .apply(|session| {
            session.decisions.tables.remove(&table.to_string());
            Ok(())
        })
        .expect("apply");
    assert_eq!(view.counts.total, before);
}

/// Guard the shape the window depends on: every counted word is attributable.
#[test]
fn view_words_reconcile_with_the_total_for_every_edit() {
    let mut session = open_defaults();

    fn reconcile(view: &qcaa_desktop::view::DocumentView) -> u32 {
        let block: u32 = view.blocks.iter().map(|b| b.words).sum();
        let table: u32 = view
            .tables
            .iter()
            .flat_map(|t| t.rows.iter().flatten())
            .flat_map(|c| c.spans.iter())
            .map(|s| s.words)
            .sum();
        let notes: u32 = view.notes.iter().map(|n| n.words).sum();
        block + table + notes
    }

    let initial = session.view();
    assert_eq!(reconcile(&initial), initial.counts.total);

    let excluded: Vec<String> = session
        .document
        .blocks
        .iter()
        .flat_map(|b| b.spans.iter())
        .filter(|s| s.base.decision == Decision::Exclude)
        .map(|s| s.id())
        .take(5)
        .collect();
    for id in excluded {
        let view = session
            .apply(|session| {
                session.decisions.spans.insert(
                    id.clone(),
                    ChoiceRecord {
                        decision: Decision::Count,
                        rule_id: Some("I-USER-OVERRIDE".into()),
                        reason: None,
                        source: Source::Manual,
                    },
                );
                Ok(())
            })
            .expect("apply");
        assert_eq!(reconcile(&view), view.counts.total, "after {id}");
    }
}

/// The delta patch a word click sends must say exactly what a full rebuild
/// would say for that span and its block or table.
#[test]
fn the_span_delta_matches_the_full_view() {
    let mut session = open_defaults();
    let target = session
        .document
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter())
        .find(|span| span.base.decision == Decision::Exclude)
        .expect("an excluded span")
        .clone();
    let id = target.id();
    session
        .record(|session| {
            session.decisions.spans.insert(
                id.clone(),
                ChoiceRecord {
                    decision: Decision::Count,
                    rule_id: Some("I-USER-OVERRIDE".into()),
                    reason: Some("test".into()),
                    source: Source::Manual,
                },
            );
            Ok(())
        })
        .expect("record");

    let full = session.view();
    let detail = qcaa_core::pipeline::apply_detailed_with_ranges(
        &session.document,
        &session.decisions,
        &session.ranges,
    );
    let counts = qcaa_desktop::view::counts_from_detail(&session.document, &detail);
    assert_eq!(counts.total, full.counts.total);
    assert_eq!(counts.sections.len(), full.counts.sections.len());

    let (span, target_info) = qcaa_desktop::view::span_update(
        &session.document,
        &session.decisions,
        &session.ranges,
        &id,
    )
    .expect("delta");
    let expected = full
        .blocks
        .iter()
        .flat_map(|block| block.spans.iter())
        .find(|candidate| candidate.id == id)
        .expect("span in full view");
    assert_eq!(span.text, expected.text);
    assert_eq!(span.decision, expected.decision);
    assert_eq!(span.rule, expected.rule);
    assert_eq!(span.reason, expected.reason);
    assert_eq!(span.confidence, expected.confidence);
    assert_eq!(span.manual, expected.manual);
    assert_eq!(span.words, expected.words);

    match target_info {
        qcaa_desktop::view::UpdateTarget::Block {
            index,
            words,
            span_count,
        } => {
            let block = full.blocks.iter().find(|b| b.index == index).unwrap();
            assert_eq!(words, block.words);
            assert_eq!(span_count, block.span_count);
        }
        other => panic!("expected a block target, got {other:?}"),
    }

    // Same check for a table-cell span.
    let cell_span = session.document.tables[0]
        .iter_cells()
        .flat_map(|cell| cell.spans.iter())
        .next()
        .expect("a table span")
        .clone();
    let cell_id = cell_span.id();
    session
        .record(|session| {
            session.decisions.spans.insert(
                cell_id.clone(),
                ChoiceRecord {
                    decision: Decision::Count,
                    rule_id: Some("I-USER-OVERRIDE".into()),
                    reason: Some("test".into()),
                    source: Source::Manual,
                },
            );
            Ok(())
        })
        .expect("record table edit");
    let full = session.view();
    let (_, target_info) = qcaa_desktop::view::span_update(
        &session.document,
        &session.decisions,
        &session.ranges,
        &cell_id,
    )
    .expect("table delta");
    match target_info {
        qcaa_desktop::view::UpdateTarget::Table { index, words } => {
            let table = full.tables.iter().find(|t| t.index == index).unwrap();
            assert_eq!(words, table.words);
        }
        other => panic!("expected a table target, got {other:?}"),
    }
}

/// A no-op save must not corrupt or rewrite the document itself.
#[test]
fn saving_does_not_mutate_the_parsed_document() {
    let mut session = open_defaults();
    let before = session.document.clone();
    let path = std::env::temp_dir().join(format!("qcaa-session-noop-{}.json", std::process::id()));
    session.save(Some(&path)).expect("save");
    assert_eq!(session.document, before);
    assert_eq!(session.view().counts.total, 428);
    let _ = std::fs::remove_file(&path);
}
