// Native tree views: sources and filter in the side bar, results in the panel.
import * as vscode from "vscode";
import type { Current } from "./current";
import type { ModelChange } from "./model";
import { type Comment, type NodeRef, STATUS_COLORS, type Statistics, type Texts, type TreeNode, type View } from "./susi";

/** A tree that is built anew when something changes that it shows. */
abstract class Tree implements vscode.TreeDataProvider<Item> {
  private readonly changed = new vscode.EventEmitter<void>();
  readonly onDidChangeTreeData = this.changed.event;

  constructor(
    protected readonly current: Current,
    protected readonly texts: Texts,
    shows: (change: ModelChange) => boolean | undefined,
  ) {
    current.onDidChange((c) => {
      if (shows(c)) {
        this.changed.fire();
      }
    });
  }

  getTreeItem(item: Item): vscode.TreeItem {
    return item;
  }

  getChildren(item?: Item): Item[] {
    if (item) {
      return item.children;
    }
    return this.current.model && this.current.model.error === undefined ? this.roots() : [];
  }

  protected abstract roots(): Item[];

  protected text(key: string): string {
    return this.texts[key] ?? key;
  }
}

export class Item extends vscode.TreeItem {
  children: Item[] = [];
  /** Source index of a source in the tree. */
  source?: number;
  /** Filter setting of a checkbox. */
  filter?: { list: "statuses" | "rowStatuses"; value: number } | { flag: "onlyMarked" | "onlyLocked" | "showExcluded" };

  nest(children: Item[], state = vscode.TreeItemCollapsibleState.Expanded): this {
    this.children = children;
    this.collapsibleState = children.length > 0 ? state : vscode.TreeItemCollapsibleState.None;
    return this;
  }
}

export class SourcesTree extends Tree {
  constructor(current: Current, texts: Texts) {
    super(current, texts, (c) => c.structure);
  }

  protected roots(): Item[] {
    const model = this.current.model;
    if (!model) {
      return [];
    }
    const all = new Item(this.text("all"));
    all.id = "all";
    all.description = String(model.info.rows);
    all.iconPath = vscode.ThemeIcon.Folder;
    all.command = { command: "susi.showNode", title: "", arguments: [undefined] };
    return [all, ...(JSON.parse(model.susi.tree()) as TreeNode[]).map((n) => node(n))];
  }
}

function node(n: TreeNode): Item {
  const item = new Item(n.label);
  item.id = `${n.node.source}:${n.node.path.join(".")}`;
  item.description = String(n.count);
  item.tooltip = n.label;
  item.command = { command: "susi.showNode", title: "", arguments: [n.node satisfies NodeRef] };
  if (n.node.path.length === 0) {
    item.iconPath = vscode.ThemeIcon.File;
    item.contextValue = "source";
    item.source = n.node.source;
  }
  return item.nest(n.children.map(node), vscode.TreeItemCollapsibleState.Collapsed);
}

export class FilterTree extends Tree {
  constructor(current: Current, texts: Texts) {
    super(current, texts, (c) => c.structure || c.view);
  }

  protected roots(): Item[] {
    const model = this.current.model;
    if (!model) {
      return [];
    }
    const { info, view } = model;
    const list = (key: "statuses" | "rowStatuses", labels: string[]) =>
      labels.map((label, value) => {
        const item = checkbox(label, view[key]?.includes(value) ?? true);
        item.filter = { list: key, value };
        const color = key === "statuses" ? STATUS_COLORS[value] : undefined;
        item.iconPath = color ? new vscode.ThemeIcon("circle-filled", new vscode.ThemeColor(color)) : undefined;
        return item;
      });
    const flags = (["onlyMarked", "onlyLocked", "showExcluded"] as const).map((flag) => {
      const item = checkbox(this.text(flag), view[flag]);
      item.filter = { flag };
      return item;
    });
    return [
      new Item(this.text("translationStatus")).nest(list("statuses", info.statuses)),
      new Item(this.text("rowStatus")).nest(list("rowStatuses", info.rowStatuses)),
      new Item(this.text("more")).nest(flags),
    ];
  }

