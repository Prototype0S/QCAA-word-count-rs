/* Frontend for the QCAA word count desktop app.
   No framework, no build step: Tauri loads this folder directly. */

const invoke = window.__TAURI__?.core?.invoke;

const el = (tag, className, text) => {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
};

const state = {
  view: null,
  baseline: 0,
};

/* Span id -> span object for the rendered document. Keeping tooltip data here
   means each word node needs no text/rule/reason attributes of its own, which
   is most of the DOM cost on a large report. */
const spanIndex = new Map();

const dom = {
  app: document.getElementById("app"),
  theme: document.getElementById("theme"),
  title: document.getElementById("doc-title"),
  document: document.getElementById("document"),
  panel: document.getElementById("panel"),
  total: document.getElementById("total"),
  delta: document.getElementById("delta"),
  stated: document.getElementById("stated"),
  captions: document.getElementById("captions"),
  dataTables: document.getElementById("data-tables"),
  buckets: document.getElementById("buckets"),
  sections: document.getElementById("sections"),
  notes: document.getElementById("notes"),
  citations: document.getElementById("citations"),
  notices: document.getElementById("notices"),
  path: document.getElementById("path"),
  filter: document.getElementById("filter"),
  undo: document.getElementById("undo"),
  redo: document.getElementById("redo"),
  save: document.getElementById("save"),
  export: document.getElementById("export"),
  exportLog: document.getElementById("export-log"),
  review: document.getElementById("review"),
  reviewSort: document.getElementById("review-sort"),
  reviewFilter: document.getElementById("review-filter"),
  reviewSearch: document.getElementById("review-search"),
  reviewCount: document.getElementById("review-count"),
  toolConf: document.getElementById("tool-conf"),
  toolConfPct: document.getElementById("tool-conf-pct"),
  toolConfFill: document.getElementById("tool-conf-fill"),
  toolConfNote: document.getElementById("tool-conf-note"),
  tip: document.getElementById("span-tip"),
};

const reviewState = { sort: "low", filter: "all", search: "" };

const RECENT_KEY = "qcaa-recent";
const RECENT_LIMIT = 8;

function filenameOf(path) {
  return String(path).split(/[\\/]/).pop() || String(path);
}

function folderOf(path) {
  const parts = String(path).split(/[\\/]/);
  parts.pop();
  return parts.join("\\");
}

function readRecent() {
  try {
    const list = JSON.parse(localStorage.getItem(RECENT_KEY) || "[]");
    if (!Array.isArray(list)) return [];
    return list.filter((entry) => entry && typeof entry.path === "string").slice(0, RECENT_LIMIT);
  } catch {
    return [];
  }
}

function writeRecent(list) {
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  } catch {
    /* a locked-down webview can refuse storage; recents are a convenience */
  }
}

function rememberFile(path) {
  const list = readRecent().filter(
    (entry) => entry.path.toLowerCase() !== String(path).toLowerCase(),
  );
  list.unshift({ path, name: filenameOf(path) });
  writeRecent(list.slice(0, RECENT_LIMIT));
}

function forgetFile(path) {
  writeRecent(readRecent().filter((entry) => entry.path !== path));
}

function confidenceClass(value) {
  if (value == null) return null;
  if (value >= 0.85) return "high";
  if (value >= 0.7) return "mid";
  return "low";
}

function meter(value) {
  const bar = el("span", "conf-meter");
  const fill = el("span", `conf-fill conf-${confidenceClass(value) || "low"}`);
  fill.style.width = `${Math.round((value ?? 0) * 100)}%`;
  bar.append(fill);
  return bar;
}

function percentLabel(value) {
  const cls = confidenceClass(value) || "low";
  return el("span", `conf-pct ${cls}`, `${Math.round((value ?? 0) * 100)}%`);
}

function apply(view) {
  state.view = view;
  render();
}

async function call(command, args = {}, options = {}) {
  if (!invoke) return;
  try {
    const result = await invoke(command, args);
    // Only state-changing commands return a document view; save and export
    // return paths, and applying those as a view blanked the window.
    if (options.apply !== false && result && typeof result === "object" && result.counts) {
      apply(result);
    }
    return result;
  } catch (error) {
    console.error(command, error);
    alert(String(error));
  }
}

