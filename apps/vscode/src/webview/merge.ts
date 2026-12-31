// Merge conflicts in place of the sheet: a card for every conflict with both versions.
import type { FromSheet } from "../protocol";
import type { Choice, Conflict, MergeView, Side, Version } from "../susi";
import { el } from "./common";

type Text = (key: string, values?: Record<string, string>) => string;

const SIDES = ["ours", "theirs"] as const;
/** Pause in typing after which the own text is sent. */
const TYPING = 400;

export class MergePage {
  readonly element = el("main", { id: "merge", hidden: true });
  private readonly cards = new Map<string, { json: string; card: HTMLElement }>();
  private readonly head = el("div", { className: "merge-head" });
  private readonly list = el("div", { className: "conflicts" });
  private view: MergeView | undefined;

  constructor(
    private readonly text: Text,
    private readonly post: (message: FromSheet) => void,
  ) {
    this.element.append(this.head, this.list);
  }

  hide(): void {
    this.element.hidden = true;
    this.cards.clear();
    this.list.replaceChildren();
    this.view = undefined;
  }

  show(view: MergeView): void {
    const labels = view.labels.join() !== this.view?.labels.join();
    this.view = view;
    this.element.hidden = false;
    // Cards and buttons are built again: the focus stays where it was.
    const focused = document.activeElement?.id;
    this.drawHead(view);
    const ids = new Set(view.conflicts.map((c) => c.id));
    for (const id of [...this.cards.keys()]) {
      if (labels || !ids.has(id)) {
        this.cards.delete(id);
      }
    }
    let changed = this.list.childElementCount !== view.conflicts.length;
    view.conflicts.forEach((c, i) => {
      const json = JSON.stringify([i, c]);
      const old = this.cards.get(c.id);
      if (old?.json === json) {
        return;
      }
      if (old && old.card.contains(document.activeElement) && document.activeElement instanceof HTMLTextAreaElement && c.choice && "text" in c.choice) {
        // Being typed: only an older state of the text can come back.
        old.json = json;
        old.card.classList.toggle("open", c.open);
        return;
      }
      const card = this.card(c, i);
      if (old && !changed) {
        old.card.replaceWith(card);
      } else {
        changed = true;
      }
      this.cards.set(c.id, { json, card });
    });
    if (changed) {
      this.list.replaceChildren(...view.conflicts.flatMap((c) => this.cards.get(c.id)?.card ?? []));
    }
    if (focused && document.activeElement === document.body) {
      document.getElementById(focused)?.focus();
    }
  }

  private button(id: string, key: string, message: FromSheet, primary = false): HTMLButtonElement {
    const b = el("button", { id, type: "button", className: primary ? "" : "secondary", textContent: this.text(key) });
    b.addEventListener("click", () => this.post(message));
    return b;
  }

  private drawHead(view: MergeView): void {
    const { text } = this;
    const some = view.conflicts.length > 0;
    const apply = this.button("merge-apply", "mergeApply", { type: "mergeApply" }, true);
    apply.disabled = view.open > 0;
    const buttons = el("div", { className: "merge-buttons" }, apply);
    if (some) {
      buttons.append(
        this.button("merge-suggested", "mergeSuggested", { type: "mergeAll", side: null }),
        this.button("merge-ours", "mergeAllOurs", { type: "mergeAll", side: "ours" }),
        this.button("merge-theirs", "mergeAllTheirs", { type: "mergeAll", side: "theirs" }),
      );
    }
    buttons.append(this.button("merge-text", "openAsText", { type: "openAsText" }));
    const open = el("strong", { id: "merge-open", hidden: view.open === 0, textContent: text("mergeOpen", { n: String(view.open) }) });
    this.head.replaceChildren(
      el("h2", { textContent: text("mergeTitle") }),
      el("p", { textContent: text(some ? "mergeIntro" : "mergeNone") }),
      el("p", { id: "merge-summary" }, view.summary, open),
      ...view.notes.map((n) => el("p", { className: "note", textContent: n })),
      buttons,
    );
  }

  private name(side: Side): string {
    const label = this.view?.labels[side === "ours" ? 0 : 1];
    return this.text(side) + (label ? ` (${label})` : "");
  }

