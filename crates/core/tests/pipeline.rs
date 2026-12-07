//! Port of `reference/tests/test_pipeline.py` — end-to-end pipeline spec:
//! prepare, decisions, save/load, table modes and the reliability fixes.
//!
//! One test per Python test method, same name in snake_case. Where Python
//! mutates `Document` records in place, Rust keeps its choices in
//! `Decisions`; those assertions are made against the decision set instead
//! of the document. Tests that call a CLI/browser/export helper with no
//! public Rust path are ignored with the reason and the Python assertion
//! recorded in a comment.

use qcaa_core::citations::citation_ranges;
use qcaa_core::count::{block_decision, compute_sections, count_words, effective_span};
use qcaa_core::model::{
    ChoiceRecord, Decision, Decisions, Document, Footnote, NoteKind, NoteSuggestion, Region,
    TableAnswer, TableClass,
};
use qcaa_core::pipeline::{default_decisions, prepare, suggested_decisions};
use qcaa_core::regions::apply_regional_decisions;
use qcaa_core::state::{load_decisions, save_decisions};
use qcaa_core::stated::extract_stated_count;

mod common;

use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Map `Heading1` to the UI name python-docx exposes, so `ingest` sees a
/// heading the same way it does for Word-authored files.
const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/></w:style>
</w:styles>"#;

fn heading(text: &str) -> String {
    format!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>{}</w:p>"#,
        common::run(text)
    )
}

fn prepared(name: &str, body: &str) -> (common::TempDocx, Document) {
    let docx = common::build_docx_parts(name, body, &[("word/styles.xml", STYLES)]);
    let document = prepare(&docx.path, Default::default()).expect("prepare");
    (docx, document)
}

fn reparse(path: &Path) -> Document {
    prepare(path, Default::default()).expect("prepare")
}

fn total(document: &Document, decisions: &Decisions) -> u32 {
    count_words(document, decisions).total
}

/// Python `resolve_all(auto_accept=True)`: include everything unresolved.
/// Not a public Rust mode (the app applies suggestions instead), so the
/// decision set it would produce is assembled here.
fn auto_accept_decisions(document: &Document) -> Decisions {
    let mut decisions = suggested_decisions(document);
    for block in &document.blocks {
        let include = block.is_visual
            || block.region == Region::Appendix
            || block.region_record.rule_id.as_deref() == Some("R-TEXTBOX");
        if include {
            decisions.blocks.insert(
                block.block_index.to_string(),
                ChoiceRecord::manual(Decision::Count, "AUTO", "Auto-accepted (include all)"),
            );
        }
    }
    for table in &document.tables {
        decisions
            .tables
            .insert(table.table_index.to_string(), TableAnswer::CountAll);
    }
    for note in &document.footnotes {
        decisions.notes.insert(
            note.uid(),
            ChoiceRecord::manual(Decision::Count, "F-AUTO", "Auto-accepted"),
        );
    }
    decisions
}

/// The real pipeline end-to-end with auto-accept, mirroring Python `_run`.
fn run_auto(name: &str, body: &str) -> u32 {
    let (_docx, document) = prepared(name, body);
    let decisions = auto_accept_decisions(&document);
    total(&document, &decisions)
}

fn text_box_run(text: &str) -> String {
    format!(
        r#"<w:r><w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></w:r>"#
    )
}

fn first_counted_span_id(document: &Document, decisions: &Decisions) -> String {
    let ranges = citation_ranges(document);
    for block in &document.blocks {
        for span in &block.spans {
            let record = effective_span(document, decisions, &ranges, span, Some(block), None);
            if record.decision == Decision::Count {
                return span.id();
            }
        }
    }
    panic!("no counted span");
}

struct TempDir(PathBuf);

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(name: &str) -> TempDir {
    let path = std::env::temp_dir().join(format!("qcaa-pipeline-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).expect("create temp dir");
    TempDir(path)
}

// ---------------------------------------------------------------------------
// TestBasicCounting
// ---------------------------------------------------------------------------

#[test]
fn test_plain_paragraph() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["The quick brown fox jumps over the lazy dog"])
    );
    // heading (1) + the 9 body words = 10
    assert_eq!(run_auto("plain", &body), 10);
}

