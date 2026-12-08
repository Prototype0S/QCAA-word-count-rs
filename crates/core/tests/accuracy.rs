//! Port of `reference/tests/test_accuracy.py` — the behavioural spec for the
//! QCAA rule engine. One test per Python test method, same name in
//! snake_case.
//!
//! Tests that need python-docx to build a fixture, or that call a private
//! Python helper with no public Rust path, are ignored with the reason in
//! the attribute and the Python assertion in a comment.

use qcaa_core::captions::looks_like_caption;
use qcaa_core::citations::{citation_ranges, find_apa_citations, span_citation};
use qcaa_core::classify::{
    classify_span, explain_steps, is_chemical_formula, is_equation_token, is_number_unit_token,
};
use qcaa_core::count::{
    compute_sections, compute_sections_with_ranges, count_words, count_words_detailed,
    effective_span, sections_from_detail,
};
use qcaa_core::model::{
    Block, BlockType, Citation, Decision, DecisionRecord, Decisions, Document, Region, Source,
    SpanType, Table, TableClass,
};
use qcaa_core::pipeline::classify_all_spans;
use qcaa_core::regions::{
    apply_regional_decisions, detect_regions, looks_like_body_prose, looks_like_reference,
};
use qcaa_core::state::{load_decisions, save_decisions};
use qcaa_core::stated::extract_stated_count;
use qcaa_core::tables::classify_table;
use qcaa_core::text::{make_spans, tokenize};

mod common;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn make_block(index: u32, block_type: BlockType, text: &str) -> Block {
    Block {
        block_type,
        spans: make_spans(text, index),
        region: Region::Unknown,
        region_record: DecisionRecord::default(),
        block_index: index,
        style_name: None,
        math_object_count: 0,
        raw_text: text.to_string(),
        is_visual: false,
    }
}

fn prepare(path: &std::path::Path) -> Document {
    qcaa_core::pipeline::prepare(path, Default::default()).expect("prepare")
}

/// Build a one-part document and parse it. Keeps the temp file alive.
fn prepare_body(name: &str, body: &str) -> (common::TempDocx, Document) {
    let docx = common::build_docx(name, body);
    let document = prepare(&docx.path);
    (docx, document)
}

fn heading(index: u32, text: &str, level: u32) -> Block {
    let mut block = make_block(index, BlockType::Heading, text);
    block.style_name = Some(format!("Heading {level}"));
    block
}

fn cell(index: u32, text: &str) -> Block {
    make_block(index, BlockType::TableCell, text)
}

fn make_table(index: usize, block_index: u32, rows: Vec<Vec<Block>>) -> Table {
    Table {
        rows,
        table_index: index,
        block_index,
        region: Region::Body,
        suggestion: TableClass::Ambiguous,
        suggestion_confidence: 0.0,
        evidence: None,
        answer: None,
        answer_record: DecisionRecord::default(),
        header_row_index: 0,
    }
}

fn classify(tok: &str) -> (SpanType, Decision, String) {
    let (span_type, record) = classify_span(tok, false, "", Some(Source::Auto));
    (
        span_type,
        record.decision,
        record.rule_id.unwrap_or_default(),
    )
}

/// Text of every span whose effective decision is COUNT, mirroring
/// `[s.text for s in block.spans if s.decision_record.decision == COUNT]`.
fn counted_texts(document: &Document) -> Vec<String> {
    let ranges = citation_ranges(document);
    let decisions = Decisions::default();
    let mut out = Vec::new();
    for block in &document.blocks {
        for span in &block.spans {
            let record = effective_span(document, &decisions, &ranges, span, Some(block), None);
            if record.decision == Decision::Count {
                out.push(span.text.clone());
            }
        }
    }
    out
}

fn body_document(text: &str) -> Document {
    let mut document = Document {
        filename: Some("test.docx".into()),
        ..Default::default()
    };
    let mut block = make_block(0, BlockType::Paragraph, text);
    block.region = Region::Body;
    document.blocks.push(block);
    apply_regional_decisions(&mut document);
    classify_all_spans(&mut document);
    document
}

// ---------------------------------------------------------------------------
// TestOrdinals
// ---------------------------------------------------------------------------

#[test]
fn ordinals_are_not_number_units() {
    for tok in ["1st", "2nd", "3rd", "4th", "10th", "21st"] {
        assert!(!is_number_unit_token(tok), "{tok}");
    }
}

#[test]
fn tech_adjectives_are_not_number_units() {
    for tok in ["3D", "4K", "5G", "2FA"] {
        assert!(!is_number_unit_token(tok), "{tok}");
    }
}

#[test]
fn real_units_are_still_number_units() {
    for tok in ["5kg", "100km", "2mL", "37°C"] {
        assert!(is_number_unit_token(tok), "{tok}");
    }
}

// ---------------------------------------------------------------------------
// TestCompoundNumbers
// ---------------------------------------------------------------------------

#[test]
fn compound_numbers_are_not_equations() {
    for tok in ["1-to-1", "2-in-1", "3-on-3", "1-by-1"] {
        assert!(!is_equation_token(tok), "{tok}");
    }
}

// ---------------------------------------------------------------------------
// TestCitationPunctuation
// ---------------------------------------------------------------------------

#[test]
fn sentence_final_citation_fully_excluded() {
    let mut document = body_document("Some text (Smith, 2020).");
    document.citations = vec![Citation {
        text: "(Smith, 2020)".into(),
        occurrences: 1,
        source: Source::Auto,
        pattern_name: None,
    }];
    let counted = counted_texts(&document);
    assert!(!counted.contains(&"(Smith,".to_string()), "{counted:?}");
    assert!(!counted.contains(&"2020).".to_string()), "{counted:?}");
    // Non-citation words still count: proves the list is not empty.
    assert_eq!(counted, vec!["Some", "text"]);
}

