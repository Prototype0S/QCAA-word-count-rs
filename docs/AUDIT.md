# Results audit

Run against `fixtures/qcqa_stress_test.docx` (639 spans, 3 tables, no
footnotes) plus its saved decisions. Re-run with `tools/verify.ps1` and
`tools/check_corpus.ps1`; the numbers below are from 7 December 2026.

## Independent runs

| Tool | Interpreter | Suggestions | Restored |
| --- | --- | --- | --- |
| Python reference | Thonny 5.0.1 bundled Python 3.14.10 (`python-docx` 1.2.0) | 429 | 457 |
| Python reference | system CPython 3.15.2 | 429 | 457 |
| Rust app / `qcaa-parity` | current debug + release builds | 425 | 453 |

The two Python interpreters produce byte-identical parity dumps, so the
reference result is not an artefact of one interpreter. The Python test suite
(128 tests) passes under both.

## Re-deriving the total

The total is not accepted on trust. A separate script walks the dump and
recomputes:

- counted spans in blocks whose region is not excluded (385 suggestions,
  410 restored), plus
- counted spans in counted tables (40 / 43), plus
- counted footnote words (0; the fixture has no footnote text).

Recomputed totals match `result.total` exactly for all four runs:

| Run | Recomputed | Reported |
| --- | --- | --- |
| Rust suggestions | 425 | 425 |
| Rust restored | 453 | 453 |
| Python suggestions | 429 | 429 |
| Python restored | 457 | 457 |

The 25-word gap between "spans marked count" and the suggestion total is the
documented appendix/region behaviour: 12 region-excluded blocks hold 25 spans
whose base classification is still *count*, but `count_words` skips the whole
block. Both implementations do this identically. Invariants checked: 639 span
ids, all unique; tables 3; table answers agree per axis.

## Where the two implementations differ

Per-span diff (`tools/diff_parity.py`):

| Axis | Differing spans | Total delta |
| --- | --- | --- |
| Suggestions | 5 | 429 → 425 |
| Restored | 5 | 457 → 453 |

All five are citations inside counted tables: Python's suggestion pass counts
them, Rust excludes them (deviation 1 in `docs/PARITY.md`). Four are words and
one is a number, hence a 4-word delta from 5 spans. No other span, table
answer, note decision, or bucket differs.

## Real report: `10.3_Science7.docx`

A student report, 4 tables, ~1,180 stated words. The Python preview showed
1,142; the Rust app showed 1,078 before deviation 10. Both were reproduced
from the document.

| Run | Total | Table answers |
| --- | --- | --- |
| Python fresh suggestions (Thonny) | 1078 | count, count, exclude, exclude |
| Rust fresh suggestions (`qcaa-parity`) | 1081 | identical, `PARITY OK` |
| Rust app default (tables and captions counted) | 1145 | all four count |
| Rust app after **Exclude captions** | 1119 | all four count |
| Python saved decisions | 1142 | all four count |
| Rust loading the same saved file | 1145 | all four count |

Rust adds 3 words because three bracketed measurements — `(26°C)` and two
others — are counted as measurements instead of Python's equations
(deviation 10). Beyond that the engines agree on every span and suggestion.
The remaining 61-word gap is decisions, not counting:

- **26 caption words**: `Figure 1…`, `Figure 2…`, `Table 1…`. The app now counts
  them by default for a maximum safety total, like tables; the **Exclude
  captions** button removes them in one click. QCAA lists captions as excluded
  visual elements, and the strict suggestions still exclude them.
- **38 table words**: the calculation table (17) and the raw-data table (21).
  The saved file set both to count-all; QCAA excludes calculations and raw or
  processed table data. Rust's suggestions excluded both.

So 1,081 is the rules-compliant suggestion total, 1,145 is the app's
maximum default (tables and captions counted), and 1,119 is one click away via
**Exclude captions**. Excluding the data and calculation tables too reaches the
strict 1,081. The old `_decisions.md` log labels the caption words
`flagged:body`; that was an older build. The current build labels them
`R-CAPTION` and counts them by default.

Table evidence matched the content: modifications and risk tables
(prose 0.50/0.67) counted; the calculation table (operators 0.30) and the
numeric results table (numeric 0.64) excluded at suggestion time.

Sections bug found and fixed: caption blocks were excluded from the total but
still added to section counts, so sections summed to 1,104 against a total of
1,081. Sections now mirror the counter (deviation 8) and sum to the total on
both axes.

## Final pass (7 December 2026)

Everything below was re-run after the last UI/behaviour changes:

- `tools/verify.ps1`: fmt, clippy `-D warnings`, workspace tests, both parity
  axes — all green.
- `tools/check_corpus.ps1`: stress document passes; Science7 fresh and restored
  axes both `PARITY OK`.
- Python reference suite under Thonny 5.0.1: 128 tests pass.
- `tools/fuzz_classify.py`: 24 decision-changing deviations, all in two documented families (non-ASCII numeric forms, bracketed measurements); 0 unexplained.
  `tools/fuzz_ingest.py`: 58 damaged archives, 0 crashes, 0 hangs.
- UI functional pass on the release build: fresh fixture 428; table exclude
  −33 then reset 428; word click 429, undo 428; scroll position preserved
  (900 → 900); confidence filters/search/collapse work; save, report and log
  all write; the start page lists Downloads and browses folders.
- Safety default on Science7: opens 1145 (all tables and captions counted);
  **Exclude data tables** gives 1107; both it and **Exclude captions** give the
  QCAA actual case, 1081. Each button toggles back to the maximum. Saved
  choices reopen at the same total.
