// A project open in the sheet. The document belongs to VS Code; the WebAssembly holds the project
// and says which lines of the document a change replaces.
import * as vscode from "vscode";
import { forAll, withFiles } from "./files";
import { hasMarkers, Merging } from "./merge";
import { type Change, type Choice, type Detail, type Edit, type Exclusion, type Exclusions, type Info, type Issue, type LineEdit, type Outcome, type Side, type SourceForm, type Validation, type View, type ViewInfo, messageOf, SusiProject } from "./susi";

export interface Selection {
  /** Current row, shown in the text view. */
  row?: string;
  /** All selected rows. */
  rows: string[];
}

/** What changed; the views refresh what they show of it. */
export interface ModelChange {
  /** The project was read again or scanned: other rows, new row ids. */
  structure?: boolean;
  /** Texts or statuses changed. */
  content?: boolean;
  /** Other rows are shown or in another order. */
  view?: boolean;
  selection?: boolean;
  issues?: boolean;
  /** The merge conflicts of the project or the decisions on them. */
  merge?: boolean;
}

/** For operations that only read the small `.sds` file. */
const NEVER = new vscode.CancellationTokenSource().token;
const DEFAULT_FILTER = { text: "", caseSensitive: false, onlyMarked: false, onlyLocked: false, showExcluded: false };

export class Model implements vscode.Disposable {
  private readonly changed = new vscode.EventEmitter<ModelChange>();
  readonly onDidChange = this.changed.event;
  private readonly subscriptions: vscode.Disposable[] = [];
  /** Changes run one after the other, so that the lines of an edit fit the document. */
  private queue: Promise<unknown> = Promise.resolve();
  private project: SusiProject | undefined;
  private applying = false;
  /** Changed since the date of the project was last set. */
  private undated = false;
  /** Being saved with a new date. */
  private dating = false;
  private disposed = false;

  /** Why the document cannot be read as a project. */
  error: string | undefined;
  /** The merge conflicts, if they are the reason for `error`. */
  merging: Merging | undefined;
  /** Text of the document whose merge conflicts are shown or being read. */
  private mergingText: string | undefined;
  info: Info = { revision: 0, rows: 0, languages: [], statuses: [], rowStatuses: [] };
  view: View = { lang: "", ...DEFAULT_FILTER };
  viewInfo: ViewInfo = { revision: 0, rows: 0, total: 0, percent: 0 };
  selection: Selection = { rows: [] };
  issues: Issue[] = [];
  issueSummary: string | undefined;
  /** Whether the last validation also reported missing translations. */
  private validatedMissing = false;
  private readonly sourceForm = new vscode.EventEmitter<SourceForm>();
  /** The sheet shows the dialog with the properties of a source. */
  readonly onShowSourceForm = this.sourceForm.event;

  constructor(
    readonly document: vscode.TextDocument,
    private readonly output: vscode.OutputChannel,
    lang: string | undefined,
  ) {
    this.view.lang = lang ?? "";
    this.read();
    this.subscriptions.push(
      this.changed,
      this.sourceForm,
      vscode.workspace.onDidChangeTextDocument((e) => {
        if (e.document !== document || e.contentChanges.length === 0) {
          return;
        }
        this.undated = true;
        if (!this.applying) {
          void this.enqueue(async () => this.read());
        }
      }),
      vscode.workspace.onWillSaveTextDocument((e) => {
        // Not when VS Code saves by itself (always on in the browser): the date is an undo step of its
        // own, so undo would only take back the date, and the next auto save would set it again.
        if (e.document === document && this.undated && e.reason === vscode.TextDocumentSaveReason.Manual) {
          this.dating = true;
          e.waitUntil(this.enqueue(async () => this.saveEdits()));
        }
      }),
      vscode.workspace.onDidSaveTextDocument((d) => {
        if (d === document && this.dating) {
          this.dating = false;
          this.undated = false;
        }
      }),
    );
  }

  dispose(): void {
    this.disposed = true;
    vscode.Disposable.from(...this.subscriptions).dispose();
    void this.queue.finally(() => {
      this.project?.free();
      this.merging?.dispose();
    });
  }

  /** The project; throws the reason if the document cannot be read. */
  get susi(): SusiProject {
    if (!this.project || this.error !== undefined) {
      throw new Error(this.error ?? "no project");
    }
    return this.project;
  }

  private enqueue<T>(work: () => Promise<T>): Promise<T> {
    const result = this.queue.then(work);
    this.queue = result.catch(() => undefined);
    return result;
  }

