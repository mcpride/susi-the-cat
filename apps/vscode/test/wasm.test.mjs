// The WebAssembly in Node: loading, local time and values that cross the border to JavaScript.
// The logic itself is tested in crates/wasm/tests.
import assert from "node:assert/strict";
import { readdir, readFile } from "node:fs/promises";
import { before, test } from "node:test";
import { fileURLToPath } from "node:url";
import { listFiles } from "@vscode/vsce";
import { initSync, setLanguage, SusiMerge, SusiProject, uiTexts } from "../pkg/susi_wasm.js";
import { versions } from "./workspace.mjs";

const demo = new URL("../../../testdata/projects/demo-ui/susi/demo.slp", import.meta.url);
let text;

before(async () => {
  initSync({ module: await readFile(new URL("../dist/susi.wasm", import.meta.url)) });
  text = (await readFile(demo, "utf8")).replace(/^\uFEFF/, "");
});

test("speaks the language of VS Code", () => {
  setLanguage("de");
  assert.equal(JSON.parse(uiTexts()).validate, "Prüfen");
  setLanguage("xx");
  assert.equal(JSON.parse(uiTexts()).validate, "Validate");
});

test("edits a cell with the local time", () => {
  const p = new SusiProject("/demo/susi/demo.slp", text);
  const { revision } = JSON.parse(p.info());
  JSON.parse(p.setView(JSON.stringify({ lang: "de" })));
  const row = JSON.parse(p.rows(0, 100)).find((r) => !r.locked);
  const { edit } = JSON.parse(p.edit(revision, JSON.stringify({ kind: "text", row: row.id, lang: "de", text: "Neu" })));
  const lines = text.split("\r\n");
  lines.splice(edit.start, edit.end - edit.start, ...edit.text.split("\n").slice(0, -1));
  assert.equal(p.sync(lines.join("\n")), false, "the document is the project");
  assert.equal(JSON.parse(p.detail(row.id, "de")).text, "Neu");
  const date = /date="(\d{14})"/.exec(edit.text)?.[1];
  const now = new Date();
  assert.equal(date.slice(0, 10), [now.getFullYear(), now.getMonth() + 1, now.getDate(), now.getHours()].map((n) => String(n).padStart(2, "0")).join(""));
  assert.throws(() => p.edit(revision + 1, JSON.stringify({ kind: "note", row: row.id, text: "x" })), Error);
});

test("asks for files and builds", () => {
  const p = new SusiProject("/demo/susi/demo.slp", text);
  p.clearFiles();
  const first = JSON.parse(p.build("null"));
  assert.ok(first.missing.length > 0);
  for (const { path } of first.missing) {
    p.addFile(path, undefined, 0);
  }
  const second = JSON.parse(p.build("null"));
  assert.deepEqual(second.missing, []);
  assert.ok(JSON.parse(p.finishBuild("[]")).errors.length > 0);
});

test("refuses other files", () => {
  assert.throws(() => new SusiProject("/a.slp", "<<<<<<< HEAD"), Error);
});

test("merges versions and applies the decisions", () => {
  const { base, ours, theirs } = versions(text);
  const m = new SusiMerge("/demo/susi/demo.slp", "", ours, theirs, base);
  const { conflicts, open } = JSON.parse(m.view());
  assert.equal(conflicts.length, 3);
  assert.equal(open, 2);
  assert.throws(() => m.choose(conflicts[0].id, '{"side":"nobody"}'), Error);
  m.chooseAll('"ours"');
  assert.equal(JSON.parse(m.view()).open, 0);
  m.choose(conflicts[0].id, '{"text":"Eigener <Text>"}');
  const edit = JSON.parse(m.result(ours));
  const lines = ours.split("\r\n");
  lines.splice(edit.start, edit.end - edit.start, ...edit.text.split("\n").slice(0, -1));
  const merged = lines.join("\n");
  assert.ok(merged.includes("Eigener &lt;Text") && merged.includes("Version actuelle"));
  assert.ok(merged.includes("Nur aktuell") && merged.includes("Nur eingehend"));
  assert.throws(() => new SusiMerge("/a.slp", "no conflict"), Error);
});

test("everything built is in the package", async () => {
  const cwd = fileURLToPath(new URL("..", import.meta.url));
  const packed = await listFiles({ cwd, dependencies: false });
  const built = (await readdir(new URL("../dist", import.meta.url))).filter((f) => f !== "test-suite.js");
  assert.deepEqual(built.filter((f) => !packed.includes(`dist/${f}`)), []);
  assert.ok(!packed.includes("dist/test-suite.js"));
});
