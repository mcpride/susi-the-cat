// Tests in the extension host: of the desktop (test/run-desktop.mjs) and of the browser
// (test/run-web.mjs). The workspace holds a copy of testdata/projects/demo-ui.
import * as vscode from "vscode";
import type { Api } from "../../src/extension";
import type { Model } from "../../src/model";
import { hasMarkers, stageResolved } from "../../src/merge";
import type { Row } from "../../src/susi";

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) {
    throw new Error(message);
  }
}

function equal<T>(actual: T, expected: T, message: string): void {
  assert(actual === expected, `${message}: ${JSON.stringify(actual)} instead of ${JSON.stringify(expected)}`);
}

async function until(condition: () => boolean, message: string): Promise<void> {
  for (let i = 0; i < 100; i++) {
    if (condition()) {
      return;
    }
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error(`Timeout: ${message}`);
}

const decode = (bytes: Uint8Array) => new TextDecoder().decode(bytes);

export async function run(): Promise<void> {
  const folder = vscode.workspace.workspaceFolders?.[0]?.uri;
  assert(folder, "no workspace");
  const uri = vscode.Uri.joinPath(folder, "susi", "demo.slp");
  const extension = vscode.extensions.getExtension<Api>("mcpride.susi-the-cat");
  assert(extension, "extension not found");
  const { current } = await extension.activate();
  await vscode.commands.executeCommand("vscode.open", uri);
  await until(() => current.model !== undefined, "the sheet does not open");
  const model = current.model as Model;
  const doc = model.document;
  const lang = "de";
  model.setView({ lang });
  const rows = () => JSON.parse(model.susi.rows(0, 100_000)) as Row[];
  const row = rows().find((r) => !r.locked && r.inline);
  assert(row, "no row to edit");
  const textOf = (id: string) => rows().find((r) => r.id === id)?.text;
  const select = (id: string) => model.select({ row: id, rows: [id] });

  const tests: [string, () => Promise<void>][] = [
    [
      "an edit is one undo step",
      async () => {
        const before = doc.getText();
        await model.edit({ kind: "text", row: row.id, lang, text: "Größer & <neu>" });
        assert(doc.isDirty && doc.getText().includes("Größer &amp; &lt;neu"), "the text is not in the document");
        equal(textOf(row.id), "Größer & <neu>", "text in the sheet");
        await vscode.commands.executeCommand("undo");
        await until(() => doc.getText() === before, "undo does not restore the document");
        await until(() => textOf(row.id) === row.text, "the sheet does not follow the undo");
        await vscode.commands.executeCommand("redo");
        await until(() => textOf(row.id) === "Größer & <neu>", "the sheet does not follow the redo");
      },
    ],
    [
      "saving sets the date and writes the file as Susi does",
      async () => {
        const date = () => /<document[^>]* date="(\d+)"/.exec(doc.getText())?.[1];
        const before = date();
        assert(await doc.save(), "not saved");
        assert(date() !== before, "date unchanged");
        const bytes = await vscode.workspace.fs.readFile(uri);
        equal([...bytes.slice(0, 3)].join(), "239,187,191", "BOM");
        assert(!/[^\r]\n/.test(decode(bytes)), "line ends");
        await until(() => textOf(row.id) === "Größer & <neu>", "text after saving");
      },
    ],
    [
      "undo works after auto save, and saving sets the date later",
      async () => {
        const date = () => /<document[^>]* date="(\d+)"/.exec(doc.getText())?.[1];
        const files = vscode.workspace.getConfiguration("files");
        await files.update("autoSaveDelay", 200, vscode.ConfigurationTarget.Global);
        await files.update("autoSave", "afterDelay", vscode.ConfigurationTarget.Global);
        try {
          const before = { date: date(), text: textOf(row.id) };
          await model.edit({ kind: "text", row: row.id, lang, text: "Auto" });
          await until(() => !doc.isDirty, "not saved automatically");
          equal(date(), before.date, "date after auto save");
          await vscode.commands.executeCommand("undo");
          await until(() => textOf(row.id) === before.text, "undo after auto save");
          await until(() => !doc.isDirty, "the undone change is not saved");
          await vscode.commands.executeCommand("redo");
          await until(() => textOf(row.id) === "Auto", "redo after auto save");
          await until(() => !doc.isDirty, "the redone change is not saved");
          // The date may have whole seconds only.
          await new Promise((r) => setTimeout(r, 1100));
          await vscode.commands.executeCommand("workbench.action.files.save");
          await until(() => date() !== before.date && !doc.isDirty, "saving by hand does not set the date");
          const saved = date();
          await new Promise((r) => setTimeout(r, 1100));
          await vscode.commands.executeCommand("workbench.action.files.save");
          equal(date(), saved, "date after saving without a change");
        } finally {
          await files.update("autoSave", undefined, vscode.ConfigurationTarget.Global);
          await files.update("autoSaveDelay", undefined, vscode.ConfigurationTarget.Global);
        }
      },
    ],
    [
      "quick changes one after the other are all kept",
      async () => {
        const some = rows()
          .filter((r) => !r.locked && r.inline)
          .slice(0, 20);
        await Promise.all(some.map((r, i) => model.edit({ kind: "text", row: r.id, lang, text: `Text ${i}` })));
        some.forEach((r, i) => equal(textOf(r.id), `Text ${i}`, r.context));
        assert(!model.susi.sync(doc.getText()), "document and project differ");
      },
    ],
    [
      "status, copy and clear of the selection",
      async () => {
        select(row.id);
        await vscode.commands.executeCommand("susi.status5");
        equal(rows().find((r) => r.id === row.id)?.status, 5, "status");
        await vscode.commands.executeCommand("susi.copyOriginal");
        equal(textOf(row.id), row.original, "copied original");
        await vscode.commands.executeCommand("susi.clearTranslation");
        equal(textOf(row.id), "", "cleared");
      },
    ],
    [
      "filter and language",
      async () => {
        const all = model.viewInfo.rows;
        model.setView({ statuses: [0] });
        assert(model.viewInfo.rows > 0 && model.viewInfo.rows < all, `rows not translated: ${model.viewInfo.rows} of ${all}`);
        const key = model.susi.keyOf(rows()[0]?.id ?? "");
        model.setView({ statuses: [] });
        equal(model.viewInfo.rows, 0, "rows without any status");
        assert(key && model.reveal(key, lang), "hidden row not shown");
        await vscode.commands.executeCommand("susi.resetFilter");
        equal(model.viewInfo.rows, all, "rows without a filter");
      },
    ],
    [
      "a change of the text is taken over and the selection kept",
      async () => {
        select(row.id);
        const edit = new vscode.WorkspaceEdit();
        const at = doc.getText().indexOf("</document>");
        edit.insert(uri, doc.positionAt(at), "<!-- x -->\r\n");
        const { revision } = model.info;
        await vscode.workspace.applyEdit(edit);
        await until(() => model.info.revision > revision, "the project is not read again");
        equal(model.selection.row, row.id, "selection");
        let refused = false;
        await model.edit({ kind: "note", row: row.id, text: "x" }, revision).catch(() => (refused = true));
        assert(refused, "an edit with old row ids must be refused");
      },
    ],
    [
      "an unreadable document is reported and can be repaired",
      async () => {
        const edit = new vscode.WorkspaceEdit();
        edit.insert(uri, new vscode.Position(1, 0), "<<<<<<< HEAD\r\n");
        await vscode.workspace.applyEdit(edit);
        await until(() => model.error !== undefined, "no error");
        await vscode.commands.executeCommand("undo");
        await until(() => model.error === undefined, "the error stays");
        assert(rows().length > 0, "no rows after the repair");
      },
    ],
    [
      "a scan is one undo step and a build writes the files",
      async () => {
        const source = vscode.Uri.joinPath(folder, "src", "assets", "i18n", "sis.json");
        const json = JSON.parse(decode(await vscode.workspace.fs.readFile(source)).replace(/^\uFEFF/, "")) as Record<string, unknown>;
        json["SUSI_NEW"] = "Brand new";
        await vscode.workspace.fs.writeFile(source, new TextEncoder().encode(JSON.stringify(json, null, 2)));
        const before = model.info.rows;
        const text = doc.getText();
        await vscode.commands.executeCommand("susi.scan");
        equal(model.info.rows, before + 1, "rows after the scan");
        const added = rows().find((r) => r.original === "Brand new");
        assert(added, "new row not found");
        await vscode.commands.executeCommand("undo");
        await until(() => doc.getText() === text && model.info.rows === before, "undo of the scan");
        await vscode.commands.executeCommand("redo");
        await until(() => model.info.rows === before + 1, "redo of the scan");
        await model.edit({ kind: "text", row: added.id, lang, text: "Nagelneu" });
        await vscode.commands.executeCommand("susi.build");
        const built = vscode.Uri.joinPath(folder, "src", "assets", "i18n", "de_v5.json");
        assert(decode(await vscode.workspace.fs.readFile(built)).includes("Nagelneu"), "translation not in the built file");
      },
    ],
    [
      "validation reports a lost placeholder",
      async () => {
        const target = rows().find((r) => r.original === "Brand new");
        assert(target, "row not found");
        await model.edit({ kind: "text", row: target.id, lang, text: "Nagelneu {0} " });
        await vscode.commands.executeCommand("susi.validate");
        const issue = model.issues.find((i) => i.key === model.susi.keyOf(target.id));
        assert(issue, `not among ${model.issues.length} results`);
        assert(model.reveal(issue.key, issue.lang), "row of the result not found");
        equal(model.selection.row, target.id, "selected row");
      },
    ],
    [
      "a validation is switched off for a row and on again",
      async () => {
        const before = model.issues.length;
        const exclusion = model.issues[0]?.exclusion;
        assert(exclusion, "no result to exclude");
        await model.changeExclusions([exclusion], []);
        assert(model.issues.length < before, "the result is still in the list");
        const file = decode(await vscode.workspace.fs.readFile(vscode.Uri.joinPath(folder, "susi", "demo.sds")));
        assert(file.includes(`class="${exclusion.class}"`), "not in the desktop file");
        const [listed] = await model.exclusions();
        assert(listed && listed.exclusion.native === exclusion.native, "not in the list");
        await model.changeExclusions([], [listed.exclusion]);
        equal(model.issues.length, before, "results after switching it on again");
      },
    ],
    [
      "languages are added and removed in one undo step each",
      async () => {
        const count = model.info.languages.length;
        const text = doc.getText();
        await model.edit({ kind: "addLanguage", lang: "tr" });
        equal(model.info.languages.length, count + 1, "languages");
        model.setView({ lang: "tr" });
        await model.edit({ kind: "removeLanguage", lang: "tr" });
        equal(model.info.languages.length, count, "languages after removing");
        assert(model.view.lang !== "tr", "the removed language is still shown");
        equal(doc.getText(), text, "document");
        await vscode.commands.executeCommand("undo");
        await until(() => model.info.languages.length === count + 1, "undo of the removal");
        await vscode.commands.executeCommand("undo");
        await until(() => doc.getText() === text, "undo of the new language");
        model.setView({ lang });
      },
    ],
    [
      "a source is added, changed and removed",
      async () => {
        const file = vscode.Uri.joinPath(folder, "src", "more.json");
        await vscode.workspace.fs.writeFile(file, new TextEncoder().encode('{ "HELLO": "Hello" }'));
        const sources = () => JSON.parse(model.susi.tree()) as { label: string }[];
        const count = sources().length;
        const { token } = new vscode.CancellationTokenSource();
        const result = await model.addSources([file], "en", token);
        equal(result?.errors.length, 0, "errors");
        equal(sources().length, count + 1, "sources");
        equal(sources()[count]?.label, "..\\src\\more.json", "path of the source");
        assert(rows().some((r) => r.original === "Hello"), "the source is not scanned");
        await model.edit({ kind: "sourceProps", source: count, values: { original: "en", pattern: "<body>_<iso>.<ext>" } });
        assert(doc.getText().includes("&lt;body&gt;_&lt;iso&gt;.&lt;ext&gt;"), "the pattern is not in the document");
        await model.edit({ kind: "removeSource", source: count });
        equal(sources().length, count, "sources after removing");
        const again = await model.addSources([vscode.Uri.joinPath(folder, "nope.json")], "en", token);
        assert(again && again.errors.length > 0 && sources().length === count, "a missing file is an error");
      },
    ],
  ];

  /** Opens a project with merge conflicts: the three of `versions` in test/workspace.mjs. */
  const openConflicts = async (file: vscode.Uri) => {
    await vscode.commands.executeCommand("susi.resolveConflicts", file);
    await until(() => current.model?.document.uri.toString() === file.toString(), "the project with conflicts does not open");
    const merged = current.model as Model;
    // Once the sources are compared, only the translations with the same date are undecided.
    await until(() => merged.merging?.view.open === 1, `conflicts: ${JSON.stringify(merged.merging?.view)} ${merged.error}`);
    return merged;
  };
  const view = (m: Model) => {
    assert(m.merging, "no conflicts");
    return m.merging.view;
  };

  tests.push([
    "merge conflicts are resolved in one undo step",
    async () => {
      const m = await openConflicts(vscode.Uri.joinPath(folder, "susi", "conflict.slp"));
      const before = m.document.getText();
      equal(view(m).labels.join(), "HEAD,feature", "names of the sides");
      equal(view(m).conflicts.length, 3, "conflicts");
      equal(await m.applyMerge(), false, "applied with an undecided conflict");
      const open = view(m).conflicts.find((c) => c.open);
      assert(open, "no undecided conflict");
      await m.chooseVersion(open.id, { text: "Eigener Text" });
      equal(view(m).open, 0, "undecided conflicts");
      equal(await m.applyMerge(), true, "applied");
      const text = m.document.getText();
      assert(m.error === undefined && !m.merging, "still in conflict");
      for (const part of ["Eigener Text", "Eingehende Fassung", "[Aporib husud]", "Nur aktuell", "Nur eingehend"]) {
        assert(text.includes(part), `not in the merged project: ${part}`);
      }
      await vscode.commands.executeCommand("undo");
      await until(() => m.document.getText() === before && m.merging !== undefined, "undo of the merge");
      await vscode.commands.executeCommand("redo");
      await until(() => m.document.getText() === text && m.error === undefined, "redo of the merge");
      await m.document.save();
    },
  ]);
  const inGit = vscode.Uri.joinPath(folder, "merge", "susi", "demo.slp");
  const hasGit = await vscode.workspace.fs.stat(inGit).then(
    () => true,
    () => false,
  );
  if (hasGit) {
    tests.push([
      "a merge of git is resolved and staged",
      async () => {
        const git = (await vscode.extensions.getExtension("vscode.git")?.activate())?.getAPI(1);
        const conflicts = () => git?.getRepository(inGit)?.state.mergeChanges.length as number | undefined;
        await until(() => conflicts() === 1, "git does not report the conflict");
        const m = await openConflicts(inGit);
        equal(view(m).notes.length, 0, `notes ${view(m).notes.join()}`);
        equal(view(m).conflicts.length, 3, "conflicts");
        await m.chooseAllVersions("theirs");
        equal(await m.applyMerge(), true, "applied");
        assert(!hasMarkers(m.document.getText()), "conflict markers");
        assert(m.document.getText().includes("Version entrante"), "not the incoming version");
        await stageResolved(m.document);
        assert(!m.document.isDirty, "not saved");
        await until(() => conflicts() === 0, "not staged");
      },
    ]);
  }

  const failed: string[] = [];
  for (const [name, test] of tests) {
    try {
      await test();
      console.log(`susi-test ok: ${name}`);
    } catch (e) {
      failed.push(name);
      console.error(`susi-test FAILED: ${name}: ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  await vscode.commands.executeCommand("workbench.action.files.save");
  assert(failed.length === 0, `failed: ${failed.join("; ")}`);
}
