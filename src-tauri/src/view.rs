//! The JSON the UI renders. One shape for every command that returns state,
//! so the frontend never has to reconcile two models.

use qcaa_core::citations::citation_ranges;
use qcaa_core::count::{
    block_decision, compute_sections_with_ranges, effective_span, table_is_excluded,
};
use qcaa_core::model::{
    CountResult, Decision, DecisionRecord, Decisions, Document, NoteSuggestion, SectionCount,
    Source, TableAnswer,
};
use qcaa_core::text::make_spans;
use serde::Serialize;
use std::borrow::Cow;

#[derive(Serialize, Clone)]
pub struct SpanView {
    pub id: String,
    pub text: String,
    /// Character offsets into the block/cell text. The window renders whole
    /// blocks as text and maps a click back to the word, so it needs the
    /// offsets rather than one DOM node per word.
    pub char_start: u32,
    pub char_end: u32,
    pub decision: &'static str,
    pub rule: Option<String>,
    pub reason: Option<Cow<'static, str>>,
    pub source: &'static str,
    pub confidence: Option<f32>,
    pub manual: bool,
    pub words: u32,
}

#[derive(Serialize)]
pub struct BlockView {
    pub index: u32,
    pub text: String,
    pub block_type: &'static str,
    pub level: Option<u32>,
    pub region: &'static str,
    pub decision: &'static str,
    pub rule: Option<String>,
    pub reason: Option<Cow<'static, str>>,
    pub manual: bool,
    pub caption: bool,
    pub words: u32,
    pub span_count: u32,
    pub spans: Vec<SpanView>,
}

#[derive(Serialize)]
pub struct CellView {
    pub block_index: u32,
    pub text: String,
    pub spans: Vec<SpanView>,
}

#[derive(Serialize)]
pub struct TableView {
    pub index: usize,
    pub region: &'static str,
    pub suggestion: &'static str,
    pub confidence: f32,
    pub answer: &'static str,
    pub words: u32,
    pub rows: Vec<Vec<CellView>>,
}

#[derive(Serialize)]
pub struct NoteView {
    pub uid: String,
    pub text: String,
    pub suggestion: &'static str,
    pub confidence: f32,
    pub decision: &'static str,
    pub words: u32,
    pub manual: bool,
}

#[derive(Serialize)]
pub struct SectionView {
    pub heading: String,
    pub words: u32,
    pub tables: u32,
}

#[derive(Serialize)]
pub struct CountView {
    pub total: u32,
    pub stated_count: Option<u32>,
    pub buckets: Vec<(String, u32)>,
    pub sections: Vec<SectionView>,
    pub math_objects: u32,
    pub unresolved_spans: u32,
    pub unresolved_footnotes: u32,
    pub confidence: f32,
    pub low_confidence: u32,
}

#[derive(Serialize)]
pub struct DocumentView {
    pub path: String,
    pub filename: String,
    pub notices: Vec<String>,
    pub counts: CountView,
    pub blocks: Vec<BlockView>,
    pub tables: Vec<TableView>,
    pub notes: Vec<NoteView>,
    pub citations: Vec<CitationView>,
    pub dirty: bool,
}

#[derive(Serialize)]
pub struct CitationView {
    pub text: String,
    pub occurrences: u32,
    pub pattern: Option<String>,
    pub counted: bool,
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

fn decision_name(decision: Decision) -> &'static str {
    match decision {
        Decision::Count => "count",
        Decision::Exclude => "exclude",
        Decision::Flag | Decision::Undecided => "flag",
    }
}

fn source_name(source: qcaa_core::model::Source) -> &'static str {
    match source {
        qcaa_core::model::Source::Auto => "auto",
        qcaa_core::model::Source::Manual => "manual",
        qcaa_core::model::Source::Default => "default",
    }
}

