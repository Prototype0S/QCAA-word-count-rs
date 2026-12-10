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
  /* Word count to preview; null means show the whole document normally. */
  limit: null,
};

/* The document is rendered one text run per same-styled group of words, not
   one node per word. `runIndex` maps a run's text node to its words so a click
   or hover can still resolve the exact span. `blockRuns` lets a review jump
   find that span without a per-word map. */
const runIndex = new Map();
const blockRuns = new Map();
const blockRecords = new Map();
const cellRecords = new Map();
let hoveredSpanId = null;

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
  filter: document.getElementById("filter"),
  undo: document.getElementById("undo"),
  redo: document.getElementById("redo"),
  save: document.getElementById("save"),
  export: document.getElementById("export"),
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
  limitInput: document.getElementById("limit-input"),
  limitApply: document.getElementById("limit-apply"),
  limitClear: document.getElementById("limit-clear"),
  limitNote: document.getElementById("limit-note"),
};

const reviewState = { sort: "low", filter: "under90", search: "" };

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

function styleKey(span, beyond) {
  return spanClasses(span) + (beyond ? " beyond" : "");
}

/// Character offsets from Rust are Unicode scalar values; Range and caret
/// offsets in the webview are UTF-16 code units. Convert as we walk the text.
function wordOffsets(text, spans) {
  const words = [];
  let char = 0;
  let u16 = 0;
  const advance = (target) => {
    while (char < target && u16 < text.length) {
      const cp = text.codePointAt(u16);
      u16 += cp > 0xffff ? 2 : 1;
      char += 1;
    }
  };
  for (const span of spans) {
    advance(span.char_start);
    const start = u16;
    advance(span.char_end);
    words.push({ span, start, end: u16 });
  }
  return words;
}

/// Consecutive words with the same style become one text run. A 650-paragraph
/// report drops from ~62k word elements to a few thousand runs.
function buildRuns(text, spans, cutoff) {
  if (!spans.length) return [];
  const groups = [];
  for (const word of wordOffsets(text, spans)) {
    const beyond = Boolean(cutoff && cutoff.ends.get(word.span.id) > cutoff.limit);
    const key = styleKey(word.span, beyond);
    const marker = Boolean(cutoff && cutoff.markerId === word.span.id);
    const last = groups[groups.length - 1];
    if (last && last.key === key && !marker) {
      last.words.push(word);
      last.end = word.end;
    } else {
      groups.push({ key, marker, words: [word], end: word.end });
    }
  }
  let cursor = 0;
  for (const group of groups) {
    group.start = cursor;
    cursor = group.end;
  }
  groups[groups.length - 1].end = text.length;
  return groups;
}

function appendRuns(container, owner, text, spans, cutoff = null) {
  if (!spans.length) {
    container.textContent = text;
    return;
  }
  const runs = blockRuns.get(owner) || [];
  blockRuns.set(owner, runs);
  for (const group of buildRuns(text, spans, cutoff)) {
    if (group.marker && cutoff) container.append(cutoffMarker(cutoff.limit));
    const node = el("span", group.key, text.slice(group.start, group.end));
    container.append(node);
    if (!node.firstChild) continue;
    const record = {
      node: node.firstChild,
      words: group.words.map((word) => ({
        span: word.span,
        start: word.start - group.start,
        end: word.end - group.start,
      })),
    };
    runIndex.set(record.node, record);
    runs.push(record);
  }
}

/// Cumulative counted words in document order, so the cut-off marker lands on
/// the exact word where the requested total is reached. `span.words` is already
/// the counted weight of the span (1 when counted, 0 otherwise).
function cutoffState(view) {
  if (state.limit == null) return null;
  const limit = state.limit;
  const ends = new Map();
  let running = 0;
  let markerId = null;
  const visit = (span) => {
    if (span.words) running += span.words;
    ends.set(span.id, running);
    if (markerId == null && running >= limit && span.words) markerId = span.id;
  };
  for (const block of view.blocks) for (const span of block.spans) visit(span);
  for (const table of view.tables) {
    for (const row of table.rows) for (const cell of row) for (const span of cell.spans) visit(span);
  }
  return { limit, ends, markerId: running >= limit ? markerId : null, total: running };
}

function cutoffMarker(limit) {
  const marker = el("span", "cutoff-marker", `cut-off at ${limit} words — text after this is ignored`);
  marker.setAttribute("role", "separator");
  return marker;
}

