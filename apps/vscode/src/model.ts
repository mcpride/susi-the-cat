// A project open in the sheet. The document belongs to VS Code; the WebAssembly holds the project
// and says which lines of the document a change replaces.
import * as vscode from "vscode";
import { forAll, withFiles } from "./files";
import { type Change, type Detail, type Edit, type Info, type Issue, type LineEdit, type Outcome, type Validation, type View, type ViewInfo, messageOf, SusiProject } from "./susi";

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
}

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
  info: Info = { revision: 0, rows: 0, languages: [], statuses: [], rowStatuses: [] };
  view: View = { lang: "", ...DEFAULT_FILTER };
  viewInfo: ViewInfo = { revision: 0, rows: 0, total: 0, percent: 0 };
  selection: Selection = { rows: [] };
  issues: Issue[] = [];
  issueSummary: string | undefined;

  constructor(
    readonly document: vscode.TextDocument,
    private readonly output: vscode.OutputChannel,
    lang: string | undefined,
  ) {
    this.view.lang = lang ?? "";
    this.read();
    this.subscriptions.push(
      this.changed,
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
    void this.queue.finally(() => this.project?.free());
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
      this.changed.fire({ structure: true });
      return;
    }
    this.refreshInfo();
    this.changed.fire({ structure: true, content: true, view: true, selection: true });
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
      const change = JSON.parse(this.susi.edit(revision, JSON.stringify(edit))) as Change;
      if (change.message) {
        vscode.window.setStatusBarMessage(change.message, 5000);
        this.output.appendLine(change.message);
        if (change.warning) {
          void vscode.window.showWarningMessage(change.message);
        }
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

  build(sources: number[] | undefined, cancelled: vscode.CancellationToken): Promise<Outcome | undefined> {
    return this.enqueue(async () => {
      this.read();
      const run = await withFiles<Outcome>(this.susi, this.document.uri, () => this.susi.build(JSON.stringify(sources ?? null)), cancelled);
      if (!run) {
        return undefined;
      }
      const failed: [string, string][] = [];
      await forAll(run.result.files, async (path) => {
        try {
          await vscode.workspace.fs.writeFile(this.document.uri.with({ path }), this.susi.builtFile(path) ?? new Uint8Array());
        } catch (e) {
          failed.push([path, messageOf(e)]);
        }
      });
      const report = JSON.parse(this.susi.finishBuild(JSON.stringify(failed))) as Outcome;
      // Linked files that changed are read again by a build.
      if (await this.replaceLines(run.result.edit)) {
        this.changed.fire({ content: true });
      }
      return { ...report, errors: [...run.unreadable, ...report.errors] };
    });
  }

  validate(missing: boolean, cancelled: vscode.CancellationToken): Promise<Validation | undefined> {
    return this.enqueue(async () => {
      const run = await withFiles<Validation>(this.susi, this.document.uri, () => this.susi.validate(missing), cancelled);
      if (run) {
        this.issues = run.result.issues;
        this.issueSummary = run.result.summary;
        this.changed.fire({ issues: true });
      }
      return run?.result;
    });
  }
}

function lineRange(edit: LineEdit): vscode.Range {
  return new vscode.Range(edit.start, 0, edit.end, 0);
}
