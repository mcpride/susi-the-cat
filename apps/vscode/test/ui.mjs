// The webviews as a user sees them: VS Code for the Web in Chromium, driven by Playwright.
// `node test/ui.mjs [folder]` writes screenshots to the folder. `SUSI_EXTENSION`: folder of an
// unpacked .vsix (`extension/`) to test instead of this one.
import assert from "node:assert/strict";
import { rm } from "node:fs/promises";
import path from "node:path";
import { open } from "@vscode/test-web";
import { chromium } from "playwright";
import { extensionPath, workspaceCopy } from "./workspace.mjs";

const shots = process.argv[2];
const port = 3100;
const { folder, project } = await workspaceCopy();
const server = await open({
  browserType: "none",
  quality: "stable",
  port,
  extensionDevelopmentPath: process.env.SUSI_EXTENSION ?? extensionPath,
  folderPath: project,
  testRunnerDataDir: path.join(extensionPath, ".vscode-test-web"),
});
const browser = await chromium.launch({ ignoreDefaultArgs: ["--hide-scrollbars"] });
const context = await browser.newContext({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 2 });
await context.grantPermissions(["clipboard-read", "clipboard-write"]);
const page = await context.newPage();
page.setDefaultTimeout(15_000);
const shot = async (name) => shots && (await page.screenshot({ path: path.join(shots, `${name}.png`) }));

/** The webview that has an element: webviews are frames in frames. */
async function frameWith(selector) {
  for (let i = 0; i < 150; i++) {
    for (const frame of page.frames()) {
      if ((await frame.locator(selector).count().catch(() => 0)) > 0) {
        return frame;
      }
    }
    await page.waitForTimeout(100);
  }
  throw new Error(`no webview with ${selector}`);
}

async function command(title) {
  await page.keyboard.press("F1");
  await page.locator(".quick-input-widget input:focus").waitFor();
  await page.keyboard.type(title);
  await page.waitForTimeout(400);
  await page.keyboard.press("Enter");
}