- Save/Report/Log buttons: `call()` used to apply every command's return as a
  document view, so Save returned a path and blanked the window. It now applies
  only results with `counts`; Save reports the filename, clears the dirty mark,
  and leaves the document on screen. Report and Log report their files.
- An empty but valid decisions file falls back to 1145, not the bare
  suggestion total.
- Collapsing the confidence section is remembered in `localStorage` and closed
  on first run.

Performance on a generated 38,500-span document (Release):

| step | before | after |
|---|---|---|
| open + render in the window | 4.09 s | 2.64 s |
| one-word decision round trip | 367 ms | 303 ms |

The gain is event delegation: five listeners per word became five for the
whole page (~190,000 fewer handlers). Core timing on the same document:
prepare 0.61–0.68 s, apply 0.07 s, parity dump 0.58–0.69 s. Counting semantics
are unchanged; the same totals and parity results hold.

## Determinism and robustness

- Two consecutive Rust dumps are byte-identical.
- Save → quit → reopen restores 453 both times (Python drifts 457 → 453 on
  its own round trip; Rust is idempotent, deviation 2).
- `tools/fuzz_classify.py`: 24 known classifier deviations (non-ASCII digits,
  equation fragments, and bracketed measurements), 0 unknown.
- `tools/fuzz_ingest.py`: 58 damaged/tricky archives, 0 crashes, 0 hangs.
- `tools/verify.ps1`: fmt, clippy, workspace tests (20 suites), both parity
  axes green.

## UI against the CLI

Release build: fresh open of the fixture shows 428 — the 425 suggestion total
plus 3 words in the table the suggestions exclude, because the app now opens
with every table counted (deviation 9). Opening with the fixture's saved
decisions shows 453 and equals the CLI restore axis. On Science7 the fresh app
shows 1145 (tables and captions counted), **Exclude data tables** gives 1107,
both exclusions give 1081, its save → reopen preserves that choice, and the
section words sum to the total.

## Size and efficiency audit (8 December 2026)

Measured on the release build and NSIS installer:

| Artifact | Size | Notes |
|---|---:|---|
| NSIS installer | 2.50 MB | What you send; current-user, LZMA |
| Portable exe | 10.81 MB | Was 11.33 MB before `strip = "symbols"` |
| `target/release` | ~2.6 GB | Build cache only, never shipped |
| `reference/` | ~0.8 MB | Python parity oracle, tests only |
| `fixtures/` | 0.9 MB | Synthetic parity fixtures, tests only |

`strip = "symbols"` in `[profile.release]` removed 0.52 MB with no runtime or
counting change. No further safe binary win is worth the cost: `opt-level = "s"`
would trade speed, and `panic = "abort"` changes error behaviour for roughly
0.2 MB. Tauri/WebView2 accounts for most of the remaining executable; duplicate
crates shown by `cargo tree --duplicates` all come from Tauri, not this code.

Build cache is the only large thing on disk: `target/` reached 7.0 GB after
debug tests plus release builds. Deleting `target/debug` and the release PDBs
freed 4.34 GB (now 2.54 GB); `target/` is Git-ignored and never shipped.
`cargo clean` removes the rest and the next release build takes about five
minutes. `[profile.dev] debug = "line-tables-only"` keeps future debug caches
much smaller while retaining file/line backtraces.

Runtime memory on Science7: about 390 MB working set / 340 MB private across the
app and its WebView2 processes (the CDP test harness inflates both slightly). A
blank window is 381 MB / 235 MB, so the document adds little; the rest is
WebView2 itself and is not removable without replacing the webview.

### Memory and speed pass (8 December 2026)

- `ingest` no longer leaks `word/document.xml`: the `Box::leak` that kept one
  full XML string alive per opened document is gone.
- **Home** now calls a `close_document` command, so the parsed document, its
  decisions and the undo stack are freed on the launch page.
- Citation ranges are computed once per open and cached on the session instead
  of recompiled (a regex per citation) on every click.
- The section list reuses the per-block/per-table totals from the count walk, so
  a view is one span walk instead of three.
- Per-span work hoists the block decision out of the inner loop.
- `span_citation` no longer collects each block into a `Vec<char>` once per span.
- A word click returns a small delta (counts, the changed span, the block/table
  total) and patches that one DOM node. The whole document is no longer
  re-serialised and re-rendered per click.
- Word nodes keep only `data-span-id`; tooltip data lives in one JS map rather
  than six attributes per word, and the review list is built only when expanded.
- Opening renders once; it previously rendered the entire document twice.

Measured on a synthetic 64,040-word / 68,086-span report: open ~1.7 s, word
click 654 ms → 26 ms, undo (full rebuild) ~460 ms. Science7: open ~90 ms, word
click 31 ms → 7 ms. Memory on the large report is still dominated by the WebView
DOM (~1.3 GB at that size); the delta path removes the per-click doubling but
not the initial DOM cost. Typical reports (a few thousand words) stay under
~0.5 GB.

The installer is already near its floor: one language, no bundled WebView2
runtime (downloaded only when missing), embedded UI. Source size is not a
runtime cost; `reference/` and tests are not compiled into the app. For disk
space, `target/` can be cleaned at any time and rebuilt with
`cargo tauri build --bundles nsis`.

## Reproducing the Thonny run

```powershell
$t = "$env:LOCALAPPDATA\Programs\Thonny\python.exe"
& $t -m pip install python-docx
& $t tools\dump_python.py fixtures\qcqa_stress_test.docx --out py_thonny.json
Set-Location reference; & $t -m unittest discover -s tests
```
