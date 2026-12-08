# UI notes

## Themes

Four themes ship, chosen from the picker in the top bar and remembered in
`localStorage` (`qcaa-theme`). `ui/theme.js` applies the stored value before
the body paints, so there is no light flash on start.

| id | name | kind |
|---|---|---|
| `light` | Light | the original paper-like interface |
| `emerald` | 01. Midnight Emerald | dark |
| `ice` | 03. Arctic Ice | dark |
| `sapphire` | 04. Royal Sapphire | dark |

Each dark theme is built from its six supplied hex values, used verbatim:

| role | emerald | ice | sapphire |
|---|---|---|---|
| `--bg` | `#071D16` | `#0B2A3D` | `#091747` |
| `--surface` | `#0E3B2E` | `#104E6F` | `#0D2C8E` |
| `--surface-2` (hover, tags) | `#174D38` | `#1E7EA0` | `#1746A2` |
| `--accent` / `--count-bg` base | `#2E7D5B` | `#4DB6D6` | `#3B82F6` |
| `--accent-hover` / `--muted` | `#5EBE97` | `#A9E4F7` | `#7DB2FF` |
| `--text` | `#D6F7E8` | `#E6F8FF` | `#E6F0FF` |

Everything else in a theme block is derived from those six: borders are alpha
versions of the lightest value, `--shadow` is black at low alpha, and the
flag/danger colours are the only outside hues, because a "needs a human" state
must not share the theme's hue. Secondary text (`--muted`, `--faint`,
`--region`) is solid, not alpha, after a contrast pass: translucent text over
the darker surfaces fell below 4.5.

Measured contrast after the pass (WCAG ratio against `--surface`):

| theme | body | muted | counted | excluded | citation | flag | heading | total | button |
|---|---|---|---|---|---|---|---|---|---|
| light | 17.8 | 7.9 | 5.1 | 5.4 | 5.0 | 4.9 | 6.4 | 5.1 | 7.9 |
| emerald | 10.9 | 8.8 | 9.7 | 6.4 | 6.3 | 9.0 | 9.7 | 9.7 | 7.8 |
| ice | 8.2 | 7.7 | 6.2 | 5.9 | 6.5 | 6.2 | 7.1 | 7.1 | 10.7 |
| sapphire | 10.3 | 7.9 | 7.7 | 6.5 | 8.6 | 8.2 | 7.9 | 7.9 | 4.7 |

Faint labels and excluded words sit at 5.0–8.5 for every theme, so no text role
is below AA. Everything body-sized clears 4.5. Emerald's counted/heading green
was lifted to `#A7F3D0` because the previous green sat too close to the dark
surface to read comfortably. Re-measure if a token changes.

### Adding a theme

1. Add a `[data-theme="id"]` block to `ui/styles.css` defining every token.
2. Add an `<option>` to `#theme` in `ui/index.html`.
3. Add the id to `allowed` in `ui/theme.js` (otherwise it will not persist).
4. Check three things: body text contrast ≥ 7, primary button ≥ 4.5,
   counted/flagged/excluded remain distinguishable from each other.

`docs/UI.md` is the source of truth for the token list; a theme that misses a
token will silently inherit the light value and look wrong.

## Token roles

| Token | Role |
|---|---|
| `--bg` | app background, behind the document |
| `--surface` | cards: blocks, tables, panel, top bar |
| `--surface-2` | hover fill, secondary rows, tags |
| `--border`, `--border-strong` | hairlines, control outlines |
| `--text`, `--muted`, `--faint` | body, labels, metadata |
| `--accent`, `--accent-hover`, `--accent-soft`, `--on-accent` | primary button, focus, drag-over wash |
| `--num` | the big total, bucket counts, section counts |
| `--heading` | section captions inside the panel |
| `--ok`, `--ok-bg` | a word that counts |
| `--warn`, `--warn-bg` | a flagged word, stated-count notice |
| `--bad`, `--bad-bg` | an excluded word, negative delta |
| `--cite`, `--cite-bg` | an in-text citation |
| `--region`, `--region-bg` | excluded because of its region (title page, references) |
| `--info`, `--info-bg` | region pills, informational tags |
| `--meter-bg` | confidence meter track |
| `--shadow`, `--radius` | card depth and corner |

## Confidence