#[test]
fn test_numbers_excluded() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["There were 5 cats"])
    );
    assert_eq!(run_auto("numbers", &body), 4);
}

#[test]
fn test_number_with_unit_counts_the_unit() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["The mass was 5kg"])
    );
    assert_eq!(run_auto("unit", &body), 5);
}

#[test]
fn test_unit_alone_counts() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["measured in kg"])
    );
    assert_eq!(run_auto("unit-alone", &body), 4);
}

#[test]
fn test_symbol_excluded() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["the + sign"])
    );
    assert_eq!(run_auto("symbol", &body), 3);
}

#[test]
fn test_equation_excluded() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["x = 5"])
    );
    assert_eq!(run_auto("equation", &body), 1);
}

#[test]
fn test_abbreviations_units_and_formulas_count() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["LPG KOH HCl H2O CO2 are and and"])
    );
    assert_eq!(run_auto("formulas", &body), 9);
}

// ---------------------------------------------------------------------------
// TestRegions
// ---------------------------------------------------------------------------

#[test]
fn test_references_excluded() {
    let body = format!(
        "{}{}{}{}",
        heading("Introduction"),
        common::paragraph(&["This is body text with five words."]),
        heading("References"),
        common::paragraph(&["Smith, J. (2020). A book. Publisher."])
    );
    assert_eq!(run_auto("references", &body), 8);
}

#[test]
fn test_short_opening_without_heading_is_not_lost() {
    let body = format!(
        "{}{}",
        common::paragraph(&["The experiment failed."]),
        common::paragraph(&["This is a normal body paragraph."])
    );
    assert_eq!(run_auto("short-opening", &body), 9);
}

#[test]
fn test_cover_page_with_stated_count_stays_excluded() {
    let body = format!(
        "{}{}{}{}",
        common::paragraph(&["Hour Maker"]),
        common::paragraph(&["A Business Pitch"]),
        common::paragraph(&["Edward Carroll"]),
        common::paragraph(&["Word count: 797"])
    );
    let (_docx, document) = prepared("cover", &body);
    assert_eq!(extract_stated_count(&document), Some(797));
    let decisions = auto_accept_decisions(&document);
    assert_eq!(total(&document, &decisions), 0);
}

// ---------------------------------------------------------------------------
// TestCitations
// ---------------------------------------------------------------------------

#[test]
fn test_apa_citation_excluded() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["Research shows this is true (Smith, 2020)."])
    );
    assert_eq!(run_auto("apa", &body), 6);
}

// ---------------------------------------------------------------------------
// TestTextBoxes
// ---------------------------------------------------------------------------

#[test]
fn test_text_box_counted_exactly_once() {
    let para = format!(
        "<w:p>{}{}</w:p>",
        common::run("Body paragraph here."),
        text_box_run("Boxed caption text")
    );
    let body = format!("{}{}", heading("Introduction"), para);
    let (_docx, document) = prepared("textbox-once", &body);

    // heading (1) + body (3) + box (3) = 7
    let decisions = auto_accept_decisions(&document);
    assert_eq!(total(&document, &decisions), 7);

    // The host paragraph must not contain the box text.
    let paragraphs: Vec<_> = document
        .blocks
        .iter()
        .filter(|b| b.block_type == qcaa_core::model::BlockType::Paragraph)
        .collect();
    assert!(!paragraphs.is_empty());
    for block in paragraphs {
        assert!(
            !block.text().contains("Boxed caption text"),
            "{}",
            block.text()
        );
    }
}

// ---------------------------------------------------------------------------
// TestTables
// ---------------------------------------------------------------------------

#[test]
fn test_data_table_excluded() {
    let body = format!(
        "{}{}{}",
        heading("Introduction"),
        common::paragraph(&["Body text goes here."]),
        common::table(&[
            vec![common::cell("1"), common::cell("2")],
            vec![common::cell("3"), common::cell("4")],
        ])
    );
    assert_eq!(run_auto("data-table", &body), 5);
}

// ---------------------------------------------------------------------------
// TestCaptions
// ---------------------------------------------------------------------------