function hasDocument() {
  return Boolean(state.view);
}

/* ---------- document rendering ---------- */

function spanClasses(span) {
  const kind =
    span.rule === "I-CITATION" ? "w-cite" : String(span.rule || "").startsWith("R-") ? "w-region" : "";
  const conf = confidenceClass(span.confidence);
  return [
    "w",
    `w-${span.decision}`,
    kind,
    span.manual ? "w-manual" : "",
    conf === "low" ? "c-low" : conf === "mid" ? "c-mid" : "",
  ]
    .filter(Boolean)
    .join(" ");
}

function spanElement(span) {
  const node = el("span", spanClasses(span), span.text);
  node.dataset.spanId = span.id;
  spanIndex.set(span.id, span);
  return node;
}

/// A word click returns only the changed span and refreshed counts, so the
/// document DOM is patched in place instead of rebuilt. At 68k spans that is
/// the difference between one node and the whole page.
function replaceSpanInView(span) {
  const view = state.view;
  for (const block of view.blocks) {
    const index = block.spans.findIndex((item) => item.id === span.id);
    if (index >= 0) {
      block.spans[index] = span;
      return;
    }
  }
  for (const table of view.tables) {
    for (const row of table.rows) {
      for (const cell of row) {
        const index = cell.spans.findIndex((item) => item.id === span.id);
        if (index >= 0) {
          cell.spans[index] = span;
          return;
        }
      }
    }
  }
}

function applySpanUpdate(update) {
  if (!state.view) return;
  const { span, target, counts } = update;
  state.view.counts = counts;
  state.view.dirty = update.dirty;
  spanIndex.set(span.id, span);
  replaceSpanInView(span);

  const node = dom.document.querySelector(`[data-span-id="${CSS.escape(span.id)}"]`);
  if (node) node.className = spanClasses(span);

  if (target.kind === "block") {
    const block = state.view.blocks.find((item) => item.index === target.index);
    if (block) block.words = target.words;
    const card = dom.document.querySelector(`[data-block-index="${target.index}"]`);
    const label = card?.querySelector(".block-words");
    if (label) label.textContent = `${target.words} / ${target.span_count} words`;
  } else if (target.kind === "table") {
    const table = state.view.tables.find((item) => item.index === target.index);
    if (table) table.words = target.words;
    const card = dom.document.querySelector(`[data-table-index="${target.index}"]`);
    const label = card?.querySelector(".table-words");
    if (label) label.textContent = `${target.words} words`;
  }

  renderChrome();
  renderPanel();
}

/// One listener set for the whole page beats five listeners per word: a
/// 38,000-span document drops ~190,000 handlers, which is most of its open
/// time. `mouseover`/`mouseout` stand in for the non-bubbling enter/leave.
function bindSpanEvents() {
  const spanAt = (target) => target?.closest?.("span.w") ?? null;

  dom.document.addEventListener("click", (event) => {
    const node = spanAt(event.target);
    if (!node) return;
    hideTip();
    const next = node.classList.contains("w-count") ? "exclude" : "count";
    call("set_span", { id: node.dataset.spanId, decision: next }, { apply: false }).then(
      (update) => {
        if (update && update.span) applySpanUpdate(update);
      },
    );
  });

  dom.document.addEventListener("contextmenu", (event) => {
    const node = spanAt(event.target);
    if (!node) return;
    event.preventDefault();
    hideTip();
    if (node.classList.contains("w-manual")) {
      call("set_span", { id: node.dataset.spanId, decision: null }, { apply: false }).then(
        (update) => {
          if (update && update.span) applySpanUpdate(update);
        },
      );
    }
  });

  dom.document.addEventListener("mouseover", (event) => {
    const node = spanAt(event.target);
    if (!node) return;
    if (event.relatedTarget && node.contains(event.relatedTarget)) return;
    showTip(node, event);
  });

  dom.document.addEventListener("mousemove", (event) => {
    if (dom.tip.hidden) return;
    moveTip(event);
  });

  dom.document.addEventListener("mouseout", (event) => {
    const node = spanAt(event.target);
    if (!node) return;
    if (event.relatedTarget && node.contains(event.relatedTarget)) return;
    hideTip();
  });
}

