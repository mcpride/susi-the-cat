// The translation sheet. Only the visible rows are in the page; they are requested in blocks.
import type { FromSheet, SheetState, ToSheet } from "../protocol";
import type { Row, Sort, Texts } from "../susi";
import { el, keepUndoInFields, vscodeApi } from "./common";

const ROW_HEIGHT = 24;
const BLOCK = 100;
/** Browsers limit the height of an element; higher sheets are scrolled proportionally. */
const MAX_HEIGHT = 8_000_000;
const COLUMNS = ["context", "status", "original", "translation", "date"] as const;
const MIN_WIDTH = 50;

let texts: Texts = {};
let colors: string[] = [];
let state: SheetState | undefined;
let blocks = new Map<number, Row[]>();
let requested = new Set<number>();
/** Answers to requests of before the last change are ignored. */
let generation = 0;
let selected = new Set<string>();
let currentIndex: number | undefined;
let anchor = 0;
let editing: { index: number; row: Row; revision: number; input: HTMLInputElement; lang: string } | undefined;
let widths = (vscodeApi.getState() as { widths?: number[] } | undefined)?.widths ?? [220, 150, 320, 320, 150];

const post = (message: FromSheet) => vscodeApi.postMessage(message);
const text = (key: string, values: Record<string, string> = {}) =>
  Object.entries(values).reduce((s, [k, v]) => s.replaceAll(`{${k}}`, v), texts[key] ?? key);

const language = el("select", { id: "language" });
const search = el("input", { id: "search", type: "search", spellcheck: false });
const matchCase = el("input", { type: "checkbox", id: "case" });
const matchCaseText = el("span");
const reset = el("button", { id: "reset", type: "button", hidden: true });
const progress = el("span", { id: "progress" });
const count = el("span", { id: "count" });
const toolbar = el("div", { id: "toolbar" }, language, search, el("label", {}, matchCase, matchCaseText), reset, count, progress);
const header = el("div", { id: "header" });
header.setAttribute("role", "row");
const canvas = el("div", { id: "canvas" });
const empty = el("p", { id: "empty", hidden: true });
const body = el("div", { id: "body", tabIndex: 0 }, canvas, empty);
body.setAttribute("role", "grid");
body.setAttribute("aria-multiselectable", "true");
const sheet = el("main", { id: "sheet" }, toolbar, header, body);
const problem = el("div", { id: "problem", hidden: true });
document.body.append(sheet, problem);

function rowAt(index: number): Row | undefined {
  return blocks.get(Math.floor(index / BLOCK))?.[index % BLOCK];
}

function request(block: number): void {
  if (!requested.has(block)) {
    requested.add(block);
    post({ type: "rows", request: generation, offset: block * BLOCK, count: BLOCK });
  }
}

/** Scroll position of the page and offset of the rows for sheets higher than `MAX_HEIGHT`. */
function geometry(): { full: number; height: number; offset: number } {
  const full = (state?.viewInfo.rows ?? 0) * ROW_HEIGHT;
  const height = Math.min(full, MAX_HEIGHT);
  const room = height - body.clientHeight;
  const offset = full > height && room > 0 ? (full - height) * Math.min(1, body.scrollTop / room) : 0;
  return { full, height, offset };
}

let drawing = 0;
function draw(): void {
  cancelAnimationFrame(drawing);
  drawing = requestAnimationFrame(drawNow);
}

function drawNow(): void {
  if (!state) {
    return;
  }
  const rows = state.viewInfo.rows;
  const { height, offset } = geometry();
  canvas.style.height = `${height}px`;
  empty.hidden = rows > 0;
  body.setAttribute("aria-rowcount", String(rows));
  const top = body.scrollTop + offset;
  const first = Math.max(0, Math.floor(top / ROW_HEIGHT) - 5);
  const last = Math.min(rows - 1, Math.ceil((top + body.clientHeight) / ROW_HEIGHT) + 5);
  for (let b = Math.floor(first / BLOCK); b <= Math.floor(last / BLOCK) && rows > 0; b++) {
    request(b);
  }
  const lines: HTMLElement[] = [];
  for (let i = first; i <= last; i++) {
    const line = editing?.index === i ? editing.input.closest<HTMLElement>(".row") : drawRow(i, rowAt(i));
    if (line) {
      line.style.top = `${i * ROW_HEIGHT - offset}px`;
      lines.push(line);
    }
  }
  if (editing && !lines.some((l) => l.contains(editing?.input ?? null))) {
    // Scrolled away: the text is taken over.
    commit();
  }
  // Moving the focused field would close it, so rows are only exchanged around it.
  const keep = editing?.input.closest<HTMLElement>(".row");
  for (const child of [...canvas.children]) {
    if (child !== keep) {
      child.remove();
    }
  }
  const at = keep ? lines.indexOf(keep) : -1;
  if (keep && at >= 0) {
    keep.before(...lines.slice(0, at));
    keep.after(...lines.slice(at + 1));
  } else {
    canvas.replaceChildren(...lines);
  }
}