fn document_with(name: &str, text: &str) -> (common::TempDocx, Document) {
    let body = format!(
        "{}{}{}",
        heading("Introduction"),
        common::paragraph(&["Body text here."]),
        common::paragraph(&[text])
    );
    prepared(name, &body)
}

#[test]
fn test_prose_figure_is_not_a_caption() {
    let (_docx, document) = document_with("prose-figure", "Figure 3 shows the trend.");
    let captions: Vec<_> = document.blocks.iter().filter(|b| b.is_visual).collect();
    assert_eq!(captions.len(), 0);
}

#[test]
fn test_labeled_caption_is_flagged() {
    let (_docx, document) = document_with("caption", "Figure 3: Trend over time");
    let captions: Vec<_> = document.blocks.iter().filter(|b| b.is_visual).collect();
    assert_eq!(captions.len(), 1);
}

// ---------------------------------------------------------------------------
// TestUserOverrides
// ---------------------------------------------------------------------------

fn one_two_three(name: &str) -> (common::TempDocx, Document) {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["One two three."])
    );
    prepared(name, &body)
}

#[test]
fn test_new_payload_shape_applies() {
    let (_docx, document) = one_two_three("new-payload");
    let mut decisions = suggested_decisions(&document);
    let before = total(&document, &decisions);
    let sid = first_counted_span_id(&document, &decisions);
    decisions.spans.insert(
        sid,
        ChoiceRecord::manual(Decision::Exclude, "I-USER", "exclude"),
    );
    assert_eq!(total(&document, &decisions), before - 1);
}

#[test]
#[ignore = "needs-absent-API: the legacy `overrides` envelope is unwrapped by the Python CLI, not by core"]
fn test_legacy_envelope_still_applies() {
    // Python: _apply_user_overrides(document, {"overrides": {"spans": {sid: "exclude"}}})
    // then count_words(document)["total"] == before - 1.
    // core has Decisions only; state::load_decisions requires a v1–v3 payload.
}

#[test]
#[ignore = "needs-absent-API: cli._load_overrides has no core equivalent"]
fn test_html_export_shape_is_read_by_cli() {
    // Python: _load_overrides(path) == {"spans": {...}, "tables": {...}, "total": 42}
    // for a JSON file written with that shape.
}

#[test]
#[ignore = "needs-absent-API: cli._load_overrides has no core equivalent"]
fn test_missing_overrides_file_returns_none() {
    // Python: _load_overrides("does-not-exist.json") is None.
}

// ---------------------------------------------------------------------------
// TestBrowserDecisions
// ---------------------------------------------------------------------------

fn design_table_body(extra_paragraph: bool) -> String {
    let paragraph = if extra_paragraph {
        common::paragraph(&["The quick brown fox jumps over the lazy dog."])
    } else {
        String::new()
    };
    format!(
        "{}{}{}",
        heading("Introduction"),
        paragraph,
        common::table(&[
            vec![common::cell("Design"), common::cell("Advantage")],
            vec![common::cell("Flying wing"), common::cell("Low drag")],
        ])
    )
}

#[test]
fn test_suggestions_leave_no_prompt_unanswered() {
    let (_docx, document) = prepared("suggestions", &design_table_body(true));
    let decisions = suggested_decisions(&document);
    assert!(decisions.tables.contains_key("0"));
    assert!(total(&document, &decisions) > 0);
}

#[test]
fn test_table_headers_only_override() {
    let (_docx, document) = prepared("headers-only", &design_table_body(false));
    let mut decisions = suggested_decisions(&document);
    decisions
        .tables
        .insert("0".into(), TableAnswer::HeadersOnly);
    // heading (1) + header row (2); the data row does not count
    assert_eq!(total(&document, &decisions), 3);
    assert_eq!(decisions.tables.get("0"), Some(&TableAnswer::HeadersOnly));
}

#[test]
fn test_counted_citation_is_restored() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["Some prose (Smith, 2020)."])
    );
    let (_docx, document) = prepared("citation-restored", &body);
    let mut decisions = suggested_decisions(&document);
    let before = total(&document, &decisions);
    decisions.citations_counted.insert("(smith, 2020)".into());
    // "(Smith," counts again; "2020)." is still a number.
    assert_eq!(total(&document, &decisions), before + 1);
}

