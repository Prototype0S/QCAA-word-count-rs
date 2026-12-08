//! The single walk that produces a total. Pure: takes a document and a
//! complete decision set; never mutates either.
//!
//! Overlay precedence (deliberate, documented in docs/PARITY.md):
//! manual span > citation > table answer > region > base.

use crate::citations::{citation_ranges, span_citation, CitationRange};
use crate::classify::{classify_span, is_equation_heavy_block};
use crate::model::{
    Block, CountResult, Decision, DecisionRecord, Decisions, Document, NoteSuggestion, Region,
    SectionCount, Source, Span, Table, TableAnswer, TableSummary,
};
use crate::regions::region_name;
use crate::tables::suggest_table_answer;
use crate::text::{make_spans, tokenize};
use std::collections::{BTreeMap, HashMap};

pub fn block_decision(
    _document: &Document,
    decisions: &Decisions,
    block: &Block,
) -> DecisionRecord {
    decisions
        .blocks
        .get(&block.block_index.to_string())
        .map(|c| c.as_record())
        .unwrap_or_else(|| block.region_record.clone())
}

pub fn table_is_excluded(_document: &Document, decisions: &Decisions, table: &Table) -> bool {
    if matches!(
        table.region,
        Region::TitlePage | Region::Contents | Region::Abstract | Region::References
    ) {
        return true;
    }
    if table.region == Region::Appendix {
        let block_decisions: Vec<Decision> = _document
            .blocks
            .iter()
            .filter(|b| b.region == Region::Appendix)
            .map(|b| block_decision(_document, decisions, b).decision)
            .collect();
        return !block_decisions.is_empty()
            && block_decisions.iter().all(|d| *d == Decision::Exclude);
    }
    false
}

fn manual_span(decisions: &Decisions, span: &Span) -> Option<DecisionRecord> {
    decisions.spans.get(&span.id()).map(|c| c.as_record())
}

fn citation_for<'a>(
    ranges: &'a BTreeMap<u32, Vec<CitationRange>>,
    span: &Span,
    decisions: &Decisions,
) -> Option<&'a CitationRange> {
    let ranges = ranges.get(&span.block_index)?;
    let range = span_citation(ranges, span)?;
    if decisions
        .citations_counted
        .contains(&range.text.to_lowercase())
    {
        return None;
    }
    Some(range)
}

/// Effective decision for one span. `table` is `(table, row_index)`.
pub fn effective_span(
    document: &Document,
    decisions: &Decisions,
    ranges: &BTreeMap<u32, Vec<CitationRange>>,
    span: &Span,
    block: Option<&Block>,
    table: Option<(&Table, usize)>,
) -> DecisionRecord {
    if let Some(record) = manual_span(decisions, span) {
        return record;
    }

    if let Some((table, row)) = table {
        if table_is_excluded(document, decisions, table) {
            // Python's table cells keep their base classification; the
            // region is enforced at the table level in `count`.
            return span.base.clone();
        }
        let answer = decisions
            .tables
            .get(&table.table_index.to_string())
            .copied()
            .or(table.answer)
            .unwrap_or_else(|| suggest_table_answer(table));
        match answer {
            TableAnswer::ExcludeAll => {
                return DecisionRecord::new(
                    Decision::Exclude,
                    "T-EXCLUDE-ALL",
                    1.0,
                    "Whole table excluded (per-table decision)",
                    Source::Auto,
                )
            }
            TableAnswer::HeadersOnly if row != table.header_row_index => {
                return DecisionRecord::new(
                    Decision::Exclude,
                    "T-DATA-ROW",
                    1.0,
                    "Data row excluded (headers only)",
                    Source::Auto,
                )
            }
            _ => {}
        }
    }

    let record = block.map(|block| block_decision(document, decisions, block));
    resolve_span(decisions, ranges, span, block, record.as_ref())
}

/// `effective_span` for a span in a block whose decision was already resolved.
/// Saves a decisions-map lookup and a `DecisionRecord` clone per span.
pub fn effective_span_in_block(
    decisions: &Decisions,
    ranges: &BTreeMap<u32, Vec<CitationRange>>,
    span: &Span,
    block: &Block,
    block_record: &DecisionRecord,
) -> DecisionRecord {
    if let Some(record) = manual_span(decisions, span) {
        return record;
    }
    resolve_span(decisions, ranges, span, Some(block), Some(block_record))
}

