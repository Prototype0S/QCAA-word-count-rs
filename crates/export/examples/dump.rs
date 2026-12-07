//! Print the decision log for a document, for eyeballing and for the
//! Python/Rust comparison in tools/compare_export.py.

use std::path::Path;

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: cargo run -p qcaa-export --example dump -- <document.docx>");
        std::process::exit(2);
    };
    let document = qcaa_core::pipeline::prepare(Path::new(&path), Default::default())
        .unwrap_or_else(|error| panic!("cannot read {path}: {error}"));
    let decisions = qcaa_core::pipeline::suggested_decisions(&document);
    let result = qcaa_core::pipeline::apply(&document, &decisions);
    print!(
        "{}",
        qcaa_export::decisions_json(&document, &decisions, &result)
    );
}
