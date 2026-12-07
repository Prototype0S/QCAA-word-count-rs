//! Table classification and suggested answers.

use crate::classify::{classify_span, is_numeric_token};
use crate::model::{Evidence, Table, TableAnswer, TableClass};
use crate::text::tokenize;
use regex::Regex;
use std::sync::OnceLock;

const CALC_OPERATOR_CHARS: &str = "+-*/=×÷^<>≤≥≈√";

fn prose_run_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b[a-z]{2,}(?:\s+[a-z]{2,}){1,}\b").unwrap())
}

pub fn classify_table(table: &mut Table) -> (TableClass, f32) {
    let mut total_cells = 0u32;
    let mut prose_cells = 0u32;
    let mut operator_cells = 0u32;
    let mut total_tokens = 0u32;
    let mut numeric_tokens = 0u32;
    let mut equation_chars = 0u32;

    for cell in table.iter_cells() {
        let text = cell.text();
        if text.trim().is_empty() {
            continue;
        }
        total_cells += 1;
        if prose_run_re().is_match(&text.to_lowercase()) {
            prose_cells += 1;
        }
        let cell_has_operator = text.chars().any(|c| CALC_OPERATOR_CHARS.contains(c));
        if cell_has_operator {
            operator_cells += 1;
            equation_chars += text
                .chars()
                .filter(|c| CALC_OPERATOR_CHARS.contains(*c))
                .count() as u32;
        }
        for tok in tokenize(text) {
            total_tokens += 1;
            if is_numeric_token(tok) {
                numeric_tokens += 1;
            }
        }
    }

    if total_cells == 0 || total_tokens == 0 {
        table.evidence = Some(Evidence {
            cells: total_cells,
            prose: 0.0,
            numeric: 0.0,
            operators: 0.0,
        });
        return (TableClass::Ambiguous, 0.0);
    }

    let prose_ratio = prose_cells as f32 / total_cells as f32;
    let operator_ratio = operator_cells as f32 / total_cells as f32;
    let numeric_ratio = numeric_tokens as f32 / total_tokens as f32;
    let boost = (equation_chars as f32 / 10.0).min(0.5);
    table.evidence = Some(Evidence {
        cells: total_cells,
        prose: prose_ratio,
        numeric: numeric_ratio,
        operators: operator_ratio,
    });

    let information = prose_ratio;
    let calculation = (operator_ratio + boost).min(1.0);
    let raw = numeric_ratio;
    let (best_class, best_score) = if information >= calculation && information >= raw {
        (TableClass::Information, information)
    } else if calculation >= raw {
        (TableClass::Calculation, calculation)
    } else {
        (TableClass::RawData, raw)
    };
    let mut scores = [information, calculation, raw];
    scores.sort_by(|a, b| b.partial_cmp(a).unwrap());
    let margin = best_score - scores[1];
    let confidence = ((best_score * 0.6) + (margin * 0.4)).clamp(0.0, 1.0);
    if best_score < 0.4 {
        return (TableClass::Ambiguous, confidence);
    }
    (best_class, confidence)
}

pub fn suggest_table_answer(table: &Table) -> TableAnswer {
    match table.suggestion {
        TableClass::Calculation | TableClass::RawData => TableAnswer::ExcludeAll,
        _ => TableAnswer::CountAll,
    }
}

pub fn table_has_strong_default(table: &Table) -> bool {
    table.suggestion != TableClass::Ambiguous && table.suggestion_confidence >= 0.5
}

/// Base classification for a cell span; table-answer overlays live in
/// `count::effective`.
pub fn classify_cell_span(text: &str, equation_heavy: bool) -> crate::model::SpanType {
    classify_span(text, equation_heavy, "", Some(crate::model::Source::Auto)).0
}