/// The overlay for a span once the manual-span choice has been ruled out
/// (`None`). Public so the view can reuse its own manual lookup instead of
/// repeating it.
pub fn resolve_span(
    decisions: &Decisions,
    ranges: &BTreeMap<u32, Vec<CitationRange>>,
    span: &Span,
    block: Option<&Block>,
    block_record: Option<&DecisionRecord>,
) -> DecisionRecord {
    if let Some(block) = block {
        let record = block_record.expect("block decision supplied with the block");
        if record.decision == Decision::Exclude {
            // Region exclusions applied during `_prepare` overwrite span
            // records with R-REGION. Appendix/caption exclusions applied
            // later leave the spans at their base classification.
            if matches!(
                record.rule_id.as_deref(),
                Some("R-TITLE_PAGE" | "R-CONTENTS" | "R-ABSTRACT" | "R-REFERENCES")
            ) {
                return DecisionRecord::new(
                    Decision::Exclude,
                    "R-REGION",
                    1.0,
                    format!(
                        "Inherits exclusion from region '{}'",
                        region_name(block.region)
                    ),
                    Source::Auto,
                );
            }
            return span.base.clone();
        }
    }

    if let Some(range) = citation_for(ranges, span, decisions) {
        return DecisionRecord::new(
            Decision::Exclude,
            "I-CITATION",
            0.9,
            "In-text citation (excluded by QCAA rules)",
            range.source,
        );
    }

    span.base.clone()
}

fn add_bucket(
    buckets: &mut BTreeMap<String, u32>,
    samples: &mut BTreeMap<String, Vec<String>>,
    key: &str,
    text: &str,
    n: u32,
) {
    *buckets.entry(key.to_string()).or_insert(0) += n;
    let sample = samples.entry(key.to_string()).or_default();
    if sample.len() < 5 {
        sample.push(text.to_string());
    }
}

fn note_decision(
    decisions: &Decisions,
    footnote: &crate::model::Footnote,
) -> Option<DecisionRecord> {
    let uid = footnote.uid();
    if let Some(choice) = decisions.notes.get(&uid) {
        return Some(choice.as_record());
    }
    Some(match footnote.suggestion {
        NoteSuggestion::Bibliographic => DecisionRecord::new(
            Decision::Exclude,
            "F-SUGGESTED",
            footnote.suggestion_confidence,
            "Suggested: bibliographic footnote",
            Source::Auto,
        ),
        _ => DecisionRecord::new(
            Decision::Count,
            "F-SUGGESTED",
            footnote.suggestion_confidence,
            "Suggested: footnote contains commentary",
            Source::Auto,
        ),
    })
}

pub fn count_words(document: &Document, decisions: &Decisions) -> CountResult {
    let ranges = citation_ranges(document);
    count_words_with_ranges(document, decisions, &ranges)
}

/// A count plus the per-block and per-table counted words that the section
/// breakdown needs. Reusing them avoids a second full span walk per view.
pub struct CountDetail {
    pub result: CountResult,
    pub(crate) block_words: HashMap<u32, u32>,
    pub(crate) table_words: HashMap<usize, u32>,
}

/// `count_words` with citation ranges already computed. The ranges depend only
/// on the document, so the session builds them once at open instead of on every
/// edit.
pub fn count_words_with_ranges(
    document: &Document,
    decisions: &Decisions,
    ranges: &BTreeMap<u32, Vec<CitationRange>>,
) -> CountResult {
    count_words_detailed(document, decisions, ranges).result
}

