// "Susi Text" in the panel: original, translation and comments of the current row.
import * as vscode from "vscode";
import { webviewHtml, webviewOptions } from "./html";
import type { Current } from "./current";
import type { FromText, ToText } from "./protocol";
import { loadSusi, messageOf } from "./susi";

export class TextViewProvider implements vscode.WebviewViewProvider {
  static readonly viewId = "susi.text";
  private view: vscode.WebviewView | undefined;
  private ready = false;
  private focusWhenReady = false;

  constructor(
    private readonly extensionUri: vscode.Uri,
    private readonly current: Current,
  ) {
    current.onDidChange((c) => {
      if (c.structure || c.content || c.selection || c.view) {
        this.update();
      }
    });
  }

  async resolveWebviewView(view: vscode.WebviewView): Promise<void> {
    this.view = view;
    this.ready = false;
    view.onDidDispose(() => {
      this.view = undefined;
      this.ready = false;
    });
    view.webview.options = webviewOptions(this.extensionUri);
    const texts = await loadSusi(this.extensionUri);
    view.webview.onDidReceiveMessage(async (m: FromText) => {
      try {
        switch (m.type) {
          case "ready":
            this.ready = true;
            this.post({ type: "texts", texts });
            this.update();
            if (this.focusWhenReady) {
              this.focusWhenReady = false;
              this.post({ type: "focus" });
            }
            break;
          case "edit":
            await this.current.model?.edit(m.edit, m.revision);
            break;
          case "move":
            this.move(m.by);
            break;
        }
      } catch (e) {
        void vscode.window.showErrorMessage(messageOf(e));
        this.update();
      }
    });
    view.webview.html = webviewHtml(view.webview, this.extensionUri, "text", "Susi");
  }

  /** Shows the view and puts the cursor into the translation. */
  async focus(): Promise<void> {
    await vscode.commands.executeCommand(`${TextViewProvider.viewId}.focus`);
    if (this.ready) {
      this.post({ type: "focus" });
    } else {
      this.focusWhenReady = true;
    }
  }

  private move(by: 1 | -1): void {
    const model = this.current.model;
    if (!model) {
      return;
    }
    const index = model.selection.row === undefined ? undefined : model.susi.indexOf(model.selection.row);
    const next = index === undefined ? 0 : index + by;
    if (next < 0 || next >= model.viewInfo.rows) {
      return;
    }
    const [row] = JSON.parse(model.susi.rowRange(next, next)) as string[];
    if (row) {
      model.select({ row, rows: [row] });
    }
  }

  private update(): void {
    if (!this.ready) {
      return;
    }
    const model = this.current.model;
    const detail = model?.detail();
    const index = detail && model?.susi.indexOf(detail.id);
    this.post({
      type: "detail",
      revision: model?.info.revision ?? 0,
      detail,
      statuses: model?.info.statuses ?? [],
      position: model && index !== undefined ? [index + 1, model.viewInfo.rows] : undefined,
    });
  }

  private post(message: ToText): void {
    void this.view?.webview.postMessage(message);
  }
}
