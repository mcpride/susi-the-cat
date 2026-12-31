// Files for scan, build and validation. The WebAssembly cannot wait for files, so an operation is
// repeated until everything it asks for is loaded (crates/core/src/files.rs).
import * as vscode from "vscode";
import type { Needed, SusiProject } from "./susi";

/** What holds the loaded files: a project or a merge. */
type Holder = Pick<SusiProject, "clearFiles" | "addFile" | "addFolder">;

const PARALLEL = 16;

/** Calls `work` for all items, at most `PARALLEL` at the same time. */
export async function forAll<T>(items: readonly T[], work: (item: T) => Promise<void>): Promise<void> {
  const rest = items.values();
  const worker = async () => {
    for (const item of rest) {
      await work(item);
    }
  };
  await Promise.all(Array.from({ length: Math.min(PARALLEL, items.length) }, worker));
}

function isMissing(e: unknown): boolean {
  return e instanceof vscode.FileSystemError && ["FileNotFound", "FileNotADirectory", "FileIsADirectory"].includes(e.code);
}

async function load(project: Holder, base: vscode.Uri, needed: Needed, unreadable: string[]): Promise<void> {
  const fs = vscode.workspace.fs;
  try {
    const uri = base.with({ path: needed.path });
    if (needed.folder) {
      const entries = await fs.readDirectory(uri);
      const list = entries.map(([name, type]) => [name, (type & vscode.FileType.Directory) !== 0]);
      project.addFolder(needed.path, JSON.stringify(list));
    } else {
      const bytes = await fs.readFile(uri);
      // Repositories opened without a checkout have no useful file times.
      const timed = uri.scheme === "file" || uri.scheme === "vscode-remote";
      project.addFile(needed.path, bytes, timed ? (await fs.stat(uri)).mtime : 0);
    }
  } catch (e) {
    if (!isMissing(e)) {
      unreadable.push(`${needed.path}: ${e instanceof Error ? e.message : String(e)}`);
    }
    if (needed.folder) {
      project.addFolder(needed.path, undefined);
    } else {
      project.addFile(needed.path, undefined, 0);
    }
  }
}

/**
 * Runs `operation` until nothing is missing. Returns its result and the files that exist but could
 * not be read, or `undefined` if cancelled.
 */
export async function withFiles<T extends { missing: Needed[] }>(
  project: Holder,
  base: vscode.Uri,
  operation: () => string,
  cancelled: vscode.CancellationToken,
): Promise<{ result: T; unreadable: string[] } | undefined> {
  const unreadable: string[] = [];
  project.clearFiles();
  try {
    for (;;) {
      const result = JSON.parse(operation()) as T;
      if (result.missing.length === 0) {
        return { result, unreadable };
      }
      await forAll(result.missing, async (needed) => {
        if (!cancelled.isCancellationRequested) {
          await load(project, base, needed, unreadable);
        }
      });
      if (cancelled.isCancellationRequested) {
        return undefined;
      }
    }
  } finally {
    project.clearFiles();
  }
}