  /** Takes over changed checkboxes. */
  apply(items: ReadonlyArray<[Item, vscode.TreeItemCheckboxState]>): void {
    const model = this.current.model;
    if (!model) {
      return;
    }
    const view: Partial<View> = {};
    for (const [{ filter }, state] of items) {
      const on = state === vscode.TreeItemCheckboxState.Checked;
      if (!filter) {
        continue;
      }
      if ("flag" in filter) {
        view[filter.flag] = on;
        continue;
      }
      const all = [...(filter.list === "statuses" ? model.info.statuses : model.info.rowStatuses).keys()];
      const before = filter.list in view ? view[filter.list] : model.view[filter.list];
      const now = all.filter((v) => (v === filter.value ? on : (before?.includes(v) ?? true)));
      view[filter.list] = now.length === all.length ? undefined : now;
    }
    model.setView(view);
  }
}

function checkbox(label: string, on: boolean): Item {
  const item = new Item(label);
  item.checkboxState = on ? vscode.TreeItemCheckboxState.Checked : vscode.TreeItemCheckboxState.Unchecked;
  return item;
}

/** Entry that shows its row when clicked. */
function rowItem(label: string, description: string, tooltip: string, key: string, lang?: string): Item {
  const item = new Item(label);
  item.description = description.replace(/\s*\n\s*/g, " ¶ ");
  item.tooltip = tooltip;
  item.command = { command: "susi.showRow", title: "", arguments: [key, lang] };
  return item;
}

export class ValidationTree extends Tree {
  constructor(current: Current, texts: Texts) {
    super(current, texts, (c) => c.issues);
  }

  protected roots(): Item[] {
    return (this.current.model?.issues ?? []).map((i) => {
      const item = rowItem(i.context, `${i.lang}: ${i.message}`, `${i.check}\n${i.context} (${i.lang})\n${i.message}`, i.key, i.lang);
      item.iconPath = i.error
        ? new vscode.ThemeIcon("error", new vscode.ThemeColor("list.errorForeground"))
        : new vscode.ThemeIcon("warning", new vscode.ThemeColor("list.warningForeground"));
      return item;
    });
  }
}

export class CommentsTree extends Tree {
  constructor(current: Current, texts: Texts) {
    super(current, texts, (c) => c.structure || c.view || c.content);
  }

  protected roots(): Item[] {
    const model = this.current.model;
    const comments = model ? (JSON.parse(model.susi.comments(model.view.lang)) as Comment[]) : [];
    return comments.map((c) => rowItem(c.context, c.comment, `${c.original}\n\n${c.comment}`, c.key));
  }
}

export class StatisticsTree extends Tree {
  constructor(current: Current, texts: Texts) {
    super(current, texts, (c) => c.structure || c.content);
  }

  protected roots(): Item[] {
    const model = this.current.model;
    if (!model) {
      return [];
    }
    const stats = JSON.parse(model.susi.statistics()) as Statistics;
    const percent = new Intl.NumberFormat(vscode.env.language, { style: "percent", maximumFractionDigits: 1 });
    const languages = stats.languages.map((l) => {
      const item = new Item(l.label);
      item.id = l.label;
      item.description = percent.format(l.percent / 100);
      const counts = l.status.map((n, i) => {
        const count = new Item(model.info.statuses[i] ?? "");
        count.description = String(n);
        const color = STATUS_COLORS[i];
        count.iconPath = color ? new vscode.ThemeIcon("circle-filled", new vscode.ThemeColor(color)) : undefined;
        return count;
      });
      const words = new Item(this.text("openWords"));
      words.description = String(l.openWords);
      return item.nest([...counts, words], vscode.TreeItemCollapsibleState.Collapsed);
    });
    return [...languages, new Item(stats.summary)];
  }
}