fn table_suggestion_name(suggestion: qcaa_core::model::TableClass) -> &'static str {
    use qcaa_core::model::TableClass;
    match suggestion {
        TableClass::Information => "Information",
        TableClass::Calculation => "Calculation",
        TableClass::RawData => "RawData",
        TableClass::Ambiguous => "Ambiguous",
    }
}

fn note_suggestion_name(suggestion: NoteSuggestion) -> &'static str {
    match suggestion {
        NoteSuggestion::Bibliographic => "Bibliographic",
        NoteSuggestion::Commentary => "Commentary",
        NoteSuggestion::Ambiguous => "Ambiguous",
    }
}

fn span_view(record: &DecisionRecord, span: &qcaa_core::model::Span) -> SpanView {
    SpanView {
        id: span.id(),
        text: span.text.clone(),
        char_start: span.char_start,
        char_end: span.char_end,
        decision: decision_name(record.decision),
        rule: record.rule_id.clone(),
        reason: record.reason.clone(),
        source: source_name(record.source),
        confidence: record.confidence,
        manual: record.source == qcaa_core::model::Source::Manual,
        words: u32::from(record.decision == Decision::Count),
    }
}

fn count_view(result: &CountResult, sections: &[SectionCount]) -> CountView {
    CountView {
        total: result.total,
        stated_count: result.stated_count,
        buckets: result
            .buckets
            .iter()
            .map(|(key, words)| (key.clone(), *words))
            .collect(),
        sections: sections
            .iter()
            .map(|section| SectionView {
                heading: section.heading.clone(),
                words: section.words,
                tables: section.tables,
            })
            .collect(),
        math_objects: result.math_objects,
        unresolved_spans: result.unresolved_spans,
        unresolved_footnotes: result.unresolved_footnotes,
        confidence: 1.0,
        low_confidence: 0,
    }
}

pub fn document_view(
    path: &std::path::Path,
    document: &Document,
    decisions: &Decisions,
    result: &CountResult,
    dirty: bool,
) -> DocumentView {
    let ranges = citation_ranges(document);
    document_view_with_ranges(path, document, decisions, result, dirty, &ranges)
}

/// `document_view` with citation ranges already computed (once per session).
pub fn document_view_with_ranges(
    path: &std::path::Path,
    document: &Document,
    decisions: &Decisions,
    result: &CountResult,
    dirty: bool,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
) -> DocumentView {
    let sections = compute_sections_with_ranges(document, decisions, ranges);
    build_view(path, document, decisions, result, &sections, dirty, ranges)
}

/// Build the view from a count that already has per-block totals, so the
/// section list needs no extra span walk.
pub fn document_view_from_detail(
    path: &std::path::Path,
    document: &Document,
    decisions: &Decisions,
    detail: &qcaa_core::count::CountDetail,
    dirty: bool,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
) -> DocumentView {
    let sections = qcaa_core::count::sections_from_detail(document, detail);
    build_view(
        path,
        document,
        decisions,
        &detail.result,
        &sections,
        dirty,
        ranges,
    )
}

/// Counts for a delta update, using the per-block totals already computed.
pub fn counts_from_detail(
    document: &Document,
    detail: &qcaa_core::count::CountDetail,
) -> CountView {
    let sections = qcaa_core::count::sections_from_detail(document, detail);
    count_view(&detail.result, &sections)
}

fn block_spans(
    decisions: &Decisions,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    block: &qcaa_core::model::Block,
    record: &DecisionRecord,
) -> Vec<SpanView> {
    // `count_words` decides these two cases once for the whole block, so the
    // view must too or the colours lie.
    let flagged = matches!(record.decision, Decision::Flag | Decision::Undecided);
    let whole_excluded = record.decision == Decision::Exclude
        && !block.spans.iter().any(|span| {
            decisions
                .spans
                .get(&span.id())
                .is_some_and(|choice| choice.decision == Decision::Count)
        });
    block
        .spans
        .iter()
        .map(|span| {
            let effective = match decisions.spans.get(&span.id()) {
                Some(choice) => choice.as_record(),
                None => {
                    let resolved = qcaa_core::count::resolve_span(
                        decisions,
                        ranges,
                        span,
                        Some(block),
                        Some(record),
                    );
                    if (flagged || whole_excluded) && resolved.decision == Decision::Count {
                        record.clone()
                    } else {
                        resolved
                    }
                }
            };
            span_view(&effective, span)
        })
        .collect()
}