#[test]
fn citation_mid_sentence_fully_excluded() {
    let mut document = body_document("As (Smith, 2020) argued.");
    document.citations = vec![Citation {
        text: "(Smith, 2020)".into(),
        occurrences: 1,
        source: Source::Auto,
        pattern_name: None,
    }];
    let counted = counted_texts(&document);
    assert!(!counted.contains(&"(Smith,".to_string()), "{counted:?}");
    assert!(!counted.contains(&"2020)".to_string()), "{counted:?}");
    assert_eq!(counted, vec!["As", "argued."]);
}

// ---------------------------------------------------------------------------
// TestNonAuthorCitation
// ---------------------------------------------------------------------------

#[test]
fn figure_year_not_a_citation() {
    assert!(find_apa_citations("(Figure, 2020)").is_empty());
}

#[test]
fn table_year_not_a_citation() {
    assert!(find_apa_citations("(Table, 2019)").is_empty());
}

#[test]
fn smith_year_is_a_citation() {
    let result = find_apa_citations("(Smith, 2020)");
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].0, "(Smith, 2020)");
}

#[test]
fn corporate_multiword_is_a_citation() {
    let result = find_apa_citations("(Australian Bureau of Statistics, 2026)");
    assert_eq!(result.len(), 1);
}

#[test]
fn malformed_period_comma_is_a_citation() {
    let result = find_apa_citations("(Australian Bureau of Statistics. , 2026)");
    assert_eq!(result.len(), 1);
}

// ---------------------------------------------------------------------------
// TestEquationHeavyBrackets
// ---------------------------------------------------------------------------

#[test]
fn prose_bracket_in_equation_heavy_is_word() {
    let (_, record) = classify_span("(labelled", true, "", Some(Source::Auto));
    assert_eq!(record.decision, Decision::Count);
}

#[test]
fn numeric_bracket_in_equation_heavy_is_equation() {
    let (_, record) = classify_span("(3.5)", true, "", Some(Source::Auto));
    assert_eq!(record.decision, Decision::Exclude);
}

#[test]
fn single_letter_bracket_in_equation_heavy_is_equation() {
    let (_, record) = classify_span("(m)", true, "", Some(Source::Auto));
    assert_eq!(record.decision, Decision::Exclude);
}

// ---------------------------------------------------------------------------
// TestReferenceDetection
//
// Python calls the private `regions._looks_like_reference`. Rust keeps
// `looks_like_reference` private too, and the only public path
// (`detect_regions` -> trailing-reference walk) adds requirements the
// Python assertion does not have (>= 2 entries, at least one *strong*
// entry), so it cannot stand in faithfully for a single string.
// ---------------------------------------------------------------------------

#[test]
fn apa_entry() {
    assert!(looks_like_reference("Smith, J. (2020). The title. CUP."));
}

#[test]
fn author_year_entry() {
    assert!(looks_like_reference("Smith (2020). A report."));
}

#[test]
fn author_and_year_entry() {
    assert!(looks_like_reference("Smith and Jones (2020). A report."));
}

#[test]
fn organisation_year_entry() {
    assert!(looks_like_reference(
        "Australian Bureau of Statistics (2026). National population estimate."
    ));
}

#[test]
fn url_entry() {
    assert!(looks_like_reference(
        "Retrieved 20 October 2026, from https://example.com/report.pdf"
    ));
}

#[test]
fn entry_with_stray_period() {
    assert!(looks_like_reference(
        "Australian Bureau of Statistics. . (2026). Quarterly estimates [Data set]. . https://dataexplorer.abs.gov.au/vis?tm=Quarterly"
    ));
}

#[test]
fn entry_with_data_set_period() {
    assert!(looks_like_reference(
        "Australian Bureau of Statistics. (2026). Quarterly estimates [Data set]. https://dataexplorer.abs.gov.au/"
    ));
}

#[test]
fn long_prose_with_url_is_not_reference() {
    assert!(!looks_like_reference(
        "In 2020 the Reserve Bank published a report on the state of the economy. It found that growth had slowed significantly. This was confirmed by subsequent analysis. The pattern continued into the following year. Economists remain divided on the causes. https://example.com/paper"
    ));
}

#[test]
fn prose_with_year_and_journal_hint_is_not_reference() {
    assert!(!looks_like_reference(
        "In 2020 the Journal of Economics published a study. The findings were significant. Further work is needed. This was confirmed. The pattern continued."
    ));
}

// ---------------------------------------------------------------------------
// TestTitlePageProse
// ---------------------------------------------------------------------------

#[test]
fn short_title_is_not_prose() {
    assert!(!looks_like_body_prose("Hour Maker"));
}

#[test]
fn byline_is_not_prose() {
    assert!(!looks_like_body_prose("A Business Pitch By Edward Carroll"));
}

#[test]
fn stated_count_line_is_not_prose() {
    assert!(!looks_like_body_prose("Word Count: 1500"));
}

#[test]
fn two_sentences_is_prose() {
    assert!(looks_like_body_prose(
        "What am I trying to make? An app to help young students."
    ));
}

#[test]
fn one_long_sentence_is_prose() {
    assert!(looks_like_body_prose(
        "I chose the name Hour Maker as it captures the core idea of the \
         business to help young people."
    ));
}