function drawRow(index: number, row: Row | undefined): HTMLElement {
  const line = el("div", { className: "row", id: `row-${index}` });
  line.setAttribute("role", "row");
  line.setAttribute("aria-rowindex", String(index + 1));
  line.dataset["index"] = String(index);
  if (!row) {
    return line;
  }
  line.dataset["vscodeContext"] = JSON.stringify({ webviewSection: "row", row: row.id, preventDefaultContextMenuItems: true });
  line.classList.toggle("selected", selected.has(row.id));
  line.classList.toggle("current", index === currentIndex);
  line.classList.toggle("locked", row.locked || row.excluded);
  line.classList.toggle("unused", state?.info.rowStatuses[row.rowStatus] !== undefined && row.rowStatus === 1);
  line.setAttribute("aria-selected", String(selected.has(row.id)));
  const status = state?.info.statuses[row.status] ?? "";
  const dot = el("span", { className: "dot" });
  dot.style.background = `var(${colors[row.status] ?? "--vscode-foreground"})`;
  const cells = [cell(row.context), cell(status, dot), cell(row.original), cell(row.text), cell(row.date)];
  cells[3]?.classList.add("translation");
  if (row.note !== "") {
    line.title = row.note;
  }
  line.append(...cells);
  return line;
}

function cell(value: string, ...before: Node[]): HTMLElement {
  const content = el("span", { dir: "auto" }, value.replace(/\s*\r?\n\s*/g, " ¶ "));
  const c = el("div", { className: "cell" }, ...before, content);
  c.setAttribute("role", "gridcell");
  return c;
}

function drawHeader(): void {
  if (!state) {
    return;
  }
  const { lang, sort } = state.view;
  const label = state.info.languages.find((l) => l.id === lang)?.label ?? lang;
  const titles = [text("context"), text("status"), text("original"), label, text("translatedOn", { lang })];
  header.replaceChildren(
    ...COLUMNS.map((column, i) => {
      const sortable = column === "context" ? "Context" : column === "date" ? "Date" : undefined;
      const arrow = sortable && sort?.column === sortable ? (sort.descending ? " ↓" : " ↑") : "";
      const title = sortable ? el("button", { type: "button" }, titles[i] + arrow) : el("span", {}, titles[i] ?? "");
      if (sortable) {
        title.title = text(sortable === "Date" ? "sortDate" : "sortContext");
        title.addEventListener("click", () => post({ type: "view", view: { sort: nextSort(sort, sortable) } }));
      }
      const grip = el("div", { className: "grip" });
      grip.addEventListener("pointerdown", (e) => resize(e, i));
      const c = el("div", { className: "cell" }, title, grip);
      c.setAttribute("role", "columnheader");
      return c;
    }),
  );
}

/** Click on a title: first direction, reverse, unsorted (as `SheetSort::next`). */
function nextSort(sort: Sort | undefined, column: Sort["column"]): Sort | null {
  const first = column === "Date";
  if (sort?.column !== column) {
    return { column, descending: first };
  }
  return sort.descending === first ? { column, descending: !first } : null;
}

function setWidths(): void {
  sheet.style.setProperty("--columns", widths.map((w) => `minmax(${MIN_WIDTH}px, ${w}fr)`).join(" "));
}

function resize(e: PointerEvent, column: number): void {
  e.preventDefault();
  const grip = e.currentTarget as HTMLElement;
  grip.setPointerCapture(e.pointerId);
  // From now on in pixels as drawn, so that the edge follows the pointer.
  widths = [...header.children].map((c) => c.clientWidth || MIN_WIDTH);
  const start = e.clientX;
  const [left = 0, right = 0] = [widths[column], widths[column + 1]];
  const move = (m: PointerEvent) => {
    const by = Math.max(MIN_WIDTH - left, Math.min(right - MIN_WIDTH, m.clientX - start));
    widths[column] = left + by;
    widths[column + 1] = right - by;
    setWidths();
  };
  grip.addEventListener("pointermove", move);
  grip.addEventListener("lostpointercapture", () => {
    grip.removeEventListener("pointermove", move);
    vscodeApi.setState({ widths });
  }, { once: true });
}

