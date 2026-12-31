import * as vscode from "vscode";
import { languages } from "./susi";

/** Lets the user choose a language from the list or type the id of another one. */
export function pickLanguage(title: string, without: readonly string[] = [], first?: string): Promise<string | undefined> {
  const known = languages().filter(([id]) => !without.includes(id));
  const item = ([id, name]: [string, string]) => ({ label: name, description: id });
  const items = known.map(item);
  if (first !== undefined) {
    const at = known.findIndex(([id]) => id === first);
    items.unshift(...(at >= 0 ? items.splice(at, 1) : [item([first, first])]));
  }
  const pick = vscode.window.createQuickPick();
  pick.title = title;
  pick.placeholder = vscode.l10n.t("Name or ID of the language, for example pt-BR");
  pick.matchOnDescription = true;
  pick.items = items;
  pick.onDidChangeValue((value) => {
    const id = value.trim();
    const other = /^[A-Za-z][\w.-]*$/.test(id) && !without.includes(id) && !items.some((i) => i.description === id);
    // At the end: what is typed is usually a name from the list.
    pick.items = other ? [...items, { label: vscode.l10n.t("Other language"), description: id, alwaysShow: true }] : items;
  });
  return new Promise((resolve) => {
    pick.onDidAccept(() => {
      resolve(pick.activeItems[0]?.description);
      pick.hide();
    });
    pick.onDidHide(() => {
      resolve(undefined);
      pick.dispose();
    });
    pick.show();
  });
}
