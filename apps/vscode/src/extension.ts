// Susi the CAT in VS Code: entry point, commands and views.
import * as vscode from "vscode";
import { Current } from "./current";
import type { Model } from "./model";
import { SheetEditorProvider } from "./sheetEditor";
import { type Edit, loadSusi, messageOf, type NodeRef, type Outcome } from "./susi";
import { TextViewProvider } from "./textView";
import { CommentsTree, FilterTree, type Item, SourcesTree, StatisticsTree, ValidationTree } from "./trees";

const l10n = vscode.l10n;

/** Returned to other extensions; used by the tests in test/suite. */
export interface Api {
  current: Current;
}

export async function activate(context: vscode.ExtensionContext): Promise<Api> {
  const output = vscode.window.createOutputChannel("Susi");
  const current = new Current();
  const texts = await loadSusi(context.extensionUri);

  const filter = new FilterTree(current, texts);
  const filterView = vscode.window.createTreeView("susi.filter", { treeDataProvider: filter, manageCheckboxStateManually: true });
  const validationView = vscode.window.createTreeView("susi.validation", { treeDataProvider: new ValidationTree(current, texts) });
  const commentsView = vscode.window.createTreeView("susi.comments", { treeDataProvider: new CommentsTree(current, texts) });
  const textView = new TextViewProvider(context.extensionUri, current);
  const status = vscode.window.createStatusBarItem("susi.position", vscode.StatusBarAlignment.Right, 100);
  status.name = "Susi";

  current.onDidChange((change) => {
    const model = current.model;
    filterView.description = model?.filtered ? texts["filterActive"] : undefined;
    validationView.message = model && model.issues.length === 0 ? (model.issueSummary ?? texts["noIssues"]) : undefined;
    validationView.description = model?.issues.length ? model.issueSummary : undefined;
    if (!model || model.error !== undefined) {
      status.hide();
      return;
    }
    const { lang } = model.view;
    const row = model.selection.row;
    const index = row === undefined ? undefined : model.susi.indexOf(row);
    if (change.structure || change.view || change.content) {
      commentsView.message = (JSON.parse(model.susi.comments(lang)) as unknown[]).length === 0 ? texts["noComments"] : undefined;
    }
    const label = model.info.languages.find((l) => l.id === lang)?.label ?? lang;
    status.text = `${index === undefined ? "–" : index + 1} / ${model.viewInfo.rows}   ${label} ${Math.floor(model.viewInfo.percent)} %`;
    status.show();
  });

  /** Runs a command on the current project and shows its errors. */
  const command = (id: string, run: (model: Model, ...args: never[]) => unknown) =>
    vscode.commands.registerCommand(id, async (...args: never[]) => {
      const model = current.model;
      if (!model) {
        void vscode.window.showInformationMessage(l10n.t("Open a translation project (.slp) first."));
        return;
      }
      try {
        await run(model, ...args);
      } catch (e) {
        void vscode.window.showErrorMessage(messageOf(e));
      }
    });

  const progress = <T>(title: string, run: (cancelled: vscode.CancellationToken) => Promise<T>) =>
    vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title, cancellable: true }, (_, cancelled) => run(cancelled));

  /** Messages of a scan or build: always in the output, which opens only for errors. */
  const report = (result: Outcome | undefined) => {
    if (!result) {
      return;
    }
    for (const line of [...result.log, ...result.errors.map((e) => `${l10n.t("Error")}: ${e}`), result.summary]) {
      output.appendLine(line);
    }
    if (result.errors.length > 0) {
      output.show(true);
      void vscode.window.showWarningMessage(result.summary);
    } else {
      void vscode.window.showInformationMessage(result.summary);
    }
  };
  const trusted = () => {
    if (!vscode.workspace.isTrusted) {
      throw new Error(l10n.t("Scan and build are only available in trusted workspaces."));
    }
  };
  const scan = async (model: Model, sources?: number[]) => {
    trusted();
    report(await progress(l10n.t("Scanning sources"), (c) => model.scan(sources, c)));
  };
  const build = async (model: Model, sources?: number[]) => {
    trusted();
    report(await progress(l10n.t("Building localized files"), (c) => model.build(sources, c)));
  };
  const validate = async (model: Model, missing: boolean) => {
    const result = await progress(l10n.t("Validating"), (c) => model.validate(missing, c));
    if (result) {
      output.appendLine(result.summary);
      await vscode.commands.executeCommand("susi.validation.focus");
    }
  };

  /** Rows of a command: the row of the context menu if it is not selected, else the selection. */
  const editRows = (id: string, edit: (rows: string[], lang: string) => Edit) =>
    command(id, async (model: Model, menu?: { row?: string }) => {
      const { row, rows } = model.selection;
      const target = menu?.row !== undefined && !rows.includes(menu.row) ? [menu.row] : rows.length > 0 ? rows : row ? [row] : [];
      if (target.length === 0) {
        void vscode.window.showInformationMessage(texts["noSelection"] ?? "");
        return;
      }
      await model.edit(edit(target, model.view.lang));
    });

  context.subscriptions.push(
    output,
    status,
    filterView,
    validationView,
    commentsView,
    filterView.onDidChangeCheckboxState((e) => filter.apply(e.items)),
    vscode.window.createTreeView("susi.sources", { treeDataProvider: new SourcesTree(current, texts) }),
    vscode.window.createTreeView("susi.statistics", { treeDataProvider: new StatisticsTree(current, texts) }),
    vscode.window.registerWebviewViewProvider(TextViewProvider.viewId, textView, { webviewOptions: { retainContextWhenHidden: true } }),
    vscode.window.registerCustomEditorProvider(
      SheetEditorProvider.viewType,
      new SheetEditorProvider(
        context,
        output,
        (m) => current.activate(m),
        (m) => current.close(m),
      ),
      { webviewOptions: { retainContextWhenHidden: true } },
    ),
    command("susi.scan", (m) => scan(m)),
    command("susi.build", (m) => build(m)),
    command("susi.scanSource", (m, item: Item) => scan(m, item.source === undefined ? undefined : [item.source])),
    command("susi.buildSource", (m, item: Item) => build(m, item.source === undefined ? undefined : [item.source])),
    command("susi.validate", (m) => validate(m, false)),
    command("susi.validateMissing", (m) => validate(m, true)),
    command("susi.resetFilter", (m) => m.resetFilter()),
    command("susi.openAsText", (m) => vscode.commands.executeCommand("vscode.openWith", m.document.uri, "default")),
    command("susi.showNode", (m, node?: NodeRef) => m.setView({ node })),
    command("susi.showRow", (m, key: string, lang?: string) => {
      if (!m.reveal(key, lang)) {
        void vscode.window.showInformationMessage(l10n.t("The row no longer exists."));
      }
    }),
    command("susi.editText", async (m, menu?: { row?: string }) => {
      if (menu?.row !== undefined && menu.row !== m.selection.row) {
        m.select({ row: menu.row, rows: [menu.row] });
      }
      await textView.focus();
    }),
    editRows("susi.copyOriginal", (rows, lang) => ({ kind: "copy", rows, lang, from: null })),
    editRows("susi.clearTranslation", (rows, lang) => ({ kind: "clear", rows, lang })),
    editRows("susi.toggleLocked", (rows) => ({ kind: "toggleLocked", rows })),
    ...[1, 2, 3, 4, 5].map((s) => editRows(`susi.status${s}`, (rows, lang) => ({ kind: "status", rows, lang, status: s }))),
  );
  return { current };
}