const TIP_DELAY = 1500;
let tipTimer = null;
let pointer = { clientX: 0, clientY: 0 };

function showTip(node, event) {
  pointer = { clientX: event.clientX, clientY: event.clientY };
  clearTimeout(tipTimer);
  tipTimer = setTimeout(() => {
    tipTimer = null;
    fillTip(node);
    dom.tip.hidden = false;
    dom.tip.classList.remove("visible");
    requestAnimationFrame(() => dom.tip.classList.add("visible"));
    moveTip(pointer);
  }, TIP_DELAY);
}

function fillTip(node) {
  const span = spanIndex.get(node.dataset.spanId);
  if (!span) return;
  const percent = span.confidence ?? null;
  dom.tip.querySelector(".tip-word").textContent = `"${span.text}"`;
  const decision = dom.tip.querySelector(".tip-decision");
  decision.textContent = span.decision;
  decision.className = `tip-decision ${span.decision}`;
  dom.tip.querySelector(".tip-rule").textContent = span.rule || "—";
  dom.tip.querySelector(".tip-reason").textContent = span.reason || "—";
  const meter = dom.tip.querySelector(".tip-meter");
  const pct = dom.tip.querySelector(".tip-pct");
  if (percent == null) {
    meter.replaceChildren();
    pct.textContent = "n/a";
    pct.className = "tip-pct";
  } else {
    meter.replaceChildren();
    const bar = el("span", "conf-meter");
    const fill = el("span", `conf-fill conf-${confidenceClass(percent)}`);
    fill.style.width = `${Math.round(percent * 100)}%`;
    bar.append(fill);
    meter.append(bar);
    pct.textContent = `${Math.round(percent * 100)}% (${confidenceClass(percent)})`;
    pct.className = `tip-pct conf-pct ${confidenceClass(percent)}`;
  }
}

function moveTip(event) {
  pointer = { clientX: event.clientX, clientY: event.clientY };
  if (dom.tip.hidden) return;
  const pad = 14;
  const width = dom.tip.offsetWidth;
  const height = dom.tip.offsetHeight;
  let left = event.clientX + pad;
  let top = event.clientY + pad;
  if (left + width > window.innerWidth - 8) left = event.clientX - width - pad;
  if (top + height > window.innerHeight - 8) top = event.clientY - height - pad;
  dom.tip.style.left = `${Math.max(8, left)}px`;
  dom.tip.style.top = `${Math.max(8, top)}px`;
}

function hideTip() {
  clearTimeout(tipTimer);
  tipTimer = null;
  dom.tip.hidden = true;
  dom.tip.classList.remove("visible");
}

function miniButton(label, title, handler) {
  const button = el("button", "mini", label);
  button.title = title;
  button.addEventListener("click", handler);
  return button;
}

function blockElement(block) {
  const card = el("div", `block bt-${block.block_type} ${block.decision}`);
  if (block.manual) card.classList.add("manual");
  if (block.level) card.classList.add(`level-${block.level}`);
  card.dataset.decision = block.decision;
  card.dataset.manual = String(block.manual);
  card.dataset.blockIndex = block.index;

  const head = el("div", "block-head");
  const regionPill = el("span", "pill region", block.region);
  head.append(regionPill);
  if (block.rule) {
    const rulePill = el("span", "pill", block.rule);
    if (block.rule === "I-CITATION") rulePill.classList.add("rule-cite");
    else if (block.rule.startsWith("R-") && block.decision === "exclude") rulePill.classList.add("rule-exclude");
    head.append(rulePill);
  }
  head.append(el("span", "block-words", `${block.words} / ${block.span_count} words`));
  head.append(el("div", "spacer"));
  if (block.span_count > 0) {
    head.append(
      miniButton("count", "Count this whole block", () =>
        call("set_block", { index: block.index, decision: "count" })),
      miniButton("exclude", "Exclude this whole block", () =>
        call("set_block", { index: block.index, decision: "exclude" })),
    );
  }
  if (block.manual) {
    head.append(
      miniButton("reset", "Back to the automatic decision", () =>
        call("set_block", { index: block.index, decision: null })),
    );
  }

  const tag = block.block_type === "heading" ? (block.level === 1 ? "h2" : "h3") : "p";
  const text = el(tag, "text");
  for (const span of block.spans) text.append(spanElement(span));

  card.append(head, text);
  return card;
}