fn table_rows_for(
    document: &Document,
    decisions: &Decisions,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    table: &qcaa_core::model::Table,
) -> Vec<Vec<CellView>> {
    let excluded_by_region = table_is_excluded(document, decisions, table);
    let region_record = DecisionRecord::new(
        Decision::Exclude,
        "R-REGION",
        1.0,
        format!(
            "Inherits exclusion from region '{}'",
            qcaa_core::regions::region_name(table.region)
        ),
        Source::Auto,
    );
    table
        .rows
        .iter()
        .enumerate()
        .map(|(row_index, row)| {
            row.iter()
                .map(|cell| {
                    let spans = cell
                        .spans
                        .iter()
                        .map(|span| {
                            let effective = match decisions.spans.get(&span.id()) {
                                Some(choice) => choice.as_record(),
                                None if excluded_by_region => region_record.clone(),
                                None => effective_span(
                                    document,
                                    decisions,
                                    ranges,
                                    span,
                                    Some(cell),
                                    Some((table, row_index)),
                                ),
                            };
                            span_view(&effective, span)
                        })
                        .collect::<Vec<_>>();
                    CellView {
                        block_index: cell.block_index,
                        text: cell.raw_text.clone(),
                        spans,
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn table_words_of(rows: &[Vec<CellView>]) -> u32 {
    rows.iter()
        .flatten()
        .flat_map(|cell| cell.spans.iter())
        .map(|span| span.words)
        .sum()
}

/// What changed in the document for a single-span delta update.
#[derive(Serialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UpdateTarget {
    Block {
        index: u32,
        words: u32,
        span_count: u32,
    },
    Table {
        index: usize,
        words: u32,
    },
}

/// Resolve one span and the totals of the block or table that contains it.
/// This is the delta path for a word click: it builds one span instead of the
/// whole document view.
pub fn span_update(
    document: &Document,
    decisions: &Decisions,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
    id: &str,
) -> Option<(SpanView, UpdateTarget)> {
    let block_index: u32 = id.split(':').next()?.parse().ok()?;
    if let Some(block) = document
        .blocks
        .iter()
        .find(|block| block.block_index == block_index)
    {
        let record = block_decision(document, decisions, block);
        let position = block.spans.iter().position(|span| span.id() == id)?;
        let spans = block_spans(decisions, ranges, block, &record);
        let words = spans.iter().map(|span| span.words).sum();
        let span = spans.into_iter().nth(position)?;
        return Some((
            span,
            UpdateTarget::Block {
                index: block.block_index,
                words,
                span_count: block.spans.len() as u32,
            },
        ));
    }
    for table in &document.tables {
        let found = table.rows.iter().enumerate().find_map(|(row, cells)| {
            cells.iter().enumerate().find_map(|(column, cell)| {
                if cell.block_index != block_index {
                    return None;
                }
                let position = cell.spans.iter().position(|span| span.id() == id)?;
                Some((row, column, position))
            })
        });
        let Some((row_index, column_index, position)) = found else {
            continue;
        };
        let rows = table_rows_for(document, decisions, ranges, table);
        let words = table_words_of(&rows);
        let span = rows
            .get(row_index)?
            .get(column_index)?
            .spans
            .get(position)?
            .clone();
        return Some((
            span,
            UpdateTarget::Table {
                index: table.table_index,
                words,
            },
        ));
    }
    None
}

fn build_view(
    path: &std::path::Path,
    document: &Document,
    decisions: &Decisions,
    result: &CountResult,
    sections: &[SectionCount],
    dirty: bool,
    ranges: &std::collections::BTreeMap<u32, Vec<qcaa_core::citations::CitationRange>>,
) -> DocumentView {
    let blocks: Vec<BlockView> = document
        .blocks
        .iter()
        .map(|block| {
            let record = block_decision(document, decisions, block);
            let spans = block_spans(decisions, ranges, block, &record);
            BlockView {
                index: block.block_index,
                text: block.raw_text.clone(),
                block_type: block_type_name(block.block_type),
                level: qcaa_core::ingest::heading_level_from_style(block.style_name.as_deref()),
                region: qcaa_core::regions::region_name(block.region),
                decision: decision_name(record.decision),
                rule: record.rule_id.clone(),
                reason: record.reason.clone(),
                manual: decisions
                    .blocks
                    .get(&block.block_index.to_string())
                    .is_some_and(|choice| choice.source == Source::Manual),
                caption: block.region_record.rule_id.as_deref() == Some("R-CAPTION"),
                words: spans.iter().map(|span| span.words).sum(),
                span_count: spans.len() as u32,
                spans,
            }
        })
        .collect();

    let tables: Vec<TableView> = document
        .tables
        .iter()
        .map(|table| {
            let answer = qcaa_core::pipeline::table_answer_for(decisions, table);
            let rows = table_rows_for(document, decisions, ranges, table);
            let words = table_words_of(&rows);
            TableView {
                index: table.table_index,
                region: qcaa_core::regions::region_name(table.region),
                suggestion: table_suggestion_name(table.suggestion),
                confidence: table.suggestion_confidence,
                answer: match answer {
                    TableAnswer::CountAll => "count_all",
                    TableAnswer::ExcludeAll => "exclude_all",
                    TableAnswer::HeadersOnly => "headers_only",
                },
                words,
                rows,
            }
        })
        .collect();

    let notes = document
        .footnotes
        .iter()
        .map(|note| {
            let uid = note.uid();
            let choice = decisions.notes.get(&uid);
            let decision = match choice {
                Some(record) => record.decision,
                None if note.suggestion == NoteSuggestion::Bibliographic => Decision::Exclude,
                None => Decision::Count,
            };
            let words = make_spans(&note.text, u32::MAX)
                .iter()
                .filter(|span| {
                    qcaa_core::classify::classify_span(&span.text, false, "", Some(Source::Auto))
                        .1
                        .decision
                        == Decision::Count
                })
                .count() as u32;
            NoteView {
                uid,
                text: note.text.clone(),
                suggestion: note_suggestion_name(note.suggestion),
                confidence: note.suggestion_confidence,
                decision: decision_name(decision),
                words: if decision == Decision::Count {
                    words
                } else {
                    0
                },
                manual: choice.is_some_and(|c| c.source == Source::Manual),
            }
        })
        .collect();

    let citations = document
        .citations
        .iter()
        .map(|citation| CitationView {
            text: citation.text.clone(),
            occurrences: citation.occurrences,
            pattern: citation.pattern_name.clone(),
            counted: decisions
                .citations_counted
                .contains(&citation.text.to_lowercase()),
        })
        .collect();

    let mut counts = count_view(result, sections);
    let mut sum = 0.0f32;
    let mut seen = 0u32;
    for span in blocks.iter().flat_map(|block| block.spans.iter()).chain(
        tables
            .iter()
            .flat_map(|table| table.rows.iter())
            .flat_map(|row| row.iter())
            .flat_map(|cell| cell.spans.iter()),
    ) {
        if let Some(confidence) = span.confidence {
            sum += confidence;
            seen += 1;
            if confidence < 0.7 {
                counts.low_confidence += 1;
            }
        }
    }
    counts.confidence = if seen > 0 { sum / seen as f32 } else { 1.0 };

    DocumentView {
        path: path.display().to_string(),
        filename: document
            .filename
            .clone()
            .unwrap_or_else(|| "document".to_string()),
        notices: document.notices.clone(),
        counts,
        blocks,
        tables,
        notes,
        citations,
        dirty,
    }
}