function scrollTo(index: number): void {
  const { full, height } = geometry();
  const view = body.clientHeight;
  const top = index * ROW_HEIGHT;
  const room = height - view;
  const visible = body.scrollTop + geometry().offset;
  if (top >= visible && top + ROW_HEIGHT <= visible + view) {
    return;
  }
  const wanted = top < visible ? top : top + ROW_HEIGHT - view;
  body.scrollTop = full > height && room > 0 ? (wanted / (full - view)) * room : wanted;
}

/** Selects a row; `extend`: all rows from the last clicked one, `add`: in addition. */
function select(index: number, extend = false, add = false): void {
  const rows = state?.viewInfo.rows ?? 0;
  if (rows === 0) {
    return;
  }
  const to = Math.max(0, Math.min(rows - 1, index));
  if (!extend) {
    anchor = to;
  }
  // Shown at once; the extension confirms it.
  currentIndex = to;
  if (!extend && !add) {
    const row = rowAt(to);
    selected = new Set(row ? [row.id] : []);
  }
  scrollTo(to);
  draw();
  post({ type: "select", from: extend ? anchor : to, to, add });
}

function startEdit(index: number, initial?: string): void {
  commit();
  const row = rowAt(index);
  if (!row || !state || row.locked) {
    return;
  }
  if (!row.inline) {
    post({ type: "openText" });
    return;
  }
  drawNow();
  const cellOfRow = document.getElementById(`row-${index}`)?.querySelector(".translation");
  if (!cellOfRow) {
    return;
  }
  const input = el("input", { type: "text", value: initial ?? row.text, dir: "auto", spellcheck: true });
  input.lang = state.view.lang;
  input.setAttribute("aria-label", text("translation"));
  editing = { index, row, revision: state.info.revision, input, lang: state.view.lang };
  cellOfRow.replaceChildren(input);
  input.focus();
  if (initial === undefined) {
    input.select();
  }
  input.addEventListener("blur", () => commit());
}

/** Takes over the text of the open cell. */
function commit(): void {
  const e = editing;
  if (!e) {
    return;
  }
  editing = undefined;
  if (e.input.value !== e.row.text) {
    e.row.text = e.input.value;
    post({ type: "edit", revision: e.revision, edit: { kind: "text", row: e.row.id, lang: e.lang, text: e.input.value } });
  }
  draw();
}

function cancel(): void {
  editing = undefined;
  draw();
  body.focus();
}

let searching: ReturnType<typeof setTimeout> | undefined;
search.addEventListener("input", () => {
  clearTimeout(searching);
  searching = setTimeout(() => post({ type: "view", view: { text: search.value } }), 200);
});
matchCase.addEventListener("change", () => post({ type: "view", view: { caseSensitive: matchCase.checked } }));
language.addEventListener("change", () => post({ type: "view", view: { lang: language.value } }));
reset.addEventListener("click", () => post({ type: "resetFilter" }));

const indexOf = (e: Event) => {
  const line = (e.target as Element).closest<HTMLElement>(".row");
  return line?.dataset["index"] === undefined ? undefined : Number(line.dataset["index"]);
};
body.addEventListener("scroll", draw);
new ResizeObserver(draw).observe(body);
body.addEventListener("click", (e) => {
  const index = indexOf(e);
  if (index === undefined || (e.target as Element).tagName === "INPUT") {
    return;
  }
  body.focus();
  if (e.ctrlKey || e.metaKey) {
    anchor = index;
    post({ type: "toggle", index });
  } else {
    select(index, e.shiftKey);
  }
});
// The menu itself comes from VS Code; its commands apply to the selection.
body.addEventListener("contextmenu", (e) => {
  const index = indexOf(e);
  const row = index === undefined ? undefined : rowAt(index);
  if (index !== undefined && row && !selected.has(row.id) && !editing) {
    select(index);
  }
});
body.addEventListener("dblclick", (e) => {
  const index = indexOf(e);
  if (index !== undefined && (e.target as Element).tagName !== "INPUT") {
    startEdit(index);
  }
});