/// The full count plus the per-block/per-table totals used by the sections.
pub fn count_words_detailed(
    document: &Document,
    decisions: &Decisions,
    ranges: &BTreeMap<u32, Vec<CitationRange>>,
) -> CountDetail {
    let mut block_words: HashMap<u32, u32> = HashMap::new();
    let mut table_words: HashMap<usize, u32> = HashMap::new();
    let mut buckets: BTreeMap<String, u32> = BTreeMap::new();
    let mut samples: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut total: u32 = 0;
    let mut table_summaries = Vec::new();
    let mut citations = crate::model::CitationSummary::default();
    let mut footnotes = crate::model::FootnoteSummary::default();
    let mut math_objects = 0u32;
    let mut unresolved_spans = 0u32;
    let mut unresolved_footnotes = 0u32;

    for block in &document.blocks {
        math_objects += block.math_object_count;
        let record = block_decision(document, decisions, block);
        let mut block_count = 0u32;

        if record.decision == Decision::Exclude {
            let has_manual_count = block.spans.iter().any(|s| {
                decisions
                    .spans
                    .get(&s.id())
                    .is_some_and(|c| c.decision == Decision::Count)
            });
            if !has_manual_count {
                let rule = record.rule_id.clone().unwrap_or_else(|| "R-REGION".into());
                add_bucket(
                    &mut buckets,
                    &mut samples,
                    &format!("excluded:{rule}"),
                    block.text(),
                    block.spans.len() as u32,
                );
                block_words.insert(block.block_index, 0);
                continue;
            }
        }

        if matches!(record.decision, Decision::Flag | Decision::Undecided) {
            add_bucket(
                &mut buckets,
                &mut samples,
                &format!("flagged:{}", region_name(block.region)),
                block.text(),
                block.spans.len() as u32,
            );
            unresolved_spans += block.spans.len() as u32;
            block_words.insert(block.block_index, 0);
            continue;
        }

        // removed block.text();
        for span in &block.spans {
            let decision = effective_span_in_block(decisions, ranges, span, block, &record);
            if decision.decision == Decision::Count {
                total += 1;
                block_count += 1;
            } else {
                let rule = decision.rule_id.clone().unwrap_or_else(|| "unknown".into());
                let key = format!("excluded:{rule}");
                add_bucket(&mut buckets, &mut samples, &key, &span.text, 1);
                if rule == "I-CITATION" {
                    if decision.source == Source::Manual {
                        citations.manual_words += 1;
                    } else {
                        citations.auto_words += 1;
                    }
                }
            }
        }
        block_words.insert(block.block_index, block_count);
    }

    for table in &document.tables {
        if table_is_excluded(document, decisions, table) {
            let n: u32 = table.iter_cells().map(|c| c.spans.len() as u32).sum();
            table_summaries.push(TableSummary {
                index: table.table_index + 1,
                suggestion: table.suggestion.as_str().to_string(),
                confidence: None,
                evidence: None,
                answer: "excluded (region)".to_string(),
                counted: 0,
                excluded: n,
            });
            *buckets
                .entry("table:excluded (in excluded region)".to_string())
                .or_insert(0) += n;
            table_words.insert(table.table_index, 0);
            continue;
        }

        let answer = decisions
            .tables
            .get(&table.table_index.to_string())
            .copied()
            .or(table.answer)
            .unwrap_or_else(|| suggest_table_answer(table));
        let mut counted = 0u32;
        let mut excluded = 0u32;
        for (row_index, row) in table.rows.iter().enumerate() {
            for cell in row {
                math_objects += cell.math_object_count;
                // removed cell.text();
                for span in &cell.spans {
                    let decision = effective_span(
                        document,
                        decisions,
                        ranges,
                        span,
                        Some(cell),
                        Some((table, row_index)),
                    );
                    match decision.decision {
                        Decision::Count => {
                            total += 1;
                            counted += 1;
                        }
                        Decision::Flag | Decision::Undecided => {
                            unresolved_spans += 1;
                        }
                        Decision::Exclude => {
                            excluded += 1;
                        }
                    }
                }
            }
        }
        let label = answer.as_str();
        table_summaries.push(TableSummary {
            index: table.table_index + 1,
            suggestion: table.suggestion.as_str().to_string(),
            confidence: Some((table.suggestion_confidence * 1000.0).round() / 1000.0),
            evidence: table.evidence,
            answer: label.to_string(),
            counted,
            excluded,
        });
        if excluded > 0 {
            *buckets.entry(format!("table:{label}")).or_insert(0) += excluded;
        }
        table_words.insert(table.table_index, counted);
    }

    for footnote in &document.footnotes {
        let spans = make_spans(&footnote.text, u32::MAX);
        match note_decision(decisions, footnote) {
            Some(record) if record.decision == Decision::Count => {
                let mut counted = 0u32;
                for span in &spans {
                    let (_, rec) = classify_span(&span.text, false, "", Some(Source::Auto));
                    if rec.decision == Decision::Count {
                        counted += 1;
                    } else {
                        let rule = rec.rule_id.unwrap_or_else(|| "unknown".into());
                        add_bucket(
                            &mut buckets,
                            &mut samples,
                            &format!("excluded:footnote-{rule}"),
                            &span.text,
                            1,
                        );
                    }
                }
                total += counted;
                footnotes.counted += 1;
                footnotes.counted_words += counted;
            }
            Some(_) => {
                add_bucket(
                    &mut buckets,
                    &mut samples,
                    "footnotes (bibliographic)",
                    &footnote.text,
                    spans.len() as u32,
                );
                footnotes.excluded += 1;
                footnotes.excluded_words += spans.len() as u32;
            }
            None => {
                unresolved_footnotes += 1;
                unresolved_spans += spans.len() as u32;
                *buckets
                    .entry("footnotes (unresolved — not counted)".to_string())
                    .or_insert(0) += spans.len() as u32;
            }
        }
    }

    citations.auto = document
        .citations
        .iter()
        .filter(|c| c.source == Source::Auto)
        .count() as u32;
    citations.manual = document
        .citations
        .iter()
        .filter(|c| c.source == Source::Manual)
        .count() as u32;

    CountDetail {
        result: CountResult {
            total,
            buckets,
            bucket_samples: samples,
            tables: table_summaries,
            citations,
            footnotes,
            math_objects,
            unresolved_spans,
            unresolved_footnotes,
            stated_count: None,
        },
        block_words,
        table_words,
    }
}