/* ---------- hit testing against the text runs ---------- */

function spanAtPoint(event) {
  const x = event.clientX;
  const y = event.clientY;
  let node = null;
  let offset = 0;
  const range = document.caretRangeFromPoint?.(x, y);
  if (range) {
    node = range.startContainer;
    offset = range.startOffset;
  } else {
    const point = document.caretPositionFromPoint?.(x, y);
    if (!point) return null;
    node = point.offsetNode;
    offset = point.offset;
  }
  if (node && node.nodeType !== Node.TEXT_NODE) {
    const child = node.childNodes[offset];
    if (child?.nodeType === Node.TEXT_NODE) {
      node = child;
      offset = 0;
    } else if (node.firstChild?.nodeType === Node.TEXT_NODE) {
      node = node.firstChild;
      offset = node.length;
    } else {
      return null;
    }
  }
  const record = node && runIndex.get(node);
  if (!record) return null;
  if (offset >= node.length && offset > 0) offset = node.length - 1;
  const words = record.words;
  let low = 0;
  let high = words.length - 1;
  while (low <= high) {
    const mid = (low + high) >> 1;
    const word = words[mid];
    if (offset < word.start) high = mid - 1;
    else if (offset > word.end) low = mid + 1;
    else return word.span;
  }
  if (!words.length) return null;
  return (offset < words[0].start ? words[0] : words[words.length - 1]).span;
}

/// The Range for one span, for review jumps and the hover highlight.
function rangeForSpan(span) {
  const blockIndex = Number(String(span.id).split(":")[0]);
  const runs = blockRuns.get(blockIndex);
  if (!runs) return null;
  for (const record of runs) {
    for (const word of record.words) {
      if (word.span.id === span.id) {
        const range = document.createRange();
        range.setStart(record.node, word.start);
        range.setEnd(record.node, word.end);
        return range;
      }
    }
  }
  return null;
}

function clearHoverHighlight() {
  hoveredSpanId = null;
  if (window.CSS?.highlights) CSS.highlights.delete("w-hover");
}

function setHoverHighlight(span) {
  if (!span || !window.CSS?.highlights) return;
  const range = rangeForSpan(span);
  if (range) CSS.highlights.set("w-hover", new Highlight(range));
}

