// The webviews as a user sees them: VS Code for the Web in Chromium, driven by Playwright.
// `node test/ui.mjs [folder]` writes screenshots to the folder.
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
  extensionDevelopmentPath: extensionPath,
  folderPath: project,
  testRunnerDataDir: path.join(extensionPath, ".vscode-test-web"),
});
const browser = await chromium.launch();
const page = await browser.newPage({ viewport: { width: 1400, height: 900 }, deviceScaleFactor: 2 });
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
    assert.equal(await sheet.locator(".row.current").getAttribute("id"), "row-2");
    await page.keyboard.press("Control+z");
    await expectText(cell, before);
    await page.keyboard.press("Control+y");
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
  async "side bar and results"() {
    await command("Susi: Validate");
    await page.getByRole("tab", { name: "Susi", exact: true }).first().click();
    await page.waitForTimeout(1500);
    await shot("results");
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
