// The translation sheet: custom editor of .slp files.
import * as vscode from "vscode";
import { webviewHtml, webviewOptions } from "./html";
import { offerStaging } from "./merge";
import { Model, type ModelChange } from "./model";
import type { FromSheet, ToSheet } from "./protocol";
import { loadSusi, messageOf, type Row, STATUS_COLORS } from "./susi";

const LANG_KEY = "susi.lang:";

export class SheetEditorProvider implements vscode.CustomTextEditorProvider {
  static readonly viewType = "susi.sheet";

  constructor(
    private readonly context: vscode.ExtensionContext,
    private readonly output: vscode.OutputChannel,
    private readonly onActive: (model: Model) => void,
    private readonly onClosed: (model: Model) => void,
  ) {}

  async resolveCustomTextEditor(document: vscode.TextDocument, panel: vscode.WebviewPanel): Promise<void> {
    const { extensionUri, workspaceState } = this.context;
    const webview = panel.webview;
    webview.options = webviewOptions(extensionUri);
    const texts = await loadSusi(extensionUri);
    const langKey = LANG_KEY + document.uri.toString();
    const model = new Model(document, this.output, workspaceState.get(langKey));
    // Before, the page has no texts for its labels. It gets everything when it is ready.
    let ready = false;
    const post = (message: ToSheet) => void (ready && webview.postMessage(message));

    const postSelection = () => {
      const { row, rows } = model.selection;
      const index = row && model.error === undefined ? model.susi.indexOf(row) : undefined;
      post({ type: "selection", row, rows, index });
    };
    const postState = (keepScroll: boolean) => {
      if (model.readingConflicts) {
        return;
      }
      if (model.merging) {
        post({ type: "merge", view: model.merging.view });
        return;
      }
      if (model.error !== undefined) {
        post({ type: "error", message: model.error });
        return;
      }
      const { info, viewInfo, view } = model;
      const { lang, text, caseSensitive, sort } = view;
      post({ type: "state", state: { info, viewInfo, view: { lang, text, caseSensitive, sort, filtered: model.filtered } }, keepScroll });
    };
    const onChange = (change: ModelChange) => {
      if (change.structure || change.content || change.view || change.merge) {
        postState(!change.view);
      }
      if (change.structure || change.view || change.selection) {
        postSelection();
      }
    };
    const onMessage = async (m: FromSheet) => {
      switch (m.type) {
        case "ready":
          ready = true;
          post({ type: "texts", texts, colors: STATUS_COLORS.map((c) => `--vscode-${c.replace(".", "-")}`) });
          postState(false);
          postSelection();
          break;
        case "view": {
          const { sort, ...view } = m.view;
          model.setView(sort === undefined ? view : { ...view, sort: sort ?? undefined });
          if (view.lang) {
            await workspaceState.update(langKey, view.lang);
          }
          break;
        }
        case "rows": {
          const rows = JSON.parse(model.susi.rows(m.offset, m.count)) as Row[];
          post({ type: "rows", request: m.request, offset: m.offset, rows });
          break;
        }
        case "select": {
          const range = JSON.parse(model.susi.rowRange(m.from, m.to)) as string[];
          const row = m.to >= m.from ? range.at(-1) : range[0];
          model.select({ row, rows: m.add ? [...new Set([...model.selection.rows, ...range])] : range });
          break;
        }
        case "toggle": {
          const [row] = JSON.parse(model.susi.rowRange(m.index, m.index)) as string[];
          const rows = model.selection.rows.filter((r) => r !== row);
          const added = row !== undefined && rows.length === model.selection.rows.length;
          model.select(added ? { row, rows: [...rows, row] } : { row: rows.at(-1), rows });
          break;
        }
        case "edit":
          await model.edit(m.edit, m.revision);
          break;
        case "openText":
          await vscode.commands.executeCommand("susi.editText");
          break;
        case "clear":
          await vscode.commands.executeCommand("susi.clearTranslation");
          break;
        case "undo":
          await model.undo(m.redo);
          break;
        case "resetFilter":
          model.resetFilter();
          break;
        case "mergeChoose":
          await model.chooseVersion(m.id, m.choice);
          break;
        case "mergeAll":
          await model.chooseAllVersions(m.side);
          break;
        case "mergeApply":
          if (await model.applyMerge()) {
            await offerStaging(document);
          }
          break;
        case "openAsText":
          await vscode.commands.executeCommand("vscode.openWith", document.uri, "default");
          break;
      }
    };

    const subscriptions = [
      model.onDidChange(onChange),
      model.onShowSourceForm((form) => {
        panel.reveal();
        post({ type: "sourceForm", form });
      }),
      webview.onDidReceiveMessage((m: FromSheet) => onMessage(m).catch((e: unknown) => vscode.window.showErrorMessage(messageOf(e)))),
      panel.onDidChangeViewState(() => {
        if (panel.active) {
          this.onActive(model);
        }
      }),
    ];
    panel.onDidDispose(() => {
      vscode.Disposable.from(...subscriptions).dispose();
      this.onClosed(model);
      model.dispose();
    });
    webview.html = webviewHtml(webview, extensionUri, "Susi", "table", "sheet");
    this.onActive(model);
  }
}