function regionLabel(region) {
  const labels = {
    title_page: "Title page",
    body: "Body",
    contents: "Contents",
    abstract: "Abstract",
    references: "References",
    appendix: "Appendix",
  };
  return labels[region] || "Document";
}

function regionDivider(region) {
  const divider = el("div", "region-divider");
  divider.append(el("span", "", regionLabel(region)));
  return divider;
}

function tableElement(table) {
  const card = el("div", "table-card");
  card.dataset.decision = table.answer === "exclude_all" ? "exclude" : "count";
  card.dataset.tableIndex = table.index;

  const head = el("div", "table-head");
  head.append(el("span", "pill", `table ${table.index + 1}`));
  head.append(el("span", "pill region", table.region));
  head.append(el("span", `pill answer-${table.answer}`, table.answer.replace("_", " ")));
  head.append(el("span", "table-words", `${table.words} words`));
  head.append(meter(table.confidence), percentLabel(table.confidence));
  head.append(el("div", "spacer"));
  head.append(
    miniButton("count all", "", () => call("set_table", { index: table.index, answer: "count_all" })),
    miniButton("headers", "", () => call("set_table", { index: table.index, answer: "headers_only" })),
    miniButton("exclude", "", () => call("set_table", { index: table.index, answer: "exclude_all" })),
    miniButton("reset", "", () => call("set_table", { index: table.index, answer: null })),
  );

  const grid = el("table");
  for (const row of table.rows) {
    const tr = el("tr");
    for (const cell of row) {
      const td = el("td");
      for (const span of cell.spans) td.append(spanElement(span), document.createTextNode(" "));
      tr.append(td);
    }
    grid.append(tr);
  }

  card.append(head, grid);
  return card;
}

function matchesFilter(block) {
  const filter = dom.filter.value;
  if (filter === "all") return true;
  if (filter === "lowconf") {
    return (block.spans || []).some(
      (span) => span.confidence != null && span.confidence < 0.7,
    );
  }
  if (filter === "flagged") return block.decision === "flag";
  if (filter === "excluded") return block.decision === "exclude";
  return block.decision === "count";
}

function renderHome() {
  const home = el("div", "home");

  const drop = el("div", "dropzone");
  const inner = el("div", "drop-inner");
  inner.append(el("h1", "", "Drop a .docx here"));
  inner.append(el("p", "", "Everything stays on this machine. No network, no telemetry."));
  const choose = el("button", "primary", "Choose a file");
  choose.addEventListener("click", openDialog);
  inner.append(choose);
  drop.append(inner);
  home.append(drop);

  const recents = readRecent();
  if (recents.length > 0) {
    const recent = el("div", "recent");
    recent.append(el("h2", "", "Recent files"));
    const list = el("ul", "recent-list");
    for (const entry of recents) {
      const item = el("li", "recent-item");
      const name = entry.name || filenameOf(entry.path);
      const open = el("button", "recent-open");
      open.append(el("span", "recent-name", name), el("span", "recent-path", folderOf(entry.path)));
      open.title = entry.path;
      open.addEventListener("click", () => openRecent(entry.path));
      const remove = el("button", "recent-remove", "×");
      remove.title = "Remove from recent files";
      remove.setAttribute("aria-label", `Remove ${name} from recent files`);
      remove.addEventListener("click", () => {
        forgetFile(entry.path);
        renderHome();
      });
      item.append(open, remove);
      list.append(item);
    }
    recent.append(list);
    home.append(recent);
  }

  dom.document.replaceChildren(home);
}

async function openRecent(path) {
  const view = await openPath(path);
  if (view) return;
  forgetFile(path);
  renderHome();
}

