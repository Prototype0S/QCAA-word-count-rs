//! The single span classifier. Order is load-bearing; see AI_SPEC.md §4.
//! `explain_steps` derives from the same predicates.

use crate::model::{Block, Decision, DecisionRecord, Source, SpanType};
use regex::Regex;
use std::sync::OnceLock;
use unicode_normalization::UnicodeNormalization;

const MATH_SYMBOLS: &str = "=×÷^*≤≥≈√∫Σ∑∴∵±∓∂∇∝∞→←⇒⇔∈∉∪∩°′″";
const SUPERSCRIPT_DIGITS: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹";
const SUBSCRIPT_DIGITS: &str = "₀₁₂₃₄₅₆₇₈₉";
const GREEK_LETTERS: &str = "αβγδεζηθικλμνξοπρστυφχψωΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ";
const FRACTION_CHARS: &str = "½⅓⅔¼¾⅕⅖⅗⅘⅙⅚⅐⅛⅜⅝⅞⅑⅒";
const TEMPERATURE_UNITS: [&str; 4] = ["°C", "°F", "℃", "℉"];
const TRAILING_PUNCT: &str = ".,;:!?)]}'\"\u{2019}\u{201d}\u{00bb}\u{203a}";
const EDGE_PUNCT: &str = ".,;:!?()[]{}\"'<>";

const UNIT_SYMBOLS: &str = "kg|g|mg|µg|μg|t|\
m|cm|mm|km|nm|µm|μm|in|ft|yd|mi|\
s|ms|µs|μs|ns|h|hr|hrs|min|mins|\
l|ml|dl|cl|µl|μl|ul|\
mol|mmol|µmol|μmol|\
k|n|kn|j|kj|mj|w|kw|mw|gw|wh|kwh|\
v|mv|kv|a|ma|µa|ua|na|ah|mah|\
pa|kpa|mpa|gpa|hz|khz|mhz|ghz|\
f|mf|uf|µf|nf|pf|h|mh|uh|µh|\
ω|ohm|ohms|kω|mω|\
rpm|rad|sr|cd|lm|lx|bq|gy|sv|kat|bar|atm|psi|\
°c|°|°f|℃|℉";

const TECH_ADJECTIVES: [&str; 14] = [
    "1d", "2d", "3d", "4d", "1k", "2k", "3k", "4k", "5k", "8k", "5g", "6g", "2fa", "3pl",
];

fn url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:https?://\S+|www\.\S+|ftp://\S+|<https?://[^>]+>)$").unwrap()
    })
}

fn email_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Za-z0-9._%+-]+@(?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,}$").unwrap())
}

fn date_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{1,4}[/.-]\d{1,2}[/.-]\d{1,4}$").unwrap())
}

fn number_unit_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(&format!(
            r"^-?(\d+(?:\.\d+)?)(°?[a-zA-ZµμΩω][a-zA-Z0-9/%^Ωω{sup}]*|°|[℃℉])$",
            sup = SUPERSCRIPT_DIGITS
        ))
        .unwrap()
    })
}

fn unit_only_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(&format!("(?i)^(?:{UNIT_SYMBOLS})$")).unwrap())
}

fn ordinal_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^-?\d+(?:st|nd|rd|th)$").unwrap())
}

fn number_word_number_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^\d+-(?:to|in|by|on|at|of|per)-\d+$").unwrap())
}

fn chem_multi_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Z][a-z]?\d*(?:[A-Z][a-z]?\d*)+$").unwrap())
}

fn chem_single_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Z][a-z]?\d*$").unwrap())
}

fn charge_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[⁰¹²³⁴⁵⁶⁷⁸⁹]*[⁺⁻+\-]+$").unwrap())
}

fn label_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^[A-Z]{1,3}\d{1,2}$").unwrap())
}

fn number_letter_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^-?\d+(?:\.\d+)?[a-z]$").unwrap())
}

fn normalise_chars_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new("[\u{FF01}-\u{FF5E}\u{FB00}-\u{FB06}]").unwrap())
}

fn has_any(tok: &str, set: &str) -> bool {
    tok.chars().any(|c| set.contains(c))
}

fn is_temperature_unit(tok: &str) -> bool {
    TEMPERATURE_UNITS.contains(&tok)
}

pub fn is_url_token(tok: &str) -> bool {
    url_re().is_match(tok)
}

pub fn is_email_token(tok: &str) -> bool {
    email_re().is_match(tok.trim_matches(|c| EDGE_PUNCT.contains(c)))
}

pub fn is_date_token(tok: &str) -> bool {
    let core = tok.trim_matches(|c| EDGE_PUNCT.contains(c));
    date_re().is_match(core)
}

