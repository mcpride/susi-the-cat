// Messages between the extension and its webviews.
import type { Choice, Detail, Edit, Info, MergeView, Row, Side, Sort, SourceForm, Texts, ViewInfo } from "./susi";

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
  /** The project has merge conflicts, shown instead of the sheet. */
  | { type: "merge"; view: MergeView }
  /** Opens the dialog with the properties of a source. */
  | { type: "sourceForm"; form: SourceForm }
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
  | { type: "undo"; redo: boolean }
  | { type: "resetFilter" }
  /** Decides on a conflict; `null`: takes the decision back. */
  | { type: "mergeChoose"; id: string; choice: Choice | null }
  /** One side for all conflicts; `null`: the suggestions. */
  | { type: "mergeAll"; side: Side | null }
  | { type: "mergeApply" }
  | { type: "openAsText" };

export type ToText =
  | { type: "texts"; texts: Texts }
  | { type: "detail"; revision: number; detail?: Detail; statuses: string[]; position?: [number, number] }
  | { type: "focus" };

export type FromText =
  | { type: "ready" }
  | { type: "edit"; revision: number; edit: Edit }
  | { type: "move"; by: 1 | -1 };

export interface ListRow {
  cells: string[];
  tone?: "error" | "warning";
}

export type ToList =
  /** `section`: `webviewSection` of the rows, for the menus in package.json. */
  | { type: "columns"; columns: { title: string; width: number }[]; section: string; tooltip: string }
  | { type: "rows"; version: number; rows: ListRow[]; empty: string };

/** `version`: of the rows that the positions belong to. */
export type FromList =
  | { type: "ready" }
  | { type: "select"; version: number; rows: number[] }
  | { type: "open"; version: number; row: number }
  | { type: "copy" };