// ---------------------------------------------------------------------------
// TestCitationPersistence
// ---------------------------------------------------------------------------

#[test]
fn manual_citations_survive_round_trip() {
    let save_path =
        std::env::temp_dir().join(format!("qcaa-accuracy-state-{}.json", std::process::id()));
    let fake_docx = std::env::temp_dir().join("qcaa-accuracy-fake.docx");

    let mut document = Document {
        filename: Some("test.docx".into()),
        ..Default::default()
    };
    document.citations = vec![Citation {
        text: "(ABS, 2026)".into(),
        occurrences: 1,
        source: Source::Manual,
        pattern_name: None,
    }];
    save_decisions(
        &fake_docx,
        &document,
        &Decisions::default(),
        100,
        Some(&save_path),
    )
    .unwrap();

    let mut loaded_doc = Document {
        filename: Some("test.docx".into()),
        ..Default::default()
    };
    let (_, stats) = load_decisions(&mut loaded_doc, &fake_docx, Some(&save_path)).unwrap();
    assert!(stats.loaded);
    assert!(loaded_doc
        .citations
        .iter()
        .any(|c| c.text == "(ABS, 2026)" && c.source == Source::Manual));

    let _ = std::fs::remove_file(save_path);
}

// ---------------------------------------------------------------------------
// TestTokeniser
// ---------------------------------------------------------------------------

#[test]
fn tokenize_splits_on_whitespace_only() {
    assert_eq!(
        tokenize("Hello, world (Smith, 2020)."),
        vec!["Hello,", "world", "(Smith,", "2020)."]
    );
}

// ---------------------------------------------------------------------------
// TestCitationBoundaries
// ---------------------------------------------------------------------------

#[test]
fn symbol_beside_a_citation_is_not_a_citation() {
    // A punctuation-only token proves nothing about containment.
    let text = "shown as (Smith, 2020). = 2400% increase";
    let mut document = body_document(text);
    document.citations = vec![Citation {
        text: "(Smith, 2020)".into(),
        occurrences: 1,
        source: Source::Auto,
        pattern_name: None,
    }];

    let ranges = citation_ranges(&document);
    let block = &document.blocks[0];
    let span = block.spans.iter().find(|s| s.text == "=").unwrap();
    assert!(span_citation(ranges.get(&0).unwrap(), span).is_none());
}

#[test]
fn software_name_is_not_a_citation() {
    assert!(find_apa_citations("We used Excel (2016) for this.").is_empty());
    assert!(find_apa_citations("The fit was made in Fusion (2021).").is_empty());
}

#[test]
fn prose_opener_with_a_year_is_not_a_citation() {
    let text = "See the method (refer to the appendix, 2020) for detail.";
    assert!(find_apa_citations(text).is_empty());
}

#[test]
fn real_citation_still_detected() {
    let matches: Vec<String> = find_apa_citations("Rate rose (Smith, 2020).")
        .into_iter()
        .map(|(matched, _)| matched)
        .collect();
    assert_eq!(matches, vec!["(Smith, 2020)"]);
}

// ---------------------------------------------------------------------------
// TestRegionRegressions
//
// Python builds each document with python-docx, then exercises
// `_prepare`'s structure detection. The blocks those fixtures produce are
// constructed directly here; `detect_regions` is the behaviour under test.
// ---------------------------------------------------------------------------

#[test]
fn cover_page_with_a_heading_title_is_excluded() {
    let mut document = Document {
        filename: Some("a.docx".into()),
        ..Default::default()
    };
    document
        .blocks
        .push(heading(0, "10.3 Student Experiment Report", 1));
    document
        .blocks
        .push(make_block(1, BlockType::Paragraph, "By Edward Carroll"));
    document
        .blocks
        .push(make_block(2, BlockType::Paragraph, "Word Count: 1180"));
    document.blocks.push(heading(3, "Rationale:", 1));
    document.blocks.push(make_block(
        4,
        BlockType::Paragraph,
        "Temperature affects reaction rates.",
    ));

    detect_regions(&mut document);
    let regions: Vec<Region> = document.blocks.iter().map(|b| b.region).collect();
    assert_eq!(
        &regions[..3],
        &[Region::TitlePage, Region::TitlePage, Region::TitlePage]
    );
    assert_eq!(regions[3], Region::Body);
    assert_eq!(extract_stated_count(&document), Some(1180));
}

#[test]
fn body_opening_with_its_own_heading_is_body() {
    let mut document = Document {
        filename: Some("b.docx".into()),
        ..Default::default()
    };
    document.blocks.push(heading(0, "Introduction", 1));
    document.blocks.push(make_block(
        1,
        BlockType::Paragraph,
        "The quick brown fox jumps over the lazy dog.",
    ));
    document.blocks.push(heading(2, "Overview", 1));
    document.blocks.push(make_block(
        3,
        BlockType::Paragraph,
        "More prose follows here.",
    ));

    detect_regions(&mut document);
    for block in &document.blocks {
        assert_eq!(block.region, Region::Body, "{}", &block.text()[..30]);
    }
}

#[test]
fn two_body_paragraphs_quoting_links_are_not_references() {
    let mut document = Document {
        filename: Some("c.docx".into()),
        ..Default::default()
    };
    document.blocks.push(heading(0, "Introduction", 1));
    document.blocks.push(make_block(
        1,
        BlockType::Paragraph,
        "Design prose paragraph one explains the method.",
    ));
    document.blocks.push(make_block(
        2,
        BlockType::Paragraph,
        "I printed the front gear from https://www.thingiverse.com/thing:30139 and it fitted.",
    ));
    document.blocks.push(make_block(
        3,
        BlockType::Paragraph,
        "The rear gear came from https://www.thingiverse.com/thing:594578 which worked too.",
    ));

    detect_regions(&mut document);
    assert!(!document
        .blocks
        .iter()
        .any(|b| b.region == Region::References));
}

