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

Each theme now uses at least five independent hue families rather than one hue at
different brightness: surfaces, accent, total, headings, and semantics.

| role | light | emerald | ice | sapphire |
|---|---|---|---|---|
| `--bg` | `#F2F5FB` | `#06130F` | `#071A28` | `#0A0F2E` |
| `--surface` | `#FFFFFF` | `#0C241B` | `#0B2F44` | `#141A4A` |
| `--page` | `#FFFFFF` | `#102E23` | `#0E3A52` | `#181F57` |
| `--accent` | `#4F46E5` | `#34D399` | `#38BDF8` | `#818CF8` |
| `--num` (total) | `#0B7A53` | `#FBBF24` | `#FBBF24` | `#FBBF24` |
| `--heading` | `#4338CA` | `#7DD3FC` | `#A5B4FC` | `#67E8F9` |

Semantic colours stay distinct per theme: counted is green, excluded rose, citations
purple/pink, review orange, tables and section counts blue, regions slate. The
document page uses `--page`, which is separate from the sidebar's `--surface`, so
the page reads as paper rather than another panel.

Borders are alpha versions of the lightest text value and shadows are black at low
alpha. Secondary text (`--muted`, `--faint`, `--region`) is solid, not alpha, so
it keeps enough contrast on the darker surfaces.

Contrast was checked by eye against `--surface` for body, muted, counted,
excluded, citation, review and total. Re-measure if a token changes: body text
should stay ≥ 7, the primary button ≥ 4.5, and counted/excluded/review must
remain distinguishable.

### Adding a theme

1. Add a `[data-theme="id"]` block to `ui/styles.css` defining every token,
   including `--page`.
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
  the exact percentage. It waits 0.5 s before appearing so sweeping the mouse
  across the page does not flicker cards, then fades in; leaving, clicking,
  scrolling or closing the window hides it. Thresholds match the Python preview:
  ≥85% high (green), ≥70% mid (amber), below that low (red). Top-bar buttons and
  other controls explain themselves with the same 0.5 s delay.
- **Word marker**: mid-confidence words get a dotted amber underline, low
  ones a dotted red underline. High confidence is left unmarked so the page
  stays calm.
- **Tool confidence meter**: the average span confidence in the summary, with
  the percentage and a note counting decisions below 70%. It is always shown,
  so "everything is 99%" still reads as a number rather than an empty panel.
- **Confidence review panel**: every scored decision, not just ten. Sort
  lowest/highest, filter to below 90% (the default) or 70%, or search the word,
  rule or reason. Clicking a row scrolls to the word and flashes it. The list
  shows the first 120 matches and says so. The section collapses to its heading
  (closed on first run, remembered after that) so the panel stays short.

Table and footnote suggestions also show their meter, because those are the
decisions most likely to be wrong.

## Cut-off preview

The panel has a **Cut-off preview** box: type a word count and press Show (or
Enter). The app walks the counted spans in reading order, places a dashed marker
after the word that reaches that total, greys out every word after it, and
scrolls the document to the marker. The panel note reports the preview total,
or says the document ends before the requested count. Clear removes the preview. This is display-only and never
changes counting: the underlying decisions and total stay the same. Opening a
new document also clears it.

## Motion

Light, short and skippable. A freshly opened document fades in once (280 ms,
not on every click), the confirmation line slides up, and pills ease their
colour. All of it sits behind `prefers-reduced-motion: no-preference`; with
reduced motion the changes are instant. Hover reveals wait 0.5 s: a word card
and a block's rule/count/exclude row (the row appears under the text so the page
never shifts under the cursor). Changing theme plays a circular colour fill from
the theme picker, and tooltip surfaces use a backdrop blur. The delay is
interaction, not decoration, so it stays.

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

- **Home** (or `Ctrl+O`) returns to the start page instead of opening a
  floating dialog. The start page lists every `.docx` in the user's Downloads
  folder, newest first, with size and modified time (Word's `~$` lock files are
  skipped). Clicking one opens it. Going home with unsaved decisions asks first.
- **Recent files** on the start page stores up to eight paths locally (never
  the documents themselves); click one to reopen it, or the `×` to forget it.
- **Browse other folders** is an inline panel on the start page. Paste a folder
  to jump there, or paste a full `.docx` path and press Enter to open it.
  Folders come first and only `.docx` files are listed; quotes copied by
  Windows "Copy as path" are stripped.
- **Save** writes `<name>_qcaa_decisions.json` beside the document. Opening the
  document again restores those decisions, so Save is the persistence step.
- **Report** writes `<name>_qcaa_decisions.html` beside the document.

The report overwrites its own previous output and never the document. A short
confirmation appears under the total showing what was written.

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
