# QCAA Word Count

A native Windows desktop app that counts a `.docx` the way QCAA defines a
written response — not the way Word does. Every word is classified, shown in
colour, and open to review, so the total can be explained rather than trusted.

Built in Rust with a Tauri shell and a plain HTML/CSS/JS frontend. Ported from
the Python reference tool in `reference/`, which remains the parity oracle.

> Independent tool. Not affiliated with or endorsed by QCAA. Always sanity-check
> a total against the current syllabus before submitting.

## What it does

- Opens a `.docx` and counts words per the QCAA inclusion/exclusion rules.
- Colours the document: counted, excluded, citation, flagged, region.
- Wraps each table in a head with **count all**, **headers**, **exclude** and
  **reset**, so a raw-data or calculation table is one click away from excluded.
- Opens with tables and captions counted, so the first number is a maximum
  worst-case total; **Exclude data tables** and **Exclude captions** turn it
  into the QCAA actual-case total in two clicks.
- Shows confidence everywhere: a summary meter, a delayed hover card per word,
  and a searchable review list of low-confidence decisions.
- Exports an HTML report beside the document, and **Save** writes the decisions
  JSON that reopens with the document next time.
- No autosave, by design. Nothing is written next to your document unless you
  press Save or Report.

## Counting rules

| Counted | Excluded |
| --- | --- |
| Body text, title, headings, subheadings | Title page, contents, abstract |
| Tables, figures and diagrams holding information, not raw data | Raw or processed data in tables, figures, diagrams |
| Quotations | Numbers, symbols, equations, calculations, dates |
| Footnotes and endnotes (unless bibliographical) | Bibliography and reference list |
| Abbreviations, initialisms, units, chemical formulas | Appendixes (default; reviewer can include) |
|  | In-text citations and page numbers |
|  | Captions, by-lines, banners, call-outs (captions counted by default here; one click excludes them) |

Two consequences worth knowing:

- **Units count, bare numbers do not.** `5 kg` and `5kg` are one word each; a
  bare `42` is zero.
- **Ambiguity is surfaced, not guessed silently.** Where QCAA needs human
  judgement — is this table data or information, is this footnote
  bibliographical — the app suggests and the reviewer decides.

Tables and captions default to **counted** in the app, so the opening total is
the maximum possible; silently dropping content is the worse error. **Exclude
data tables** drops every raw/calculation table, **Exclude captions** drops the
caption blocks, and each table head excludes just that table. With both applied
the total is the strict QCAA actual case; suggestion-mode parity with Python
still excludes both.

## Install and run

**Installer (for sharing):** send this one file; the recipient needs no Rust,
no Node and no build tools:

```
target\release\bundle\nsis\QCAA Word Count_0.1.0_x64-setup.exe
```

It is 2.5 MB, installs for the current user only (no admin prompt), adds a Start
Menu shortcut, and uninstalls from Windows Settings. Windows 10/11 with WebView2
is required; the installer downloads it only if the machine is missing it. The
installer is unsigned, so SmartScreen shows "Windows protected your PC" on first
run — **More info → Run anyway**.

**Portable exe:** run `target\release\qcaa-desktop.exe`. The UI is embedded, so
this single file is the whole app.

**Build from source:**

```powershell
cargo tauri build --bundles nsis
# portable exe:  target\release\qcaa-desktop.exe
# installer:     target\release\bundle\nsis\QCAA Word Count_0.1.0_x64-setup.exe
```

Requirements: Rust 1.74 or newer, Tauri CLI v2, and the Tauri Windows
prerequisites (MSVC build tools, WebView2). `rust-version` is pinned in
`Cargo.toml`.

Build artefacts live in `target/` (Git-ignored, never shipped) and can grow to
several GB. `cargo clean` frees it; the next build takes about five minutes.
The installer and portable exe above are the only files needed afterwards.

## Using it

1. **Home** (or `Ctrl+O`) returns to the start page. It lists every `.docx`
   waiting in your Downloads folder (newest first, with size and time) and up
   to eight recent files; click one to open it. **Browse other folders** takes
   a pasted folder or `.docx` path and lists folders first, `.docx` only. Drag
   a file onto the window at any time.
2. Read the total and the buckets in the summary. Click any word to toggle
   count/exclude; click a table head to change how its cells are treated,
   **Exclude data tables** for raw/calculation tables, or **Exclude captions**
   to drop caption blocks. Both applied gives the QCAA actual-case total.
3. Hover a word for 0.5 s to see its decision, rule, reason and confidence.
4. Type a word count in **Cut-off preview** to see where counting stops: a
   dashed marker shows the cut-off and everything after it is greyed out.
   **Clear** returns to the normal view.
5. Open **Confidence review** to sort, filter or search the scored decisions.
   Click a row to jump to that word.
6. **Save** writes `<name>_qcaa_decisions.json` beside the document; opening
   the document again restores those decisions. **Report** writes a standalone
   HTML report.

Shortcuts: `Ctrl+O` start page, `Ctrl+S` save, `Ctrl+Z` undo,
`Ctrl+Shift+Z`/`Ctrl+Y` redo.

Four themes ship: Light, Midnight Emerald, Arctic Ice and Royal Sapphire. The
choice is remembered on the machine.

## Accuracy

The count is the product. Parity is checked span by span against the Python
reference, not just by totals.

```powershell
powershell -ExecutionPolicy Bypass -File tools/verify.ps1
```

That runs formatting, clippy with warnings denied, the workspace tests, and both
parity axes (fresh suggestions and restored decisions). The known deviations
are listed in [docs/PARITY.md](docs/PARITY.md); `tools/diff_parity.py
--allow-known` filters exactly those and nothing else.

- Reference: 128 Python tests pass; Rust reproduces the fixture at 425
  suggestions / 453 restored.
- Sections reconcile with the total — blocks + tables + footnotes = total.
- A real student report (`10.3_Science7.docx`) was audited end to end; see
  [docs/AUDIT.md](docs/AUDIT.md).
- Fuzzers cover token classification and damaged `.docx` archives.

Do not "fix" a failing count by editing a fixture or widening `--allow-known`.

## Repository layout

| Path | Contents |
| --- | --- |
| `crates/core` | Ingest, classification, regions, citations, tables, footnotes, counting |
| `crates/parity` | `qcaa-parity`, the CLI dump used by the parity gates |
| `crates/export` | JSON/CSV decision-log writers |
| `crates/report` | Standalone HTML report |
| `src-tauri` | Desktop shell, session commands and view model |
| `ui` | Frontend: no bundler, no framework, embedded assets |
| `reference` | Verbatim Python port source and tests (parity oracle) |
| `fixtures` | Synthetic stress document, saved decisions, generator |
| `tools` | Parity, corpus, fuzz and dump scripts |
| `docs` | [AUDIT](docs/AUDIT.md), [PARITY](docs/PARITY.md), [UI](docs/UI.md), [PORTING](docs/PORTING.md) |

`corpus/` is git-ignored: real student reports are not committed. To check a
real document against Python, put it in `corpus/` and run
`tools/check_corpus.ps1`.

## Known limitations

- `.docx` only; no `.doc`, PDF or ODT.
- Image-only figures have no extractable text, so only their captions are seen.
- Headers and footers are skipped, which correctly drops page numbers.
- The HTML report has its own fixed light/dark palette and does not follow the
  app theme.
- The installer is built but not code-signed, so SmartScreen warns on first run.

## Licence

MIT. See [LICENSE](LICENSE).

Built in collaboration with DeepSeek AI, based on the original Python tool and
its QCAA rule specification.
