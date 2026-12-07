//! Dump the full per-span parity report for one `.docx`.
//!
//!   qcaa-parity <document.docx> [--out report.json] [--no-suggestions]
//!                               [--load decisions.json]
//!
//! With `--load`, the saved decision file is restored first and the dump shows
//! the document *after* restore, which is the path that matters when a teacher
//! reopens yesterday's review. The Python side is `tools/dump_python.py`; diff
//! the two JSON files with `tools/diff_parity.py`.

use qcaa_core::model::ParseOptions;
use qcaa_core::{pipeline, state};
use std::path::PathBuf;

fn usage() -> ! {
    eprintln!(
        "usage: qcaa-parity <document.docx> [--out report.json] [--no-suggestions] [--load decisions.json]"
    );
    std::process::exit(2);
}

fn main() {
    let mut path: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut load: Option<PathBuf> = None;
    let mut suggestions = true;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = args.next().map(PathBuf::from),
            "--load" => load = args.next().map(PathBuf::from),
            "--no-suggestions" => suggestions = false,
            "-h" | "--help" => {
                eprintln!("usage: qcaa-parity <document.docx> [--out report.json] [--no-suggestions] [--load decisions.json]");
                std::process::exit(0);
            }
            other => path = Some(PathBuf::from(other)),
        }
    }
    let Some(path) = path else { usage() };

    let mut document = match pipeline::prepare(&path, ParseOptions::default()) {
        Ok(document) => document,
        Err(err) => {
            eprintln!("error: {err}");
            std::process::exit(1);
        }
    };
    let decisions = match load {
        Some(load_path) => match state::load_decisions(&mut document, &path, Some(&load_path)) {
            Ok((decisions, stats)) => {
                eprintln!(
                    "restored {} span(s), skipped {}, mismatched {}",
                    stats.restored, stats.skipped, stats.mismatched
                );
                decisions
            }
            Err(err) => {
                eprintln!("error loading {}: {err}", load_path.display());
                std::process::exit(1);
            }
        },
        None if suggestions => pipeline::suggested_decisions(&document),
        None => Default::default(),
    };
    let report = qcaa_core::parity::dump(&document, &decisions);
    let text = serde_json::to_string_pretty(&report).expect("serialize report");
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
