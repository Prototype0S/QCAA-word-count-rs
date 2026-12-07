//! Classify every line of a tokens file with `qcaa_core::classify`.
//!
//!   classify_dump <tokens.txt> [--out report.json]
//!
//! Mirrors `tools/classify_dump.py`. One token per line; emits
//! `[{"token", "type", "decision", "rule"}]` with the same schema and
//! ordering as the Python dump.

use qcaa_core::classify::classify_span;
use qcaa_core::model::Source;
use serde_json::json;
use std::path::PathBuf;

fn usage() -> ! {
    eprintln!("usage: classify_dump <tokens.txt> [--out report.json]");
    std::process::exit(2);
}

fn main() {
    let mut tokens_path: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next().map(PathBuf::from),
            "-h" | "--help" => {
                eprintln!("usage: classify_dump <tokens.txt> [--out report.json]");
                std::process::exit(0);
            }
            other => tokens_path = Some(PathBuf::from(other)),
        }
    }
    let Some(tokens_path) = tokens_path else {
        usage()
    };

    let text = match std::fs::read_to_string(&tokens_path) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("error reading {}: {err}", tokens_path.display());
            std::process::exit(1);
        }
    };

    let mut payload = Vec::new();
    for token in text.lines() {
        let (span_type, record) = classify_span(token, false, "", Some(Source::Auto));
        payload.push(json!({
            "token": token,
            "type": serde_json::to_value(span_type).expect("serialize span type"),
            "decision": serde_json::to_value(record.decision).expect("serialize decision"),
            "rule": record.rule_id,
        }));
    }

    let text = serde_json::to_string_pretty(&payload).expect("serialize tokens");
    match out {
        Some(path) => {
            if let Err(err) = std::fs::write(&path, text) {
                eprintln!("error writing {}: {err}", path.display());
                std::process::exit(1);
            }
        }
        None => println!("{text}"),
    }
}
