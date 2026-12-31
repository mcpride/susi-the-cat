# Concept: Susi as a VS Code extension

> **Status:** option C is implemented in `crates/wasm` and `apps/vscode`, see
> [architecture](architecture.md#12-vs-code-extension-appsvscode-susi-wasm). This paper of
> 2026-12-11 (Susi 0.33.0) remains as the record of the reasons. Decided differently: scan and build
> are included, the translation memory is not; sources, filter, text and results are views of
> VS Code instead of parts of the sheet; `date` is set when saving; agents in the browser are left
> out.

Susi could get a second user interface: a VS Code extension that also runs in the browser
(vscode.dev). `susi-core` would run in it as WebAssembly, below a new translation sheet in HTML.

- **It looks feasible.** `susi-core` compiles to WebAssembly without changes and is fast enough
  in a test with Node. A test in VS Code and in a browser is still missing.
- **The first version would only translate:** open a project, translate, commit. Scan and build
  stay with `susi-cli`. The estimate is about four weeks for one person.
- **The main question is not technical:** is a second user interface worth maintaining for good?
  See [open questions](#7-open-questions).

Contents:

1. [Options](#1-options)
2. [Scope of the first version](#2-scope-of-the-first-version)
3. [What is known so far](#3-what-is-known-so-far)
4. [Design](#4-design)
5. [Pitfalls](#5-pitfalls)
6. [Work packages](#6-work-packages)
7. [Open questions](#7-open-questions)
8. [Appendix: repeating the measurements](#appendix-repeating-the-measurements)

---

## 1. Options

| Option | For | Against |
|---|---|---|
| **A:** the existing egui GUI as WebAssembly | same interface as the desktop | needs a rebuild of the GUI, see below |
| **B:** extension with `susi-cli` as a background process | all Rust code stays as it is; also works over Remote SSH and WSL | one package per platform; not in the browser |
| **C:** extension with `susi-core` as WebAssembly | one package for all platforms; works in the browser and where company policies block executables | file access must change for scan and build; no git, DeepL or MCP server |

This paper describes **option C**.

**Option A** is the weakest. The GUI reads and writes files directly through `susi-core`, while a
VS Code webview only reaches files asynchronously through the extension. Threads, native file
dialogs, git and the DeepL client do not work there either. In addition, egui 0.37 has no
right-to-left text, and on the web no support for screen readers through AccessKit.

**Option B** remains the fallback. The extension, the sheet and the handling of the `.slp` would be
the same; only the connection to `susi-core` differs. Switching later would lose little work.

## 2. Scope of the first version

| | Features |
|---|---|
| **Included** | edit translations and comments, status (also for several rows), copy and clear cells, filter and sort, source tree, suggestions from the translation memory, validation, undo |
| **Later** | scan and build, screenshots, export and import, pseudo translation, adding languages and sources, excluding validations |
| **Display only** | pictures and binary data |
| **Left out for now** | DeepL, git workflow (its base, `rudi-git`, does no I/O of its own and compiles to WebAssembly; `susi-workflow` itself needs native git and HTTP) |

## 3. What is known so far

### Measured

With a small test binding around `susi-core`, run in Node 26 on a Windows 10 PC:

| Project | Change a cell | Read again (undo) | Filter | Validate |
|---|---|---|---|---|
| `susi-i18n.slp`, 1,006 rows | 3 ms | 3 ms | 1 ms | 4 ms |
| synthetic, 9,030 rows (3.5 MB) | 34 ms | 30 ms | 3 ms | 35 ms |
| synthetic, 27,090 rows (10.4 MB) | 97 ms | 94 ms | 10 ms | 93 ms |

- *Change a cell* includes writing the project as text and finding the changed lines. The time
  VS Code needs to apply and display the change is not included.
- The WebAssembly file has 1.2 MB, 0.4 MB compressed.
- For all 202 `.slp` files in `testdata/`, changing a cell and replacing only the changed lines gave
  exactly the text Susi writes. In 15 of them, more than 20 lines changed at once, because Susi
  rewrites files of older Sisulizer versions.
- Scan and build from bytes in memory worked for six RESX and JSON sources.

### From the code

- Susi always writes `.slp` files as UTF-8 with BOM and CRLF, and all 202 test files are stored that
  way. VS Code can therefore treat them as normal text documents.
- `ops::scan_file` and `ops::build_content` already work on bytes without files.
- The session of the MCP server ([`session.rs`](../../crates/mcp/src/session.rs)) does not suit an
  editor: it addresses rows by key and sets the status *Auto translated* by default.

### From the documentation of VS Code

- VS Code handles saving, backup and hot exit of
  [text based custom editors](https://code.visualstudio.com/api/extension-guides/custom-editors).
- Extensions in the browser [cannot start programs](https://code.visualstudio.com/api/extension-guides/web-extensions)
  and reach files only through `vscode.workspace.fs`.
- Custom editors are possible in the browser: Microsoft's
  [Hex Editor](https://github.com/microsoft/vscode-hexeditor/blob/main/package.json) is built this way.
- vscode.dev [opens GitHub repositories directly](https://code.visualstudio.com/docs/remote/vscode-web),
  with commits from the Source Control view. Local folders need Chrome or Edge.
- Since VS Code 1.129, [diffs stay text](https://code.visualstudio.com/updates/v1_129) even if a
  custom editor is the default for a file type.

### Not checked yet

- Speed and behaviour in a real browser and in VS Code, including undo and files changed on disk.
- Whether the extension would run in the [GitLab Web IDE](https://docs.gitlab.com/user/project/web_ide/).
  It can load extensions from Open VSX.
- Whether the DeepL API can be called from a browser at all.

## 4. Design

### 4.1 Overview

```mermaid
flowchart LR
    subgraph vscode["VS Code or vscode.dev"]
        webview["Webview<br/>sheet and editor (HTML)"]
        subgraph host["Extension host"]
            ext["Extension<br/>(TypeScript)"]
            wasm["susi.wasm<br/>susi-core + bindings"]
        end
        doc[(".slp as<br/>text document")]
    end
    webview <-- "messages" --> ext
    ext <-- "calls" --> wasm
    ext <-- "edits, changes" --> doc
```

The WebAssembly runs in the extension host rather than in the webview, so that the source tree and
the commands also work when no sheet is visible.

### 4.2 The `.slp` is a VS Code text document

This is the central decision. The extension registers a `CustomTextEditorProvider`, and VS Code owns
the document. Undo, saving, recovery after a crash and files changed on disk are then handled by
VS Code instead of by Susi, which has no undo for project changes today.

**When the translator changes a cell:**

1. The webview sends the new text to the extension.
2. The WebAssembly changes the project, writes it as text and returns the lines that differ.
3. The extension replaces these lines in the document. This is one undo step.

**When something else changes the document** (undo, git, an agent, the text editor):

1. The extension passes the whole text to the WebAssembly, which reads the project again.
2. The sheet is refreshed. The selected row is found again by its context, as `SusiApp::reload`
   does in the GUI.

`slp::save` does more than write the file, and VS Code will not do this by itself:

| Today when saving | Proposal |
|---|---|
| sets `date` of `<document>` | only when saving, not with every change: the attribute is at the top of the file, so each change would replace everything from there to the edited cell. See also [open question 5](#7-open-questions). |
| keeps the previous version as `*.~slp` | leave out |
| writes validation exclusions to `.sds` | respect them, but do not change them in the first version |
| adds translations to the translation memory (GUI option) | leave out |

### 4.3 Bindings

A new crate `crates/wasm` exposes a project with `wasm-bindgen`. A sketch:

```ts
class SusiProject {
  constructor(text: string, uiLang: string)
  sync(text: string): void                  // the document was changed elsewhere
  rows(filter, offset, count): Row[]        // the visible part of the sheet
  setCell(row, lang, text): LineEdit        // lines to replace in the .slp
  setStatus(rows, lang, status): LineEdit
  validate(): Issue[]
  tmLookup(row, lang): TmMatch[]
}
```

Rows are addressed by `RowRef` (source and position), which is only valid until the project is read
again. A revision number lets the bindings reject calls that refer to an older state.

Two rules move from the GUI ([`app.rs`](../../apps/susi/src/app.rs)) to `susi-core`, so that both
interfaces behave the same: the status after an edit (`SusiApp::write_translation`) and the sort
order of the sheet (`SheetSort`).

### 4.4 User interface

```
Side bar       | demo.slp                                 [Validate]
v Sources      | German v    Search ______    Status v      90 %
  > en.json    +--------------+--------+-----------+------------
  > Res.resx   | Context      | Status | Original  | German
               | menu/open    |   o    | Open      | Öffnen
               +--------------+--------+-----------+------------
               | Original | Translation | TM, validation, comment
```

As in the GUI, single-line texts are edited in the sheet and texts with line breaks in the area below.
Text is handed over when the translator leaves the field or pauses. With every key press there would
be too many undo steps; without the pause, `Ctrl+S` would miss the text being typed.

### 4.5 Translation memory

The file in the user's profile cannot be reached from a browser. Suggestions come from the
translations of the open project, as *Translate duplicates* in the GUI already does, and optionally
from a TMX file in the repository.

### 4.6 Scan and build (later)

This is the largest change to `susi-core`. Its functions read files directly, but in VS Code files
can only be loaded asynchronously. The proposal is a small file module in `susi-core`: native builds
use the disk as before, the WebAssembly uses files in memory.

1. The extension starts the scan.
2. The WebAssembly reports the files and folders it misses, and discards the result.
3. The extension loads them, and the scan runs again until nothing is missing.
4. The extension applies the changes to the `.slp` or writes the built files.

Places that access files:

| Function | Access |
|---|---|
| `ops::walk_dir` | list folders (sources with wildcards) |
| `ops::scan_source_impl` | read the original and its modification time |
| `ops::import_translations` | read existing localized files |
| `ops::build_project`, `ops::write_output` | read originals, compare and write output files |
| `formats::resx::scan_all` | read files referenced by a `.resx` |
| `custom_data::refresh_linked` | read linked files and their modification time |

Missing files must become errors. Without a file system, a scan of `src\*.md` reported 0 files and
0 errors in the test, which looks like success.

VS Code's own [WASI support](https://github.com/microsoft/vscode-wasm) would offer files without this
change, but it is still experimental.

## 5. Pitfalls

- **`Ctrl+Z` in a text field** undoes the last change of the document instead of the typing, because
  custom editors come first. The webview must
  [intercept the key](https://github.com/joyautomation/nautilus/pull/24).
- **Validation results belong in the sheet.** A click in the Problems panel
  [does not tell a custom editor the line](https://github.com/microsoft/vscode/issues/211351), and
  Microsoft declined to change that.
- **`F1`, `F5` and `F9`** have other meanings in VS Code. Use buttons instead of the shortcuts of the GUI.
- **Texts contain HTML.** The webview must never insert them as HTML.
- **Unreadable `.slp`**, show the error and offer the text editor. Merge conflicts are resolved in the sheet (see [architecture](architecture.md#12-vs-code-extension-appsvscode-susi-wasm)).
- **BOM:** `slp::to_bytes` writes one, but the text of a VS Code document has none. The bindings must
  remove it, otherwise the first line always differs.
- **The validation check `data`** looks for linked files. Without file access it would report all of
  them as missing, so it must be skipped at first.
- **Agents** work on their own copy of the project in the MCP server. It refuses to save if the file
  has changed since it was opened, so it cannot overwrite what was saved in VS Code.

## 6. Work packages

Rough estimates for one person:

| | Content | Days | Done when |
|---|---|---|---|
| 1 | `crates/wasm`, build with `cargo xtask` | 2–3 | changes to all test projects give the expected text |
| 2 | extension with a simple sheet, desktop and browser | 3–4 | editing, undo, saving and changes from outside work |
| 3 | complete sheet and editor area | 6–8 | 1,000 rows can be edited smoothly |
| 4 | filter, source tree, translation memory, validation | 3–4 | a project can be translated without the GUI |
| 5 | browser tests, CI, publishing | 3 | the extension can be installed |
| | **First version** | **17–22** | |
| 6 | scan and build | 4–5 | a project can be maintained without `susi-cli` |

Packages 1 and 2 take about a week and settle the points that are [not checked yet](#not-checked-yet),
except GitLab and DeepL. They are a good point to decide whether to go on.

## 7. Open questions

1. **Who is it for?** Translators who do not want to install anything need the browser, and so
   option C. Developers who already work in VS Code might be served better by option B, or simply by
   easier access to the MCP server.
   **Answer:** primarily B and maybe C. 
2. **Is a second user interface worth it?** Every new feature of the sheet would have to be built
   twice, and TypeScript would become a second language in the repository.
   **Answer:** Yes
3. **Where are the projects hosted?** GitHub works with vscode.dev. GitLab would need the Web IDE,
   which should be tested before anything else.
   **Answer:** primarily GitHub. Local VSCodeServer on Android is also an option.
4. **Who scans and builds?** In the first version this is up to developers or the CI. A scan changes
   the `.slp`, so its result must be committed before the translators start.
   **Answer:** developers
5. **How are conflicts avoided?** If two branches save the same project, both change `date` in the
   same line, and merging them always conflicts. The extension could leave `date` alone, but it is
   unknown whether Sisulizer relies on it.
   **Answer:** Conflict resolving can be done outside the extension. (Later: the extension resolves
   conflicts itself, and the date is none.)
6. **Where does the translation memory live?** Are the translations of the project enough, or should a
   TMX file be shared in the repository?
   **Answer:** not in the same repository, TM support can be implemented later.
7. **Do agents need access in the browser?** The MCP server cannot run there. VS Code's language model
   tools might replace it; this has not been checked.
   **Answer:** Check it!

---

## Appendix: repeating the measurements

The test binding was not committed. To build it again:

1. Install the target: `rustup target add wasm32-unknown-unknown`.
2. Create a crate of type `cdylib` that depends on `susi-core`, `wasm-bindgen` and `chrono` with the
   feature `wasmbind` (provides the local time). The lint `unsafe_code = "forbid"` can stay.
3. Wrap `slp::parse`, `Row::set_translation`, `slp::to_bytes`, `RowFilter::apply` and
   `validate::validate` in a `#[wasm_bindgen]` struct.
4. Build with `cargo build --release --target wasm32-unknown-unknown` and the profile settings
   `lto = "fat"`, `codegen-units = 1`, `opt-level = 3`, `panic = "abort"`.
5. Run `wasm-bindgen --target web` in the version of the crate (here 0.2.129) and load the result in
   Node with `initSync`.

The times are medians. The synthetic projects contain the source of `docs/user/susi-help.slp` 10 and
30 times.