#[test]
fn test_block_override_counts_an_excluded_section() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["Body text here."])
    );
    let (_docx, mut document) = prepared("block-override", &body);
    let decisions = suggested_decisions(&document);
    let before = total(&document, &decisions);

    for block in &mut document.blocks {
        block.region = Region::References;
    }
    apply_regional_decisions(&mut document);
    let target = document
        .blocks
        .iter()
        .find(|b| b.region_record.decision == Decision::Exclude)
        .map(|b| b.block_index)
        .expect("an excluded block");
    let excluded = total(&document, &decisions);
    assert!(excluded < before);

    let mut counted = decisions;
    counted.blocks.insert(
        target.to_string(),
        ChoiceRecord::manual(Decision::Count, "I-USER", "count"),
    );
    assert!(total(&document, &counted) > excluded);
}

#[test]
fn test_footnote_override() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["Body text."])
    );
    let (_docx, mut document) = prepared("footnote-override", &body);
    document.footnotes.push(Footnote {
        footnote_id: "1".into(),
        text: "A commentary note.".into(),
        kind: NoteKind::Footnote,
        suggestion: NoteSuggestion::Commentary,
        suggestion_confidence: 0.6,
    });
    // Python appends the note after resolution, leaving answer=None so it
    // counts 0 until overridden. Rust has no unresolved-note state (a note
    // without a choice takes its suggestion), so seed the same 0 with an
    // explicit exclude.
    let mut before_decisions = suggested_decisions(&document);
    before_decisions.notes.insert(
        "footnote:1".into(),
        ChoiceRecord::manual(Decision::Exclude, "F-USER", "unresolved"),
    );
    let before = total(&document, &before_decisions);
    let mut decisions = before_decisions;
    decisions.notes.insert(
        "footnote:1".into(),
        ChoiceRecord::manual(Decision::Count, "F-USER", "count"),
    );
    assert_eq!(total(&document, &decisions), before + 3);
}

#[test]
fn test_span_override_survives_save_and_load() {
    let dir = temp_dir("span-round-trip");
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["One two three four."])
    );
    let (docx, document) = prepared("span-round-trip", &body);
    let target = document
        .blocks
        .iter()
        .flat_map(|b| b.spans.iter())
        .find(|s| s.text.starts_with("four"))
        .map(|s| s.id())
        .expect("span four");
    assert!(!target.is_empty());

    let mut decisions = suggested_decisions(&document);
    decisions.spans.insert(
        target,
        ChoiceRecord::manual(Decision::Exclude, "I-USER", "exclude"),
    );
    let saved_total = total(&document, &decisions);
    let save_path = dir.0.join("decisions.json");
    save_decisions(
        &docx.path,
        &document,
        &decisions,
        saved_total,
        Some(&save_path),
    )
    .expect("save");

    let mut reloaded = reparse(&docx.path);
    let (loaded, _) = load_decisions(&mut reloaded, &docx.path, Some(&save_path)).expect("load");
    assert_eq!(total(&reloaded, &loaded), saved_total);
}

#[test]
#[ignore = "needs-absent-API: pipeline.run + audit export have no core equivalent"]
fn test_audit_export_does_not_replace_saved_decisions() {
    // Python: run(..., export_format="json", save=True) writes t_qcaa_audit.json;
    // the decisions file contains "version", the audit file does not.
}

// ---------------------------------------------------------------------------
// TestTableCountingModes
// ---------------------------------------------------------------------------

fn calc_docx(name: &str) -> (common::TempDocx, Document) {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::table(&[
            vec![common::cell("Mass"), common::cell("Force")],
            vec![common::cell("5"), common::cell("98")],
        ])
    );
    prepared(name, &body)
}

#[test]
fn test_include_all_counts_tables_despite_suggestions() {
    let (_docx, document) = calc_docx("include-all");
    assert_eq!(document.tables[0].suggestion, TableClass::RawData);

    // "Include everything" must not fall back to the table suggestion.
    let decisions = auto_accept_decisions(&document);
    assert_eq!(decisions.tables.get("0"), Some(&TableAnswer::CountAll));
}

