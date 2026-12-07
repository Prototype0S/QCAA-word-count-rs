//! End-to-end checks against the synthetic stress fixture. These pin the
//! known deliberate deviation: citations inside a counted table stay
//! excluded in Rust (Python's table answer re-counts them).

use qcaa_core::model::ParseOptions;
use qcaa_core::pipeline::{apply, prepare, suggested_decisions};
use qcaa_core::state::{load_decisions, save_decisions};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures")
        .join(name)
}

#[test]
fn stress_fixture_parses_and_counts() {
    let path = fixture("qcqa_stress_test.docx");
    if !path.exists() {
        eprintln!("fixture missing, skipping: {}", path.display());
        return;
    }
    let document = prepare(&path, ParseOptions::default()).unwrap();
    assert_eq!(document.blocks.len(), 40, "block count");
    assert_eq!(document.tables.len(), 3, "table count");
    let decisions = suggested_decisions(&document);
    let result = apply(&document, &decisions);

    // Python 6.2.0 reports 429. The difference is exactly the 4 words of
    // the citation inside the counted table, which Rust excludes.
    assert_eq!(result.total, 425);
    assert_eq!(result.unresolved_spans, 0);
    assert_eq!(result.buckets.get("excluded:I-CITATION"), Some(&64));
    assert_eq!(result.buckets.get("excluded:R-TITLE_PAGE"), Some(&20));
    assert_eq!(result.stated_count, Some(900));
}

#[test]
fn decisions_round_trip_through_v3_file() {
    let path = fixture("qcqa_stress_test.docx");
    if !path.exists() {
        return;
    }
    let document = prepare(&path, ParseOptions::default()).unwrap();
    let decisions = suggested_decisions(&document);
    let total = apply(&document, &decisions).total;

    let save_path =
        std::env::temp_dir().join(format!("qcaa-roundtrip-{}.json", std::process::id()));
    save_decisions(&path, &document, &decisions, total, Some(&save_path)).unwrap();

    let mut reloaded = prepare(&path, ParseOptions::default()).unwrap();
    let (loaded, stats) = load_decisions(&mut reloaded, &path, Some(&save_path)).unwrap();
    assert!(stats.loaded);
    assert_eq!(apply(&reloaded, &loaded).total, total);
    let _ = std::fs::remove_file(save_path);
}