/// Per-heading counts, matching `output/stats.py::compute_statistics` except
/// for one correction (deviation 8): excluded blocks and tables contribute
/// nothing, so the section words always add up to `count_words`'s total.
pub fn compute_sections(document: &Document, decisions: &Decisions) -> Vec<SectionCount> {
    let ranges = citation_ranges(document);
    compute_sections_with_ranges(document, decisions, &ranges)
}

/// `compute_sections` with citation ranges already computed for the session.
pub fn compute_sections_with_ranges(
    document: &Document,
    decisions: &Decisions,
    ranges: &BTreeMap<u32, Vec<CitationRange>>,
) -> Vec<SectionCount> {
    let mut counted_by_index: HashMap<u32, u32> = HashMap::new();
    for block in &document.blocks {
        let record = block_decision(document, decisions, block);
        let has_manual_count = block.spans.iter().any(|s| {
            decisions
                .spans
                .get(&s.id())
                .is_some_and(|c| c.decision == Decision::Count)
        });
        if record.decision == Decision::Exclude && !has_manual_count {
            counted_by_index.insert(block.block_index, 0);
            continue;
        }
        if matches!(record.decision, Decision::Flag | Decision::Undecided) {
            counted_by_index.insert(block.block_index, 0);
            continue;
        }
        // removed block.text();
        let count = block
            .spans
            .iter()
            .filter(|s| {
                effective_span_in_block(decisions, ranges, s, block, &record).decision
                    == Decision::Count
            })
            .count() as u32;
        counted_by_index.insert(block.block_index, count);
    }
    let mut table_words: HashMap<usize, u32> = HashMap::new();
    for table in &document.tables {
        if table_is_excluded(document, decisions, table) {
            table_words.insert(table.table_index, 0);
            continue;
        }
        let mut n = 0u32;
        for (row, cells) in table.rows.iter().enumerate() {
            for cell in cells {
                // removed cell.text();
                for span in &cell.spans {
                    if effective_span(
                        document,
                        decisions,
                        ranges,
                        span,
                        Some(cell),
                        Some((table, row)),
                    )
                    .decision
                        == Decision::Count
                    {
                        n += 1;
                    }
                }
            }
        }
        table_words.insert(table.table_index, n);
    }

    let mut items: Vec<(u32, u8, bool, usize)> = Vec::new();
    for (i, b) in document.blocks.iter().enumerate() {
        items.push((b.block_index, 1, false, i));
    }
    for (i, t) in document.tables.iter().enumerate() {
        items.push((t.block_index, 0, true, i));
    }
    items.sort_by_key(|x| (x.0, x.1));

    let mut sections: Vec<SectionCount> = Vec::new();
    let mut current = SectionCount {
        heading: "(start of document)".to_string(),
        words: 0,
        tables: 0,
    };
    for (_, _, is_table, i) in items {
        if is_table {
            let table = &document.tables[i];
            current.words += table_words.get(&table.table_index).copied().unwrap_or(0);
            current.tables += 1;
        } else {
            let block = &document.blocks[i];
            if block.block_type == crate::model::BlockType::Heading {
                if current.words > 0
                    || current.tables > 0
                    || current.heading != "(start of document)"
                {
                    sections.push(current);
                }
                current = SectionCount {
                    heading: if block.text().trim().is_empty() {
                        "(untitled)".to_string()
                    } else {
                        block.text().trim().to_string()
                    },
                    words: counted_by_index
                        .get(&block.block_index)
                        .copied()
                        .unwrap_or(0),
                    tables: 0,
                };
            } else {
                current.words += counted_by_index
                    .get(&block.block_index)
                    .copied()
                    .unwrap_or(0);
            }
        }
    }
    if current.words > 0 || current.tables > 0 || current.heading != "(start of document)" {
        sections.push(current);
    }
    sections
        .into_iter()
        .filter(|s| s.words > 0 || s.tables > 0)
        .collect()
}