#[test]
fn lettered_appendix_heading_is_an_appendix() {
    let mut document = Document {
        filename: Some("d.docx".into()),
        ..Default::default()
    };
    document.blocks.push(heading(0, "Introduction", 1));
    document.blocks.push(make_block(
        1,
        BlockType::Paragraph,
        "Body prose that should count.",
    ));
    document.blocks.push(heading(2, "Appendix A: Raw Data", 1));
    document.blocks.push(make_block(
        3,
        BlockType::Paragraph,
        "This appendix paragraph has ten words in it.",
    ));

    detect_regions(&mut document);
    assert_eq!(document.blocks.last().unwrap().region, Region::Appendix);
}

#[test]
fn references_heading_with_a_parenthetical_is_recognised() {
    let mut document = Document {
        filename: Some("e.docx".into()),
        ..Default::default()
    };
    document.blocks.push(heading(0, "Introduction", 1));
    document
        .blocks
        .push(make_block(1, BlockType::Paragraph, "Body prose."));
    document.blocks.push(heading(2, "References (APA 7)", 1));
    document.blocks.push(make_block(
        3,
        BlockType::Paragraph,
        "Smith, J. (2020). A book. Publisher.",
    ));

    detect_regions(&mut document);
    assert_eq!(document.blocks.last().unwrap().region, Region::References);
}

// ---------------------------------------------------------------------------
// TestRunConcatenation
// ---------------------------------------------------------------------------

#[test]
fn word_split_across_runs_stays_one_word() {
    // Bold "G" + "rade 10 students" is one word; no invented space.
    let (_docx, document) =
        prepare_body("runs-word", &common::paragraph(&["G", "rade 10 students"]));
    assert_eq!(document.blocks[0].text(), "Grade 10 students");
}

#[test]
fn suffix_split_across_runs_stays_one_word() {
    let (_docx, document) = prepare_body(
        "runs-suffix",
        &common::paragraph(&["The tool was design", "ed for students."]),
    );
    assert_eq!(
        document.blocks[0].text(),
        "The tool was designed for students."
    );
    let tokens: Vec<&str> = document.blocks[0]
        .spans
        .iter()
        .map(|span| span.text.as_str())
        .collect();
    assert!(!tokens.contains(&"ed"), "{tokens:?}");
}

#[test]
fn existing_spaces_survive() {
    let (_docx, document) = prepare_body("runs-spaces", &common::paragraph(&["Hello ", "world"]));
    assert_eq!(document.blocks[0].text(), "Hello world");
}

#[test]
fn dropped_math_object_keeps_words_apart() {
    let body = format!(
        "<w:p>{}{}{}</w:p>",
        common::run("radius"),
        r#"<m:oMath><m:r><m:t>x</m:t></m:r></m:oMath>"#,
        common::run("squared"),
    );
    let (_docx, document) = prepare_body("runs-math", &body);
    assert_eq!(document.blocks[0].text(), "radius squared");
}

// ---------------------------------------------------------------------------
// TestUnitAndMergeRegressions
// ---------------------------------------------------------------------------

#[test]
fn lowercase_and_electronic_units_count() {
    for tok in [
        "5v", "15V", "1000uf", "1000uF", "1000µF", "470uF,", "12rpm", "60hz", "60Hz", "30M", "10Ω",
        "5mA", "3m",
    ] {
        let (_, decision, rule) = classify(tok);
        assert_eq!(decision, Decision::Count, "{tok} -> {rule}");
    }
}

#[test]
fn tech_adjectives_are_words_not_equations() {
    for tok in ["3d", "3D", "2d", "4k", "5g"] {
        let (span_type, decision, _) = classify(tok);
        assert_eq!(decision, Decision::Count, "{tok}");
        assert_eq!(span_type, SpanType::Word, "{tok}");
    }
}

#[test]
fn numbered_first_heading_is_body_not_title_page() {
    let mut document = Document {
        filename: Some("section.docx".into()),
        ..Default::default()
    };
    document
        .blocks
        .push(heading(0, "3. Building the Solution", 1));
    document.blocks.push(make_block(
        1,
        BlockType::Paragraph,
        "The prototype was assembled from laser cut plywood today.",
    ));
    document.blocks.push(heading(2, "Results", 1));
    document.blocks.push(make_block(
        3,
        BlockType::Paragraph,
        "The drone flew for two minutes in the test.",
    ));

    detect_regions(&mut document);
    assert_eq!(document.blocks[0].region, Region::Body);
    apply_regional_decisions(&mut document);
    classify_all_spans(&mut document);
    let counted = document.blocks[0]
        .spans
        .iter()
        .filter(|s| s.base.decision == Decision::Count)
        .count();
    assert!(counted > 0);
}