function renderDocument() {
  const view = state.view;
  spanIndex.clear();
  dom.document.replaceChildren();
  if (!view) {
    renderHome();
    return;
  }

  const page = el("div", "page");
  let region = null;
  for (const block of view.blocks) {
    if (!matchesFilter(block)) continue;
    if (block.region !== region) {
      page.append(regionDivider(block.region));
      region = block.region;
    }
    page.append(blockElement(block));
  }
  for (const table of view.tables) {
    const spans = table.rows.flat().flatMap((cell) => cell.spans);
    if (!matchesFilter({ decision: table.answer === "exclude_all" ? "exclude" : "count", spans })) continue;
    if (table.region !== region) {
      page.append(regionDivider(table.region));
      region = table.region;
    }
    page.append(tableElement(table));
  }
  dom.document.append(page);
}

/* ---------- summary panel ---------- */

function renderReview(view) {
  const spans = [];
  for (const block of view.blocks) spans.push(...block.spans);
  for (const table of view.tables) {
    for (const row of table.rows) for (const cell of row) spans.push(...cell.spans);
  }

  const scored = spans.filter((span) => span.confidence != null && !span.manual);
  const section = document.getElementById("review-section");
  section.hidden = scored.length === 0;

  const threshold =
    reviewState.filter === "under70" ? 0.7 : reviewState.filter === "under90" ? 0.9 : null;
  const query = reviewState.search.trim().toLowerCase();
  let ranked = scored.filter((span) => threshold == null || span.confidence < threshold);
  if (query) {
    ranked = ranked.filter((span) =>
      [span.text, span.rule, span.reason].some((value) =>
        (value || "").toLowerCase().includes(query)),
    );
  }
  ranked.sort((a, b) =>
    reviewState.sort === "high" ? b.confidence - a.confidence : a.confidence - b.confidence);

  dom.review.replaceChildren();
  const shown = ranked.slice(0, 120);
  for (const span of shown) {
    const item = el("li", span.decision === "exclude" ? "dropped" : "");
    item.title = `${span.rule || ""} ${span.reason || ""}`.trim();
    const word = el("span", "word", span.text);
    const meta = el("span", "meta");
    meta.append(meter(span.confidence), percentLabel(span.confidence));
    item.append(word, meta);
    item.addEventListener("click", () => {
      const node = dom.document.querySelector(`[data-span-id="${CSS.escape(span.id)}"]`);
      if (!node) return;
      node.scrollIntoView({ block: "center", behavior: "smooth" });
      node.classList.add("flash");
      setTimeout(() => node.classList.remove("flash"), 1200);
    });
    dom.review.append(item);
  }

  if (ranked.length === 0) {
    dom.review.append(el("li", "review-empty", "No decisions match this filter."));
  }
  dom.reviewCount.textContent =
    ranked.length === 0
      ? ""
      : `${ranked.length} decision${ranked.length === 1 ? "" : "s"}` +
        (ranked.length > shown.length ? ` · first ${shown.length} shown` : "");
}