  /** Takes over the text of the document if it is not the text of the project. */
  private read(): void {
    if (this.disposed) {
      return;
    }
    const text = this.document.getText();
    try {
      if (!this.project) {
        this.project = new SusiProject(this.document.uri.path, text);
      } else {
        const keys = this.selectionKeys();
        if (!this.project.sync(text) && this.error === undefined) {
          return;
        }
        this.error = undefined;
        this.restoreSelection(keys);
      }
      this.error = undefined;
    } catch (e) {
      this.error = messageOf(e);
      if (hasMarkers(text)) {
        void this.readConflicts(text);
      } else {
        this.endMerging();
      }
      this.changed.fire({ structure: true });
      return;
    }
    this.endMerging();
    this.refreshInfo();
    this.changed.fire({ structure: true, content: true, view: true, selection: true });
  }

  /** The versions in conflict are still being read: neither `error` nor `merging` is right yet. */
  readingConflicts = false;

  private endMerging(): void {
    const { merging } = this;
    // It may still be comparing the sources.
    void this.queue.finally(() => merging?.dispose());
    this.merging = undefined;
    this.readingConflicts = false;
    this.mergingText = undefined;
  }

  /** Reads the versions of a project with merge conflicts. */
  private async readConflicts(text: string): Promise<void> {
    if (text === this.mergingText) {
      return;
    }
    this.endMerging();
    this.mergingText = text;
    this.readingConflicts = true;
    const current = () => !this.disposed && this.mergingText === text;
    let merging: Merging;
    try {
      merging = await Merging.open(this.document.uri, text);
    } catch (e) {
      // For example an incomplete conflict: `error` is shown.
      this.output.appendLine(messageOf(e));
      if (current()) {
        this.readingConflicts = false;
        this.changed.fire({ merge: true });
      }
      return;
    }
    if (!current()) {
      merging.dispose();
      return;
    }
    this.merging = merging;
    this.readingConflicts = false;
    this.changed.fire({ merge: true });
    if (vscode.workspace.isTrusted) {
      await this.enqueue(async () => {
        if (current()) {
          await merging.checkSources(NEVER);
          this.changed.fire({ merge: true });
        }
      }).catch((e: unknown) => this.output.appendLine(messageOf(e)));
    }
  }

  /** Decides on a conflict (`null`: takes the decision back). */
  chooseVersion(id: string, choice: Choice | null): Promise<void> {
    return this.decide((m) => m.choose(id, choice));
  }

  /** Takes one side for all conflicts (`null`: the suggestions). */
  chooseAllVersions(side: Side | null): Promise<void> {
    return this.decide((m) => m.chooseAll(side));
  }

  private decide(change: (merging: Merging) => void): Promise<void> {
    return this.enqueue(async () => {
      if (this.merging) {
        try {
          change(this.merging);
        } finally {
          this.changed.fire({ merge: true });
        }
      }
    });
  }

  /** Replaces the document by the merged project, in one undo step. Returns whether it did. */
  applyMerge(): Promise<boolean> {
    return this.enqueue(async () => {
      this.read();
      const { merging } = this;
      if (!merging || merging.view.open > 0 || merging.text !== this.document.getText()) {
        return false;
      }
      return this.replaceLines(JSON.parse(merging.result()) as LineEdit | null);
    });
  }

  private selectionKeys(): { row?: string; rows: string[] } {
    const key = (row: string) => this.project?.keyOf(row);
    const { row, rows } = this.selection;
    // Many selected rows are not worth finding again.
    return { row: row && key(row), rows: rows.length > 500 ? [] : rows.map(key).filter((k) => k !== undefined) };
  }

  private restoreSelection(keys: { row?: string; rows: string[] }): void {
    const find = (key: string) => this.project?.findKey(key);
    const row = keys.row && find(keys.row);
    const rows = keys.rows.length === 1 ? [] : keys.rows.map(find).filter((r) => r !== undefined);
    this.selection = { row: row || undefined, rows: rows.length > 0 ? rows : row ? [row] : [] };
  }

  private refreshInfo(): void {
    this.info = JSON.parse(this.susi.info()) as Info;
    if (!this.info.languages.some((l) => l.id === this.view.lang)) {
      // Not the original language, if there is another one.
      const row = JSON.parse(this.susi.rowRange(0, 0)) as string[];
      const original = row[0] && (JSON.parse(this.susi.detail(row[0], "")) as Detail).originalLang;
      this.view.lang = (this.info.languages.find((l) => l.id !== original) ?? this.info.languages[0])?.id ?? "";
    }
    this.refreshView();
  }

  private refreshView(): void {
    this.viewInfo = JSON.parse(this.susi.setView(JSON.stringify(this.view))) as ViewInfo;
  }

