// "Susi Text": original, translation and comments of the current row.
import type { FromText, ToText } from "../protocol";
import type { DataView, Detail, Texts } from "../susi";
import { el, keepUndoInFields, vscodeApi } from "./common";

/** Pause in typing after which a text is taken over: one undo step, and saved with `Ctrl+S`. */
const PAUSE = 600;

let texts: Texts = {};
let detail: Detail | undefined;
let revision = 0;

const post = (message: FromText) => vscodeApi.postMessage(message);
const text = (key: string, values: Record<string, string | number> = {}) =>
  Object.entries(values).reduce((s, [k, v]) => s.replaceAll(`{${k}}`, String(v)), texts[key] ?? key);

/** A text field that hands over its text after a pause in typing and when it is left. */
class Field {
  readonly area = el("textarea", { rows: 1, dir: "auto" });
  readonly label = el("label");
  readonly box = el("div", { className: "field" }, this.label, this.area);
  private timer: ReturnType<typeof setTimeout> | undefined;
  /** Text the project has, as far as known here. */
  private known = "";

  constructor(
    id: string,
    private readonly send: ((value: string, d: Detail) => FromText & { type: "edit" }) | undefined,
  ) {
    this.area.id = id;
    this.label.htmlFor = id;
    this.area.readOnly = !send;
    this.area.addEventListener("input", () => {
      clearTimeout(this.timer);
      this.timer = setTimeout(() => this.flush(), PAUSE);
    });
    this.area.addEventListener("blur", () => this.flush());
  }

  flush(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    if (this.send && detail && this.area.value !== this.known) {
      this.known = this.area.value;
      post(this.send(this.area.value, detail));
    }
  }

  /** `same`: still the same cell, where typing not yet handed over is kept. */
  show(value: string, same: boolean, enabled: boolean): void {
    // A text area only knows \n.
    const shown = value.replace(/\r\n?/g, "\n");
    if (same && this.timer !== undefined) {
      return;
    }
    clearTimeout(this.timer);
    this.timer = undefined;
    this.known = shown;
    if (this.area.value !== shown) {
      this.area.value = shown;
    }
    this.area.readOnly = !this.send || !enabled;
  }
}

/** Line breaks as in the original: most formats keep the difference between CRLF and LF. */
function withLineBreaks(value: string, d: Detail): string {
  const like = d.text.includes("\n") ? d.text : d.original;
  return like.includes("\r\n") ? value.replaceAll("\n", "\r\n") : value;
}

const original = new Field("original", undefined);
const translation = new Field("translation", (value, d) => ({
  type: "edit",
  revision,
  edit: { kind: "text", row: d.id, lang: d.lang, text: withLineBreaks(value, d) },
}));
const note = new Field("note", (value, d) => ({ type: "edit", revision, edit: { kind: "note", row: d.id, text: value } }));
const comment = new Field("comment", (value, d) => ({ type: "edit", revision, edit: { kind: "comment", row: d.id, lang: d.lang, text: value } }));
const fields = [original, translation, note, comment];

const status = el("select", { id: "status" });
const previous = el("button", { type: "button", textContent: "↑" });
const next = el("button", { type: "button", textContent: "↓" });
const position = el("span", { id: "position" });
const context = el("span", { id: "context" });
const counter = el("span", { id: "counter" });
const lockedNote = el("span", { id: "locked" });
const bar = el("div", { id: "bar" }, previous, next, position, status, counter, lockedNote, context);
const data = el("div", { id: "data" });
const grid = el("div", { id: "grid" }, original.box, note.box, translation.box, comment.box);
const empty = el("p", { id: "empty" });
document.body.append(bar, grid, data, empty);

function picture(title: string, d: DataView): HTMLElement {
  const box = el("figure", {}, el("figcaption", { textContent: `${title}: ${d.summary || "–"}` }));
  if (d.url) {
    box.append(el("img", { src: d.url, alt: d.summary }));
  }
  return box;
}

function count(): void {
  const n = [...translation.area.value].length;
  const max = detail?.maxChars ?? 0;
  counter.textContent = max > 0 ? text("characters", { n, max }) : "";
  counter.classList.toggle("over", n > max);
}

function show(m: Extract<ToText, { type: "detail" }>): void {
  const same = detail !== undefined && m.detail?.id === detail.id && m.detail.lang === detail.lang && m.revision === revision;
  if (!same) {
    // Typing in the cell of before, unless its row id is no longer valid.
    if (m.revision === revision) {
      fields.forEach((f) => f.flush());
    }
  }
  ({ detail, revision } = m);
  const d = m.detail;
  empty.hidden = d !== undefined;
  bar.hidden = !d;
  grid.hidden = !d;
  data.hidden = !d?.data;
  if (!d) {
    return;
  }
  original.label.textContent = `${text("original")} [${d.originalLang}]`;
  translation.label.textContent = `${text("translation")} – ${d.langLabel}`;
  translation.area.lang = d.lang;
  original.area.lang = d.originalLang;
  original.box.hidden = translation.box.hidden = d.data !== null;
  original.show(d.original, same, false);
  translation.show(d.text, same, d.editable);
  note.show(d.note, same, true);
  comment.show(d.comment, same, d.hasTranslation);
  if (d.data) {
    data.replaceChildren(picture(text("original"), d.data[0]), picture(text("translation"), d.data[1]));
  }
  // "Not translated" cannot be chosen: that is a cell without a text.
  status.replaceChildren(...m.statuses.map((label, i) => el("option", { value: String(i), textContent: label, disabled: i === 0 })));
  status.value = String(d.status);
  status.disabled = !d.hasTranslation;
  position.textContent = m.position ? m.position.join(" / ") : "";
  context.textContent = d.context;
  context.title = `${d.source}\n${d.context}`;
  lockedNote.textContent = d.locked ? text("locked") : "";
  if (!same) {
    fields.forEach((f) => (f.area.scrollTop = 0));
  }
  count();
}

translation.area.addEventListener("input", count);
status.addEventListener("change", () => {
  if (detail) {
    translation.flush();
    post({ type: "edit", revision, edit: { kind: "status", rows: [detail.id], lang: detail.lang, status: Number(status.value) } });
  }
});
const move = (by: 1 | -1) => {
  fields.forEach((f) => f.flush());
  post({ type: "move", by });
};
previous.addEventListener("click", () => move(-1));
next.addEventListener("click", () => move(1));
document.addEventListener("keydown", (e) => {
  const command = e.ctrlKey || e.metaKey;
  if (command && e.key === "Enter") {
    move(e.shiftKey ? -1 : 1);
    e.preventDefault();
  } else if (command && e.key.toLowerCase() === "s") {
    fields.forEach((f) => f.flush());
  }
});

window.addEventListener("message", (e: MessageEvent<ToText>) => {
  const m = e.data;
  switch (m.type) {
    case "texts":
      ({ texts } = m);
      note.label.textContent = text("rowComment");
      comment.label.textContent = text("translationComment");
      empty.textContent = text("noSelection");
      status.setAttribute("aria-label", text("status"));
      previous.title = `${text("previousRow")} (Ctrl+Shift+Enter)`;
      next.title = `${text("nextRow")} (Ctrl+Enter)`;
      previous.setAttribute("aria-label", text("previousRow"));
      next.setAttribute("aria-label", text("nextRow"));
      break;
    case "detail":
      show(m);
      break;
    case "focus":
      translation.area.focus();
      break;
  }
});

keepUndoInFields();
bar.hidden = grid.hidden = data.hidden = true;
post({ type: "ready" });