  private card(c: Conflict, index: number): HTMLElement {
    const { text } = this;
    const chosen: Choice | undefined = c.choice ?? (c.open ? undefined : { side: c.suggested });
    const title = el("h3", { id: `conflict-${index}`, textContent: c.title });
    const card = el("section", { className: "conflict" }, title, el("p", { className: "place", textContent: c.place, title: c.place }));
    card.classList.toggle("open", c.open);
    card.setAttribute("aria-labelledby", title.id);
    if (c.original !== null) {
      card.append(this.line("original", c.original));
    }
    if (c.base) {
      card.append(this.line("base", c.base.text || c.base.status || text("emptyText")));
    }
    const radio = (value: string, checked: boolean) => el("input", { type: "radio", name: `choice-${index}`, id: `choice-${index}-${value}`, checked });
    const versions = SIDES.map((side) => {
      const input = radio(side, chosen !== undefined && "side" in chosen && chosen.side === side);
      input.addEventListener("change", () => this.post({ type: "mergeChoose", id: c.id, choice: { side } }));
      const head = el("span", { className: "side" }, input, this.name(side));
      if (c.suggested === side && c.reason !== "") {
        head.append(el("span", { className: "badge", textContent: `${text("suggested")}: ${c.reason}` }));
      }
      return el("label", { className: `version ${side}` }, head, ...this.content(c[side], c[side === "ours" ? "theirs" : "ours"]));
    });
    card.append(el("div", { className: "versions" }, ...versions));
    if (c.editable) {
      card.append(this.ownText(c, chosen, radio("text", chosen !== undefined && "text" in chosen)));
    }
    return card;
  }

  private ownText(c: Conflict, chosen: Choice | undefined, input: HTMLInputElement): HTMLElement {
    const own = chosen && "text" in chosen ? chosen.text : undefined;
    const area = el("textarea", { value: own ?? "", rows: 2, dir: "auto", spellcheck: true, hidden: own === undefined, id: `${input.id}-area` });
    area.setAttribute("aria-label", this.text("ownText"));
    let sent = own;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const send = () => {
      clearTimeout(timer);
      if (area.value !== sent) {
        sent = area.value;
        this.post({ type: "mergeChoose", id: c.id, choice: { text: area.value } });
      }
    };
    area.addEventListener("input", () => {
      clearTimeout(timer);
      timer = setTimeout(send, TYPING);
    });
    // Also before a click on a button is handled.
    area.addEventListener("change", send);
    input.addEventListener("change", () => {
      area.hidden = false;
      area.value = c[chosen && "side" in chosen ? chosen.side : c.suggested]?.text ?? "";
      area.focus();
      send();
    });
    return el("div", { className: "own" }, el("label", {}, input, this.text("ownText")), area);
  }

  private line(key: string, value: string): HTMLElement {
    return el("p", { className: "line" }, el("span", { className: "label", textContent: `${this.text(key)}: ` }), el("span", { dir: "auto", textContent: value }));
  }

  private content(version: Version | null, other: Version | null): HTMLElement[] {
    if (!version) {
      return [el("em", { textContent: this.text("absent") })];
    }
    const details = [version.status, version.date].filter((s) => s).join(" · ");
    const content: HTMLElement[] = [];
    if (version.text !== "") {
      content.push(el("span", { className: "value", dir: "auto" }, ...marked(version.text, other?.text ?? version.text)));
    } else if (!version.status || (other && other.text !== "")) {
      content.push(el("em", { textContent: this.text("emptyText") }));
    }
    if (details !== "") {
      content.push(el("span", { className: "details", textContent: details }));
    }
    return content;
  }
}

/** `value` with the part marked that differs from `other`. */
function marked(value: string, other: string): (Node | string)[] {
  const [a, b] = [Array.from(value), Array.from(other)];
  const room = Math.min(a.length, b.length);
  let start = 0;
  while (start < room && a[start] === b[start]) {
    start++;
  }
  let end = 0;
  while (end < room - start && a[a.length - 1 - end] === b[b.length - 1 - end]) {
    end++;
  }
  const part = (from: number, to: number) => a.slice(from, to).join("");
  const middle = part(start, a.length - end);
  return middle === "" ? [value] : [part(0, start), el("mark", { textContent: middle }), part(a.length - end, a.length)];
}
