// Susi the CAT in VS Code: entry point, commands and views.
import * as vscode from "vscode";
import { Current } from "./current";
import { CommentsList, ValidationList } from "./listView";
import type { Model } from "./model";
import { pickLanguage } from "./pickLanguage";
import { SheetEditorProvider } from "./sheetEditor";
import { type Edit, loadSusi, messageOf, type NodeRef, type Outcome, type SourceForm } from "./susi";
import { TextViewProvider } from "./textView";
import { FilterTree, type Item, LanguagesTree, SourcesTree, StatisticsTree } from "./trees";

const l10n = vscode.l10n;

/** Extensions of the files that Susi can scan (`SourceKind::from_path`). */
const SOURCE_FILES = ["json", "resx", "resw", "po", "pot", "tsv", "properties", "xml", "arb", "ts", "md", "markdown", "adoc", "asciidoc"];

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
  const validation = new ValidationList(context.extensionUri, current, texts);
  const comments = new CommentsList(context.extensionUri, current, texts);
  const languagesTree = new LanguagesTree(current, texts);
  const languagesView = vscode.window.createTreeView("susi.languages", { treeDataProvider: languagesTree });
  const textView = new TextViewProvider(context.extensionUri, current);
  const status = vscode.window.createStatusBarItem("susi.position", vscode.StatusBarAlignment.Right, 100);
  status.name = "Susi";

  current.onDidChange(() => {
    const model = current.model;
    filterView.description = model?.filtered ? texts["filterActive"] : undefined;
    if (!model || model.error !== undefined) {
      status.hide();
      return;
    }
    const { lang } = model.view;
    const row = model.selection.row;
    const index = row === undefined ? undefined : model.susi.indexOf(row);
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

  /** A text of `susi-core` with its placeholder filled in. */
  const filled = (key: string, name: string, value: string) => (texts[key] ?? key).replace(`{${name}}`, () => value);
  /** Asks before something is removed. */
  const confirmed = async (question: string) => {
    const remove = texts["remove"] ?? "Remove";
    return (await vscode.window.showWarningMessage(question, { modal: true }, remove)) === remove;
  };
  const addSource = async (model: Model) => {
    trusted();
    const { uri } = model.document;
    const title = texts["addSource"] ?? "";
    const files = await vscode.window.showOpenDialog({
      canSelectMany: true,
      defaultUri: vscode.Uri.joinPath(uri, ".."),
      filters: { [l10n.t("Supported sources")]: SOURCE_FILES, [l10n.t("All files")]: ["*"] },
      openLabel: title,
      title,
    });
    if (!files || files.length === 0) {
      return;
    }
    if (files.some((f) => f.scheme !== uri.scheme || f.authority !== uri.authority)) {
      throw new Error(l10n.t("Sources must be on the same file system as the project."));
    }
    const form = model.info.rows > 0 ? (JSON.parse(model.susi.sourceForm(0)) as SourceForm) : undefined;
    const original = String(form?.fields.find((f) => f.id === "original")?.value ?? "en");
    const lang = await pickLanguage((texts["originalLanguage"] ?? "").replace(/:$/, ""), [], original);
    if (lang) {
      report(await progress(title, (c) => model.addSources(files, lang, c)));
    }
  };
  const addLanguage = async (model: Model) => {
    const lang = await pickLanguage(
      l10n.t("Add language"),
      model.info.languages.map((l) => l.id),
    );
    if (lang) {
      await model.edit({ kind: "addLanguage", lang });
      model.setView({ lang });
      const added = languagesTree.getChildren().find((i) => i.lang === lang);
      if (added && languagesView.visible) {
        await languagesView.reveal(added);
      }
    }
  };
  /** The list of the validations that are switched off; the chosen ones run again. */
  const excluded = async (model: Model, scope: "original" | "translation", title: string | undefined) => {
    const list = (await model.exclusions()).filter((e) => e.exclusion.scope === scope);
    if (list.length === 0) {
      void vscode.window.showInformationMessage(texts["noExcluded"] ?? "");
      return;
    }
    const items = list.map(({ check, exclusion }) => ({ label: check, description: exclusion.context, detail: exclusion.native, exclusion }));
    const chosen = await vscode.window.showQuickPick(items, {
      canPickMany: true,
      title,
      placeHolder: l10n.t("Choose the validations to switch on again"),
      matchOnDescription: true,
      matchOnDetail: true,
    });
    if (chosen && chosen.length > 0) {
      await model.changeExclusions(
        [],
        chosen.map((c) => c.exclusion),
      );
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
    filterView.onDidChangeCheckboxState((e) => filter.apply(e.items)),
    vscode.window.createTreeView("susi.sources", { treeDataProvider: new SourcesTree(current, texts) }),
    languagesView,
    vscode.window.createTreeView("susi.statistics", { treeDataProvider: new StatisticsTree(current, texts) }),
    vscode.window.registerWebviewViewProvider(TextViewProvider.viewId, textView, { webviewOptions: { retainContextWhenHidden: true } }),
    ...[validation, comments].map((list) =>
      vscode.window.registerWebviewViewProvider(list.id, list, { webviewOptions: { retainContextWhenHidden: true } }),
    ),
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
    command("susi.copyIssues", () => validation.copy()),
    command("susi.copyComments", () => comments.copy()),
    command("susi.excludeIssues", async (m) => {
      const exclusions = validation.selection.map((i) => i.exclusion).filter((e) => e !== null);
      if (exclusions.length > 0) {
        await m.changeExclusions(exclusions, []);
      }
    }),
    command("susi.excludedOriginal", (m) => excluded(m, "original", texts["excludedOriginal"])),
    command("susi.excludedTranslation", (m) => excluded(m, "translation", texts["excludedTranslation"])),
    command("susi.addSource", addSource),
    command("susi.sourceProperties", (m, item: Item) => m.showSourceForm(item.source ?? 0)),
    command("susi.removeSource", async (m, item: Item) => {
      const { revision } = m.info;
      if (item.source !== undefined && (await confirmed(filled("removeSource", "name", String(item.label))))) {
        await m.edit({ kind: "removeSource", source: item.source }, revision);
      }
    }),
    command("susi.addLanguage", addLanguage),
    command("susi.removeLanguage", async (m, item: Item) => {
      if (item.lang !== undefined && (await confirmed(filled("removeLanguage", "lang", String(item.label))))) {
        await m.edit({ kind: "removeLanguage", lang: item.lang });
      }
    }),
    command("susi.showLanguage", (m, lang: string) => m.setView({ lang })),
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
    // git opens a file in conflict as text, whatever the editor of its type is.
    vscode.commands.registerCommand("susi.resolveConflicts", async (uri?: vscode.Uri) => {
      const file = uri ?? vscode.window.activeTextEditor?.document.uri ?? current.model?.document.uri;
      if (!file?.path.toLowerCase().endsWith(".slp")) {
        void vscode.window.showInformationMessage(l10n.t("Open a translation project (.slp) first."));
        return;
      }
      await vscode.commands.executeCommand("vscode.openWith", file, SheetEditorProvider.viewType);
    }),
    editRows("susi.copyOriginal", (rows, lang) => ({ kind: "copy", rows, lang, from: null })),
    editRows("susi.clearTranslation", (rows, lang) => ({ kind: "clear", rows, lang })),
    editRows("susi.toggleLocked", (rows) => ({ kind: "toggleLocked", rows })),
    ...[1, 2, 3, 4, 5].map((s) => editRows(`susi.status${s}`, (rows, lang) => ({ kind: "status", rows, lang, status: s }))),
  );
  return { current };
}