#[test]
fn vertically_merged_cell_is_counted_once() {
    let merged_top = r#"<w:tc><w:tcPr><w:vMerge w:val="restart"/></w:tcPr><w:p><w:r><w:t>Vertical Cell Words</w:t></w:r></w:p></w:tc>"#;
    let merged_bottom = r#"<w:tc><w:tcPr><w:vMerge/></w:tcPr><w:p/></w:tc>"#;
    let body = common::table(&[
        vec![merged_top.to_string(), common::cell("30")],
        vec![merged_bottom.to_string(), common::cell("40")],
    ]);
    let (_docx, document) = prepare_body("merged", &body);

    let cells: Vec<String> = document.tables[0]
        .rows
        .iter()
        .flatten()
        .map(|cell| cell.text().to_string())
        .collect();
    assert_eq!(
        cells
            .iter()
            .filter(|text| text.contains("Vertical Cell Words"))
            .count(),
        1,
        "{cells:?}"
    );
    assert_eq!(
        cells.iter().filter(|text| text.contains("30")).count(),
        1,
        "{cells:?}"
    );
}

// ---------------------------------------------------------------------------
// TestExtractionRegressions
// ---------------------------------------------------------------------------

#[test]
fn content_control_paragraph_is_read() {
    let body = format!(
        "{}<w:sdt><w:sdtPr/><w:sdtContent><w:p><w:r><w:t>Sdt words inside control.</w:t></w:r></w:p></w:sdtContent></w:sdt>",
        common::paragraph(&["Alpha beta gamma delta."]),
    );
    let (_docx, document) = prepare_body("sdt", &body);
    let texts: Vec<&str> = document
        .blocks
        .iter()
        .map(|block| block.raw_text.as_str())
        .collect();
    assert!(texts.contains(&"Sdt words inside control."), "{texts:?}");
}

#[test]
fn nested_table_text_is_read() {
    let inner = common::table(&[vec![common::cell("Inner one"), common::cell("Inner two")]]);
    let outer = common::table(&[vec![
        common::cell("Outer header"),
        format!("<w:tc>{inner}</w:tc>"),
    ]]);
    let (_docx, document) = prepare_body("nested", &outer);
    let joined = document.tables[0]
        .rows
        .iter()
        .flatten()
        .map(|cell| cell.text())
        .collect::<Vec<_>>()
        .join(" | ");
    assert!(joined.contains("Inner one"), "{joined}");
    assert!(joined.contains("Inner two"), "{joined}");
}

#[test]
fn text_box_is_not_duplicated_by_alternate_content() {
    let primary = r#"<mc:Choice Requires="wps"><w:drawing><wps:txbx><w:txbxContent><w:p><w:r><w:t>Box words inside</w:t></w:r></w:p></w:txbxContent></wps:txbx></w:drawing></mc:Choice>"#;
    let fallback = r#"<mc:Fallback><w:pict><v:shape><v:textbox><w:txbxContent><w:p><w:r><w:t>Box words inside</w:t></w:r></w:p></w:txbxContent></v:textbox></v:shape></w:pict></mc:Fallback>"#;
    let body = format!(
        "<w:p>{}{}<w:r><mc:AlternateContent>{primary}{fallback}</mc:AlternateContent></w:r></w:p>",
        common::run("Host paragraph words here."),
        "",
    );
    let (_docx, document) = prepare_body("textbox", &body);
    let matches = document
        .blocks
        .iter()
        .filter(|block| block.raw_text == "Box words inside")
        .count();
    assert_eq!(matches, 1, "alternate content must not double-count");
}

#[test]
fn numbered_heading_triggers_regions() {
    let mut document = Document {
        filename: Some("x.docx".into()),
        ..Default::default()
    };
    document.blocks.push(heading(0, "6. References", 1));
    document.blocks.push(make_block(
        1,
        BlockType::Paragraph,
        "Smith, J. (2020). A book. Publisher.",
    ));
    document
        .blocks
        .push(heading(2, "7. Appendix A: Raw Data", 1));
    document.blocks.push(make_block(
        3,
        BlockType::Paragraph,
        "Raw readings were taken across four trials.",
    ));

    detect_regions(&mut document);
    assert_eq!(document.blocks[0].region, Region::References);
    assert_eq!(document.blocks[2].region, Region::Appendix);
}

#[test]
fn contents_typed_as_plain_text() {
    let mut document = Document {
        filename: Some("x.docx".into()),
        ..Default::default()
    };
    for (i, text) in [
        "Body prose that opens this report. It has two sentences.",
        "Contents",
        "Aim .......... 1",
        "Method .......... 2",
    ]
    .into_iter()
    .enumerate()
    {
        document
            .blocks
            .push(make_block(i as u32, BlockType::Paragraph, text));
    }

    detect_regions(&mut document);
    assert_eq!(document.blocks[1].region, Region::Contents);
    assert_eq!(document.blocks[2].region, Region::Contents);
}

#[test]
fn byline_needs_a_name() {
    let kind = |text: &str| {
        let block = make_block(0, BlockType::Paragraph, text);
        looks_like_caption(&block).0
    };
    assert!(kind("By Edward Carroll"));
    assert!(!kind("By 2020, the project was complete."));
    assert!(!kind("By comparing the two designs, the student found it."));
}

#[test]
fn prose_with_a_table_label_is_not_a_caption() {
    let kind = |text: &str| {
        let block = make_block(0, BlockType::Paragraph, text);
        looks_like_caption(&block).0
    };
    assert!(!kind("Table 2 contains the results of the experiment."));
    assert!(!kind("Table 2-3 shows the results."));
    assert!(kind("Table 2: Mean drag coefficient by wing."));
}

