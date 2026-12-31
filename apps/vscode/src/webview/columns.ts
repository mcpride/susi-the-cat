// Columns of a table: a fixed header above rows that scroll in both directions, as in the lists of
// the GUI (apps/susi/src/list.rs). Dragging a divider changes only the column to its left.
import { el } from "./common";

const MIN_WIDTH = 30;

export class Columns {
  /** Content of the header, as wide as all columns. */
  readonly titles = el("div", { className: "columns" });
  /** Widths in pixels once a divider was moved; before that the columns fill the view. */
  private widths: number[] | undefined;
  tooltip = "";

  constructor(
    private readonly header: HTMLElement,
    private readonly body: HTMLElement,
    private defaults: number[],
    saved: number[] | undefined,
    private readonly save: (widths: number[]) => void,
  ) {
    this.widths = saved?.length === defaults.length ? saved : undefined;
    this.titles.setAttribute("role", "row");
    header.append(this.titles);
    body.addEventListener("scroll", () => (header.scrollLeft = body.scrollLeft));
    new ResizeObserver(() => this.apply()).observe(body);
    this.apply();
  }

  /** Other columns: `defaults` are their widths. */
  reset(defaults: number[]): void {
    this.defaults = defaults;
    if (this.widths?.length !== defaults.length) {
      this.widths = undefined;
    }
    this.apply();
  }

  /** Shows the titles, each with a divider at its right edge. */
  show(titles: HTMLElement[]): void {
    this.titles.replaceChildren(
      ...titles.map((title, i) => {
        const grip = el("div", { className: "grip", title: this.tooltip });
        grip.addEventListener("pointerdown", (e) => this.drag(e, i));
        grip.addEventListener("dblclick", () => {
          const widths = this.current();
          widths[i] = this.defaults[i] ?? MIN_WIDTH;
          this.set(widths);
          this.save(widths);
        });
        const cell = el("div", { className: "cell" }, title, grip);
        cell.setAttribute("role", "columnheader");
        return cell;
      }),
    );
  }

  private current(): number[] {
    if (this.widths) {
      return [...this.widths];
    }
    const sum = this.defaults.reduce((a, b) => a + b, 0);
    // A little narrower than by default is better than scrolling.
    const scale = Math.max(0.6, this.body.clientWidth / sum);
    return this.defaults.map((w) => Math.floor(w * scale));
  }

  private set(widths: number[]): void {
    this.widths = widths;
    this.apply();
  }

  private apply(): void {
    const widths = this.current();
    const style = document.documentElement.style;
    style.setProperty("--columns", widths.map((w) => `${w}px`).join(" "));
    style.setProperty("--width", `${widths.reduce((a, b) => a + b, 0)}px`);
    this.header.scrollLeft = this.body.scrollLeft;
  }

  private drag(e: PointerEvent, column: number): void {
    if (e.button !== 0) {
      return;
    }
    e.preventDefault();
    const grip = e.currentTarget as HTMLElement;
    grip.setPointerCapture(e.pointerId);
    grip.classList.add("active");
    const start = e.clientX;
    const widths = this.current();
    const width = widths[column] ?? MIN_WIDTH;
    const move = (m: PointerEvent) => {
      if (m.clientX !== start || this.widths) {
        widths[column] = Math.max(MIN_WIDTH, width + m.clientX - start);
        this.set([...widths]);
      }
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener(
      "lostpointercapture",
      () => {
        grip.removeEventListener("pointermove", move);
        grip.classList.remove("active");
        if (this.widths) {
          this.save(this.widths);
        }
      },
      { once: true },
    );
  }
}
