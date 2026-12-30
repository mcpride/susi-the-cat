// Tests in the extension host: of the desktop (test/run-desktop.mjs) and of the browser
// (test/run-web.mjs). The workspace holds a copy of testdata/projects/demo-ui.
import * as vscode from "vscode";
import type { Api } from "../../src/extension";
import type { Model } from "../../src/model";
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
  ];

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