Every decision carries the classifier's confidence (0–1). Four places use it:

- **Hover card** on any word: text, decision, rule, reason, and a meter with
  the exact percentage. It waits 1.5 s before appearing so sweeping the mouse
  across the page does not flicker cards, then fades in over 140 ms; leaving,
  clicking, scrolling or closing the window hides it. Thresholds match the
  Python preview: ≥85% high (green), ≥70% mid (amber), below that low (red).
- **Word marker**: mid-confidence words get a dotted amber underline, low
  ones a dotted red underline. High confidence is left unmarked so the page
  stays calm.
- **Tool confidence meter**: the average span confidence in the summary, with
  the percentage and a note counting decisions below 70%. It is always shown,
  so "everything is 99%" still reads as a number rather than an empty panel.
- **Confidence review panel**: every scored decision, not just ten. Sort
  lowest/highest, filter to below 90% or 70%, or search the word, rule or
  reason. Clicking a row scrolls to the word and flashes it. The list shows the
  first 120 matches and says so. The section collapses to its heading (closed
  on first run, remembered after that) so the panel stays short.

Table and footnote suggestions also show their meter, because those are the
decisions most likely to be wrong.

## Motion

Light, short and skippable. A freshly opened document fades in once (280 ms,
not on every click), the confirmation line slides up, and pills ease their
colour. All of it sits behind `prefers-reduced-motion: no-preference`; with
reduced motion the changes are instant. Hover reveals wait 1.5 s: a word card
and a block's rule/count/exclude row (the row appears under the text so the page
never shifts under the cursor). The delay is interaction, not decoration, so it
stays.

Rules for new UI:

- New colour → new token first, then reference it. Never a literal in a rule.
- Semantic colours (`ok`/`bad`/`cite`/`warn`/`region`) are distinct per theme
  on purpose; "counted" must never look like "citation" or "needs review".
- Excluded text must stay legible, not invisible: `--region` against
  `--surface` is the contrast floor.
- The HTML report (`crates/report`) has its own embedded palette because it
  must stand alone offline. It follows the OS light/dark preference; it does
  not read the app theme. Restyle it by hand if that matters.

## Opening, saving, exporting

Native Windows file dialogs proved unreliable (they could return "cancelled"
without ever appearing), so the app does not use them.

- **Open .docx** (or `Ctrl+O`) returns to the start page instead of opening a
  floating dialog. The start page lists every `.docx` in the user's Downloads
  folder, newest first, with size and modified time (Word's `~$` lock files are
  skipped). Clicking one opens it.
- **Recent files** on the start page stores up to eight paths locally (never
  the documents themselves); click one to reopen it, or the `×` to forget it.
- **Browse other folders** is an inline panel on the start page. Paste a folder
  to jump there, or paste a full `.docx` path and press Enter to open it.
  Folders come first and only `.docx` files are listed; quotes copied by
  Windows "Copy as path" are stripped.
- **Home** does the same as **Open**: it closes the current document and
  returns to the start page. Going home with unsaved decisions asks first.
- **Save** writes `<name>_qcaa_decisions.json` beside the document.
- **Report** writes `<name>_qcaa_decisions.html` beside the document.
- **Log** writes `<name>_qcaa_decision_log.json` and `.csv` beside it.

The exports overwrite their own previous output and never the document. A
short confirmation appears under the total showing what was written.

**Tables and captions start counted.** Opening a document counts every table's
readable words and every caption block, so the first number is the maximum
(worst-case) total and nothing is silently dropped. Each table head shows
`count all`, `headers`, `exclude` and `reset`. Two bulk buttons under the
toolbar handle the actual case: **Exclude data tables** drops every table whose
suggestion is raw data or calculation, and **Exclude captions** drops caption
blocks. Each flips to **Count all …** when fully excluded. Both together give
the strict QCAA total. This is the app's default, not the parity suggestion:
`qcaa-parity` still dumps Python-matching suggestions (deviation 9).

## Accuracy

The count is the product. Two gates must stay green after any change:

```powershell
cargo test --workspace
powershell -ExecutionPolicy Bypass -File tools/check_parity.ps1
```

`crates/core/tests/view_smoke.rs` additionally proves the window's numbers
reconcile with the core total (blocks + tables + footnotes = total). Never
"fix" a failing count by changing a fixture or widening `--allow-known`.
