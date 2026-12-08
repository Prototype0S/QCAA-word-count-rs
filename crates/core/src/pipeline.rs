//! Orchestration: prepare (analyse once) then apply (pure overlay).

use crate::captions::detect_captions;
use crate::citations::collect_citations;
use crate::classify::{classify_span, is_equation_heavy_block};
use crate::count::{count_words_detailed, CountDetail};
use crate::footnotes::{classify_footnote, read_footnotes};
use crate::ingest::ingest;
use crate::model::{
    Block, ChoiceRecord, CountResult, Decision, Decisions, Document, NoteSuggestion, ParseOptions,
    Source, TableAnswer,
};
use crate::regions::{apply_regional_decisions, assign_table_regions, detect_regions};
use crate::stated::extract_stated_count;
use crate::tables::{classify_table, suggest_table_answer};
use crate::Result;
use std::path::Path;

/// Parse + classify, once per document. Returns analysis state with no
/// user choices applied.
pub fn prepare(path: &Path, opts: ParseOptions) -> Result<Document> {
    let mut document = ingest(path, opts)?;

    for table in &mut document.tables {
        let (class, confidence) = classify_table(table);
        table.suggestion = class;
        table.suggestion_confidence = confidence;
    }

    detect_regions(&mut document);
    assign_table_regions(&mut document);
    apply_regional_decisions(&mut document);
    classify_all_spans(&mut document);
    detect_captions(&mut document);

    document.footnotes = read_footnotes(path)?;
    for footnote in &mut document.footnotes {
        let (suggestion, confidence) = classify_footnote(&footnote.text);
        footnote.suggestion = suggestion;
        footnote.suggestion_confidence = confidence;
    }

    document.citations = collect_citations(&document);
    Ok(document)
}

pub fn classify_all_spans(document: &mut Document) {
    for block in &mut document.blocks {
        let equation_heavy = is_equation_heavy_block(block);
        for span in &mut block.spans {
            let (span_type, record) =
                classify_span(&span.text, equation_heavy, "", Some(Source::Auto));
            span.span_type = span_type;
            span.base = record;
        }
    }
    for table in &mut document.tables {
        for cell in table.iter_cells_mut() {
            let equation_heavy = is_equation_heavy_block(cell);
            for span in &mut cell.spans {
                let (span_type, record) =
                    classify_span(&span.text, equation_heavy, "", Some(Source::Auto));
                span.span_type = span_type;
                span.base = record;
            }
        }
    }
}

/// The tool's own suggestions, expressed as a complete decision set.
/// Mirrors `interactive.apply_suggestions`.
pub fn suggested_decisions(document: &Document) -> Decisions {
    let mut decisions = Decisions::default();

    for block in &document.blocks {
        if block.region == crate::model::Region::Appendix
            && block.region_record.decision == Decision::Flag
        {
            decisions.blocks.insert(
                block.block_index.to_string(),
                ChoiceRecord {
                    decision: Decision::Exclude,
                    rule_id: Some("R-APPENDIX".into()),
                    reason: Some(
                        "Suggested: appendixes are excluded unless supplementary content counts"
                            .into(),
                    ),
                    source: Source::Auto,
                },
            );
        } else if block.region_record.rule_id.as_deref() == Some("R-TEXTBOX") {
            decisions.blocks.insert(
                block.block_index.to_string(),
                ChoiceRecord {
                    decision: Decision::Count,
                    rule_id: Some("R-TEXTBOX".into()),
                    reason: Some("Suggested: text box treated as prose".into()),
                    source: Source::Auto,
                },
            );
        } else if block.is_visual {
            decisions.blocks.insert(
                block.block_index.to_string(),
                ChoiceRecord {
                    decision: Decision::Exclude,
                    rule_id: Some("R-CAPTION".into()),
                    reason: Some(
                        "Suggested: captions are visual elements, which QCAA excludes — count it if it carries information"
                            .into(),
                    ),
                    source: Source::Auto,
                },
            );
        }
    }

    for table in &document.tables {
        decisions
            .tables
            .insert(table.table_index.to_string(), suggest_table_answer(table));
    }

    for footnote in &document.footnotes {
        let (decision, reason) = match footnote.suggestion {
            NoteSuggestion::Bibliographic => {
                (Decision::Exclude, "Suggested: bibliographic footnote")
            }
            _ => (Decision::Count, "Suggested: footnote contains commentary"),
        };
        decisions.notes.insert(
            footnote.uid(),
            ChoiceRecord {
                decision,
                rule_id: Some("F-SUGGESTED".into()),
                reason: Some(reason.into()),
                source: Source::Auto,
            },
        );
    }

    decisions
}

/// What the app opens a document with: the suggested decisions, except every
/// table starts on "count all". A reviewer can still exclude a table with one
/// click, but the default never silently throws table words away.
/// The app's opening state: a deliberate upper bound, not the QCAA suggestion.
///
/// Tables and captions are counted so nothing is silently dropped; a student
/// can exclude either in one click. `suggested_decisions` keeps the stricter
/// Python-matching answers for parity.
pub fn default_decisions(document: &Document) -> Decisions {
    let mut decisions = suggested_decisions(document);
    for table in &document.tables {
        decisions
            .tables
            .insert(table.table_index.to_string(), TableAnswer::CountAll);
    }
    for block in &document.blocks {
        if block.region_record.rule_id.as_deref() == Some("R-CAPTION") {
            decisions.blocks.insert(
                block.block_index.to_string(),
                ChoiceRecord {
                    decision: Decision::Count,
                    rule_id: Some("R-CAPTION".into()),
                    reason: Some(
                        "Default: captions counted so the total is a maximum - exclude them for QCAA's visual-element rule"
                            .into(),
                    ),
                    source: Source::Default,
                },
            );
        }
    }
    decisions
}

/// Pure recompute. No parse, no mutation.
pub fn apply(document: &Document, decisions: &Decisions) -> CountResult {
    let ranges = crate::citations::citation_ranges(document);
    apply_with_ranges(document, decisions, &ranges)
}

/// `apply` with citation ranges already computed (once per session).
pub fn apply_with_ranges(
    document: &Document,
    decisions: &Decisions,
    ranges: &std::collections::BTreeMap<u32, Vec<crate::citations::CitationRange>>,
) -> CountResult {
    apply_detailed_with_ranges(document, decisions, ranges).result
}

/// The count plus the per-block totals the view's section list needs, from a
/// single span walk.
pub fn apply_detailed_with_ranges(
    document: &Document,
    decisions: &Decisions,
    ranges: &std::collections::BTreeMap<u32, Vec<crate::citations::CitationRange>>,
) -> CountDetail {
    let mut detail = count_words_detailed(document, decisions, ranges);
    detail.result.stated_count = extract_stated_count(document);
    detail
}

pub fn prepare_and_apply(
    path: &Path,
    opts: ParseOptions,
) -> Result<(Document, Decisions, CountResult)> {
    let document = prepare(path, opts)?;
    let decisions = suggested_decisions(&document);
    let result = apply(&document, &decisions);
    Ok((document, decisions, result))
}

pub fn table_answer_for(decisions: &Decisions, table: &crate::model::Table) -> TableAnswer {
    decisions
        .tables
        .get(&table.table_index.to_string())
        .copied()
        .or(table.answer)
        .unwrap_or_else(|| suggest_table_answer(table))
}

pub fn block_is_manual(decisions: &Decisions, block: &Block) -> bool {
    decisions
        .blocks
        .contains_key(&block.block_index.to_string())
}