body.addEventListener("keydown", (e) => {
  if (editing) {
    editKey(e, editing.index);
    return;
  }
  const page = Math.max(1, Math.floor(body.clientHeight / ROW_HEIGHT) - 1);
  const at = currentIndex ?? -1;
  const moves: Record<string, number> = {
    ArrowDown: at + 1,
    ArrowUp: at - 1,
    PageDown: at + page,
    PageUp: at - page,
    Home: 0,
    End: (state?.viewInfo.rows ?? 1) - 1,
  };
  const to = moves[e.key];
  const command = e.ctrlKey || e.metaKey;
  if (to !== undefined) {
    select(to, e.shiftKey);
  } else if (command && e.key.toLowerCase() === "a") {
    anchor = 0;
    post({ type: "select", from: 0, to: (state?.viewInfo.rows ?? 1) - 1, add: false });
  } else if ((e.key === "Enter" || e.key === "F2") && currentIndex !== undefined) {
    startEdit(currentIndex);
  } else if (e.key === "Delete") {
    post({ type: "clear" });
  } else if (e.key.length === 1 && e.key !== " " && !command && !e.altKey && currentIndex !== undefined) {
    // Typing replaces the text, as in a spreadsheet.
    startEdit(currentIndex, "");
    return;
  } else {
    return;
  }
  e.preventDefault();
});

function editKey(e: KeyboardEvent, index: number): void {
  if (e.isComposing) {
    return;
  }
  if (e.key === "Escape") {
    cancel();
  } else if (e.key === "Enter" || e.key === "Tab") {
    commit();
    body.focus();
    const next = index + (e.shiftKey ? -1 : 1);
    if (next >= 0 && next < (state?.viewInfo.rows ?? 0)) {
      select(next);
      if (e.key === "Tab") {
        startEdit(next);
      }
    }
  } else {
    if (e.key.toLowerCase() === "s" && (e.ctrlKey || e.metaKey)) {
      // Saving includes the open cell.
      commit();
      body.focus();
    }
    return;
  }
  e.preventDefault();
}

function showState(next: SheetState, keepScroll: boolean): void {
  const revision = state?.info.revision;
  state = next;
  sheet.hidden = false;
  problem.hidden = true;
  if (editing && (editing.revision !== next.info.revision || editing.lang !== next.view.lang)) {
    // The row may be another one now; the typed text would go into the wrong cell.
    editing = undefined;
  }
  generation++;
  requested = new Set();
  if (!keepScroll || revision !== next.info.revision) {
    blocks = new Map();
  }
  const { info, view, viewInfo } = next;
  language.replaceChildren(...info.languages.map((l) => el("option", { value: l.id, textContent: l.label })));
  language.value = view.lang;
  if (document.activeElement !== search) {
    search.value = view.text;
  }
  matchCase.checked = view.caseSensitive;
  reset.hidden = !view.filtered;
  count.textContent = viewInfo.rows === viewInfo.total ? String(viewInfo.total) : `${viewInfo.rows} / ${viewInfo.total}`;
  progress.textContent = `${Math.floor(viewInfo.percent)} %`;
  drawHeader();
  draw();
}

function showProblem(message: string): void {
  state = undefined;
  editing = undefined;
  sheet.hidden = true;
  problem.hidden = false;
  const open = el("button", { type: "button", textContent: text("openAsText") });
  open.addEventListener("click", () => post({ type: "openAsText" }));
  problem.replaceChildren(el("h2", { textContent: text("unreadable") }), el("p", { textContent: message }), open);
}

function setTexts(): void {
  language.setAttribute("aria-label", text("language"));
  language.title = text("language");
  search.placeholder = text("filterText");
  search.setAttribute("aria-label", text("filterText"));
  matchCaseText.textContent = text("matchCase");
  reset.textContent = text("resetFilter");
  progress.title = text("progress");
  empty.textContent = text("noRows");
}

window.addEventListener("message", (e: MessageEvent<ToSheet>) => {
  const m = e.data;
  switch (m.type) {
    case "texts":
      ({ texts, colors } = m);
      setTexts();
      break;
    case "state":
      showState(m.state, m.keepScroll);
      break;
    case "rows":
      if (m.request === generation) {
        blocks.set(m.offset / BLOCK, m.rows);
        draw();
      }
      break;
    case "selection": {
      const moved = m.index !== currentIndex;
      selected = new Set(m.rows);
      currentIndex = m.index;
      if (moved && m.index !== undefined) {
        anchor = m.index;
        scrollTo(m.index);
      }
      body.setAttribute("aria-activedescendant", m.index === undefined ? "" : `row-${m.index}`);
      draw();
      break;
    }
    case "error":
      showProblem(m.message);
      break;
    case "edit":
      if (currentIndex !== undefined) {
        startEdit(currentIndex);
      }
      break;
  }
});

keepUndoInFields();
setWidths();
post({ type: "ready" });