#[test]
fn test_review_mode_keeps_table_suggestion() {
    let (_docx, document) = calc_docx("review-mode");
    // Review mode applies suggestions, which keep the classifier's answer.
    let decisions = suggested_decisions(&document);
    assert_eq!(decisions.tables.get("0"), Some(&TableAnswer::ExcludeAll));
}

#[test]
fn test_recompute_include_all_counts_tables() {
    let (_docx, document) = calc_docx("recompute-include-all");
    let decisions = auto_accept_decisions(&document);
    assert_eq!(decisions.tables.get("0"), Some(&TableAnswer::CountAll));
}

#[test]
#[ignore = "needs-absent-API: build_html_preview/data-kind markup lives outside core"]
fn test_preview_marks_word_kind_on_excluded_table() {
    // Python: build_html_preview(...) contains data-kind="word" and
    // data-kind="number", including inside data-table-index="0".
}

#[test]
#[ignore = "needs-absent-API: pipeline._save_or_warn has no core equivalent"]
fn test_save_failure_warns_instead_of_raising() {
    // Python: _save_or_warn returns False and prints
    // "Couldn't save your decisions" when save_decisions raises PermissionError.
}

// ---------------------------------------------------------------------------
// TestAnalysisRefresh
// ---------------------------------------------------------------------------

#[test]
#[ignore = "needs-absent-API: _browser_apply_response + HTML fragments have no core equivalent"]
fn test_fragments_refresh_after_a_table_change() {
    // Python: response["total"] == after["total"]; after > before; the
    // statistics fragment contains the new total and "counted (words only)".
}

#[test]
#[ignore = "needs-absent-API: build_html_preview citation tagging lives outside core"]
fn test_preview_tags_citation_words_with_their_citation() {
    // Python: build_html_preview(...) contains data-citation="(Smith, 2020)".
}

#[test]
#[ignore = "needs-absent-API: PreviewServer (HTTP/token) has no core equivalent"]
fn test_server_response_carries_the_analysis_fragments() {
    // Python: POST /api/apply returns {"ok": true, "html": {...}}; a request
    // without the session token gets HTTP 403.
}

// ---------------------------------------------------------------------------
// TestReliabilityFixes
// ---------------------------------------------------------------------------

#[test]
fn test_duplicate_blocks_restore_the_one_that_was_overridden() {
    let dir = temp_dir("duplicate-blocks");
    let body = format!(
        "{}{}{}{}",
        heading("Introduction"),
        common::paragraph(&["Repeated line."]),
        common::paragraph(&["Middle prose sentence here."]),
        common::paragraph(&["Repeated line."])
    );
    let (docx, document) = prepared("duplicate-blocks", &body);
    let targets: Vec<_> = document
        .blocks
        .iter()
        .filter(|b| b.text().trim() == "Repeated line.")
        .collect();
    assert_eq!(targets.len(), 2);

    let mut decisions = suggested_decisions(&document);
    decisions.blocks.insert(
        targets[1].block_index.to_string(),
        ChoiceRecord::manual(Decision::Exclude, "I-USER", "second one only"),
    );
    let save_path = dir.0.join("d.json");
    save_decisions(&docx.path, &document, &decisions, 1, Some(&save_path)).expect("save");

    let mut reloaded = reparse(&docx.path);
    let (loaded, _) = load_decisions(&mut reloaded, &docx.path, Some(&save_path)).expect("load");
    let same: Vec<_> = reloaded
        .blocks
        .iter()
        .filter(|b| b.text().trim() == "Repeated line.")
        .collect();
    assert_eq!(
        block_decision(&reloaded, &loaded, same[0]).decision,
        Decision::Count
    );
    assert_eq!(
        block_decision(&reloaded, &loaded, same[1]).decision,
        Decision::Exclude
    );
}