  setView(view: Partial<View>): void {
    this.view = { ...this.view, ...view };
    if (this.error === undefined) {
      this.refreshView();
      this.changed.fire({ view: true, selection: view.lang !== undefined });
    }
  }

  resetFilter(): void {
    this.setView({ ...DEFAULT_FILTER, statuses: undefined, rowStatuses: undefined, node: undefined });
  }

  /** Whether anything but the source tree and the language restricts the rows. */
  get filtered(): boolean {
    const v = this.view;
    return v.text !== "" || v.statuses !== undefined || v.rowStatuses !== undefined || v.onlyMarked || v.onlyLocked;
  }

  select(selection: Selection): void {
    this.selection = selection;
    this.changed.fire({ selection: true });
  }

  detail(): Detail | undefined {
    const { row } = this.selection;
    if (!row || !this.view.lang || this.error !== undefined) {
      return undefined;
    }
    try {
      return JSON.parse(this.susi.detail(row, this.view.lang)) as Detail;
    } catch {
      return undefined;
    }
  }

  /** Selects the row with a lasting key, and shows all rows if the filter hides it. */
  reveal(key: string, lang?: string): boolean {
    const row = this.susi.findKey(key);
    if (!row) {
      return false;
    }
    const view = lang !== undefined && this.info.languages.some((l) => l.id === lang) ? { lang } : {};
    this.setView(view);
    if (this.susi.indexOf(row) === undefined) {
      this.resetFilter();
    }
    this.select({ row, rows: [row] });
    return true;
  }

  /** Changes the project and the document in one undo step. `revision`: of the row ids. */
  edit(edit: Edit, revision = this.info.revision): Promise<void> {
    return this.enqueue(async () => {
      // The document may have changed without its event being handled yet.
      this.read();
      // Languages and sources: other row ids, as if the project was read again.
      const keys = "row" in edit || "rows" in edit ? undefined : this.selectionKeys();
      const change = JSON.parse(this.susi.edit(revision, JSON.stringify(edit))) as Change;
      if (change.message) {
        vscode.window.setStatusBarMessage(change.message, 5000);
        this.output.appendLine(change.message);
        if (change.warning) {
          void vscode.window.showWarningMessage(change.message);
        }
      }
      if (keys) {
        if (edit.kind === "removeSource") {
          // The results and the source tree address sources by their position.
          this.view.node = undefined;
          this.issues = [];
          this.issueSummary = undefined;
        }
        this.restoreSelection(keys);
        this.refreshInfo();
        await this.replaceLines(change.edit);
        this.changed.fire({ structure: true, content: true, view: true, selection: true, issues: true });
        return;
      }
      if (!(await this.replaceLines(change.edit))) {
        return;
      }
      if (edit.kind === "text" && this.issues.length > 0) {
        // As in the GUI: an edited cell is no longer reported until the next validation.
        const key = this.susi.keyOf(edit.row);
        this.issues = this.issues.filter((i) => i.key !== key || i.lang !== edit.lang);
        this.changed.fire({ issues: true });
      }
      this.viewInfo = JSON.parse(this.susi.viewInfo()) as ViewInfo;
      // The rows shown stay until the filter changes, so that an edited row does not disappear.
      this.changed.fire({ content: true });
    });
  }

  /** Undoes the last change of the active editor, after all edits made before. */
  undo(redo: boolean): Promise<void> {
    return this.enqueue(async () => {
      await vscode.commands.executeCommand(redo ? "redo" : "undo");
    });
  }

  /** Returns whether the document changed. */
  private async replaceLines(edit: LineEdit | null): Promise<boolean> {
    if (!edit) {
      return false;
    }
    const change = new vscode.WorkspaceEdit();
    change.replace(this.document.uri, lineRange(edit), edit.text);
    this.applying = true;
    let done = false;
    try {
      done = await vscode.workspace.applyEdit(change);
    } finally {
      this.applying = false;
      // Usually equal. If not, the document is right: the edit was refused or came too late.
      this.read();
    }
    if (!done) {
      throw new Error(vscode.l10n.t("The project cannot be changed (read-only?)."));
    }
    return true;
  }

  private saveEdits(): vscode.TextEdit[] {
    if (this.error !== undefined || this.document.getText() === "") {
      return [];
    }
    const { edit } = JSON.parse(this.susi.touch()) as Change;
    return edit ? [vscode.TextEdit.replace(lineRange(edit), edit.text)] : [];
  }