const steps = {
  async "open the sheet"() {
    await page.goto(`http://localhost:${port}/`);
    await page.getByRole("treeitem", { name: "susi", exact: true }).click();
    await page.getByRole("treeitem", { name: "demo.slp" }).dblclick();
    sheet = await frameWith("#sheet .row .translation");
    await sheet.locator("#language").selectOption("de");
    await sheet.locator(".row .translation").first().waitFor();
    await shot("sheet");
  },
  async "edit a cell with the keyboard and undo it"() {
    const cell = sheet.locator("#row-1 .translation");
    const before = await cell.textContent();
    await cell.click();
    await page.keyboard.press("Enter");
    await page.keyboard.type("Neuer Text");
    await page.keyboard.press("Enter");
    await expectText(cell, "Neuer Text");
    await sheet.locator("#row-2.current").waitFor();
    await page.keyboard.press("Control+z");
    await expectText(cell, before);
    await page.keyboard.press("Control+y");
    await expectText(cell, "Neuer Text");
    // At once, before the edit can have reached the document.
    const other = sheet.locator("#row-5 .translation");
    const text = await other.textContent();
    await other.click();
    await page.keyboard.press("Enter");
    await page.keyboard.type("Schnell");
    await page.keyboard.press("Enter");
    await page.keyboard.press("Control+z");
    await page.waitForTimeout(700);
    await expectText(other, text);
    await expectText(cell, "Neuer Text");
  },
  async "undo in an open cell only changes the field"() {
    const cell = sheet.locator("#row-1 .translation");
    await cell.dblclick();
    const input = sheet.locator(".row input");
    await page.keyboard.press("End");
    await page.keyboard.type("xyz");
    await page.keyboard.press("Control+z");
    await page.waitForTimeout(300);
    assert.equal(await input.count(), 1, "the cell was closed");
    assert.ok(!(await input.inputValue()).includes("xyz"), "not undone in the field");
    await page.keyboard.press("Escape");
    await expectText(cell, "Neuer Text");
  },
  async "the text panel edits the current row"() {
    await sheet.locator("#row-1 .cell").first().click();
    await command("Susi: Edit text");
    const text = await frameWith("#translation");
    const area = text.locator("#translation");
    assert.equal(await area.inputValue(), "Neuer Text");
    await area.fill("Zeile eins");
    await text.locator("#note").fill("Kommentar");
    await expectText(sheet.locator("#row-1 .translation"), "Zeile eins");
    await page.waitForTimeout(800);
    assert.equal(await text.locator("#note").inputValue(), "Kommentar");
    await shot("text");
  },
  async "a divider changes only the column to its left"() {
    const cells = sheet.locator("#header .cell");
    const widths = () => cells.evaluateAll((all) => all.map((c) => c.getBoundingClientRect().width));
    const drag = async (column, by) => {
      const box = await cells.nth(column).locator(".grip").boundingBox();
      await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await page.mouse.down();
      await page.mouse.move(box.x + box.width / 2 + by / 2, box.y + 5);
      await page.mouse.move(box.x + box.width / 2 + by, box.y + 5);
      await page.mouse.up();
    };
    const before = await widths();
    await drag(1, 90);
    const after = await widths();
    assert.deepEqual(after.map((w, i) => Math.round(w - before[i])), [0, 90, 0, 0, 0]);
    await drag(2, 200);
    const body = sheet.locator("#body");
    assert.ok(await body.evaluate((b) => b.scrollWidth > b.clientWidth), "no horizontal scroll bar");
    await body.evaluate((b) => (b.scrollLeft = b.scrollWidth));
    await page.waitForTimeout(200);
    const left = (selector) => sheet.locator(selector).last().evaluate((c) => Math.round(c.getBoundingClientRect().left));
    assert.equal(await left("#header .cell"), await left("#row-1 .cell"), "titles are not above their columns");
    await shot("columns");
    await cells.nth(2).locator(".grip").dblclick();
    assert.equal(Math.round((await widths())[2]), 320, "default width");
    await body.evaluate((b) => (b.scrollLeft = 0));
  },
  async "search and reset"() {
    await sheet.locator("#search").fill("zzzz-nothing");
    await sheet.locator("#empty").waitFor({ state: "visible" });
    await sheet.locator("#reset").click();
    await sheet.locator("#row-1 .translation").waitFor();
    assert.equal(await sheet.locator("#search").inputValue(), "");
  },
  async "the context menu selects the row and sets its status"() {
    await sheet.locator("#row-3 .cell").first().click({ button: "right" });
    await page.waitForTimeout(500);
    assert.equal(await sheet.locator(".row.current").getAttribute("id"), "row-3");
    await shot("menu");
    await page.getByRole("menuitem", { name: "Status" }).hover();
    await page.getByRole("menuitem", { name: "For review" }).hover();
    // Menus ignore a click right after they have opened.
    await page.waitForTimeout(500);
    await page.getByRole("menuitem", { name: "For review" }).click();
    await expectText(sheet.locator("#row-3 .cell").nth(1), "For review");
  },
  async "properties of a source"() {
    await page.getByRole("tab", { name: "Susi", exact: true }).first().click();
    const source = page.getByRole("treeitem", { name: /sis\.json/ }).first();
    await source.hover();
    await source.getByRole("button", { name: "Properties…" }).click();
    const dialog = sheet.locator("#source-form");
    await dialog.waitFor();
    const pattern = dialog.locator("#field-pattern");
    const before = await pattern.inputValue();
    await pattern.fill("x_<iso>.json");
    await shot("source");
    await dialog.getByRole("button", { name: "OK" }).click();
    await dialog.waitFor({ state: "detached" });
    await page.waitForTimeout(500);
    await source.hover();
    await source.getByRole("button", { name: "Properties…" }).click();
    assert.equal(await pattern.inputValue(), "x_<iso>.json");
    await pattern.fill(before);
    await dialog.getByRole("button", { name: "OK" }).click();
    await dialog.waitFor({ state: "detached" });
  },
  async "add and remove a language"() {
    const languages = page.getByRole("tree", { name: "Languages" }).getByRole("treeitem");
    const count = await languages.count();
    await command("Susi: Add language");
    await page.locator(".quick-input-widget input:focus").waitFor();
    await page.keyboard.type("Turkish");
    await page.waitForTimeout(400);
    await page.keyboard.press("Enter");
    const turkish = page.getByRole("treeitem", { name: /Turkish/ });
    await turkish.waitFor();
    await shot("languages");
    await turkish.hover();
    await turkish.getByRole("button", { name: "Remove language…" }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
    await turkish.waitFor({ state: "detached" });
    assert.ok(count > 1);
  },
  async "results are a table to copy and exclude from"() {
    await command("Susi: Validate (including");
    const list = await frameWith("body:has(#header .cell:nth-child(5)) #list .row"); // Not the comments, they have 3 columns.
    const rows = list.locator(".row");
    assert.equal(await list.locator("#header .cell").count(), 5);
    const first = await rows.first().locator(".cell").allTextContents();
    await shot("results");
    await rows.first().click();
    await page.keyboard.press("Control+c");
    await page.waitForTimeout(300);
    assert.equal(await page.evaluate(() => navigator.clipboard.readText()), first.join("\t"));
    await rows.nth(1).click({ modifiers: ["Shift"] });
    await page.getByRole("button", { name: "Copy validation results" }).click();
    await page.waitForTimeout(300);
    assert.equal((await page.evaluate(() => navigator.clipboard.readText())).split("\n").length, 2);
    await rows.first().click();
    await rows.first().click({ button: "right" });
    await page.waitForTimeout(500);
    await shot("exclude");
    await page.getByRole("menuitem", { name: "Exclude", exact: true }).click();
    await rows.first().getByText(first[2], { exact: true }).waitFor({ state: "detached" });
    await command("Susi: Excluded translation validations");
    await page.locator(".quick-input-list .monaco-list-row").first().waitFor();
    await shot("excluded");
    await page.locator(".quick-input-list .monaco-list-row").first().click();
    await page.keyboard.press("Enter");
    await rows.first().getByText(first[2], { exact: true }).waitFor();
    assert.deepEqual(await rows.first().locator(".cell").allTextContents(), first);
  },
  async "merge conflicts are decided and applied"() {
    await page.getByRole("tab", { name: "Explorer" }).first().click();
    await page.getByRole("treeitem", { name: "conflict.slp" }).dblclick();
    const merge = await frameWith("#merge .conflict");
    const cards = merge.locator(".conflict");
    await merge.locator(".conflict.open").nth(1).waitFor({ state: "detached" });
    assert.equal(await cards.count(), 3);
    const apply = merge.locator("#merge-apply");
    assert.ok(await apply.isDisabled(), "undecided conflicts");
    await shot("merge");
    await page.setViewportSize({ width: 420, height: 800 });
    await page.waitForTimeout(500);
    await shot("merge-narrow");
    await page.setViewportSize({ width: 1400, height: 900 });
    const open = merge.locator(".conflict.open");
    const id = await open.locator("h3").getAttribute("id");
    const card = merge.locator(`.conflict:has(#${id})`);
    await open.getByText("Own text").click();
    const area = card.locator("textarea");
    await area.fill("Mein Text");
    await page.waitForTimeout(800);
    assert.equal(await area.inputValue(), "Mein Text");
    assert.ok(await area.evaluate((a) => a === document.activeElement), "the focus is lost");
    await cards.first().locator(".version.ours input").check();
    await page.waitForTimeout(300);
    assert.ok(await cards.first().locator(".version.ours input").isChecked());
    await shot("merge-decided");
    await area.fill("Mein letzter Text");
    await apply.click();
    await merge.locator("#sheet .row .translation").first().waitFor();
    await merge.locator("#language").selectOption("fr");
    await merge.locator(".row .translation").getByText("Mein letzter Text", { exact: true }).waitFor();
    await shot("merged");
  },
};

let sheet;
async function expectText(locator, wanted) {
  for (let i = 0; i < 50; i++) {
    if ((await locator.textContent()) === wanted) {
      return;
    }
    await page.waitForTimeout(100);
  }
  assert.equal(await locator.textContent(), wanted);
}

try {
  for (const [name, step] of Object.entries(steps)) {
    await step();
    console.log(`ok: ${name}`);
  }
} catch (e) {
  await shot("failed");
  console.error(e);
  process.exitCode = 1;
} finally {
  await browser.close();
  server.dispose();
  await rm(folder, { recursive: true, force: true });
}
process.exit();