pub fn is_superscript_unit_token(tok: &str) -> bool {
    let base = tok.trim_end_matches(|c| SUPERSCRIPT_DIGITS.contains(c));
    if base == tok || base.is_empty() {
        return false;
    }
    if base.chars().count() < 2 && base != "m" {
        return false;
    }
    unit_only_re().is_match(base)
}

pub fn is_chemical_formula(tok: &str) -> bool {
    if tok.is_empty() || !tok.starts_with(|c: char| c.is_ascii_uppercase()) {
        return false;
    }
    let has_charge = charge_re().find(tok).is_some();
    let core = charge_re().replace(tok, "");
    if core.is_empty() || !core.starts_with(|c: char| c.is_ascii_uppercase()) {
        return false;
    }
    let core_ascii: String = core
        .chars()
        .map(|c| match c {
            '₀' => '0',
            '₁' => '1',
            '₂' => '2',
            '₃' => '3',
            '₄' => '4',
            '₅' => '5',
            '₆' => '6',
            '₇' => '7',
            '₈' => '8',
            '₉' => '9',
            other => other,
        })
        .collect();
    if chem_multi_re().is_match(&core_ascii) {
        return true;
    }
    if has_charge || has_any(tok, SUBSCRIPT_DIGITS) {
        return chem_single_re().is_match(&core_ascii);
    }
    false
}

/// Digits, including the non-ASCII ones Python accepts with `str.isdigit()`.
///
/// `char::is_numeric` is a little wider than Python's `isdigit()`: it also
/// accepts fractions (½) and Roman numerals (Ⅻ). Counting those as words is
/// wrong under QCAA rules, so the wider set is deliberate. Deviation 6 in
/// docs/PARITY.md; the differential fuzzer pins the rest of the agreement.
fn is_digit_char(c: char) -> bool {
    c.is_numeric()
}

pub fn is_numeric_token(tok: &str) -> bool {
    let has_letter = tok.chars().any(|c| c.is_alphabetic());
    let has_digit = tok
        .chars()
        .any(|c| is_digit_char(c) || FRACTION_CHARS.contains(c));
    has_digit && !has_letter
}

pub fn is_number_unit_token(tok: &str) -> bool {
    if ordinal_re().is_match(tok) {
        return false;
    }
    if TECH_ADJECTIVES.contains(&tok.to_lowercase().as_str()) {
        return false;
    }
    number_unit_re().is_match(tok)
}

fn is_measurement(tok: &str) -> bool {
    let Some(caps) = number_unit_re().captures(tok) else {
        return false;
    };
    let Some(suffix) = caps.get(2).map(|m| m.as_str()) else {
        return false;
    };
    if matches!(suffix, "℃" | "℉" | "°") {
        return true;
    }
    if matches!(format!("°{suffix}").as_str(), "°C" | "°F") {
        return true;
    }
    let base = suffix.trim_end_matches(|c| SUPERSCRIPT_DIGITS.contains(c));
    unit_only_re().is_match(base)
}

pub fn is_unit_token(tok: &str) -> bool {
    if tok.chars().count() < 2 {
        return false;
    }
    if tok.eq_ignore_ascii_case("in") {
        return false;
    }
    unit_only_re().is_match(tok)
}

pub fn is_symbol_token(tok: &str) -> bool {
    !tok.chars().any(|c| c.is_alphanumeric())
}

pub fn is_equation_token(tok: &str) -> bool {
    if number_word_number_re().is_match(tok) {
        return false;
    }
    if TECH_ADJECTIVES.contains(&tok.to_lowercase().as_str()) {
        return false;
    }
    if has_any(tok, MATH_SYMBOLS) {
        return true;
    }
    if has_any(tok, SUPERSCRIPT_DIGITS) || has_any(tok, SUBSCRIPT_DIGITS) {
        return true;
    }
    if has_any(tok, GREEK_LETTERS) {
        return true;
    }
    if number_letter_re().is_match(tok) {
        return true;
    }
    if has_any(tok, "+-/<>≤≥") && tok.chars().any(is_digit_char) {
        let letters = tok.chars().filter(|c| c.is_alphabetic()).count();
        return letters < 3;
    }
    false
}

fn is_single_letter_variable(tok: &str) -> bool {
    tok.chars().count() == 1 && tok.chars().all(|c| c.is_lowercase() && c.is_alphabetic())
}

fn contains_bracket(tok: &str) -> bool {
    tok.chars().any(|c| "()[]{}".contains(c))
}

pub fn is_equation_heavy_block(block: &Block) -> bool {
    is_equation_heavy_spans(&block.spans)
}

pub fn is_equation_heavy_spans(spans: &[crate::model::Span]) -> bool {
    if spans.is_empty() {
        return false;
    }
    let mathy = spans
        .iter()
        .filter(|s| {
            is_equation_token(&s.text) || is_symbol_token(&s.text) || is_numeric_token(&s.text)
        })
        .count();
    (mathy as f32 / spans.len() as f32) >= 0.55
}

