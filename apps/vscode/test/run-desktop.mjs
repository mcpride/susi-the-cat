// Runs test/suite in a desktop VS Code: the one in SUSI_VSCODE (path of Code.exe or code) or a
// downloaded one. It has its own profile and does not touch the installed extensions and settings.
import { rm } from "node:fs/promises";
import path from "node:path";
import { runTests } from "@vscode/test-electron";
import { conflictRepository, extensionPath, workspaceCopy } from "./workspace.mjs";

const { folder, project } = await workspaceCopy();
try {
  await conflictRepository(project);
  await runTests({
    vscodeExecutablePath: process.env.SUSI_VSCODE || undefined,
    extensionDevelopmentPath: extensionPath,
    extensionTestsPath: path.join(extensionPath, "dist", "test-suite.js"),
    launchArgs: [
      project,
      "--disable-extensions",
      "--disable-workspace-trust",
      "--skip-welcome",
      "--skip-release-notes",
      `--user-data-dir=${path.join(folder, "user")}`,
      `--extensions-dir=${path.join(folder, "extensions")}`,
    ],
  });
} catch (e) {
  console.error(String(e));
  process.exitCode = 1;
} finally {
  await rm(folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 }).catch(() => undefined);
}