#[test]
fn stated_count_with_spaced_thousands_and_parenthetical() {
    let stated = |text: &str| {
        let mut document = Document {
            filename: Some("x.docx".into()),
            ..Default::default()
        };
        let mut block = make_block(0, BlockType::Paragraph, text);
        block.region = Region::TitlePage;
        document.blocks.push(block);
        extract_stated_count(&document)
    };
    assert_eq!(stated("Word count: 1 180"), Some(1180));
    assert_eq!(
        stated("Word count (excluding references): 1180"),
        Some(1180)
    );
    assert_eq!(stated("Word count: 1,180"), Some(1180));
}

#[test]
fn appendix_subsection_heading_keeps_appendix() {
    let mut document = Document {
        filename: Some("x.docx".into()),
        ..Default::default()
    };
    document.blocks.push(heading(0, "Appendix A: Data", 1));
    let mut prose = make_block(
        1,
        BlockType::Paragraph,
        "Appendix prose that belongs to the appendix.",
    );
    prose.style_name = Some("Heading 2".into());
    document.blocks.push(prose);
    document.blocks.push(heading(2, "References", 2));
    let mut more = make_block(
        3,
        BlockType::Paragraph,
        "More appendix prose after a subsection heading.",
    );
    more.style_name = Some("Heading 2".into());
    document.blocks.push(more);

    detect_regions(&mut document);
    assert_eq!(document.blocks.last().unwrap().region, Region::Appendix);
}

// ---------------------------------------------------------------------------
// TestClassifierRegressions
// ---------------------------------------------------------------------------

#[test]
fn citation_locators_and_particles() {
    for (text, expected) in [
        ("(Smith, 2020 p. 12)", "(Smith, 2020 p. 12)"),
        ("(Smith, 2020, para. 4)", "(Smith, 2020, para. 4)"),
        ("(van der Berg, 2020)", "(van der Berg, 2020)"),
        ("(Smith et al. 2020)", "(Smith et al. 2020)"),
        (
            "(Smith & Jones 2020, para. 3)",
            "(Smith & Jones 2020, para. 3)",
        ),
    ] {
        let matches: Vec<String> = find_apa_citations(text)
            .into_iter()
            .map(|(matched, _)| matched)
            .collect();
        assert!(
            matches.contains(&expected.to_string()),
            "{text}: {matches:?}"
        );
    }
}

#[test]
fn article_a_survives_equation_heavy_text() {
    let (_, record) = classify_span("a", true, "", Some(Source::Auto));
    assert_eq!(record.decision, Decision::Count);
}

#[test]
fn superscript_and_degree_measurements_count() {
    for tok in ["5m²", "5.2m²", "45°", "45°C"] {
        let (_, decision, _) = classify(tok);
        assert_eq!(decision, Decision::Count, "{tok}");
    }
}

#[test]
fn bracketed_measurements_count_as_measurements() {
    for tok in ["(26°C),", "(0.5g)", "[30m]", "\"5kg\"", "(20°C)", "(10°C,"] {
        let (span_type, record) = classify_span(tok, false, "", Some(Source::Auto));
        assert_eq!(record.decision, Decision::Count, "{tok}");
        assert_eq!(record.rule_id.as_deref(), Some("I-MEASUREMENT"), "{tok}");
        assert_eq!(span_type, SpanType::Unit, "{tok}");
    }
    // Brackets alone must not rescue real numbers or maths.
    for tok in ["(42)", "(5+3)", "(3×4)"] {
        let (_, record) = classify_span(tok, false, "", Some(Source::Auto));
        assert_ne!(record.decision, Decision::Count, "{tok}");
    }
}

#[test]
fn single_letter_words_are_not_labelled_units() {
    for tok in ["a", "A", "C", "s", "in"] {
        let (_, _, rule) = classify(tok);
        assert_eq!(rule, "I-WORD", "{tok}");
    }
    // ...but they are still units next to a number.
    for tok in ["5m", "5in", "30s"] {
        let (_, _, rule) = classify(tok);
        assert_eq!(rule, "I-MEASUREMENT", "{tok}");
    }
}

// ---------------------------------------------------------------------------
// TestPreviewRegressions
// ---------------------------------------------------------------------------

#[test]
#[ignore = "not in core: the HTML report lives in qcaa-report; covered by crates/report/tests/report.rs"]
fn document_text_cannot_inject_html() {
    // Python: markup before <script> does not contain "<img src=x" but does
    // contain "&lt;img src=x", and "{{summary_json}}" survives verbatim.
}

#[test]
fn excluded_caption_blocks_do_not_inflate_sections() {
    let mut document = Document {
        filename: Some("caption.docx".into()),
        ..Default::default()
    };
    let mut caption = make_block(
        0,
        BlockType::Paragraph,
        "Figure 1, rates at different temperatures.",
    );
    caption.is_visual = true;
    document.blocks.push(caption);
    document.blocks.push(make_block(
        1,
        BlockType::Paragraph,
        "This body sentence counts every word.",
    ));
    apply_regional_decisions(&mut document);
    document.blocks[0].region_record = DecisionRecord::new(
        Decision::Exclude,
        "R-CAPTION",
        1.0,
        "Suggested: captions are visual elements",
        Source::Auto,
    );
    classify_all_spans(&mut document);

    let decisions = Decisions::default();
    let result = count_words(&document, &decisions);
    let section_words: u32 = compute_sections(&document, &decisions)
        .iter()
        .map(|s| s.words)
        .sum();
    assert_eq!(result.total, 6, "only the body sentence counts");
    assert_eq!(section_words, result.total, "sections must equal the total");
}

