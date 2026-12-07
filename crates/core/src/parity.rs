//! Per-span parity dump. The diff, not the total, is the oracle: one
//! wrongly counted span and one wrongly excluded span cancel out.

use crate::citations::citation_ranges;
use crate::count::{block_decision, compute_sections, effective_span};
use crate::model::{Decision, Decisions, Document};
use crate::pipeline::apply;
use crate::regions::region_name;
use serde_json::{json, Value};
use std::collections::BTreeMap;

pub fn dump(document: &Document, decisions: &Decisions) -> Value {
    let result = apply(document, decisions);
    let ranges = citation_ranges(document);

    let blocks: Vec<Value> = document
        .blocks
        .iter()
        .map(|block| {
            let region_record = block_decision(document, decisions, block);
            // removed block.text();
            let spans: Vec<Value> = block
                .spans
                .iter()
                .map(|span| {
                    let record =
                        effective_span(document, decisions, &ranges, span, Some(block), None);
                    json!({
                        "id": span.id(),
                        "text": span.text,
                        "type": span.span_type,
                        "decision": record.decision,
                        "rule": record.rule_id,
                        "reason": record.reason,
                        "confidence": record.confidence,
                        "source": record.source,
                        "tags": span.tags.iter().collect::<Vec<_>>(),
                    })
                })
                .collect();
            json!({
                "index": block.block_index,
                "type": block.block_type,
                "region": region_name(block.region),
                "region_decision": region_record.decision,
                "region_rule": region_record.rule_id,
                "region_confidence": region_record.confidence,
                "region_source": region_record.source,
                "text": block.text(),
                "is_visual": block.is_visual,
                "spans": spans,
            })
        })
        .collect();

    let tables: Vec<Value> = document
        .tables
        .iter()
        .map(|table| {
            let answer = decisions
                .tables
                .get(&table.table_index.to_string())
                .copied()
                .or(table.answer);
            let rows: Vec<Value> = table
                .rows
                .iter()
                .enumerate()
                .map(|(row_index, row)| {
                    let cells: Vec<Value> = row
                        .iter()
                        .map(|cell| {
                            // removed cell.text();
                            let spans: Vec<Value> = cell
                                .spans
                                .iter()
                                .map(|span| {
                                    let record = effective_span(
                                        document,
                                        decisions,
                                        &ranges,
                                        span,
                                        Some(cell),
                                        Some((table, row_index)),
                                    );
                                    json!({
                                        "id": span.id(),
                                        "text": span.text,
                                        "type": span.span_type,
                                        "decision": record.decision,
                                        "rule": record.rule_id,
                                        "reason": record.reason,
                                        "confidence": record.confidence,
                                        "source": record.source,
                                    })
                                })
                                .collect();
                            json!({
                                "block_index": cell.block_index,
                                "text": cell.text(),
                                "spans": spans,
                            })
                        })
                        .collect();
                    json!({ "cells": cells })
                })
                .collect();
            json!({
                "index": table.table_index,
                "region": region_name(table.region),
                "suggestion": table.suggestion,
                "confidence": table.suggestion_confidence,
                "evidence": table.evidence,
                "answer": answer,
                "headers_only_row": table.header_row_index,
                "rows": rows,
            })
        })
        .collect();

    let footnotes: Vec<Value> = document
        .footnotes
        .iter()
        .map(|note| {
            let uid = note.uid();
            let decision = decisions.notes.get(&uid).map(|c| c.decision).unwrap_or(
                if note.suggestion == crate::model::NoteSuggestion::Bibliographic {
                    Decision::Exclude
                } else {
                    Decision::Count
                },
            );
            json!({
                "uid": uid,
                "id": note.footnote_id,
                "kind": note.kind,
                "text": note.text,
                "suggestion": note.suggestion,
                "confidence": note.suggestion_confidence,
                "answer": decision,
            })
        })
        .collect();

    let citations: Vec<Value> = document
        .citations
        .iter()
        .map(|citation| {
            json!({
                "text": citation.text,
                "occurrences": citation.occurrences,
                "source": citation.source,
                "pattern": citation.pattern_name,
            })
        })
        .collect();

    let sections = compute_sections(document, decisions);

    json!({
        "filename": document.filename,
        "total": result.total,
        "buckets": result.buckets,
        "bucket_samples": result.bucket_samples,
        "tables": result.tables,
        "citations": result.citations,
        "footnotes": result.footnotes,
        "math_objects": result.math_objects,
        "unresolved_spans": result.unresolved_spans,
        "unresolved_footnotes": result.unresolved_footnotes,
        "stated_count": result.stated_count,
        "notices": document.notices,
        "sections": sections,
        "blocks": blocks,
        "table_groups": tables,
        "note_groups": footnotes,
        "citation_groups": citations,
    })
}

/// Compact per-span projection used by the diff tool.
pub fn span_map(dump: &Value) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    let mut push = |container: &Value| {
        if let Some(spans) = container.get("spans").and_then(Value::as_array) {
            for span in spans {
                if let Some(id) = span.get("id").and_then(Value::as_str) {
                    out.insert(
                        id.to_string(),
                        json!({
                            "rule": span.get("rule"),
                            "decision": span.get("decision"),
                        }),
                    );
                }
            }
        }
    };
    if let Some(blocks) = dump.get("blocks").and_then(Value::as_array) {
        for block in blocks {
            push(block);
        }
    }
    if let Some(tables) = dump.get("table_groups").and_then(Value::as_array) {
        for table in tables {
            if let Some(rows) = table.get("rows").and_then(Value::as_array) {
                for row in rows {
                    if let Some(cells) = row.get("cells").and_then(Value::as_array) {
                        for cell in cells {
                            push(cell);
                        }
                    }
                }
            }
        }
    }
    out
}