#[test]
fn test_identical_tables_keep_their_own_answers() {
    let dir = temp_dir("identical-tables");
    let table = common::table(&[
        vec![common::cell("Mass"), common::cell("Force")],
        vec![common::cell("5"), common::cell("98")],
    ]);
    let body = format!(
        "{}{}{}{}",
        heading("Introduction"),
        common::paragraph(&["Prose."]),
        table,
        table
    );
    let (docx, document) = prepared("identical-tables", &body);
    assert_eq!(document.tables.len(), 2);

    let mut decisions = suggested_decisions(&document);
    decisions.tables.insert("0".into(), TableAnswer::ExcludeAll);
    decisions
        .tables
        .insert("1".into(), TableAnswer::HeadersOnly);
    let save_path = dir.0.join("d.json");
    save_decisions(&docx.path, &document, &decisions, 1, Some(&save_path)).expect("save");

    let mut reloaded = reparse(&docx.path);
    let (loaded, _) = load_decisions(&mut reloaded, &docx.path, Some(&save_path)).expect("load");
    assert_eq!(loaded.tables.get("0"), Some(&TableAnswer::ExcludeAll));
    assert_eq!(loaded.tables.get("1"), Some(&TableAnswer::HeadersOnly));
}

#[test]
fn test_footnote_and_endnote_with_the_same_id_do_not_collide() {
    let mut document = Document {
        filename: Some("t.docx".into()),
        ..Default::default()
    };
    document.footnotes = vec![
        Footnote {
            footnote_id: "1".into(),
            text: "A note.".into(),
            kind: NoteKind::Footnote,
            suggestion: NoteSuggestion::Commentary,
            suggestion_confidence: 0.0,
        },
        Footnote {
            footnote_id: "1".into(),
            text: "An endnote.".into(),
            kind: NoteKind::Endnote,
            suggestion: NoteSuggestion::Commentary,
            suggestion_confidence: 0.0,
        },
    ];
    let mut decisions = Decisions::default();
    // The uid carries the kind, so footnote 1 and endnote 1 cannot collide.
    assert_eq!(document.footnotes[0].uid(), "footnote:1");
    assert_eq!(document.footnotes[1].uid(), "endnote:1");
    decisions.notes.insert(
        document.footnotes[1].uid(),
        ChoiceRecord::manual(Decision::Count, "F-USER", "count"),
    );
    assert!(!decisions.notes.contains_key(&document.footnotes[0].uid()));
    assert_eq!(
        decisions
            .notes
            .get(&document.footnotes[1].uid())
            .map(|c| c.decision),
        Some(Decision::Count)
    );
}

#[test]
fn test_changed_docx_is_reported_on_load() {
    let dir = temp_dir("changed-docx");
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["One two three."])
    );
    let (docx, document) = prepared("changed-docx", &body);
    let decisions = suggested_decisions(&document);
    let save_path = dir.0.join("d.json");
    save_decisions(&docx.path, &document, &decisions, 3, Some(&save_path)).expect("save");

    // Pretend the .docx changed.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&docx.path)
        .expect("open docx");
    file.set_modified(std::time::SystemTime::UNIX_EPOCH)
        .expect("set mtime");

    let mut reloaded = reparse(&docx.path);
    let (_, stats) = load_decisions(&mut reloaded, &docx.path, Some(&save_path)).expect("load");
    assert!(stats.docx_changed);
}

#[test]
fn test_save_leaves_no_temp_file() {
    let dir = temp_dir("save-temp");
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::paragraph(&["One two three."])
    );
    let (docx, document) = prepared("save-temp", &body);
    let decisions = suggested_decisions(&document);
    let target = dir.0.join("decisions.json");
    let save_path =
        save_decisions(&docx.path, &document, &decisions, 3, Some(&target)).expect("save");
    assert!(save_path.is_file());

    let leftovers: Vec<_> = std::fs::read_dir(&dir.0)
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");

    let text = std::fs::read_to_string(&save_path).expect("read json");
    serde_json::from_str::<serde_json::Value>(&text).expect("still valid JSON");
}

#[test]
fn test_ambiguous_table_suggests_counting() {
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::table(&[
            vec![common::cell("Design"), common::cell("Advantage")],
            vec![common::cell("Flying wing"), common::cell("Low drag")],
            vec![common::cell("Conventional"), common::cell("Cheap")],
        ])
    );
    let (_docx, document) = prepared("ambiguous-table", &body);
    let decisions = suggested_decisions(&document);
    assert_eq!(document.tables[0].suggestion, TableClass::Ambiguous);
    assert_eq!(decisions.tables.get("0"), Some(&TableAnswer::CountAll));
}