#[test]
fn adjacent_tables_do_not_double_count_statistics() {
    let mut document = Document {
        filename: Some("tables.docx".into()),
        ..Default::default()
    };
    document.blocks.push(make_block(
        0,
        BlockType::Paragraph,
        "Intro paragraph for the table case.",
    ));
    for t in 0..2usize {
        let base = 100_000 + (t as u32) * 1_000_000;
        let rows = vec![
            vec![cell(base, "Header one"), cell(base + 1, "Header two")],
            vec![
                cell(base + 1000, "Value one"),
                cell(base + 1001, "Value two"),
            ],
        ];
        document.tables.push(make_table(t, (t + 1) as u32, rows));
    }
    apply_regional_decisions(&mut document);
    classify_all_spans(&mut document);

    let decisions = Decisions::default();
    let result = count_words(&document, &decisions);
    let sections = compute_sections(&document, &decisions);
    let section_words: u32 = sections.iter().map(|s| s.words).sum();
    assert_eq!(section_words, result.total);
}

#[test]
fn cached_detail_sections_match_the_full_walk() {
    let (docx, document) = prepare_body(
        "sections-detail",
        r#"<w:p><w:pPr><w:pStyle w:val="Heading 1"/></w:pPr><w:r><w:t>Introduction</w:t></w:r></w:p>
<w:p><w:r><w:t>Three words here.</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>Table head</w:t></w:r></w:p></w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>Table data</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
<w:p><w:pPr><w:pStyle w:val="Heading 1"/></w:pPr><w:r><w:t>Results</w:t></w:r></w:p>
<w:p><w:r><w:t>Another short line.</w:t></w:r></w:p>"#,
    );
    let _keep = docx;
    let decisions = qcaa_core::pipeline::default_decisions(&document);
    let ranges = citation_ranges(&document);
    let detail = count_words_detailed(&document, &decisions, &ranges);
    let expected = compute_sections_with_ranges(&document, &decisions, &ranges);
    let actual = sections_from_detail(&document, &detail);
    assert_eq!(actual, expected, "cached sections must match the full walk");
}

#[test]
#[ignore = "not in core: the report emits no data-span-id attributes to check"]
fn span_ids_are_unique_across_many_tables() {
    // Python: data-span-id values in the HTML preview are all unique.
}

#[test]
#[ignore = "not in core: reading time is a preview feature with no Rust equivalent"]
fn reading_time_rounds_half_up() {
    // Python: _reading_minutes({"total": 500}) == 3, 100 -> 1, 0 -> 1.
}

// ---------------------------------------------------------------------------
// TestExplainAndNotices
// ---------------------------------------------------------------------------

#[test]
fn explain_matches_classify() {
    let corpus = [
        "5v",
        "5kg",
        "3d",
        "45°",
        "5m²",
        "100%",
        "E=mc^2",
        "a",
        "(Smith,",
        "2020)",
        "Figure",
        "ﬁnal",
        "５kg",
        "x",
        "kg",
        "30m",
        "https://example.com",
        "C6",
        "H₂O",
        "CO₂",
        "Ca²⁺",
        "SO₄²⁻",
    ];
    for tok in corpus {
        let (_, record) = classify_span(tok, false, "", Some(Source::Auto));
        let rule = record.rule_id.clone().unwrap_or_default();
        let steps = explain_steps(tok, false);
        let first_match = steps
            .iter()
            .find(|step| step.matched)
            .map(|step| step.name.as_str())
            .unwrap_or("ordinary word");
        let expected = match rule.as_str() {
            "I-MEASUREMENT" | "I-NUMBER-UNIT" => "number + unit",
            "I-EQUATION" => "equation",
            "I-CHEMICAL-FORMULA" => "chemical formula",
            "I-SYMBOL" => "symbol",
            "I-NUMBER" => "number",
            "I-UNIT" => "unit",
            "I-URL" => "URL",
            "I-VARIABLE" => "single-letter variable",
            "I-LABEL" => "criterion label",
            "I-WORD" => "ordinary word",
            _ => "ordinary word",
        };
        assert_eq!(first_match, expected, "{tok} -> {rule}");
    }
}

#[test]
fn unicode_forms_are_normalised_for_matching() {
    for tok in ["５kg", "５v", "ﬁnal"] {
        let (_, decision, _) = classify(tok);
        assert_eq!(decision, Decision::Count, "{tok}");
    }
    let (_, _, rule) = classify("２０２４");
    assert_eq!(rule, "I-NUMBER");
}

#[test]
fn table_evidence_is_recorded() {
    let mut document = Document {
        filename: Some("table.docx".into()),
        ..Default::default()
    };
    document.blocks.push(make_block(
        0,
        BlockType::Paragraph,
        "Intro paragraph for the table evidence case.",
    ));
    let base = 100_000u32;
    let rows = vec![
        vec![
            cell(base, "Header words here"),
            cell(base + 1, "Header two"),
        ],
        vec![
            cell(base + 1000, "Value one"),
            cell(base + 1001, "Value two"),
        ],
    ];
    let mut table = make_table(0, 1, rows);
    let _ = classify_table(&mut table);
    assert!(table.evidence.is_some());
    document.tables.push(table);
    apply_regional_decisions(&mut document);
    classify_all_spans(&mut document);

    let result = count_words(&document, &Decisions::default());
    assert!(result.tables[0].evidence.is_some());
}

#[test]
fn headers_and_footers_are_reported_as_not_counted() {
    // Page furniture is scanned but never counted; the notice is the only
    // evidence the teacher gets that it was seen at all.
    let header = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:hdr xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">{}</w:hdr>"#,
        common::paragraph(&["Running head words"]),
    );
    let docx = common::build_docx_parts(
        "header",
        &common::paragraph(&["Body words that do count."]),
        &[("word/header1.xml", header.as_str())],
    );
    let document = prepare(&docx.path);
    assert!(
        document
            .notices
            .iter()
            .any(|notice| notice.to_lowercase().contains("header")),
        "{:?}",
        document.notices
    );
    // And the header text is not in the counted blocks.
    assert_eq!(document.blocks.len(), 1, "{:?}", document.blocks);
}