function renderPanel() {
  const view = state.view;
  if (!view) {
    dom.panel.hidden = true;
    return;
  }
  dom.panel.hidden = false;

  const { counts } = view;
  dom.total.textContent = counts.total;

  const delta = counts.total - state.baseline;
  dom.delta.textContent = delta === 0 ? "" : `${delta > 0 ? "+" : ""}${delta} since opening`;
  dom.delta.classList.toggle("down", delta < 0);

  const confidence = counts.confidence ?? 1;
  const confClass = confidenceClass(confidence) || "low";
  dom.toolConf.hidden = !view;
  dom.toolConfPct.textContent = `${Math.round(confidence * 100)}% (${confClass})`;
  dom.toolConfPct.className = `conf-pct ${confClass}`;
  dom.toolConfFill.className = `conf-fill conf-${confClass}`;
  dom.toolConfFill.style.width = `${Math.round(confidence * 100)}%`;
  dom.toolConfNote.textContent = counts.low_confidence
    ? `${counts.low_confidence} decision${counts.low_confidence === 1 ? "" : "s"} below 70% confidence`
    : "Every decision is at least 70% confident.";

  if (counts.stated_count != null) {
    dom.stated.hidden = false;
    dom.stated.textContent = `Document states ${counts.stated_count} words.`;
  } else {
    dom.stated.hidden = true;
  }

  const captions = view.blocks.filter((block) => block.caption);
  const captionsCounted = captions.length > 0 && captions.every((block) => block.decision === "count");
  dom.captions.hidden = captions.length === 0;
  dom.captions.textContent = captionsCounted ? "Exclude captions" : "Count all captions";
  dom.captions.title = captionsCounted
    ? "Captions are counted so the total is a maximum; exclude them for QCAA's visual-element rule"
    : "Count every caption block for a maximum total";

  const dataTables = view.tables.filter(
    (table) => table.suggestion === "RawData" || table.suggestion === "Calculation",
  );
  const dataCounted =
    dataTables.length > 0 && dataTables.every((table) => table.answer === "count_all");
  dom.dataTables.hidden = dataTables.length === 0;
  dom.dataTables.textContent = dataCounted ? "Exclude data tables" : "Count all data tables";
  dom.dataTables.title = dataCounted
    ? "Raw and calculation tables are counted so the total is a maximum; exclude them for QCAA's data rule"
    : "Count every raw and calculation table for a maximum total";

  dom.buckets.replaceChildren();
  for (const [key, words] of counts.buckets) {
    const item = el("li");
    item.append(el("span", "key", key), el("span", "n", String(words)));
    dom.buckets.append(item);
  }

  dom.sections.replaceChildren();
  for (const section of counts.sections) {
    const item = el("li");
    item.append(el("span", "key", section.heading), el("span", "n", String(section.words)));
    dom.sections.append(item);
  }

  // The review list is the most expensive panel section; build it only while
  // its section is expanded. Opening it later renders on demand.
  if (!reviewSection.classList.contains("collapsed")) renderReview(view);

  dom.notes.replaceChildren();
  document.getElementById("notes-section").hidden = view.notes.length === 0;
  for (const note of view.notes) {
    const item = el("li", note.decision);
    const text = el("span", "txt", note.text);
    const meta = el("span", "meta");
    meta.append(meter(note.confidence), percentLabel(note.confidence), el("span", "n", String(note.words)));
    item.append(text, meta);
    item.title = `${note.suggestion} — click to toggle`;
    item.addEventListener("click", () =>
      call("set_note", { uid: note.uid, decision: note.decision === "count" ? "exclude" : "count" }));
    dom.notes.append(item);
  }

  dom.citations.replaceChildren();
  document.getElementById("citations-section").hidden = view.citations.length === 0;
  for (const citation of view.citations) {
    const item = el("li", citation.counted ? "count" : "exclude");
    const text = el("span", "txt", citation.text);
    text.append(el("em", "", ` ×${citation.occurrences}`));
    item.append(text, el("span", "n", citation.counted ? "counted" : "citations excluded"));
    item.addEventListener("click", () =>
      call("set_citation", { text: citation.text, counted: !citation.counted }));
    dom.citations.append(item);
  }

  dom.notices.replaceChildren();
  document.getElementById("notices-section").hidden = view.notices.length === 0;
  for (const notice of view.notices) dom.notices.append(el("li", "", notice));

  dom.path.textContent = view.path;
}

function renderChrome() {
  const view = state.view;
  dom.app.classList.toggle("empty", !view);
  dom.title.textContent = view ? view.filename : "No document open";
  dom.title.classList.toggle("dirty", Boolean(view?.dirty));
  dom.undo.disabled = !view;
  dom.redo.disabled = !view;
  dom.save.disabled = !view;
  dom.export.disabled = !view;
  dom.exportLog.disabled = !view;
}

function render() {
  renderChrome();
  renderDocument();
  renderPanel();
}

/* ---------- opening ---------- */

const picker = {
  root: document.getElementById("picker"),
  list: document.getElementById("picker-list"),
  path: document.getElementById("picker-path"),
  open: document.getElementById("picker-open"),
  up: document.getElementById("picker-up"),
  close: document.getElementById("picker-close"),
  selected: null,
  listing: null,
};

function setSelected(path) {
  picker.selected = path;
  picker.open.disabled = !path;
  for (const item of picker.list.children) {
    item.classList.toggle("selected", item.dataset.path === path);
  }
}

