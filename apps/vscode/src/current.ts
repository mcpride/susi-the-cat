// The project whose sheet was active last: the views in the side bar and the panel show it.
import * as vscode from "vscode";
import type { Model, ModelChange } from "./model";

const EVERYTHING: ModelChange = { structure: true, content: true, view: true, selection: true, issues: true };

export class Current {
  private readonly changed = new vscode.EventEmitter<ModelChange>();
  readonly onDidChange = this.changed.event;
  /** All open projects, the active one last. */
  private readonly models: Model[] = [];
  private listener: vscode.Disposable | undefined;

  get model(): Model | undefined {
    return this.models.at(-1);
  }

  activate(model: Model): void {
    if (this.model !== model) {
      this.remove(model);
      this.models.push(model);
      this.show();
    }
  }

  close(model: Model): void {
    const active = this.model === model;
    this.remove(model);
    if (active) {
      this.show();
    }
  }

  private remove(model: Model): void {
    const i = this.models.indexOf(model);
    if (i >= 0) {
      this.models.splice(i, 1);
    }
  }

  private show(): void {
    this.listener?.dispose();
    this.listener = this.model?.onDidChange((c) => this.changed.fire(c));
    void vscode.commands.executeCommand("setContext", "susi.active", this.model !== undefined);
    this.changed.fire(EVERYTHING);
  }
}