  /** Scans the sources (all without `sources`). `undefined`: cancelled. */
  scan(sources: number[] | undefined, cancelled: vscode.CancellationToken): Promise<Outcome | undefined> {
    return this.enqueue(async () => {
      this.read();
      const keys = this.selectionKeys();
      const run = await withFiles<Outcome>(this.susi, this.document.uri, () => this.susi.scan(JSON.stringify(sources ?? null)), cancelled);
      if (!run) {
        return undefined;
      }
      this.restoreSelection(keys);
      this.refreshInfo();
      await this.replaceLines(run.result.edit);
      this.changed.fire({ structure: true, content: true, view: true, selection: true });
      return { ...run.result, errors: [...run.unreadable, ...run.result.errors] };
    });
  }

  /** Adds files as sources and scans them. `undefined`: cancelled. */
  addSources(files: readonly vscode.Uri[], original: string, cancelled: vscode.CancellationToken): Promise<Outcome | undefined> {
    return this.enqueue(async () => {
      this.read();
      const keys = this.selectionKeys();
      const paths = JSON.stringify(files.map((f) => f.path));
      // Files that cannot be read are among the errors.
      const run = await withFiles<Outcome>(this.susi, this.document.uri, () => this.susi.addSources(paths, original), cancelled);
      if (!run) {
        return undefined;
      }
      this.restoreSelection(keys);
      this.refreshInfo();
      await this.replaceLines(run.result.edit);
      this.changed.fire({ structure: true, content: true, view: true, selection: true });
      return run.result;
    });
  }

  showSourceForm(source: number): void {
    this.sourceForm.fire(JSON.parse(this.susi.sourceForm(source)) as SourceForm);
  }

  build(sources: number[] | undefined, cancelled: vscode.CancellationToken): Promise<Outcome | undefined> {
    return this.enqueue(async () => {
      this.read();
      const run = await withFiles<Outcome>(this.susi, this.document.uri, () => this.susi.build(JSON.stringify(sources ?? null)), cancelled);
      if (!run) {
        return undefined;
      }
      const failed = await this.writeFiles(run.result.files);
      const report = JSON.parse(this.susi.finishBuild(JSON.stringify(failed))) as Outcome;
      // Linked files that changed are read again by a build.
      if (await this.replaceLines(run.result.edit)) {
        this.changed.fire({ content: true });
      }
      return { ...report, errors: [...run.unreadable, ...report.errors] };
    });
  }

  /** Writes files of the last operation; returns the ones that failed, with the reason. */
  private async writeFiles(paths: string[]): Promise<[string, string][]> {
    const failed: [string, string][] = [];
    await forAll(paths, async (path) => {
      try {
        await vscode.workspace.fs.writeFile(this.document.uri.with({ path }), this.susi.builtFile(path) ?? new Uint8Array());
      } catch (e) {
        failed.push([path, messageOf(e)]);
      }
    });
    return failed;
  }

  /** Validations that are switched off for a row (`.sds` file next to the project). */
  exclusions(): Promise<Exclusions["list"]> {
    return this.enqueue(async () => {
      const run = await withFiles<Exclusions>(this.susi, this.document.uri, () => this.susi.exclusions(), NEVER);
      return run?.result.list ?? [];
    });
  }

  /** Switches validations of a row off (`add`) or on again (`remove`) and renews the results. */
  async changeExclusions(add: Exclusion[], remove: Exclusion[]): Promise<void> {
    await this.enqueue(async () => {
      const operation = () => this.susi.changeExclusions(JSON.stringify(add), JSON.stringify(remove));
      const run = await withFiles<Outcome>(this.susi, this.document.uri, operation, NEVER);
      if (run && run.unreadable.length > 0) {
        // Not to be replaced by a file with only the new exclusions.
        throw new Error(run.unreadable.join("\n"));
      }
      const [failed] = await this.writeFiles(run?.result.files ?? []);
      if (failed) {
        throw new Error(failed.join(": "));
      }
    });
    if (this.issueSummary !== undefined) {
      await this.validate(this.validatedMissing, NEVER);
    }
  }

  validate(missing: boolean, cancelled: vscode.CancellationToken): Promise<Validation | undefined> {
    return this.enqueue(async () => {
      const run = await withFiles<Validation>(this.susi, this.document.uri, () => this.susi.validate(missing), cancelled);
      if (run) {
        this.issues = run.result.issues;
        this.issueSummary = run.result.summary;
        this.validatedMissing = missing;
        this.changed.fire({ issues: true });
      }
      return run?.result;
    });
  }
}

function lineRange(edit: LineEdit): vscode.Range {
  return new vscode.Range(edit.start, 0, edit.end, 0);
}