function flashSpan(span) {
  const range = rangeForSpan(span);
  if (!range || !window.CSS?.highlights) return;
  const rect = range.getBoundingClientRect();
  const box = dom.document.getBoundingClientRect();
  dom.document.scrollTop += rect.top - box.top - box.height / 2;
  CSS.highlights.set("w-flash", new Highlight(range));
  setTimeout(() => CSS.highlights.delete("w-flash"), 1200);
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

function forgetRuns(index) {
  const old = blockRuns.get(index);
  if (old) for (const run of old) runIndex.delete(run.node);
  blockRuns.set(index, []);
}

function redrawBlock(index) {
  const record = blockRecords.get(index);
  if (!record) return;
  forgetRuns(index);
  record.text.replaceChildren();
  appendRuns(record.text, index, record.block.text, record.block.spans, cutoffState(state.view));
}

function redrawCell(index) {
  const record = cellRecords.get(index);
  if (!record) return;
  forgetRuns(index);
  record.cell.replaceChildren();
  appendRuns(record.cell, index, record.block.text, record.block.spans, cutoffState(state.view));
}

function applySpanUpdate(update) {
  if (!state.view) return;
  const { span, target, counts } = update;
  state.view.counts = counts;
  state.view.dirty = update.dirty;
  replaceSpanInView(span);
  clearHoverHighlight();
  hideTip();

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
  // A decision changes which spans count, so cut-off positions move with it.
  if (state.limit != null) {
    const scroll = dom.document.scrollTop;
    renderDocument();
    dom.document.scrollTop = scroll;
  } else {
    const owner = Number(String(span.id).split(":")[0]);
    if (cellRecords.has(owner)) redrawCell(owner);
    else if (blockRecords.has(owner)) redrawBlock(owner);
  }
}

/// One listener set for the whole page beats five listeners per word: a
/// 38,000-span document drops ~190,000 handlers, which is most of its open
/// time. `mouseover`/`mouseout` stand in for the non-bubbling enter/leave.
function bindSpanEvents() {
  dom.document.addEventListener("click", (event) => {
    const span = spanAtPoint(event);
    if (!span) return;
    hideTip();
    clearHoverHighlight();
    const next = span.decision === "count" ? "exclude" : "count";
    call("set_span", { id: span.id, decision: next }, { apply: false }).then((update) => {
      if (update && update.span) applySpanUpdate(update);
    });
  });

  dom.document.addEventListener("contextmenu", (event) => {
    const span = spanAtPoint(event);
    if (!span) return;
    event.preventDefault();
    hideTip();
    if (span.manual) {
      call("set_span", { id: span.id, decision: null }, { apply: false }).then((update) => {
        if (update && update.span) applySpanUpdate(update);
      });
    }
  });

  dom.document.addEventListener("mouseover", (event) => {
    const span = spanAtPoint(event);
    if (!span) return;
    if (span.id !== hoveredSpanId) {
      hoveredSpanId = span.id;
      setHoverHighlight(span);
    }
    showTip(span, event);
  });

  dom.document.addEventListener("mousemove", (event) => {
    const span = spanAtPoint(event);
    if (span && span.id !== hoveredSpanId) {
      hoveredSpanId = span.id;
      setHoverHighlight(span);
      if (!dom.tip.hidden) fillTip(span);
    }
    if (dom.tip.hidden) return;
    moveTip(event);
  });

  dom.document.addEventListener("mouseout", (event) => {
    if (event.relatedTarget && dom.document.contains(event.relatedTarget)) {
      const span = spanAtPoint(event);
      if (span) return;
    }
    if (event.relatedTarget && event.relatedTarget.closest?.("span.w")) return;
    hideTip();
    clearHoverHighlight();
  });
}

const TIP_DELAY = 500;
let tipTimer = null;
let pointer = { clientX: 0, clientY: 0 };

function showTip(span, event) {
  pointer = { clientX: event.clientX, clientY: event.clientY };
  clearTimeout(tipTimer);
  tipTimer = setTimeout(() => {
    tipTimer = null;
    fillTip(span);
    dom.tip.hidden = false;
    dom.tip.classList.remove("visible");
    requestAnimationFrame(() => dom.tip.classList.add("visible"));
    moveTip(pointer);
  }, TIP_DELAY);
}

function fillTip(span) {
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

/* ---------- toolbar / control tooltips (500 ms) ---------- */

const uiTip = document.getElementById("ui-tip");
let uiTipTimer = null;
let uiTipTarget = null;

function hideUiTip() {
  clearTimeout(uiTipTimer);
  uiTipTimer = null;
  uiTipTarget = null;
  uiTip.hidden = true;
  uiTip.classList.remove("visible");
}

function showUiTip(node) {
  uiTip.textContent = node.dataset.tip;
  uiTip.hidden = false;
  const rect = node.getBoundingClientRect();
  const width = uiTip.offsetWidth;
  const left = Math.max(8, Math.min(rect.left + rect.width / 2 - width / 2, window.innerWidth - width - 8));
  uiTip.style.left = `${left}px`;
  uiTip.style.top = `${rect.bottom + 8}px`;
  requestAnimationFrame(() => uiTip.classList.add("visible"));
}

document.addEventListener("mouseover", (event) => {
  const node = event.target.closest?.("[data-tip]");
  if (!node || node.matches(":disabled") || node === uiTipTarget) return;
  clearTimeout(uiTipTimer);
  uiTipTarget = node;
  uiTipTimer = setTimeout(() => {
    uiTipTimer = null;
    if (uiTipTarget === node) showUiTip(node);
  }, TIP_DELAY);
});

document.addEventListener("mouseout", (event) => {
  const node = event.target.closest?.("[data-tip]");
  if (!node || node !== uiTipTarget) return;
  if (event.relatedTarget && node.contains(event.relatedTarget)) return;
  hideUiTip();
});
window.addEventListener("blur", hideUiTip);
window.addEventListener("scroll", hideUiTip, true);
document.addEventListener("click", hideUiTip, true);

function miniButton(label, title, handler) {
  const button = el("button", "mini", label);
  button.title = title;
  button.addEventListener("click", handler);
  return button;
}

function blockElement(block, cutoff = null) {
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
  appendRuns(text, block.index, block.text, block.spans, cutoff);
  blockRecords.set(block.index, { block, text });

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

function tableElement(table, cutoff = null) {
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
      appendRuns(td, cell.block_index, cell.text, cell.spans, cutoff);
      cellRecords.set(cell.block_index, { block: cell, cell: td });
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

function formatBytes(bytes) {
  if (!bytes) return "0 KB";
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function formatWhen(ms) {
  if (!ms) return "";
  const date = new Date(ms);
  const sameDay = date.toDateString() === new Date().toDateString();
  return sameDay
    ? date.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })
    : date.toLocaleDateString();
}

function fileButton(name, meta, path, onOpen) {
  const button = el("button", "recent-open");
  button.append(el("span", "recent-name", name), el("span", "recent-meta", meta));
  button.title = path;
  button.addEventListener("click", onOpen);
  return button;
}

async function fillDownloads(container) {
  if (!invoke) {
    container.replaceChildren(el("p", "home-empty", "Run the desktop app to see Downloads."));
    return;
  }
  try {
    const files = await invoke("list_downloads");
    container.replaceChildren();
    if (files.length === 0) {
      container.append(el("p", "home-empty", "No .docx files in Downloads."));
      return;
    }
    const list = el("ul", "recent-list");
    for (const file of files) {
      const item = el("li", "recent-item");
      item.append(
        fileButton(
          file.name,
          `${formatBytes(file.bytes)} · ${formatWhen(file.modified_ms)}`,
          file.path,
          () => openPath(file.path),
        ),
      );
      list.append(item);
    }
    container.append(list);
  } catch (error) {
    container.replaceChildren(el("p", "home-empty", String(error)));
  }
}

function renderHome() {
  const home = el("div", "home");

  const head = el("div", "home-head");
  head.append(el("h1", "", "Open a report"));
  head.append(
    el("p", "", "Drop a .docx here or pick one below. Everything stays on this machine."),
  );
  home.append(head);

  const drop = el("div", "dropzone");
  drop.append(el("div", "drop-inner", "Drop a .docx anywhere in this window"));
  home.append(drop);

  const downloads = el("section", "home-section downloads");
  downloads.append(el("h2", "", "Downloads"));
  const downloadsList = el("div", "home-list");
  downloadsList.append(el("p", "home-empty", "Loading Downloads…"));
  downloads.append(downloadsList);
  home.append(downloads);

  const recents = readRecent();
  if (recents.length > 0) {
    const recent = el("section", "home-section recent");
    recent.append(el("h2", "", "Recent files"));
    const list = el("ul", "recent-list");
    for (const entry of recents) {
      const item = el("li", "recent-item");
      const name = entry.name || filenameOf(entry.path);
      item.append(fileButton(name, folderOf(entry.path), entry.path, () => openRecent(entry.path)));
      const remove = el("button", "recent-remove", "×");
      remove.title = "Remove from recent files";
      remove.setAttribute("aria-label", `Remove ${name} from recent files`);
      remove.addEventListener("click", () => {
        forgetFile(entry.path);
        renderHome();
      });
      item.append(remove);
      list.append(item);
    }
    recent.append(list);
    home.append(recent);
  }

  home.append(browseSection());

  dom.document.replaceChildren(home);
  fillDownloads(downloadsList);
}

function browseSection() {
  const browse = el("details", "browse");
  browse.append(el("summary", "", "Browse other folders"));

  const body = el("div", "browse-body");
  const bar = el("div", "browse-bar");
  const input = el("input", "browse-path");
  input.type = "text";
  input.spellcheck = false;
  input.autocomplete = "off";
  input.placeholder = "Paste a folder or .docx path, then press Enter";
  input.setAttribute("aria-label", "Folder or document path");
  const up = el("button", "browse-up", "Up");
  up.disabled = true;
  bar.append(input, up);
  const list = el("ul", "browse-list");
  list.append(el("li", "home-empty", "Open this panel to browse Documents."));
  body.append(bar, list);
  browse.append(body);

  let listing = null;

  const load = async (path) => {
    list.replaceChildren(el("li", "home-empty", "Loading…"));
    try {
      const data = await invoke("list_directory", { path });
      listing = data;
      input.value = data.path;
      up.disabled = !data.parent;
      list.replaceChildren();
      if (data.entries.length === 0) {
        list.append(el("li", "home-empty", "No folders or .docx files here."));
      }
      for (const entry of data.entries) {
        const item = el("li", entry.is_dir ? "dir" : "file");
        item.title = entry.path;
        item.append(
          el("span", entry.is_dir ? "icon dir-icon" : "icon file-icon"),
          el("span", "name", entry.name),
        );
        item.addEventListener("click", () => {
          if (entry.is_dir) load(entry.path);
          else openPath(entry.path);
        });
        list.append(item);
      }
    } catch (error) {
      list.replaceChildren(el("li", "home-empty", `Cannot open folder: ${error}`));
    }
  };

  input.addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    event.stopPropagation();
    const raw = input.value.trim().replace(/^"|"$/g, "").trim();
    if (!raw) {
      input.value = listing?.path ?? "";
      return;
    }
    if (/\.docx$/i.test(raw)) openPath(raw);
    else load(raw);
  });
  input.addEventListener("focus", () => input.select());
  up.addEventListener("click", () => {
    if (listing?.parent) load(listing.parent);
  });
  browse.addEventListener("toggle", () => {
    if (browse.open && !listing) load(null);
  });

  return browse;
}

async function openRecent(path) {
  const view = await openPath(path);
  if (view) return;
  forgetFile(path);
  renderHome();
}

function renderDocument() {
  const view = state.view;
  runIndex.clear();
  blockRuns.clear();
  blockRecords.clear();
  cellRecords.clear();
  clearHoverHighlight();
  dom.document.replaceChildren();
  if (!view) {
    renderHome();
    return;
  }

  const cutoff = cutoffState(view);
  const page = el("div", "page");
  let region = null;
  for (const block of view.blocks) {
    if (!matchesFilter(block)) continue;
    if (block.region !== region) {
      page.append(regionDivider(block.region));
      region = block.region;
    }
    page.append(blockElement(block, cutoff));
  }
  for (const table of view.tables) {
    const spans = table.rows.flat().flatMap((cell) => cell.spans);
    if (!matchesFilter({ decision: table.answer === "exclude_all" ? "exclude" : "count", spans })) continue;
    if (table.region !== region) {
      page.append(regionDivider(table.region));
      region = table.region;
    }
    page.append(tableElement(table, cutoff));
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
    item.addEventListener("click", () => flashSpan(span));
    dom.review.append(item);
  }

  if (ranked.length === 0) {
    const relaxed =
      threshold == null
        ? "No decisions match this filter."
        : `No decisions below ${Math.round(threshold * 100)}% — everything is at least that confident.`;
    dom.review.append(el("li", "review-empty", relaxed));
  }
  dom.reviewCount.textContent =
    ranked.length === 0
      ? ""
      : `${ranked.length} decision${ranked.length === 1 ? "" : "s"}` +
        (ranked.length > shown.length ? ` · first ${shown.length} shown` : "");
}

function renderLimitNote() {
  const total = state.view?.counts.total ?? 0;
  const active = state.limit != null;
  dom.limitClear.hidden = !active;
  if (!active) {
    dom.limitNote.textContent = "Type a word count to preview where counting stops.";
    return;
  }
  dom.limitNote.textContent =
    state.limit > total
      ? `This document counts ${total} words, so ${state.limit} is past the end.`
      : `Showing the first ${state.limit} words; everything after the dashed marker is ignored.`;
}

function renderPanel() {
  const view = state.view;
  if (!view) {
    dom.panel.hidden = true;
    return;
  }
  dom.panel.hidden = false;
  renderLimitNote();

  const { counts } = view;
  dom.total.textContent = counts.total;

  const delta = counts.total - state.baseline;
  dom.delta.textContent = delta === 0 ? "" : `${delta > 0 ? "+" : ""}${delta} since opening`;
  dom.delta.classList.toggle("down", delta < 0);

  const confidence = counts.confidence ?? 1;
  const confClass = confidenceClass(confidence) || "low";
  dom.toolConf.hidden = !view;
  dom.toolConf.dataset.level = confClass;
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
  // `data-tip` only: a native `title` would show a second, slower tooltip.
  dom.captions.dataset.tip = captionsCounted
    ? "Captions are counted so the total is a maximum; exclude them for QCAA's visual-element rule"
    : "Count every caption block for a maximum total";

  const dataTables = view.tables.filter(
    (table) => table.suggestion === "RawData" || table.suggestion === "Calculation",
  );
  const dataCounted =
    dataTables.length > 0 && dataTables.every((table) => table.answer === "count_all");
  dom.dataTables.hidden = dataTables.length === 0;
  dom.dataTables.textContent = dataCounted ? "Exclude data tables" : "Count all data tables";
  dom.dataTables.dataset.tip = dataCounted
    ? "Raw and calculation tables are counted so the total is a maximum; exclude them for QCAA's data rule"
    : "Count every raw and calculation table for a maximum total";

  dom.buckets.replaceChildren();
  for (const [key, words] of counts.buckets) {
    const item = el("li");
    const tone = key.startsWith("excluded")
      ? "bad"
      : key.startsWith("flagged")
        ? "warn"
        : key.startsWith("table")
          ? "info"
          : "ok";
    item.append(el("span", "key", key), el("span", `n n-${tone}`, String(words)));
    dom.buckets.append(item);
  }

  dom.sections.replaceChildren();
  for (const section of counts.sections) {
    const item = el("li");
    item.append(el("span", "key", section.heading), el("span", "n n-info", String(section.words)));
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
}

function render() {
  renderChrome();
  renderDocument();
  renderPanel();
}

/* ---------- opening ---------- */

/// The launch page is the file chooser. Open and Home both return here, so the
/// Downloads list and recents are always one click away.
async function requestHome() {
  if (!hasDocument()) {
    renderHome();
    return;
  }
  if (state.view.dirty && !confirm("Go back to the start page without saving this document's decisions?")) {
    return;
  }
  await call("close_document");
  state.view = null;
  state.baseline = 0;
  state.limit = null;
  dom.limitInput.value = "";
  hideTip();
  render();
}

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
    state.limit = null;
    dom.limitInput.value = "";
    render();
    dom.document.classList.remove("fresh");
    void dom.document.offsetWidth;
    dom.document.classList.add("fresh");
    setTimeout(() => dom.document.classList.remove("fresh"), 320);
  }
  return view ?? null;
}

