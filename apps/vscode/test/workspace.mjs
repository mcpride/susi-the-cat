import { cp, mkdtemp } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const extensionPath = fileURLToPath(new URL("..", import.meta.url));

/** A copy of a test project in a new temporary folder. */
export async function workspaceCopy() {
  const folder = await mkdtemp(path.join(tmpdir(), "susi-vscode-"));
  await cp(path.join(extensionPath, "../../testdata/projects/demo-ui"), path.join(folder, "demo-ui"), { recursive: true });
  return { folder, project: path.join(folder, "demo-ui") };
}
