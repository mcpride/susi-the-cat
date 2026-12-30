// Messages between the extension and its webviews.
import type { Detail, Edit, Info, Row, Sort, Texts, ViewInfo } from "./susi";

export interface SheetState {
  info: Info;
  viewInfo: ViewInfo;
  view: { lang: string; text: string; caseSensitive: boolean; sort?: Sort; filtered: boolean };
}

export type ToSheet =
  | { type: "texts"; texts: Texts; colors: string[] }
  /** `keepScroll`: only texts changed, the rows are the same. */
  | { type: "state"; state: SheetState; keepScroll: boolean }
  | { type: "rows"; request: number; offset: number; rows: Row[] }
  /** `index`: position of the current row in the view. */
  | { type: "selection"; row?: string; rows: string[]; index?: number }
  | { type: "error"; message: string }
  /** Opens the current cell for editing. */
  | { type: "edit" };

export type FromSheet =
  | { type: "ready" }
  | { type: "view"; view: { lang?: string; text?: string; caseSensitive?: boolean; sort?: Sort | null } }
  | { type: "rows"; request: number; offset: number; count: number }
  /** Selects the rows between two positions, `to` becomes the current row; `add`: keeps the others. */
  | { type: "select"; from: number; to: number; add: boolean }
  | { type: "toggle"; index: number }
  | { type: "edit"; revision: number; edit: Edit }
  /** Edits the current cell in the text view. */
  | { type: "openText" }
  | { type: "clear" }
  | { type: "resetFilter" }
  | { type: "openAsText" };

export type ToText =
  | { type: "texts"; texts: Texts }
  | { type: "detail"; revision: number; detail?: Detail; statuses: string[]; position?: [number, number] }
  | { type: "focus" };

export type FromText =
  | { type: "ready" }
  | { type: "edit"; revision: number; edit: Edit }
  | { type: "move"; by: 1 | -1 };
