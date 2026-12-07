use qcaa_core::classify::{classify_span, explain_steps, is_equation_heavy_spans};
use qcaa_core::model::{Decision, Source, SpanType};
use qcaa_core::text::make_spans;

fn decision(tok: &str) -> (SpanType, Decision, String) {
    let (span_type, record) = classify_span(tok, false, "", Some(Source::Auto));
    (
        span_type,
        record.decision,
        record.rule_id.unwrap_or_default(),
    )
}

#[test]
fn counts_words_units_and_formulae() {
    for tok in [
        "word", "37°C", "5kg", "m²", "H₂O", "H2O", "Ca²⁺", "C6", "3D", "5v", "USB", "kg",
    ] {
        let (_, decision, rule) = decision(tok);
        assert_eq!(decision, Decision::Count, "{tok} gave {rule}");
    }
}

#[test]
fn excludes_numbers_symbols_equations_dates_and_links() {
    for tok in [
        "42",
        "$",
        "πr²",
        "3/4/2026",
        "test@example.com",
        "https://example.com",
    ] {
        let (_, decision, rule) = decision(tok);
        assert_eq!(decision, Decision::Exclude, "{tok} gave {rule}");
    }
}

#[test]
fn temperature_units_are_included() {
    for tok in ["°C", "°F", "℃", "℉"] {
        assert_eq!(decision(tok).1, Decision::Count, "{tok}");
    }
}

#[test]
fn equations_beat_numbers() {
    assert_eq!(decision("x²").2, "I-EQUATION");
    assert_eq!(decision("p<0.05").2, "I-EQUATION");
    assert_eq!(decision("2020q").2, "I-NUMBER-UNIT");
}

#[test]
fn article_a_survives_equation_heavy_text() {
    let spans = make_spans("a x 2 = 1", 0);
    assert!(is_equation_heavy_spans(&spans));
    let (_, record) = classify_span("a", true, "", Some(Source::Auto));
    assert_eq!(record.decision, Decision::Count);
}

#[test]
fn tokenizer_matches_whitespace_split_and_char_offsets() {
    let text = "Hello, world 42";
    let spans = make_spans(text, 7);
    assert_eq!(spans.len(), 3);
    assert_eq!(spans[0].text, "Hello,");
    assert_eq!((spans[0].char_start, spans[0].char_end), (0, 6));
    assert_eq!((spans[1].char_start, spans[1].char_end), (7, 12));
    assert_eq!(spans[2].block_index, 7);
    assert_eq!(&text[7..12], "world");
}

#[test]
fn explain_has_a_match_for_every_token() {
    for tok in ["5kg", "42", "H2O", "℃", "test@example.com"] {
        let steps = explain_steps(tok, false);
        assert!(steps.iter().any(|step| step.matched), "{tok}");
    }
    assert!(explain_steps("word", false)
        .iter()
        .all(|step| !step.matched));
}

/// The differential fuzzer (`tools/fuzz_classify.py`) found that ASCII-only
/// digit checks counted Arabic-Indic digits and circled numerals as words.
/// Python's `str.isdigit()` excludes them; QCAA does too.
#[test]
fn non_ascii_digits_are_numbers_not_words() {
    for tok in [
        "\u{0663}",
        "\u{0967}\u{0968}\u{0969}",
        "\u{2460}",
        "\u{2469}",
        "\u{0663}+\u{0664}",
    ] {
        let (_, decision, rule) = decision(tok);
        assert_eq!(decision, Decision::Exclude, "{tok:?} gave {rule}");
        assert_ne!(rule, "I-WORD", "{tok:?} counted as a word");
    }
    assert_eq!(decision("\u{0663}").2, "I-NUMBER");
    assert_eq!(decision("\u{0663}+\u{0664}").2, "I-EQUATION");
}
