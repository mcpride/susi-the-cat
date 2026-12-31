// susi-core as WebAssembly: loading and the types of its JSON values (crates/wasm/src/session.rs).
import * as vscode from "vscode";
import { initSync, knownLanguages, setLanguage, SusiMerge, uiTexts, SusiProject } from "../pkg/susi_wasm.js";

export { SusiMerge, SusiProject };

export interface NodeRef {
  source: number;
  path: number[];
}

export interface Info {
  revision: number;
  rows: number;
  languages: { id: string; label: string }[];
  statuses: string[];
  rowStatuses: string[];
}

export interface TreeNode {
  label: string;
  count: number;
  node: NodeRef;
  children: TreeNode[];
}

export interface Sort {
  column: "Context" | "Date";
  descending: boolean;
}

export interface View {
  lang: string;
  text: string;
  caseSensitive: boolean;
  statuses?: number[];
  rowStatuses?: number[];
  node?: NodeRef;
  onlyMarked: boolean;
  onlyLocked: boolean;
  showExcluded: boolean;
  sort?: Sort;
}

export interface ViewInfo {
  revision: number;
  rows: number;
  total: number;
  percent: number;
}

export interface Row {
  id: string;
  context: string;
  status: number;
  rowStatus: number;
  original: string;
  text: string;
  inline: boolean;
  date: string;
  note: string;
  locked: boolean;
  excluded: boolean;
  marked: boolean;
  data: boolean;
}

export interface DataView {
  summary: string;
  url: string | null;
}

export interface Detail {
  id: string;
  context: string;
  source: string;
  originalLang: string;
  lang: string;
  langLabel: string;
  original: string;
  text: string;
  note: string;
  comment: string;
  status: number;
  hasTranslation: boolean;
  editable: boolean;
  locked: boolean;
  maxChars: number;
  data: [DataView, DataView] | null;
}

export type Edit =
  | { kind: "text"; row: string; lang: string; text: string }
  | { kind: "note"; row: string; text: string }
  | { kind: "comment"; row: string; lang: string; text: string }
  | { kind: "status"; rows: string[]; lang: string; status: number }
  | { kind: "copy"; rows: string[]; lang: string; from: string | null }
  | { kind: "clear"; rows: string[]; lang: string }
  | { kind: "toggleLocked"; rows: string[] }
  | { kind: "addLanguage"; lang: string }
  | { kind: "removeLanguage"; lang: string }
  | { kind: "removeSource"; source: number }
  | { kind: "sourceProps"; source: number; values: Record<string, string | number | boolean> };

/** Text, choice (index of an option), checkbox or number; without `id` only information. */
export interface Field {
  id: string | null;
  label: string;
  value: string | number | boolean | null;
  options: string[];
  max: number | null;
  needs: string | null;
}

export interface SourceForm {
  source: number;
  revision: number;
  title: string;
  fields: Field[];
}

export interface LineEdit {
  start: number;
  end: number;
  text: string;
}

export interface Change {
  edit: LineEdit | null;
  message: string | null;
  warning: boolean;
}

export interface Needed {
  path: string;
  folder: boolean;
}

export interface Outcome {
  missing: Needed[];
  edit: LineEdit | null;
  summary: string;
  errors: string[];
  files: string[];
  log: string[];
}

export interface Issue {
  key: string;
  context: string;
  lang: string;
  error: boolean;
  check: string;
  source: string;
  message: string;
  exclusion: Exclusion | null;
}

/** A check that is switched off for a row, see crates/core/src/sds.rs. */
export interface Exclusion {
  scope: "original" | "translation";
  class: string;
  context: string;
  native: string;
}

export interface Exclusions {
  missing: Needed[];
  list: { check: string; exclusion: Exclusion }[];
}

export interface Validation {
  missing: Needed[];
  summary: string;
  issues: Issue[];
}

export interface Statistics {
  summary: string;
  languages: { label: string; percent: number; status: number[]; openWords: number }[];
}

export interface Comment {
  key: string;
  context: string;
  original: string;
  comment: string;
}

/** Side of a merge in the words of git: ours is the checked out branch. */
export type Side = "ours" | "theirs";

export type Choice = { side: Side } | { text: string };

export interface Version {
  text: string;
  status: string | null;
  date: string;
}

export interface Conflict {
  id: string;
  title: string;
  place: string;
  original: string | null;
  /** `null`: does not exist in this version. */
  base: Version | null;
  ours: Version | null;
  theirs: Version | null;
  suggested: Side;
  /** Why it is suggested, empty without a reason. */
  reason: string;
  choice: Choice | null;
  /** Nobody has decided, and there is no reason for the suggestion. */
  open: boolean;
  editable: boolean;
}

export interface MergeView {
  labels: [string, string];
  summary: string;
  notes: string[];
  open: number;
  conflicts: Conflict[];
}

export interface SourceCheck {
  missing: Needed[];
  errors: string[];
}

export type Texts = Record<string, string>;

/** Colors of the translation statuses, contributed in package.json. */
export const STATUS_COLORS = ["susi.notTranslated", "susi.bestGuess", "susi.autoTranslated", "susi.translated", "susi.forReview", "susi.complete"];

let texts: Texts | undefined;

/** Loads the WebAssembly once and returns the labels in the language of VS Code. */
export async function loadSusi(extension: vscode.Uri): Promise<Texts> {
  if (!texts) {
    const module = await vscode.workspace.fs.readFile(vscode.Uri.joinPath(extension, "dist", "susi.wasm"));
    initSync({ module });
    setLanguage(vscode.env.language);
    texts = JSON.parse(uiTexts()) as Texts;
  }
  return texts;
}

/** Ids and names of the languages to choose from. */
export function languages(): [string, string][] {
  return JSON.parse(knownLanguages()) as [string, string][];
}

/** Message of an exception, also of one thrown by the WebAssembly. */
export function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}
