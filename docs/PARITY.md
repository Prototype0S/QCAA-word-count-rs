# Parity contract

The diff oracle is `parity::dump` vs `tools/dump_python.py`: every span's
`(id, rule_id, decision)`, every table answer, every note decision, every
bucket. Totals are only a summary; two compensating errors cancel in a total.

## Overlay precedence

Python mutates span records in place. The order of those mutations decides
the count:

1. `apply_table_answer(COUNT_ALL)` re-classifies cell spans.
2. `apply_citation_exclusions` runs later and overwrites citations.
3. Resolving a table answer afterwards re-classifies again — wiping step 2.

Rust keeps `Span.base` immutable and resolves per span:

```
manual span > citation > table answer > region > base
```

Consequences:

- A citation inside a counted table stays excluded (deliberate; QCAA excludes
  in-text citations regardless of container). This is the only known
  count-changing deviation.
- A manual word toggle beats everything, including a whole-table exclusion.
- A counted region still excludes its citations.
- Recomputing can never lose a citation exclusion, because nothing is
  rewritten.

## Known deviations

| # | Deviation | Effect |
|---|---|---|
| 1 | Citations inside counted tables excluded | stress fixture 425 vs 429 |
| 2 | `ParseOptions.resolve_style_names` off by default | parity; the app may enable `w:basedOn` resolution, a documented behaviour change |
| 3 | `mc:Fallback` text boxes skipped | matches Python, not a deviation, pinned by test |
| 4 | v4 writer not implemented yet; v1–v3 load only | save remains v3-compatible |
| 5 | `Decisions.tables` stores a bare `TableAnswer`, not `(answer, source, reason)` | counts identical; the app cannot mark a table answer as manual in the audit trail. Port list: `count.rs`, `pipeline::table_answer_for`, `state.rs`, `parity.rs`, `view.rs` |
| 6 | Digit test is `char::is_numeric`, not Python's `str.isdigit()` | Python counts `½`, `Ⅻ` and `⑩` as words; Rust excludes them as numbers. Found by `tools/fuzz_classify.py`. Excluding is right under QCAA rules, and every other digit form now matches Python |
| 7 | Decision-log export attributes an appendix exclusion to its spans | Python's log lists those spans as `count`/`I-WORD` while its own total excludes the block. Rust records `exclude`/`R-APPENDIX`, so the log agrees with the number. Counts identical |
| 8 | By-section counts skip excluded blocks and tables | Python's `compute_statistics` counts caption/appendix spans that its total excludes, so its section words do not add up to its own total (Science7: 1104 vs 1078). Rust's sections always sum to the total |
| 9 | App default counts every table and caption | `pipeline::suggested_decisions` still matches Python and parity; the desktop app opens with `default_decisions`, which forces `count_all` and counts caption blocks so nothing is silently dropped. Bulk buttons exclude all raw/calculation tables or all captions in one click |
| 10 | Bracketed measurements count | `(26°C),` and `(0.5g)` are measurements, not equations. Python calls `(26°C)` an equation (the degree sign reads as a superscript) and `(0.5g)` a plain word. Rust strips edge punctuation for the unit/measurement/chemical checks, so Science7 fresh is 1081 rather than 1078. Bracketed numbers `(42)` and maths `(5+3)` are still excluded |

`tools/diff_parity.py --allow-known` filters deviations 1, 8 and 10.

## Restore axis

`tools/check_parity.ps1` diffs two populations, because reopening a saved
review is its own code path:

| axis | Python | Rust |
|---|---|---|
| fresh + suggestions | 429 | 425 |
| `--load` the saved decisions | 457 | 453 |

The restore axis pins two properties:

- Loading applies table answers, block overrides, span overrides, footnote
  answers and manual citations in the same order as the Python tool; the five
  span differences are the same deviation 1, nothing new.
- Rust's save → load is idempotent: `total_at_save` comes back unchanged.
  Python's restore re-suggests over the counted table, so it returns 457 for a
  file it saved at 453. Do not "fix" this by copying Python; the saved number
  is the one the teacher signed off on.

`qcaa-parity --load <json>` and `tools/dump_python.py --load <json>` expose the
axis for any document.

## Beyond the fixture

Two tools test agreement on inputs the stress document never contains:

- `python tools/fuzz_classify.py` generates ~6,300 seeded tokens (units,
  superscripts, ordinals, equations, chemistry, URLs, Unicode, random strings)
  and diffs `(type, decision, rule)` against the Python classifier. Non-zero
  exit on any mismatch. This is how deviation 6 was found: 482 mismatches on
  non-ASCII digits, then 5 after the fix.
- `python tools/compare_export.py <doc.docx>` diffs the full decision-log JSON
  against Python's exporter, field by field. This is how deviation 7 was
  found, and it caught a real bug: the Rust view and export were reporting the
  block's region rule for every span instead of the `R-REGION` record the
  counter actually uses.

Both are expected to exit non-zero today, on exactly the documented
differences. Any new group is a regression or a new deviation to write down.

`python tools/fuzz_ingest.py` is the third: it mutates the stress document
(truncation, byte flips, missing parts, malformed XML, 1001-row tables,
4100-entry archives, deep nesting) and requires every input to be parsed or
refused cleanly — never a panic, never a hang. This is how the nesting crash
was found.

## Rules that must not drift

- One tokenizer: `text::make_spans` is `\S+` with character offsets.
  `text::tokenize` (alnum-only) is used only for table classification and
  footnote word counts.
- Char offsets, not bytes. Span id is `block_index:char_start`.
- Synthetic cell indices: `100_000 + table*1_000_000 + row*1000 + col`.
  Rows/columns ≥1000 would collide with the next table's ids, so `ingest`
  refuses the document (`MAX_TABLE_ROWS` / `MAX_TABLE_COLS`) instead of
  merging; pinned by `ingest::grid_tests`.
- XML nesting is capped (`MAX_XML_DEPTH`, 200) by scanning the raw part before
  it is parsed, because both the XML parser and the text walk recurse. Found
  by `tools/fuzz_ingest.py`: 60 nested tables used to abort the process.
  Ingestion also runs on a 32 MB stack so a legal-but-deep table cannot crash
  the window.
- Block indexes increment only for non-empty blocks (text or math), because
  saved span keys depend on them.
- Text boxes inside table cells are folded into the cell, never emitted as
  blocks.
- Math subtrees emit no text; they only set the dropped-element separator.
- A caption is a short label-led block; prose that names a figure is not.
- Bucket keys are user-facing; port verbatim.
