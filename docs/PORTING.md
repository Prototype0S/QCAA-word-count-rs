# Module map and porting status

| Python | Rust | Status |
|---|---|---|
| `model.py` | `model.rs` | done |
| `ingest.py` | `ingest.rs` | done, needs corpus hardening |
| `helpers.py` tokenizer | `text.rs` | done |
| `helpers.py` classifier | `classify.rs` | done, explain shares predicates |
| `regions.py` | `regions.rs` | done |
| `captions.py` | `captions.rs` | done |
| `citations.py` | `citations.rs` | done; lookahead rewritten |
| `footnotes.py` | `footnotes.rs` | done |
| `tables.py` | `tables.rs` | done |
| `stated.py` | `stated.rs` | done |
| `interactive.py` suggestions | `pipeline.rs` | done |
| `count.py` | `count.rs` | done, immutable overlay |
| `state.py` | `state.rs` | v1–v3 load, v3 save |
| `output/stats.py` | `count::compute_sections` | done |
| `output/export.py` | `crates/export` | done: JSON + CSV, `python tools/compare_export.py` diffs it against Python |
| `output/html.py` + `preview_template.html` + `theme-preview` | `ui/` | replaced by native review screen, not a port |
| `server.py` | — | not needed; Tauri commands replace it |
| `cli.py` | `qcaa-parity`, `qcaa-desktop` | partial (no batch mode yet) |
| `tutorial.py` | — | UI phase |

## Desktop shell

| Concern | File |
|---|---|
| commands (`open_document`, `set_span`, `set_table`, …) | `src-tauri/src/session.rs` |
| JSON shape the window renders | `src-tauri/src/view.rs` |
| window, CSP, asset embedding | `src-tauri/tauri.conf.json`, `src-tauri/src/lib.rs` |
| frontend (no bundler) | `ui/index.html`, `ui/app.js`, `ui/styles.css` |
| report | `crates/report/src/lib.rs` |

The view layer mirrors `count_words`' three whole-block cases (region
exclusion, flag, block override) so the colours cannot disagree with the
total. `src-tauri/tests/view_smoke.rs` pins that reconciliation on the stress
fixture: blocks + tables + footnotes must equal `CountResult.total`.

## Files copied from the Python repo

`reference/` holds a verbatim copy (no `__pycache__`, no `.venv`):

- `qcaa_word_count/` — the package, including `output/`
- `preview_template.html`, `theme-preview/`
- `tests/test_accuracy.py`, `tests/test_pipeline.py` — the spec to port
- `RUST_PORT.md`, `AI_SPEC.md`, `advanced.md` — port brief and QCAA rules

`fixtures/` holds the synthetic stress document, its generator and a saved v3
decisions file. Real reports belong in `corpus/`, which is git-ignored.

`tools/dump_python.py` defaults to `reference/`; `QCAA_PY` overrides it.