/// The section breakdown from a count that already recorded per-block and
/// per-table totals. The assembly is identical to `compute_sections`; only the
/// span walk is skipped, so the numbers match by construction.
pub fn sections_from_detail(document: &Document, detail: &CountDetail) -> Vec<SectionCount> {
    let mut items: Vec<(u32, u8, bool, usize)> = Vec::new();
    for (i, b) in document.blocks.iter().enumerate() {
        items.push((b.block_index, 1, false, i));
    }
    for (i, t) in document.tables.iter().enumerate() {
        items.push((t.block_index, 0, true, i));
    }
    items.sort_by_key(|x| (x.0, x.1));

    let mut sections: Vec<SectionCount> = Vec::new();
    let mut current = SectionCount {
        heading: "(start of document)".to_string(),
        words: 0,
        tables: 0,
    };
    for (_, _, is_table, i) in items {
        if is_table {
            let table = &document.tables[i];
            current.words += detail
                .table_words
                .get(&table.table_index)
                .copied()
                .unwrap_or(0);
            current.tables += 1;
        } else {
            let block = &document.blocks[i];
            let words = detail
                .block_words
                .get(&block.block_index)
                .copied()
                .unwrap_or(0);
            if block.block_type == crate::model::BlockType::Heading {
                if current.words > 0
                    || current.tables > 0
                    || current.heading != "(start of document)"
                {
                    sections.push(current);
                }
                current = SectionCount {
                    heading: if block.text().trim().is_empty() {
                        "(untitled)".to_string()
                    } else {
                        block.text().trim().to_string()
                    },
                    words,
                    tables: 0,
                };
            } else {
                current.words += words;
            }
        }
    }
    if current.words > 0 || current.tables > 0 || current.heading != "(start of document)" {
        sections.push(current);
    }
    sections
        .into_iter()
        .filter(|s| s.words > 0 || s.tables > 0)
        .collect()
}

pub fn counted_words(document: &Document, decisions: &Decisions) -> u32 {
    count_words(document, decisions).total
}

pub fn total_math(document: &Document) -> u32 {
    document
        .blocks
        .iter()
        .map(|b| b.math_object_count)
        .sum::<u32>()
        + document
            .tables
            .iter()
            .flat_map(|t| t.iter_cells())
            .map(|c| c.math_object_count)
            .sum::<u32>()
}

pub fn is_equation_heavy(block: &Block) -> bool {
    is_equation_heavy_block(block)
}

pub fn token_count(text: &str) -> usize {
    tokenize(text).len()
}
