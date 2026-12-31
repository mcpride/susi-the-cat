// A list of the panel (validation results, comments): only the visible rows are in the page.
import type { FromList, ToList } from "../protocol";
import type { ListRow } from "../protocol";
import { Columns } from "./columns";
import { el, vscodeApi } from "./common";

const ROW_HEIGHT = 22;

let rows: ListRow[] = [];
let version = 0;
let selected = new Set<number>();
let current: number | undefined;
let anchor = 0;
let section = "";

const post = (message: FromList) => vscodeApi.postMessage(message);
const header = el("div", { id: "header" });
const canvas = el("div", { id: "canvas" });
const empty = el("p", { id: "empty", hidden: true });
const body = el("div", { id: "body", tabIndex: 0 }, canvas, empty);
body.setAttribute("role", "grid");
body.setAttribute("aria-multiselectable", "true");
document.body.append(el("main", { id: "list" }, header, body));
const columns = new Columns(
  header,
  body,
  [],
  (vscodeApi.getState() as { widths?: number[] } | undefined)?.widths,
  (widths) => vscodeApi.setState({ widths }),
);

let drawing = 0;
function draw(): void {
  cancelAnimationFrame(drawing);
  drawing = requestAnimationFrame(() => {
    canvas.style.height = `${rows.length * ROW_HEIGHT}px`;
    empty.hidden = rows.length > 0;
    const first = Math.max(0, Math.floor(body.scrollTop / ROW_HEIGHT) - 5);
    const last = Math.min(rows.length, Math.ceil((body.scrollTop + body.clientHeight) / ROW_HEIGHT) + 5);
    canvas.replaceChildren(...rows.slice(first, last).map((row, i) => drawRow(row, first + i)));
  });
}

function drawRow(row: ListRow, index: number): HTMLElement {
  const cells = row.cells.map((value) => {
    const c = el("div", { className: "cell" }, el("span", { dir: "auto", title: value }, value.replace(/\s*\r?\n\s*/g, " ¶ ")));
    c.setAttribute("role", "gridcell");
    return c;
  });
  const line = el("div", { className: `row ${row.tone ?? ""}` }, ...cells);
  line.setAttribute("role", "row");
  line.setAttribute("aria-rowindex", String(index + 1));
  line.setAttribute("aria-selected", String(selected.has(index)));
  line.classList.toggle("selected", selected.has(index));
  line.classList.toggle("current", index === current);
  line.dataset["index"] = String(index);
  line.dataset["vscodeContext"] = JSON.stringify({ webviewSection: section, preventDefaultContextMenuItems: true });
  line.style.top = `${index * ROW_HEIGHT}px`;
  return line;
}

function changed(): void {
  post({ type: "select", version, rows: [...selected].sort((a, b) => a - b) });
  draw();
}

/** Selects a row; `extend`: all rows from the last clicked one. */
function select(index: number, extend = false): void {
  if (rows.length === 0) {
    return;
  }
  const to = Math.max(0, Math.min(rows.length - 1, index));
  if (!extend) {
    anchor = to;
  }
  current = to;
  const from = Math.min(anchor, to);
  selected = new Set(Array.from({ length: Math.abs(to - anchor) + 1 }, (_, i) => from + i));
  const top = to * ROW_HEIGHT;
  if (top < body.scrollTop) {
    body.scrollTop = top;
  } else if (top + ROW_HEIGHT > body.scrollTop + body.clientHeight) {
    body.scrollTop = top + ROW_HEIGHT - body.clientHeight;
  }
  changed();
}

const indexOf = (e: Event) => {
  const index = (e.target as Element).closest<HTMLElement>(".row")?.dataset["index"];
  return index === undefined ? undefined : Number(index);
};
body.addEventListener("scroll", draw);
new ResizeObserver(draw).observe(body);
body.addEventListener("click", (e) => {
  const index = indexOf(e);
  if (index === undefined) {
    return;
  }
  if (e.ctrlKey || e.metaKey) {
    selected = new Set(selected.has(index) ? [...selected].filter((i) => i !== index) : [...selected, index]);
    anchor = current = index;
    changed();
    return;
  }
  select(index, e.shiftKey);
  if (!e.shiftKey) {
    post({ type: "open", version, row: index });
  }
});
// The commands of the menu apply to the selection.
body.addEventListener("contextmenu", (e) => {
  const index = indexOf(e);
  if (index !== undefined && !selected.has(index)) {
    select(index);
  }
});
body.addEventListener("keydown", (e) => {
  const page = Math.max(1, Math.floor(body.clientHeight / ROW_HEIGHT) - 1);
  const at = current ?? -1;
  const moves: Record<string, number> = { ArrowDown: at + 1, ArrowUp: at - 1, PageDown: at + page, PageUp: at - page, Home: 0, End: rows.length - 1 };
  const to = moves[e.key];
  const command = (e.ctrlKey || e.metaKey) && !e.altKey;
  if (to !== undefined) {
    select(to, e.shiftKey);
  } else if (e.key === "Enter" && current !== undefined) {
    post({ type: "open", version, row: current });
  } else if (command && e.key.toLowerCase() === "a") {
    selected = new Set(rows.keys());
    changed();
  } else if (command && e.key.toLowerCase() === "c") {
    post({ type: "copy" });
    e.stopPropagation();
  } else {
    return;
  }
  e.preventDefault();
});

window.addEventListener("message", (e: MessageEvent<ToList>) => {
  const m = e.data;
  if (m.type === "columns") {
    section = m.section;
    columns.tooltip = m.tooltip;
    columns.reset(m.columns.map((c) => c.width));
    columns.show(m.columns.map((c) => el("span", { textContent: c.title })));
    return;
  }
  // The same list with other texts keeps the selection; the rows of another one are other rows.
  if (m.rows.length !== rows.length) {
    selected = new Set();
    current = current === undefined || m.rows.length === 0 ? undefined : Math.min(current, m.rows.length - 1);
    anchor = current ?? 0;
  }
  ({ version, rows } = m);
  empty.textContent = m.empty;
  changed();
});
post({ type: "ready" });
