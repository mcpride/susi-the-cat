// Merge conflicts of a project: the versions of both sides, from git or from the conflict markers,
// and the decisions of the user (crates/wasm/src/merge.rs).
import * as vscode from "vscode";
import { withFiles } from "./files";
import { type Choice, type MergeView, type Side, type SourceCheck, SusiMerge } from "./susi";

/** The part used here of the API of the git extension of VS Code. */
interface Repository {
  buffer(ref: string, path: string): Promise<Uint8Array>;
  add(paths: string[]): Promise<void>;
  state: { mergeChanges: { uri: vscode.Uri }[] };
}
interface GitApi {
  state: "uninitialized" | "initialized";
  onDidChangeState: vscode.Event<string>;
  getRepository(uri: vscode.Uri): Repository | null;
}

const GIT_TIMEOUT = 5000;

/** The repository of a file. `undefined` without git: in the browser or if it is switched off. */
async function repositoryOf(uri: vscode.Uri): Promise<Repository | undefined> {
  const extension = vscode.extensions.getExtension<{ getAPI(version: 1): GitApi }>("vscode.git");
  if (!extension) {
    return undefined;
  }
  try {
    const api = (await extension.activate()).getAPI(1);
    if (api.state !== "initialized") {
      // Just started: the repositories are still being opened.
      await new Promise<void>((resolve) => {
        const done = () => {
          clearTimeout(timer);
          listener.dispose();
          resolve();
        };
        const timer = setTimeout(done, GIT_TIMEOUT);
        const listener = api.onDidChangeState(done);
      });
    }
    return api.getRepository(uri) ?? undefined;
  } catch {
    return undefined;
  }
}

/** Version of a file in conflict in the index: 1 the common one, 2 ours, 3 theirs. */
async function stage(repository: Repository, uri: vscode.Uri, n: 1 | 2 | 3): Promise<string | undefined> {
  try {
    return new TextDecoder().decode(await repository.buffer(`:${n}`, uri.fsPath));
  } catch {
    return undefined;
  }
}

export function hasMarkers(text: string): boolean {
  return /^<{7}( |\r?$)/m.test(text);
}

export class Merging implements vscode.Disposable {
  view: MergeView;
  /** Source files that could not be compared. */
  private errors: string[] = [];

  private constructor(
    private readonly susi: SusiMerge,
    private readonly uri: vscode.Uri,
    /** Text of the document that the conflicts belong to. */
    readonly text: string,
  ) {
    this.view = this.read();
  }

  /** Throws if the text has no complete conflict or a version cannot be read. */
  static async open(uri: vscode.Uri, text: string): Promise<Merging> {
    const repository = await repositoryOf(uri);
    const [base, ours, theirs] = repository ? await Promise.all(([1, 2, 3] as const).map((n) => stage(repository, uri, n))) : [];
    return new Merging(new SusiMerge(uri.path, text, ours, theirs, base), uri, text);
  }

  private read(): MergeView {
    const view = JSON.parse(this.susi.view()) as MergeView;
    return { ...view, notes: [...view.notes, ...this.errors] };
  }

  choose(id: string, choice: Choice | null): void {
    this.susi.choose(id, JSON.stringify(choice));
    this.view = this.read();
  }

  chooseAll(side: Side | null): void {
    this.susi.chooseAll(JSON.stringify(side));
    this.view = this.read();
  }

  /** Looks up in the source files which original texts are the current ones. */
  async checkSources(cancelled: vscode.CancellationToken): Promise<void> {
    const run = await withFiles<SourceCheck>(this.susi, this.uri, () => this.susi.checkSources(), cancelled);
    if (run) {
      this.errors = [...new Set([...run.unreadable, ...run.result.errors])];
      this.view = this.read();
    }
  }

  /** The lines of the document to replace, as JSON. */
  result(): string {
    return this.susi.result(this.text);
  }

  dispose(): void {
    this.susi.free();
  }
}

/** After the merge: offers to save the project and to mark it as resolved in git. */
export async function offerStaging(document: vscode.TextDocument): Promise<void> {
  const { uri } = document;
  const repository = await repositoryOf(uri);
  const message = vscode.l10n.t("The merge conflicts are resolved. Check the project and save it.");
  if (!repository?.state.mergeChanges.some((c) => c.uri.toString() === uri.toString())) {
    void vscode.window.showInformationMessage(message);
    return;
  }
  const save = vscode.l10n.t("Save and stage");
  if ((await vscode.window.showInformationMessage(message, save)) === save) {
    await stageResolved(document, repository);
  }
}

export async function stageResolved(document: vscode.TextDocument, repository?: Repository): Promise<void> {
  if (hasMarkers(document.getText())) {
    // Undone in the meantime.
    throw new Error(vscode.l10n.t("The project still has merge conflicts."));
  }
  if (document.isDirty && !(await document.save())) {
    throw new Error(vscode.l10n.t("The project cannot be saved."));
  }
  await (repository ?? (await repositoryOf(document.uri)))?.add([document.uri.fsPath]);
}