async function loadDirectory(path) {
  picker.list.replaceChildren(el("li", "picker-empty", "Loading…"));
  try {
    const listing = await invoke("list_directory", { path });
    picker.listing = listing;
    picker.path.value = listing.path;
    picker.up.disabled = !listing.parent;
    picker.list.replaceChildren();
    picker.list.scrollTop = 0;
    if (listing.entries.length === 0) {
      picker.list.append(el("li", "picker-empty", "No folders or .docx files here."));
    }
    for (const entry of listing.entries) {
      const item = el("li", entry.is_dir ? "dir" : "file");
      item.dataset.path = entry.path;
      item.append(el("span", entry.is_dir ? "icon dir-icon" : "icon file-icon"), el("span", "name", entry.name));
      item.addEventListener("click", () => {
        if (entry.is_dir) loadDirectory(entry.path);
        else setSelected(entry.path);
      });
      item.addEventListener("dblclick", async () => {
        if (entry.is_dir) return;
        const view = await openPath(entry.path);
        if (view) closePicker();
      });
      picker.list.append(item);
    }
    setSelected(null);
    return true;
  } catch (error) {
    picker.list.replaceChildren(el("li", "picker-empty", `Cannot open folder: ${error}`));
    return false;
  }
}

// Accepts a path typed or pasted into the address bar: a `.docx` opens
// straight away, anything else is treated as a folder to browse.
async function submitPath() {
  const raw = picker.path.value.trim().replace(/^"|"$/g, "").trim();
  if (!raw) {
    picker.path.value = picker.listing?.path ?? "";
    return;
  }
  if (/\.docx$/i.test(raw)) {
    const view = await openPath(raw);
    if (view) closePicker();
    else picker.path.value = picker.listing?.path ?? "";
    return;
  }
  const loaded = await loadDirectory(raw);
  if (!loaded) picker.path.value = picker.listing?.path ?? "";
}

function openPicker() {
  if (!invoke) return;
  picker.root.hidden = false;
  picker.path.value = "";
  loadDirectory(null);
  picker.path.focus();
}

function closePicker() {
  picker.root.hidden = true;
  picker.selected = null;
}

picker.close.addEventListener("click", closePicker);
picker.path.addEventListener("keydown", (event) => {
  if (event.key !== "Enter") return;
  event.preventDefault();
  event.stopPropagation();
  submitPath();
});
picker.path.addEventListener("focus", () => picker.path.select());
picker.up.addEventListener("click", () => {
  if (picker.listing?.parent) loadDirectory(picker.listing.parent);
});
picker.open.addEventListener("click", () => {
  if (!picker.selected) return;
  const path = picker.selected;
  closePicker();
  openPath(path);
});
picker.root.addEventListener("click", (event) => {
  if (event.target === picker.root) closePicker();
});

async function openPath(path) {
  if (!path) return null;
  // `apply: false` stops `call` rendering the whole document once, only for
  // `openPath` to render it again below. One build, and the baseline is set
  // before that build so the "since opening" delta starts at zero.
  const view = await call("open_document", { path, loadSaved: true }, { apply: false });
  if (view) {
    rememberFile(view.path || path);
    state.view = view;
    state.baseline = view.counts.total;
    render();
    dom.document.classList.remove("fresh");
    void dom.document.offsetWidth;
    dom.document.classList.add("fresh");
    setTimeout(() => dom.document.classList.remove("fresh"), 320);
  }
  return view ?? null;
}

function openDialog() {
  openPicker();
}

/* ---------- theme ---------- */

dom.theme.value = document.documentElement.dataset.theme || "light";
dom.theme.addEventListener("change", () => {
  document.documentElement.dataset.theme = dom.theme.value;
  try {
    localStorage.setItem("qcaa-theme", dom.theme.value);
  } catch (error) {
    /* a locked-down webview can refuse storage; the theme still applies */
  }
});

/* ---------- wiring ---------- */

document.getElementById("open").addEventListener("click", openDialog);
document.getElementById("home").addEventListener("click", async () => {
  if (!hasDocument()) return;
  if (state.view.dirty && !confirm("Go back to the start page without saving this document's decisions?")) {
    return;
  }
  await call("close_document");
  state.view = null;
  state.baseline = 0;
  hideTip();
  render();
});
dom.undo.addEventListener("click", () => call("undo"));
dom.redo.addEventListener("click", () => call("redo"));

function toast(message) {
  dom.delta.textContent = message;
  dom.delta.classList.remove("down");
}