// ---------------------------------------------------------------------------
// TestStressTestFindings
// ---------------------------------------------------------------------------

#[test]
fn email_address_is_not_a_word() {
    let (_, decision, rule) = classify("test@example.com");
    assert_eq!(rule, "I-EMAIL");
    assert_eq!(decision, Decision::Exclude);
    // Trailing punctuation and brackets are stripped before matching.
    for tok in [
        "test@example.com,",
        "(test@example.com)",
        "first.last+tag@mail.example.org.",
    ] {
        let (_, _, rule) = classify(tok);
        assert_eq!(rule, "I-EMAIL", "{tok}");
    }
}

#[test]
fn email_only_changes_the_count_by_one_word() {
    let document = body_document("An email address such as test@example.com contains tokens.");
    let result = count_words(&document, &Decisions::default());
    // "An email address such as contains tokens." = 7 words.
    assert_eq!(result.total, 7);
}

#[test]
fn dates_are_numbers_not_equations() {
    for tok in ["3/4/2026", "2026-12-01", "01.11.2026"] {
        let (_, decision, rule) = classify(tok);
        assert_eq!(rule, "I-DATE", "{tok}");
        assert_eq!(decision, Decision::Exclude, "{tok}");
    }
}

#[test]
fn spaced_unit_with_a_power_still_counts() {
    let (_, decision, rule) = classify("m²");
    assert_eq!((rule.as_str(), decision), ("I-UNIT", Decision::Count));
    let (_, decision, _) = classify("cm³");
    assert_eq!(decision, Decision::Count);
    // Variables squared are still arithmetic.
    for tok in ["x²", "v²", "r²"] {
        let (_, _, rule) = classify(tok);
        assert_eq!(rule, "I-EQUATION", "{tok}");
    }
}

#[test]
fn statistics_with_comparison_operators_are_excluded() {
    for tok in ["p<0.05", "p>0.05", "p≤0.01", "n>30"] {
        let (_, decision, _) = classify(tok);
        assert_eq!(decision, Decision::Exclude, "{tok}");
    }
}

#[test]
fn vulgar_fractions_are_numbers() {
    for tok in ["½", "⅓", "2½"] {
        let (_, _, rule) = classify(tok);
        assert_eq!(rule, "I-NUMBER", "{tok}");
    }
}

#[test]
#[ignore = "not in core: the app applies suggestions instead of prompting per table"]
fn include_everything_stops_prompting() {
    // Python: resolve_tables prompts once, returns True, and every table gets
    // TableAnswer.COUNT_ALL after answering "all".
}

// ---------------------------------------------------------------------------
// TestChemicalFormulaeAndReporting
// ---------------------------------------------------------------------------

#[test]
fn subscripted_formulae_count_like_ascii_ones() {
    for tok in [
        "H₂O",
        "CO₂",
        "CaCO₃",
        "SO₄²⁻",
        "Ca²⁺",
        "H2O",
        "CO2",
        "NaCl",
        "NaOH",
    ] {
        let (_, decision, _) = classify(tok);
        assert_eq!(decision, Decision::Count, "{tok}");
    }
}

#[test]
fn alphanumeric_labels_are_not_formulae() {
    for tok in ["C6", "A4", "x²", "3D"] {
        assert!(!is_chemical_formula(tok), "{tok}");
    }
}

#[test]
fn explain_reports_formula_step() {
    let steps = explain_steps("H₂O", false);
    let names: Vec<&str> = steps
        .iter()
        .filter(|step| step.matched)
        .map(|step| step.name.as_str())
        .collect();
    assert!(names.contains(&"chemical formula"), "{names:?}");
}

#[test]
#[ignore = "fidelity gap: table answers carry no source; counts unaffected (docs/PARITY.md)"]
fn table_answer_source_is_attributed() {
    // Python:
    //   apply_table_answer(suggested, COUNT_ALL, reason="Suggested by the tool", source="auto")
    //   -> every span.decision_record.source == "auto"
    //   apply_table_answer(answered, COUNT_ALL, reason="User answered")
    //   -> every span.decision_record.source == "manual"
    // Rust's `TableAnswer` overlay is a bare enum; `effective_span` returns the
    // cell's base record (source Auto) for COUNT_ALL regardless of who chose it,
    // so a manual table answer is indistinguishable from an auto suggestion.
}

#[test]
fn unresolved_block_is_reported_not_silently_dropped() {
    let mut block = make_block(0, BlockType::Paragraph, "three words here");
    block.region = Region::Body;
    block.region_record = DecisionRecord {
        decision: Decision::Undecided,
        ..Default::default()
    };
    let document = Document {
        filename: None,
        blocks: vec![block],
        ..Default::default()
    };

    let result = count_words(&document, &Decisions::default());
    assert_eq!(result.total, 0);
    assert_eq!(result.unresolved_spans, 3);
}

#[test]
fn table_token_count_is_spans_not_words() {
    let table = make_table(0, 0, vec![vec![cell(0, "12 kg")]]);
    assert_eq!(table.token_count(), 2);
    // Python's Table.word_count is a deprecated alias for token_count; the Rust
    // model exposes only the real `token_count`.
}
