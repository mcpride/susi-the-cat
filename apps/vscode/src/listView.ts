// Lists of the panel as tables like in the GUI: with columns and a horizontal scroll bar, which
// tree views do not have.
import * as vscode from "vscode";
import type { Current } from "./current";
import { webviewHtml, webviewOptions } from "./html";
import type { Model, ModelChange } from "./model";
import type { FromList, ListRow, ToList } from "./protocol";
import { type Comment, type Issue, loadSusi, messageOf, type Texts } from "./susi";

/** An entry that belongs to a row of the project. */
interface Entry {
  key: string;
  lang?: string;
}

abstract class ListView<T extends Entry> implements vscode.WebviewViewProvider {
  private view: vscode.WebviewView | undefined;
  private ready = false;
  private entries: T[] = [];
  private selected: number[] = [];
  private version = 0;

  constructor(
    readonly id: string,
    /** `webviewSection` of the rows for the menus. */
    private readonly section: string,
    private readonly extensionUri: vscode.Uri,
    protected readonly current: Current,
    protected readonly texts: Texts,
    shows: (change: ModelChange) => boolean | undefined,
  ) {
    current.onDidChange((c) => {
      if (shows(c)) {
        this.update();
      }
    });
  }

  protected abstract columns(): { title: string; width: number }[];
  protected abstract list(model: Model): T[];
  protected abstract row(entry: T): ListRow;
  /** Text of an empty list. */
  protected abstract empty(model: Model): string;
  protected abstract description(model: Model): string | undefined;

  async resolveWebviewView(view: vscode.WebviewView): Promise<void> {
    this.view = view;
    this.ready = false;
    view.onDidDispose(() => {
      this.view = undefined;
      this.ready = false;
    });
    view.onDidChangeVisibility(() => this.update());
    view.webview.options = webviewOptions(this.extensionUri);
    await loadSusi(this.extensionUri);
    view.webview.onDidReceiveMessage((m: FromList) => this.onMessage(m).catch((e: unknown) => vscode.window.showErrorMessage(messageOf(e))));
    view.webview.html = webviewHtml(view.webview, this.extensionUri, "Susi", "table", "list");
  }

  private async onMessage(m: FromList): Promise<void> {
    if (m.type === "ready") {
      this.ready = true;
      this.post({ type: "columns", columns: this.columns(), section: this.section, tooltip: this.text("resizeColumn") });
      this.update();
    } else if (m.type === "copy") {
      await this.copy();
    } else if (m.version !== this.version) {
      return; // The list has changed in the meantime.
    } else if (m.type === "select") {
      this.selected = m.rows;
    } else {
      const entry = this.entries[m.row];
      if (entry) {
        await vscode.commands.executeCommand("susi.showRow", entry.key, entry.lang);
      }
    }
  }

  /** The selected entries. */
  get selection(): T[] {
    return this.selected.map((i) => this.entries[i]).filter((e) => e !== undefined);
  }

  /** Puts the selected entries on the clipboard, without a selection all of them. */
  async copy(): Promise<void> {
    const entries = this.selection.length > 0 ? this.selection : this.entries;
    if (entries.length > 0) {
      await vscode.env.clipboard.writeText(entries.map((e) => line(this.row(e).cells)).join("\n"));
    }
  }

  private update(): void {
    if (!this.view || !this.ready || !this.view.visible) {
      return;
    }
    const model = this.current.model;
    const usable = model && model.error === undefined ? model : undefined;
    this.entries = usable ? this.list(usable) : [];
    this.selected = [];
    this.version++;
    this.view.description = usable && this.description(usable);
    this.post({ type: "rows", version: this.version, rows: this.entries.map((e) => this.row(e)), empty: usable ? this.empty(usable) : "" });
  }

  protected text(key: string): string {
    return this.texts[key] ?? key;
  }

  private post(message: ToList): void {
    void this.view?.webview.postMessage(message);
  }
}

/** As the GUI copies an entry: separated by tabs, on one line. */
function line(cells: string[]): string {
  return cells.map((c) => c.replace(/\s*\r?\n\s*/g, " ¶ ").replaceAll("\t", " ")).join("\t");
}

export class ValidationList extends ListView<Issue> {
  constructor(extensionUri: vscode.Uri, current: Current, texts: Texts) {
    super("susi.validation", "issue", extensionUri, current, texts, (c) => c.issues);
  }

  protected columns() {
    return [
      { title: this.text("type"), width: 80 },
      { title: this.text("check"), width: 220 },
      { title: this.text("language"), width: 80 },
      { title: this.text("context"), width: 260 },
      { title: this.text("message"), width: 300 },
    ];
  }

  protected list(model: Model): Issue[] {
    return model.issues;
  }

  protected row(i: Issue): ListRow {
    const tone = i.error ? "error" : "warning";
    return { cells: [this.text(tone), i.check, i.lang, `${i.source}: ${i.context}`, i.message], tone };
  }

  protected empty(model: Model): string {
    return model.issueSummary ?? this.text("noIssues");
  }

  protected description(model: Model): string | undefined {
    return model.issues.length > 0 ? model.issueSummary : undefined;
  }
}

export class CommentsList extends ListView<Comment> {
  constructor(extensionUri: vscode.Uri, current: Current, texts: Texts) {
    super("susi.comments", "comment", extensionUri, current, texts, (c) => c.structure || c.view || c.content);
  }

  protected columns() {
    return [
      { title: this.text("context"), width: 260 },
      { title: this.text("original"), width: 320 },
      { title: this.text("comment"), width: 300 },
    ];
  }

  protected list(model: Model): Comment[] {
    return JSON.parse(model.susi.comments(model.view.lang)) as Comment[];
  }

  protected row(c: Comment): ListRow {
    return { cells: [c.context, c.original, c.comment] };
  }

  protected empty(): string {
    return this.text("noComments");
  }

  protected description(): undefined {
    return undefined;
  }
}
