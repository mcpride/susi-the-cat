import { execFileSync, spawnSync } from "node:child_process";
import { cp, mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const extensionPath = fileURLToPath(new URL("..", import.meta.url));

/**
 * Three versions of the test project. In conflict are a translation (theirs is newer), one with the
 * same date on both sides, and an original text, which the source file has as in ours.
 */
export function versions(text) {
  const change = (from, ...parts) =>
    parts.reduce((s, [a, b]) => {
      if (!s.includes(a)) {
        throw new Error(`not in the test project: ${a}`);
      }
      return s.replace(a, b);
    }, from);
  const native = "<native>[Aporib husud]</native>";
  const newer = '<lang id="de" date="20261029095945">Łzipolitug</lang>';
  const same = '<lang id="fr" date="20200608161335">Tosimod</lang>';
  const base = change(text, [native, "<native>[Aporib]</native>"]);
  return {
    base,
    ours: change(
      base,
      ["<native>[Aporib]</native>", native],
      [newer, '<lang id="de" date="20261101100000">Aktuelle Fassung</lang>'],
      [same, '<lang id="fr" date="20261101100000">Version actuelle</lang>'],
      [">Kuparev<", ">Nur aktuell<"],
    ),
    theirs: change(
      base,
      ["<native>[Aporib]</native>", "<native>[Aporib neu]</native>"],
      [newer, '<lang id="de" date="20261102100000">Eingehende Fassung</lang>'],
      [same, '<lang id="fr" date="20261101100000">Version entrante</lang>'],
      [">Fapalovu<", ">Nur eingehend<"],
    ),
  };
}

/** The text with conflict markers that git writes for the versions (`merge.conflictStyle` diff3). */
export async function marked(folder, { base, ours, theirs }) {
  const files = Object.entries({ ours, base, theirs }).map(([name, text]) => [path.join(folder, name), text]);
  for (const [file, text] of files) {
    await writeFile(file, text);
  }
  const result = spawnSync("git", ["merge-file", "-p", "--diff3", "-L", "HEAD", "-L", "base", "-L", "feature", ...files.map(([f]) => f)], { encoding: "utf8", maxBuffer: 1 << 28 });
  if (!(result.status > 0 && result.status < 128)) {
    throw new Error(`git merge-file: ${result.stderr}`);
  }
  return result.stdout;
}

/** A git repository in the workspace with the test project in the middle of a merge. */
export async function conflictRepository(project) {
  const folder = path.join(project, "merge");
  await cp(path.join(extensionPath, "../../testdata/projects/demo-ui"), folder, { recursive: true });
  const slp = path.join(folder, "susi", "demo.slp");
  const settings = { "user.name": "Susi", "user.email": "susi@example.com", "core.autocrlf": "false", "commit.gpgsign": "false", "core.hooksPath": "no-hooks" };
  const git = (...args) => execFileSync("git", ["-C", folder, ...Object.entries(settings).flatMap(([k, v]) => ["-c", `${k}=${v}`]), ...args], { stdio: "pipe" });
  const { base, ours, theirs } = versions(await readFile(slp, "utf8"));
  const commit = async (text) => {
    await writeFile(slp, text);
    git("add", "-A");
    git("commit", "-q", "-m", "x");
  };
  git("init", "-q", "-b", "main");
  git("config", "core.autocrlf", "false");
  await commit(base);
  git("checkout", "-q", "-b", "feature");
  await commit(theirs);
  git("checkout", "-q", "main");
  await commit(ours);
  try {
    git("merge", "feature");
  } catch {
    return; // As wanted: conflicts.
  }
  throw new Error("git has merged without conflicts");
}

/** A copy of a test project in a new temporary folder, with `susi/conflict.slp`, which has conflict markers. */
export async function workspaceCopy() {
  const folder = await mkdtemp(path.join(tmpdir(), "susi-vscode-"));
  await cp(path.join(extensionPath, "../../testdata/projects/demo-ui"), path.join(folder, "demo-ui"), { recursive: true });
  const project = path.join(folder, "demo-ui");
  const text = await readFile(path.join(project, "susi", "demo.slp"), "utf8");
  await writeFile(path.join(project, "susi", "conflict.slp"), await marked(folder, versions(text)));
  return { folder, project };
}