/* ---------- theme ---------- */

function applyTheme(name) {
  const root = document.documentElement;
  const commit = () => {
    root.dataset.theme = name;
    dom.theme.value = name;
    try {
      localStorage.setItem("qcaa-theme", name);
    } catch (error) {
      /* a locked-down webview can refuse storage; the theme still applies */
    }
  };
  const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  if (!document.startViewTransition || reduce) {
    commit();
    return;
  }
  // A circular colour fill from the theme picker. Supported by WebView2's
  // Chromium; the fallback above keeps older runtimes instant.
  const rect = dom.theme.getBoundingClientRect();
  root.style.setProperty("--theme-x", `${Math.round(rect.left + rect.width / 2)}px`);
  root.style.setProperty("--theme-y", `${Math.round(rect.top + rect.height / 2)}px`);
  document.startViewTransition(commit);
}

dom.theme.value = document.documentElement.dataset.theme || "light";
dom.theme.addEventListener("change", () => applyTheme(dom.theme.value));

/* ---------- wiring ---------- */

document.getElementById("home").addEventListener("click", requestHome);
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
  toast(`saved: ${String(written).split(/[\\/]/).pop()} — reopens with these decisions`);
}

dom.save.addEventListener("click", saveDocument);

dom.export.addEventListener("click", async () => {
  if (!hasDocument()) return;
  const written = await call("export_report", { path: null });
  if (written) toast(`report saved: ${String(written).split(/[\\/]/).pop()}`);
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

function applyLimit() {
  if (!hasDocument()) return;
  const value = Number.parseInt(dom.limitInput.value, 10);
  state.limit = Number.isFinite(value) && value > 0 ? value : null;
  renderDocument();
  renderLimitNote();
  // Jump to the cut-off so the user sees the answer instead of scrolling for it.
  dom.document.querySelector(".cutoff-marker")?.scrollIntoView({ block: "center", behavior: "smooth" });
}

function clearLimit() {
  state.limit = null;
  dom.limitInput.value = "";
  renderDocument();
  renderLimitNote();
}

dom.limitApply.addEventListener("click", applyLimit);
dom.limitClear.addEventListener("click", clearLimit);
dom.limitInput.addEventListener("keydown", (event) => {
  if (event.key === "Enter") applyLimit();
});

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
  if (!event.ctrlKey) return;
  const key = event.key.toLowerCase();
  if (key === "o") { event.preventDefault(); requestHome(); }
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