async function saveDocument() {
  if (!hasDocument()) return;
  const written = await call("save_state", { path: null });
  if (!written) return;
  state.view.dirty = false;
  renderChrome();
  toast(`saved: ${String(written).split(/[\\/]/).pop()}`);
}

dom.save.addEventListener("click", saveDocument);

dom.export.addEventListener("click", async () => {
  if (!hasDocument()) return;
  const written = await call("export_report", { path: null });
  if (written) toast(`report saved: ${String(written).split(/[\\/]/).pop()}`);
});
dom.exportLog.addEventListener("click", async () => {
  if (!hasDocument()) return;
  const paths = await call("export_decisions", { path: null });
  if (!paths) return;
  const names = (paths || []).map((p) => String(p).split(/[\\/]/).pop()).join(" + ");
  toast(`log saved: ${names}`);
});
document.getElementById("suggest").addEventListener("click", () => call("use_suggestions"));
dom.captions.addEventListener("click", () => {
  const captions = (state.view?.blocks || []).filter((block) => block.caption);
  const allCounted = captions.length > 0 && captions.every((block) => block.decision === "count");
  call("set_captions", { counted: !allCounted });
});
dom.dataTables.addEventListener("click", () => {
  const dataTables = (state.view?.tables || []).filter(
    (table) => table.suggestion === "RawData" || table.suggestion === "Calculation",
  );
  const allCounted =
    dataTables.length > 0 && dataTables.every((table) => table.answer === "count_all");
  call("set_data_tables", { counted: !allCounted });
});
dom.filter.addEventListener("change", renderDocument);

function updateReviewState() {
  reviewState.sort = dom.reviewSort.value;
  reviewState.filter = dom.reviewFilter.value;
  reviewState.search = dom.reviewSearch.value;
  if (state.view) renderReview(state.view);
}
dom.reviewSort.addEventListener("change", updateReviewState);
dom.reviewFilter.addEventListener("change", updateReviewState);
dom.reviewSearch.addEventListener("input", updateReviewState);

const reviewToggle = document.getElementById("review-toggle");
const reviewSection = document.getElementById("review-section");
function setReviewOpen(open) {
  reviewSection.classList.toggle("collapsed", !open);
  reviewToggle.setAttribute("aria-expanded", String(open));
  if (open && state.view) renderReview(state.view);
  try {
    localStorage.setItem("qcaa-review-open", open ? "1" : "0");
  } catch {
    // Storage can be unavailable; the toggle still works for this session.
  }
}
reviewToggle.addEventListener("click", () =>
  setReviewOpen(reviewToggle.getAttribute("aria-expanded") !== "true"));
setReviewOpen(localStorage.getItem("qcaa-review-open") === "1");

window.addEventListener("scroll", hideTip, true);
window.addEventListener("blur", hideTip);
bindSpanEvents();

window.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !picker.root.hidden) {
    closePicker();
    return;
  }
  if (event.key === "Enter" && !picker.root.hidden && picker.selected) {
    event.preventDefault();
    picker.open.click();
    return;
  }
  if (!event.ctrlKey) return;
  const key = event.key.toLowerCase();
  if (key === "o") { event.preventDefault(); openDialog(); }
  if (key === "s") { event.preventDefault(); saveDocument(); }
  if (key === "z" && !event.shiftKey) { event.preventDefault(); call("undo"); }
  if ((key === "z" && event.shiftKey) || key === "y") { event.preventDefault(); call("redo"); }
});

for (const type of ["dragenter", "dragover"]) {
  dom.document.addEventListener(type, (event) => {
    event.preventDefault();
    dom.document.querySelector(".dropzone")?.classList.add("dragover");
  });
}
for (const type of ["dragleave", "drop"]) {
  dom.document.addEventListener(type, () =>
    dom.document.querySelector(".dropzone")?.classList.remove("dragover"));
}

if (window.__TAURI__?.webviewWindow) {
  window.__TAURI__.webviewWindow
    .getCurrentWebviewWindow()
    .onDragDropEvent((event) => {
      if (event.payload?.type !== "drop") return;
      const file = event.payload.paths.find((path) => path.toLowerCase().endsWith(".docx"));
      if (file) openPath(file);
    })
    .catch(() => {});
}

render();