fn strip_trailing_punct(tok: &str) -> &str {
    tok.trim_end_matches(|c| TRAILING_PUNCT.contains(c))
}

fn normalise_for_match(tok: &str) -> std::borrow::Cow<'_, str> {
    if normalise_chars_re().is_match(tok) {
        std::borrow::Cow::Owned(tok.nfkc().collect())
    } else {
        std::borrow::Cow::Borrowed(tok)
    }
}

fn record(
    decision: Decision,
    rule: &str,
    confidence: f32,
    why: &'static str,
    reason_prefix: &str,
    source: Source,
) -> DecisionRecord {
    let reason = if reason_prefix.is_empty() {
        std::borrow::Cow::Borrowed(why)
    } else {
        std::borrow::Cow::Owned(format!("{reason_prefix}: {why}"))
    };
    DecisionRecord {
        decision,
        rule_id: Some(rule.to_string()),
        confidence: Some(confidence),
        reason: Some(reason),
        source,
    }
}

/// Classify one token. `equation_heavy` is computed per block/cell.
pub fn classify_span(
    tok: &str,
    equation_heavy: bool,
    reason_prefix: &str,
    source: Option<Source>,
) -> (SpanType, DecisionRecord) {
    let resolved = source.unwrap_or(if reason_prefix.is_empty() {
        Source::Auto
    } else {
        Source::Manual
    });
    let stripped = strip_trailing_punct(tok);
    let match_tok = normalise_for_match(if stripped.is_empty() { tok } else { stripped });
    let m: &str = &match_tok;
    // Brackets and quotes around a value are punctuation, not maths:
    // "(26°C)," is a measurement, not an equation. Only unwrap when what is
    // inside is actually a measurement or a superscript unit, so stray
    // bracket fragments keep their old classification.
    let unwrapped = m
        .trim_start_matches(['(', '[', '{', '"', '\''])
        .trim_end_matches([')', ']', '}', '"', '\'']);
    let edge =
        if unwrapped != m && (is_measurement(unwrapped) || is_superscript_unit_token(unwrapped)) {
            unwrapped
        } else {
            m
        };

    if is_url_token(m) {
        return (
            SpanType::Symbol,
            record(
                Decision::Exclude,
                "I-URL",
                0.95,
                "URLs are excluded (not a word)",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_email_token(tok) {
        return (
            SpanType::Symbol,
            record(
                Decision::Exclude,
                "I-EMAIL",
                0.95,
                "email addresses are excluded (not a word)",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_date_token(m) {
        return (
            SpanType::Number,
            record(
                Decision::Exclude,
                "I-DATE",
                0.9,
                "dates are numbers (excluded)",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_temperature_unit(m) || is_temperature_unit(edge) {
        return (
            SpanType::Unit,
            record(
                Decision::Count,
                "I-UNIT",
                0.9,
                "temperature unit (counted)",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_number_unit_token(edge) {
        if is_measurement(edge) {
            return (
                SpanType::Unit,
                record(
                    Decision::Count,
                    "I-MEASUREMENT",
                    0.9,
                    "measurement (unit counts per QCAA rules)",
                    reason_prefix,
                    resolved,
                ),
            );
        }
        return (
            SpanType::Number,
            record(
                Decision::Exclude,
                "I-NUMBER-UNIT",
                0.95,
                "number with unrecognised suffix (treated as a number)",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_superscript_unit_token(edge) {
        return (
            SpanType::Unit,
            record(
                Decision::Count,
                "I-UNIT",
                0.9,
                "unit of measurement (counted)",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_chemical_formula(edge) {
        return (
            SpanType::Word,
            record(
                Decision::Count,
                "I-CHEMICAL-FORMULA",
                0.9,
                "chemical formulae are included by QCAA rules",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_equation_token(m) {
        return (
            SpanType::Equation,
            record(
                Decision::Exclude,
                "I-EQUATION",
                0.9,
                "equations and calculations are excluded by QCAA rules",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_symbol_token(tok) {
        return (
            SpanType::Symbol,
            record(
                Decision::Exclude,
                "I-SYMBOL",
                0.95,
                "symbols are excluded by QCAA rules",
                reason_prefix,
                resolved,
            ),
        );
    }
    if is_numeric_token(m) {
        return (
            SpanType::Number,
            record(
                Decision::Exclude,
                "I-NUMBER",
                0.95,
                "numbers are excluded by QCAA rules",
                reason_prefix,
                resolved,
            ),
        );
    }
    if equation_heavy && is_single_letter_variable(m) && !m.eq_ignore_ascii_case("a") {
        return (
            SpanType::Equation,
            record(
                Decision::Exclude,
                "I-VARIABLE",
                0.75,
                "single-letter variable inside equation-heavy text",
                reason_prefix,
                resolved,
            ),
        );
    }
    if equation_heavy && contains_bracket(m) {
        let inner = m.trim_matches(|c| "()[]{}".contains(c));
        let mathy_inner = inner.chars().any(is_digit_char)
            || has_any(inner, MATH_SYMBOLS)
            || has_any(inner, GREEK_LETTERS)
            || (inner.chars().all(|c| c.is_alphabetic()) && inner.chars().count() == 1);
        if mathy_inner {
            return (
                SpanType::Equation,
                record(
                    Decision::Exclude,
                    "I-EQUATION-FRAGMENT",
                    0.75,
                    "bracketed token inside equation-heavy text",
                    reason_prefix,
                    resolved,
                ),
            );
        }
    }
    if is_unit_token(m) {
        return (
            SpanType::Unit,
            record(
                Decision::Count,
                "I-UNIT",
                0.9,
                "unit of measurement (counted)",
                reason_prefix,
                resolved,
            ),
        );
    }
    if label_re().is_match(m) {
        return (
            SpanType::Word,
            record(
                Decision::Count,
                "I-LABEL",
                1.0,
                "label or abbreviation (counts as a word)",
                reason_prefix,
                resolved,
            ),
        );
    }
    (
        SpanType::Word,
        record(
            Decision::Count,
            "I-WORD",
            1.0,
            "ordinary word",
            reason_prefix,
            resolved,
        ),
    )
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct ExplainStep {
    pub name: String,
    pub matched: bool,
    pub note: String,
}

/// Same predicates in the same order as `classify_span`.
pub fn explain_steps(tok: &str, equation_heavy: bool) -> Vec<ExplainStep> {
    let stripped = strip_trailing_punct(tok);
    let m = if stripped.is_empty() { tok } else { stripped };
    let step = |name: &str, matched: bool, note: &str| ExplainStep {
        name: name.to_string(),
        matched,
        note: note.to_string(),
    };
    vec![
        step("URL", is_url_token(m), "URLs are excluded"),
        step("email", is_email_token(tok), "email addresses are excluded"),
        step("date", is_date_token(m), "dates are numbers"),
        step(
            "temperature unit",
            is_temperature_unit(m),
            "temperature units count",
        ),
        step(
            "number + unit",
            is_number_unit_token(m),
            "measurements count, other number+suffix tokens are numbers",
        ),
        step(
            "superscript unit",
            is_superscript_unit_token(m),
            "units count",
        ),
        step(
            "chemical formula",
            is_chemical_formula(m),
            "chemical formulae count",
        ),
        step("equation", is_equation_token(m), "equations are excluded"),
        step("symbol", is_symbol_token(tok), "symbols are excluded"),
        step("number", is_numeric_token(m), "numbers are excluded"),
        step(
            "single-letter variable",
            equation_heavy && is_single_letter_variable(m) && !m.eq_ignore_ascii_case("a"),
            "only inside equation-heavy text",
        ),
        step(
            "bracketed equation fragment",
            equation_heavy && contains_bracket(m),
            "only inside equation-heavy text",
        ),
        step("unit", is_unit_token(m), "units count"),
        step("criterion label", label_re().is_match(m), "labels count"),
    ]
}

pub fn explain_line(tok: &str) -> String {
    let (span_type, record) = classify_span(tok, false, "", None);
    let mut out = format!(
        "{tok:?} -> {} / {} / {}  ({})",
        span_type_name(span_type),
        record.rule_id.unwrap_or_default(),
        decision_name(record.decision),
        record.reason.unwrap_or_default()
    );
    let mut fired = false;
    for step in explain_steps(tok, false) {
        if step.matched && !fired {
            out.push_str(&format!("\n  [MATCH] {} — {}", step.name, step.note));
            fired = true;
        } else {
            out.push_str(&format!("\n  [     ] {}", step.name));
        }
    }
    if !fired {
        out.push_str("\n  [MATCH] ordinary word — counts");
    }
    out
}

fn span_type_name(t: SpanType) -> &'static str {
    match t {
        SpanType::Word => "word",
        SpanType::Abbreviation => "abbreviation",
        SpanType::Number => "number",
        SpanType::Unit => "unit",
        SpanType::Symbol => "symbol",
        SpanType::Equation => "equation",
        SpanType::Calculation => "calculation",
        SpanType::Citation => "citation",
        SpanType::Quotation => "quotation",
        SpanType::Punctuation => "punctuation",
        SpanType::Whitespace => "whitespace",
        SpanType::Unknown => "unknown",
    }
}

fn decision_name(d: Decision) -> &'static str {
    match d {
        Decision::Count => "count",
        Decision::Exclude => "exclude",
        Decision::Flag => "flag",
        Decision::Undecided => "undecided",
    }
}
