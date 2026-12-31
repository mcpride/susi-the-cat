// Runs test/suite in VS Code for the Web (Chromium): there the extension runs in a web worker.
// The workspace is a file system of @vscode/test-web, which keeps changes in memory.
import { rm } from "node:fs/promises";
import path from "node:path";
import { runTests } from "@vscode/test-web";
import { extensionPath, workspaceCopy } from "./workspace.mjs";

const { folder, project } = await workspaceCopy();
try {
  await runTests({
    browserType: "chromium",
    quality: "stable",
    headless: true,
    extensionDevelopmentPath: extensionPath,
    extensionTestsPath: path.join(extensionPath, "dist", "test-suite.js"),
    folderPath: project,
    testRunnerDataDir: path.join(extensionPath, ".vscode-test-web"),
  });
} catch (e) {
  console.error(String(e));
  process.exitCode = 1;
} finally {
  await rm(folder, { recursive: true, force: true });
}