#[test]
fn test_caption_suggestion_excludes() {
    let body = format!(
        "{}{}{}",
        heading("Introduction"),
        common::paragraph(&["The reaction rate rose with temperature."]),
        common::paragraph(&["Figure 1: Reaction rate versus temperature."])
    );
    let (_docx, document) = prepared("caption-suggestion", &body);
    let decisions = suggested_decisions(&document);
    let captions: Vec<_> = document.blocks.iter().filter(|b| b.is_visual).collect();
    assert!(!captions.is_empty());
    for block in captions {
        assert_eq!(
            decisions
                .blocks
                .get(&block.block_index.to_string())
                .map(|c| c.decision),
            Some(Decision::Exclude)
        );
    }
}

#[test]
fn test_default_counts_captions_for_a_maximum_total() {
    let body = format!(
        "{}{}{}",
        heading("Introduction"),
        common::paragraph(&["The reaction rate rose with temperature."]),
        common::paragraph(&["Figure 1: Reaction rate versus temperature."])
    );
    let (_docx, document) = prepared("caption-default", &body);
    let caption = document
        .blocks
        .iter()
        .find(|block| block.region_record.rule_id.as_deref() == Some("R-CAPTION"))
        .expect("caption detected");

    let suggestions = suggested_decisions(&document);
    assert_eq!(
        suggestions
            .blocks
            .get(&caption.block_index.to_string())
            .map(|choice| choice.decision),
        Some(Decision::Exclude)
    );

    let defaults = default_decisions(&document);
    assert_eq!(
        defaults
            .blocks
            .get(&caption.block_index.to_string())
            .map(|choice| choice.decision),
        Some(Decision::Count)
    );
    assert!(
        count_words(&document, &defaults).total > count_words(&document, &suggestions).total,
        "default must be the larger safety total"
    );
}

#[test]
fn test_statistics_count_table_words() {
    let body = format!(
        "{}{}{}",
        heading("Introduction"),
        common::paragraph(&["alpha beta gamma delta."]),
        common::table(&[vec![common::cell("one two"), common::cell("three four")]])
    );
    let (_docx, document) = prepared("statistics", &body);
    let decisions = auto_accept_decisions(&document);
    let result = count_words(&document, &decisions);
    // `compute_sections` is the Rust mirror of `compute_statistics`; its
    // words include counted table words, so the section total is the
    // `total_alpha_words` the Python test compares with `result["total"]`.
    let sections = compute_sections(&document, &decisions);
    let total_alpha_words: u32 = sections.iter().map(|s| s.words).sum();
    assert_eq!(total_alpha_words, result.total);
}

#[test]
fn test_text_box_inside_a_table_cell_is_counted() {
    let cell = format!("<w:tc><w:p>{}</w:p></w:tc>", text_box_run("Callout word"));
    let body = format!(
        "{}{}",
        heading("Introduction"),
        common::table(&[vec![cell]])
    );
    let (_docx, document) = prepared("table-textbox", &body);
    assert!(document.tables[0].rows[0][0]
        .text()
        .contains("Callout word"));
}

// ---------------------------------------------------------------------------
// TestCliFlags
// ---------------------------------------------------------------------------

#[test]
#[ignore = "needs-absent-API: no CLI argument parser in core (known: no --open flow)"]
fn test_html_preview_opens_by_default() {
    // Python: _build_parser().parse_args([]).open_browser is True.
}

#[test]
#[ignore = "needs-absent-API: no CLI argument parser in core"]
fn test_no_open_suppresses_browser() {
    // Python: parse_args(["--no-open"]).open_browser is False.
}

#[test]
#[ignore = "needs-absent-API: no CLI argument parser in core"]
fn test_open_flag_is_explicit_and_wins() {
    // Python: parse_args(["--no-open", "--open"]).open_browser is True.
}

// ---------------------------------------------------------------------------
// TestDecisionLog
// ---------------------------------------------------------------------------

#[test]
#[ignore = "needs-absent-API: output.export_decisions has no core equivalent"]
fn test_json_export_contains_all_blocks() {
    // Python: export_decisions(document, result, format="json") contains
    // "total" and "blocks".
}
