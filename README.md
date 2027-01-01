# Susi the CAT

![Meow](assets/app-icon/susi-256.png)

**susi** ("Susi the CAT", CAT = computer-assisted translation) is a localization tool written in Rust. It is meant to replace the discontinued Sisulizer 4 and edits existing Sisulizer project files (`.slp`) directly.

The project consists of four parts:

| Program        | Purpose                                                                                |
|----------------|----------------------------------------------------------------------------------------|
| `susi`         | Desktop GUI modeled on the Sisulizer user interface (tree, grid, filter, output)       |
| `susi-cli`     | Command line for build pipelines, compatible with `SlMake`, also hosts the MCP server  |
| `susi-cli mcp` | MCP interface for AI agents (Model Context Protocol, stdio)                            |
| VS Code extension | Translation sheet, scan, build and validation in VS Code, also in the browser ([description](apps/vscode/README.md)) |

Supported sources are: 

* **.NET RESX** (`.resx`) and **UWP/WinUI resources** (`.resw`, localized to `Strings/<language>/`)
* **JSON** (i18next/ngx-translate key trees)
* **PO/gettext** (`.po`/`.pot`, including compilation to `.mo`)
* **TSV i18n catalogs** (`.tsv`, the format of Susi's own catalogs; not supported by Sisulizer).
* **Java resource bundles** (`.properties`).
* **Android string resources** (`res/values/strings.xml`, localized to `res/values-b+<language>/`).
* **Flutter ARB** (`lib/l10n/app_en.arb`, Application Resource Bundles; not supported by Sisulizer).
* **WebExtension messages** (`_locales/en/messages.json` of Chrome/Firefox/Edge extensions; not
  supported by Sisulizer).
* **Qt Linguist** (`.ts` files of `lupdate`, compiled to `.qm` by `lrelease`; not supported by
  Sisulizer).
* **Markdown documents** (`.md`, translated paragraph by paragraph; CommonMark, GitHub Flavored
  Markdown, mdBook; not supported by Sisulizer).
* **AsciiDoc documents** (`.adoc`, translated block by block, line style and hard line breaks as
  in the original; not supported by Sisulizer).

![Susi's graphical user interface in light theme](docs/user/src/images/main-window.jpg)

---

## Building

Prerequisites:

- Rust ≥ 1.95 (edition 2024)
- On Windows: **Visual Studio Build Tools** with the "MSVC x64" component and the Windows SDK
  (x64 CRT). Without them the linker fails with `LNK1104`. If necessary, build from the
  "x64 Native Tools Command Prompt".

```powershell
cargo build --release          # target\release\susi.exe and susi-cli.exe
cargo xtask dist               # release build (with icon and version info) and copy to dist\, user guide into dist\help\
cargo xtask help               # user guide (docs\user, English and German) into target\help\ (needs mdbook, see below)
cargo xtask sbom               # CycloneDX SBOM per app into dist\ (cargo install cargo-cyclonedx --locked)
cargo xtask ci                 # rustfmt --check, clippy -D warnings, all tests
cargo xtask fmt | lint | test
cargo xtask icons              # render assets\app-icon\susi.svg to susi.ico and susi-256.png
cargo xtask vscode             # VS Code extension into dist\susi-the-cat-<version>.vsix (see below)
cargo xtask set-version 0.3.0  # set the workspace version in Cargo.toml and Cargo.lock (used by the release)
```

Workspace layout:

```
crates/core   susi-core: project model (.slp read/write), RESX/JSON/PO scan and build, MO,
              translation memory (TMX), Excel/CSV/TXT/XLIFF/TMX exchange, validation,
              statistics, pseudo translation, filters, settings,
              i18n (user interface language, catalogs in crates/core/src/i18n/*.tsv)
crates/mcp    susi-mcp: MCP server (rmcp, stdio)
crates/workflow
              susi-workflow: git workflow for translators (GitLab merge requests, GitHub pull requests),
              based on rudi-git, the workflow of Rudi
crates/deepl  susi-deepl: machine translation with the DeepL API, copy and paste bridge to chat assistants
crates/wasm   susi-wasm: susi-core as WebAssembly for the VS Code extension
apps/susi     GUI (egui/eframe)
apps/susi-cli CLI (SlMake compatible) + `mcp` task
apps/vscode   VS Code extension (TypeScript)
xtask         automation (cargo xtask …)
assets        app icon and animated cat (see below)
docs/user     user guide for translators (mdBook, English and German; offline and online help)
docs/dev      developer documentation: architecture overview, maintaining the user guide
testdata      test fixtures (see below)
.github       CI and release workflow; release tooling in package.json and .releaserc.json (see below)
```

How the applications and crates fit together (dependencies, data model, scan/build pipeline,
GUI, CLI, MCP server, git workflow, CI) is described with diagrams in the
[architecture overview](docs/dev/architecture.md).

### User guide (`docs/user/`)

The help for translators and reviewers is a separate, non-technical
[user guide](docs/user/src/index.md) in English and German, built with
[mdBook](https://rust-lang.github.io/mdBook/). The German translation is maintained with Susi:
`docs/user/susi-help.slp` has the pages as [Markdown source](#markdown-documents), and
`cargo xtask help` builds the translated pages. Every release archive contains the guide of its
version in `help/`, which `F1` in the GUI opens context-sensitively; without it, the
[online help](https://mcpride.github.io/susi-the-cat/) of the latest release is opened.

```powershell
cargo install mdbook --version 0.5.4 --locked
cargo xtask help
```

Writing, translating and publishing are described in
[maintaining the user guide](docs/dev/user-guide.md).

### VS Code extension (`apps/vscode/`)

Prerequisites: Node.js ≥ 24 and

```powershell
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.131 --locked   # same version as the crate in Cargo.toml
```

`cargo xtask vscode` builds `crates/wasm` as WebAssembly, checks and bundles the TypeScript, runs
the tests in Node and packages the extension; `--no-package` stops before the package. Tests with
VS Code itself, each with a copy of a test project (in `apps/vscode`):

```powershell
npm run test:desktop           # downloads VS Code; $env:SUSI_VSCODE = path of an installed Code.exe
npx playwright install chromium
npm run test:web               # the same tests in VS Code for the Web
npm run test:ui                # keyboard and mouse in the sheet; "-- <folder>" writes screenshots
```

### App icon (`assets/app-icon/`)

`susi.svg` is the master: a cat head shaped like a speech bubble (CAT = computer-assisted
translation) in front of a translation bubble. `cargo xtask icons` renders it to `susi.ico` (16–256 px) and `susi-256.png`;
both are committed, so a normal build needs no extra tools. `apps/*/build.rs` embed the icon and
version info into `susi.exe` and `susi-cli.exe` (via `rc.exe` from the Windows SDK; without it the
build only warns, `cargo xtask dist` fails). The GUI also uses the PNG as window icon and in the
About dialog.

`assets/mascot/susi-mascot.svg` is the cat top right in the main window: as drawn, it is the app
icon (a test checks this); hidden groups hold the alternative parts of the other poses (closed eyes,
flicked ears, moved whiskers, open mouth). The GUI renders the poses at run time (resvg) and
switches between them every 30 to 60 seconds; the meow with its speech bubble only answers a click
(`apps/susi/src/mascot.rs`). When the app icon changes, change the mascot as well.

### Test data (`testdata/`)

The integration tests run against synthetic fixtures that are part of the workspace:

| Directory | Content | Used by |
|-----------|---------|---------|
| `testdata/projects/demo-ui/`, `demo-settings/`, `demo-widget/` | Three JSON projects (`susi\demo.slp` and the JSON files under `assets\i18n`); `demo-ui` also references a source of `demo-widget` | scan/build tests (`crates/core/tests/ops.rs`), CLI test, headless GUI tests |
| `testdata/projects/wpf-resources/` | `Resources.slp`, `Resources.resx` and the German `Resources.de.resx` as built by Sisulizer | RESX build comparison |
| `testdata/projects/custom-data/` | `Strings.resx` with pictures, an icon, byte arrays and file references, German files for them, and what Sisulizer 4.0.374 made of it (`sisulizer/scan.slp`, `translated.slp`, `Strings.de.resx`) | [images and binary data](#images-and-binary-data) in core, CLI, GUI and MCP tests |
| `testdata/slp/` | 194 further `.slp` projects of all source types (VCL, .NET, Java, Qt, HTML, databases, ...) | `.slp` round trip (`crates/core/tests/samples.rs`) |

- The fixtures are fully anonymized: every word in texts, translations, comments, keys, names and paths was
  replaced by a pseudo word of the same length, case pattern and script (Latin, Cyrillic, Greek, CJK, Hangul,
  Arabic, ...), consistently across all files, so projects and their sources still match. Binary
  data (images, icons, hashes) was replaced by random bytes. Only the file format structure remains:
  element and attribute names, class names, enumeration values, numbers, dates, escapes, whitespace
  and line endings.
- The `.slp` round trip covers all 201 projects. Projects written by Sisulizer 4.0.353 or newer
  must be reproduced byte for byte; for older ones the output must be stable.
- The tests work on copies in a temporary directory; `testdata/` itself is never modified.
- The JSON projects intentionally reproduce typical drift: `demo-ui` is in sync, `demo-settings`
  lacks two keys added to its source after the last scan, and `demo-widget` is an old project whose
  source has been rewritten since. The tests expect exactly these differences (as Sisulizer reports them).
- `.gitattributes` excludes `testdata/` from line-ending conversion, because the files are
  compared byte for byte.

### Continuous integration and releases

`.github/workflows/ci.yml` runs on every push and pull request:

1. **test** – `cargo xtask ci` (rustfmt, clippy, all tests) on Windows, Linux and macOS;
   **user guide** – `cargo xtask help --check` (builds the guide, fails if the translation
   project `docs/user/susi-help.slp` is out of date with the pages);
   **VS Code extension** – `cargo xtask vscode` and the tests with VS Code on the desktop and in
   the browser.
2. **semantic-release** (pushes to `main` only, after all tests passed) – [semantic-release](https://semantic-release.gitbook.io/)
   derives the next version from the commit messages since the last `v*` tag
   ([Conventional Commits](https://www.conventionalcommits.org/)):

   | Commit message                                   | Release |
   |--------------------------------------------------|---------|
   | `fix: …`, `perf: …`                               | patch (0.2.0 → 0.2.1) |
   | `feat: …`                                         | minor (0.2.0 → 0.3.0) |
   | `feat!: …` or a `BREAKING CHANGE:` footer          | major (0.2.0 → 1.0.0) |
   | `chore:`, `docs:`, `ci:`, `test:`, `refactor:`, `style:`, `build:` | no release |

   For a release it prepends the notes to `CHANGELOG.md`, sets the version in `Cargo.toml` and
   `Cargo.lock` (`cargo xtask set-version`), commits these files as `chore(release): x.y.z [skip ci]`,
   creates the tag `vx.y.z` and a draft GitHub release.
3. **build** – checks out the tag and runs `cargo xtask dist` and `cargo xtask sbom` on each
   platform; the archives `susi-the-cat-x.y.z-windows-x64.zip`, `…-linux-x64.tar.gz` and
   `…-macos-arm64.tar.gz` (with `susi`, `susi-cli`, their SBOMs `susi.cdx.json` and
   `susi-cli.cdx.json`, the user guide in `help/`, `README.md`, `CHANGELOG.md` and a `.sha256`
   file each) are attached to the release, and the SBOMs also on their own
   (`susi-the-cat-x.y.z-<platform>-susi.cdx.json`, `…-susi-cli.cdx.json`). The VS Code extension
   is attached as `susi-the-cat-x.y.z.vsix`.
4. **publish** – publishes the draft once all files are attached.
   **VS Code Marketplace** – then publishes the attached `.vsix` in the Marketplace, if the
   repository variable `VSCODE_MARKETPLACE` is `true` (see below).
5. **online help** – deploys the user guide of the release to GitHub Pages
   (`https://mcpride.github.io/susi-the-cat/`). Requires *Settings › Pages › Source: GitHub
   Actions* once.

Notes:

- The release tooling is pinned in `package.json`/`package-lock.json` (Node.js ≥ 24.10). Local
  preview of the next version: `npm ci`, then `npx semantic-release --dry-run --no-ci` (needs a
  `GITHUB_TOKEN` with access to the repository).
- **SBOM**: [cargo-cyclonedx](https://github.com/CycloneDX/cyclonedx-rust-cargo) (pinned in the
  workflow) writes CycloneDX 1.6 JSON per application with the dependencies built for that platform
  (versions, licenses, package URLs, crates.io checksums, dependency graph). Build dependencies are
  listed with scope `excluded`, dev-dependencies and the release tooling are not included. The
  timestamp is the commit time (`SOURCE_DATE_EPOCH`), so the SBOM is reproducible. Tools such as
  syft, grype or Dependency-Track read it directly. (syft itself finds no dependencies in plain
  Rust executables and lists the whole workspace, npm tooling included, when scanning the sources.)
- The tag of the last release must exist (initially `v0.2.0`); without any `v*` tag semantic-release
  would start with 1.0.0.
- **VS Code Marketplace**: the job uses [trusted publishing](https://code.visualstudio.com/api/working-with-extensions/publishing-extension)
  instead of a token. Once: create the publisher `mcpride` in the
  [Marketplace management](https://marketplace.visualstudio.com/manage), upload the `.vsix` of a
  release there by hand, add a policy under *Trusted Publishing* (owner `mcpride`, repository
  `susi-the-cat`, workflow `ci.yml`, no environment) and set the repository variable
  `VSCODE_MARKETPLACE` to `true` (*Settings › Secrets and variables › Actions › Variables*). If the
  job fails, the release is still complete; correct the cause and re-run the failed job. The
  images of the store page are in `apps/vscode/images/` and are loaded from `main`.
- If `main` is a protected branch, the GitHub Actions bot must be allowed to push the release commit.
- The Linux and macOS builds are unsigned plain executables (no installer, no `.app` bundle). On macOS
  remove the quarantine flag after download: `xattr -d com.apple.quarantine susi susi-cli`.

---

## User interface (`susi`)

```powershell
.\susi [project.slp]
```

Operation follows Sisulizer:

- **Menus**: File, Edit, Search, View, Project, Validation, Column, Row, Translation, Tools,
  Help. Keyboard shortcuts: `Ctrl+S`, `Ctrl+O`, `Ctrl+N`, `Ctrl+F`, `F5` (scan),
  `F9` (build), `F1` (help). The current language is selected at the end of *View* (or by clicking a cell).
- **Help**: `F1` opens the [user guide](#user-guide-docsuser) page for the open dialog or the
  panel under the mouse pointer (in the output area its tab), in the user interface language: the
  guide shipped with the version (`help/` next to the executable), otherwise the online help.
  *Help › User guide* opens its start page.
- **Panels**: project tree, grid, filter bar and every tab of the output area are panels of a
  dock. Drag a tab into another panel or onto the edge of a panel to split it, drag the gap
  between panels to resize them, close a tab with its ×; the grid stays (its tab marks unsaved
  changes). *View* shows and hides the panels, *View › Reset panel layout* restores the default
  arrangement described below.
- **Project tree** (left): "All", with the sources and their nodes below. The context menu offers
  properties, scanning/building a single source, setting the status of all rows of a node and
  "Remove source".
- **Translation grid** (center):
  - Columns for context, status, original and one column per language (or only the selected
    language with its comment). Context and original have a lavender background, problem cells
    a pink one.
  - "Translated on" shows when the translation of the selected language was last edited; its
    tooltip also shows when the row was created and when its original changed (*View* toggles
    the column).
  - Sorting: clicking the header of "Translated on" cycles through newest first → oldest first →
    unsorted (document order); rows without a translation date stay at the end. Clicking
    "Context" cycles through A–Z → Z–A → unsorted. An arrow marks the sorted column.
  - A colored bar shows the translation status, a triangle indicates a comment, a camera
    a [screenshot](#screenshots).
  - The grid scrolls horizontally and vertically; the header row stays fixed. Resize columns by
    dragging the separator in the column header; a double-click resets the width.
  - In-cell editing: `F2`/`Enter` or double-click; `Enter` accepts and moves to the next row,
    `Esc` cancels. Double-clicking multi-line text opens it in the Editor tab.
  - Editing changes the status *Not translated*, *Best guess* or *Auto translated* to
    *Translated*.
  - Row and column commands have the same names and order: *Status*, *Copy from* (a submenu with
    *Original* and the other project languages, e.g. to fill `de-CH` from `de`) and *Clear
    translation*. The row commands (menus *Row* and *Edit*, context menu of a cell) change the
    selected cell. The column commands (menu *Column* for the current language, or right-click the
    header of a language or status column) change the visible rows: copying opens a dialog
    (empty cells only, or also overwriting translations), clearing asks for confirmation. Copying
    skips rows marked "Do not translate", excluded rows and rows without text to copy, and
    changes the status like editing; clearing also removes the translation comments.
- **Filter** (right): translation status, row status (new, modified, unused, in use), date,
  marked, locked, with/without screenshot and text. When a filter is active, the notice "Special filters on!" appears.
  See [Reviewing recent changes](#reviewing-recent-changes).
- **Bottom tabs**:
  - Output, Validation (a click jumps to the cell), Search (including "Use as filter"),
    Statistics and Comments.
  - The lists in Output, Validation, Search and Comments scroll horizontally like the grid, and
    their columns can be resized the same way (widths last until the program is closed).
  - Editor: original, translation, comments, properties and translation memory suggestions with
    "Apply", and a DeepL suggestion on request (see [Machine translation](#machine-translation-deepl)).
    For pictures and binary data: both pictures (or a hex dump) with *Load…*, *Link to
    file…*, *Remove file link* and *Save as…*, see [Images and binary data](#images-and-binary-data).
  - Screenshots: the screenshots of the selected row with its marked area, see
    [Screenshots](#screenshots).
- **Dialogs**: Languages, Add source, Source properties (write method, output pattern, excluded
  data types of RESX sources),
  Row properties, Export and Import (tabs *Options* and, for Excel, CSV and text files,
  *Columns*), Translate with translation memory, Translate with DeepL,
  Translate with chat assistant,
  Pseudo translation, Screenshots, Options (tabs *General* and *Translation providers*).

Unsaved changes are prompted for when closing, opening or creating a project.

When another program changes the open `.slp` (Sisulizer working on it in parallel, `susi-cli`,
an AI agent through `susi-cli mcp`, git), Susi notices it within about two seconds and asks
whether to reload it: *Reload* keeps the language, filter, tree node and selected row; with
unsaved changes it warns that they will be lost (*Discard changes and reload*). *Don't reload*
keeps the open project until the file changes again. A file rewritten with the same content and
Susi's own saves do not ask.

### Reviewing recent changes

Like Sisulizer, Susi stores three timestamps (local time) in the `.slp` file:

| Timestamp | Set when | Date filter (`-datetype:`) |
|-----------|----------|----------------------------|
| Row created | a scan finds a new string | `created` |
| Original changed | a scan finds a changed original text | `changed` |
| Translation date (per language) | a translation is edited, imported, translated from the TM or pseudo translated | `translated` |

The date filter shows rows whose selected timestamp (or any of them) lies in a period:
*Today*, *Last 7 days*, *Last 30 days* or *Period…* with "From"/"To" (e.g. `2026-11-01`,
`01.11.2026 14:30`, `today`, `yesterday`, `7d`, `12h`; a date without time covers the whole day).
Translation dates are only checked for the shown languages (single-language view: the selected
one). The same filter is available in the CLI (`export`, `validate`, `report`) and in the MCP tool
`list_rows`:

```powershell
# Excel file with all German translations of the last 7 days for review
susi-cli export Review.xlsx -lang:de -since:7d -datetype:translated app.slp
# Strings that are new since a release
susi-cli export New.xlsx -since:2026-11-01 -datetype:created app.slp
```

Deleted translations and earlier texts leave no trace in the project; to compare with an older
state, compare the `.slp` file with its version in the source control.

---

## User interface language (English/German)

GUI and CLI are available in English and German. English is the default and fallback language.

- **GUI**: *Tools → User interface language* or *Tools → Options…*: "Automatic (system language)",
  "English" or "Deutsch". The change takes effect immediately and is stored in `settings.json`
  (`ui_language`). Automatic means: `SUSI_LANG`, otherwise the system language, otherwise English.
- **CLI**: precedence is `-uilang:de|en|auto` (also `--uilang=de`) → environment variable
  `SUSI_LANG` → GUI setting → system language → English. For build pipelines a fixed language is
  recommended, e.g. `-uilang:en`.
- **MCP** always answers in English.
- **Exchange files** (Excel/CSV/text) get column headers, status names and the worksheet name in
  one of the user interface languages. In the GUI the export dialog sets it (*Language of column
  headers and status values*): English by default, otherwise another language or the one of the
  user interface. The choice is remembered in `settings.json` (`export_label_language`: a code
  such as `de`, or `ui` for the user interface language). In the CLI `-uilang:` decides. On
  import, headers and status names are recognized in every user interface language, regardless
  of the current one.

Texts are written in English in the code and serve as keys. The catalogs
`crates/core/src/i18n/de-*.tsv` (`core`, `cli`, `gui`) contain one entry per line:
`context<TAB>English<TAB>translation`. If an entry is missing, the English text is shown.
`cargo test -p susi-core i18n` checks that every translatable text has an entry, that no entry is
orphaned and that the `{placeholders}` match.

To add another language, create `xx-*.tsv` and register it in `LANGUAGES` in
`crates/core/src/i18n.rs`.

### Translating Susi

Susi maintains its own catalogs: `crates/core/src/i18n/susi-i18n.slp` has the four German
catalogs as TSV sources (original language English, see [TSV catalogs](#tsv-catalogs)).
`cargo test -p susi-core i18n` checks that the project covers all catalogs and that building it
reproduces them byte for byte.

- **New or changed texts**: add/change the line in `de-*.tsv` (with or without German translation),
  then `susi-cli scan crates\core\src\i18n\susi-i18n.slp`. The scan takes over German translations
  into empty cells. Translate the remaining rows in Susi and build (*Project → Build* or
  `susi-cli create crates\core\src\i18n\susi-i18n.slp`).
- **Changed translations**: edit them in Susi and build; the project is authoritative.
- **New language** (e.g. French): add it to the project and build. The output pattern
  `<iso>-core.<ext>` creates `fr-core.tsv` etc.; register the files in `LANGUAGES`.

---

## Command line (`susi-cli`, SlMake compatible)

```
susi-cli <tasks> project.slp [-q] [-a] [-w] [-e] [-h]
```

| Task | SlMake | Description |
|------|--------|-------------|
| `add [file]` | – | Add a source (.json/.resx/.resw/.po/.pot/.tsv/.properties/Android .xml/.arb/Qt .ts/`_locales/<lang>/messages.json`/Markdown .md/AsciiDoc .adoc, wildcards allowed); creates the project if needed. `-type:json\|resx\|po\|tsv\|properties\|android\|arb\|webext\|ts\|md\|adoc` checks the type; `-dialect:gfm\|mdbook\|commonmark` sets the dialect of Markdown sources |
| `scan` | `scan` | Scan sources |
| `create` (`build`, `make`) | `create` | Create localized files (default task) |
| `export [file]` | `export` | Export to `.xlsx`, `.csv`, `.txt`, `.xlf`, `.tmx` |
| `import [file]` | `import` | Import from the same formats |
| `translate` | `translate` | Translate using the translation memory or [DeepL](#machine-translation-deepl) (`-engine:tm`, `deepl` or `tm,deepl`) |
| `savetotm` | – | Save translations to the TM |
| `duplicate` | `duplicate` | Translate duplicate strings |
| `copy` | – | Copy the original or another language (`-from:`) into the `-lang:` languages, e.g. `de-CH` from `de`; empty cells only unless `-overwrite` (GUI: *Copy from*) |
| `validate` | `validate` | Validate translations |
| `report [file]` | `report` | Report (`.html`, `.txt`, `.json`, otherwise stdout) |
| `remove` | `remove` | Remove unused rows |
| `fillpseudo` / `removepseudo` | same | Pseudo translation |
| `info` | – | Languages, sources, progress, pictures and binary data, screenshots |
| `mcp` | – | Start the MCP server |
| `screenshot [action]` | – | Manage [screenshots](#screenshots): `list`, `add`, `link`, `unlink`, `remove`, `prune`, `refresh`, `import` (manifest of UI tests) |
| `deepl [action]` | – | DeepL API key and account: `status` (default), `login`, `logout`, `languages`; needs no project |

Important options are `-lang:de;fr`, `-status:…`, `-include:` and `-exclude:` (sources),
`-since:`, `-until:` and `-datetype:` (date filter, see
[Reviewing recent changes](#reviewing-recent-changes)),
`-overwrite`, `-from:` (copy), `-tm:[file]`, `-fuzzy:N`, `-engine:`, `-formality:` (translate), `-screenshots:auto|none|link|embed` (export), `-nosave`
and `-forcesave`. Instead of `-opt:value`,
`--opt=value` is accepted as well. `-uilang:en|de` selects the output language. `susi-cli <task> -h`
prints help for a task.

**Exit codes**:

- With `-w`: `2` on errors, `1` on warnings, otherwise `0`.
- Without `-w`: `1` on errors, otherwise `0`.
- Excluded validation findings do not count (see *Excluded findings* below).

Pipeline example:

```powershell
susi-cli scan create -w app.slp
susi-cli copy -from:de -lang:de-CH create -lang:de-CH app.slp
susi-cli validate -lang:de -w app.slp
susi-cli export open.xlsx -lang:de;fr -status:untranslated app.slp
```

**Checks** of `validate` (`-check:a;b`, default: all except `missing`; GUI: *Validation*):

| Keyword | Checks | Severity |
|---|---|---|
| `missing` | Untranslated rows | Warning |
| `format` | Placeholders: .NET `{0}`/`{name}`, i18next `{{x}}`, printf `%s`, Qt `%1`/`%L1`/`%n`, WebExtension `$NAME$`; ICU messages by their arguments (`{count, plural}`) | Error |
| `tags` | Markup tags (`<b>`, `</b>`); line breaks (`<br>`, `<br/>`, `<wbr>`) are not compared, as a translation may break a long text in other places | Error |
| `whitespace`, `newline` | Leading/trailing spaces, line breaks | Warning |
| `period`, `colon`, `exclamation`, `question` | End punctuation (including full-width and Spanish forms) | Warning |
| `length` | Maximum number of characters of the row | Error |
| `allspaces` | Translation consists of spaces only | Error |
| `hotkey` | Number of `&` mnemonics | Warning |
| `duplicate` | The same original translated differently | Warning |
| `control` | Control characters such as DEL in originals and translations | Error |
| `icu` | ICU MessageFormat syntax of translations and of originals that use it: braces, the mandatory `other` case, plural categories (a translated `eins{…}`), argument types | Error |
| `icucases` | ICU plural forms the target language needs (CLDR, e.g. Polish `few` and `many`; `=1` counts as `one`) and the select cases of the original | Warning |
| `screenshot` | Linked screenshot image missing | Warning |
| `data` | Pictures and binary data: linked file missing, picture translation of another format or size, translation of a picture that is no picture | Warning |

**Excluded findings** (false positives): a finding excluded in the GUI (context menu of the
validation results › *Exclude*) or in Sisulizer (*Validation › Exclude*) is no longer reported.
`validate` neither counts it for the exit code nor writes it to the JUnit report, and prints only
how many findings were excluded. An exclusion applies to one check of one row in all languages
and ends when the row's original changes. The exclusions are stored like Sisulizer stores them,
in the desktop file next to the project (`app.slp` → `app.sds`,
`<validator>/<original|translation>/<excludedvalidations>`), so commit that file with the project.
Checks that Sisulizer does not have are stored under class names of the form `TSusi…Validation`.

**Test reports in GitLab CI**: `validate -junit:file` also writes the result to a
[JUnit XML report](https://docs.gitlab.com/ci/testing/unit_test_reports/). Errors become failed
tests, with `-w` warnings as well (the same rule as for the exit code); without findings the file
is still written, without tests. Each finding is a test case named `[language] context: check`
in a suite per source, with the message, the original and the translation as failure text.
GitLab shows them in the merge request and in the pipeline's *Tests* tab:

```yaml
susi-validate:
  stage: test
  script:
    - susi-cli validate -junit:susi-junit.xml -w l10n/app.slp
  artifacts:
    when: always
    reports:
      junit: susi-junit.xml
```

SlMake options without an equivalent in susi (e.g. `-ignorecase`) are ignored with a notice.
Unsupported tasks and translation engines (`-engine:` other than `tm` and `deepl`) abort with an
error message.

---

## MCP interface for AI agents

Configuration, e.g. in VS Code `mcp.json` or in the Copilot CLI:

```json
{ "servers": { "susi": { "command": "susi-cli", "args": ["mcp"] } } }
```

Optionally a project is opened right away: `"args": ["mcp", "C:\\path\\app.slp"]`.

Tools (33):

- `open_project`, `create_project`, `save_project`, `project_info`
- `list_rows` (filters including the date range `since`/`until`/`date_field` and
  `has_screenshot`, paging; rows carry their created/changed and translation dates and their
  screenshots), `get_row`
- `get_screenshot` (the image itself plus the rows it shows), `attach_screenshot`,
  `detach_screenshot` (see [Screenshots](#screenshots))
- `set_translations` (batch; default status *Auto translated*), `set_status`,
  `set_row_properties`
- `copy_translations` (the original or another language into one language, for all rows, a
  source or given keys, without passing the texts through the agent; like *Copy from* in the GUI)
- `get_picture` (a picture row as image content), `load_translation_file` (translation of a
  picture or binary row from a file, linked by default; see [Images and binary data](#images-and-binary-data))
- `add_language`, `add_source` (with `dialect` for Markdown files), `scan`, `build`
- `validate`, `statistics`
- `tm_translate`, `tm_lookup`, `tm_save`
- `deepl_translate` (rows, languages, `overwrite`, `formality`, `glossary`, `use_comments`),
  `deepl_usage` (see [Machine translation](#machine-translation-deepl))
- `export`, `import`, `fill_pseudo`
- `workflow_status`, `workflow_list`, `workflow_select`, `workflow_fetch`, `workflow_save`,
  `workflow_publish` (see [Git workflow](#git-workflow-gitlab-github))

A typical agent workflow:

1. `open_project`
2. `list_rows` with status "untranslated"
3. `set_translations`
4. `validate`
5. `save_project`

A human then reviews the translations in the GUI and sets them to *Translated* or *Complete*.

If another program (such as the GUI) has saved the project since the agent opened it, `save_project`
and `workflow_save` refuse to overwrite it. The agent then opens the project again and repeats its
changes.

---

## Machine translation (DeepL)

Susi translates cells with the [DeepL API](https://developers.deepl.com/) (crate `susi-deepl`),
in the GUI, on the command line (`translate -engine:deepl`) and over MCP (`deepl_translate`). In
the GUI:

- *Translation › Translate with DeepL…* (toolbar 🌐 DeepL): dialog for all rows or the rows of the
  view, the current language (default) or all languages, with a preview of cells and characters.
- *Column › Translate with DeepL…* and the context menu of a column header: the same dialog for
  the visible rows of that column.
- *Row › Translate with DeepL* and the context menu of a cell: translates the selected cells of
  the current language at once, replacing existing translations (like *Copy from*), with the
  formality, glossary and context choices of the last dialog.
- Text editor: *Suggest a translation* for the edited cell, *Apply* takes it over.
- *Tools › Options…*, tab *Translation providers*, group *DeepL*: API key and endpoint.

**API key.** DeepL API Free (keys ending in `:fx`, server `api-free.deepl.com`) or Pro
(`api.deepl.com`). The key is never written to a file of Susi. It comes from the environment
variable `DEEPL_AUTH_KEY` (build servers) or from git's credential helper (Windows Credential
Manager), where the options or `susi-cli deepl login` store it after DeepL has accepted it.
`susi-cli deepl status` shows the key in use (shortened) and the characters used, `deepl logout`
removes the stored key.

**Endpoint.** The option *Endpoint* (`settings.json`: `deepl.endpoint`) or the environment
variable `SUSI_DEEPL_URL` (takes precedence) selects another server, e.g. a regional endpoint or a
proxy; a trailing `/v2` is removed. With such an endpoint and no key, requests are sent without
`Authorization` header (a proxy that adds the key, a DeepL-compatible server); a 403 answer is
then reported as a missing key. DeepL's own servers always need a key.

**What is sent.** Only untranslated cells (with `-overwrite` / *Replace existing translations* all),
skipping rows marked *Do not translate*, excluded rows, pictures, binary data and pseudo languages.
An equal original is sent once per language, in requests of up to 50 texts. Optionally the row
comment is sent as `context` (not billed; a commented row then gets its own request). With
`-engine:tm,deepl` (GUI: *Take exact matches of the translation memory first*) exact TM matches
are taken first and only the rest goes to DeepL. For gettext (PO) sources the header fields
(`Last-Translator`, `Language-Team`) are not sent, the context contains the `msgctxt` and, for a
plural row, the form and the numbers the target language uses it for (`po::plural_row_numbers`);
plural rows the target language does not use are left out, and rows of different forms or
contexts are never merged.

**Protection.** Texts are sent as XML (`tag_handling=xml`): placeholders (`{0}`, `{name}`,
`{{x}}`, `%s`, `%1$d`, `%(name)s`, Qt `%1`/`%L1`/`%n`, `$NAME$`, `${x}`), escape sequences,
entities and single tags become `<x id="N"/>`, tag pairs `<g id="N">…</g>`; leading/trailing white
space is re-applied from the original. `&` hotkeys of RESX, Qt TS and other Sisulizer sources are
removed and set again before the same letter of the translation (`&&` stays). ICU messages with
`plural`/`select` arguments are not sent (DeepL would translate their keywords).

**Results.** *Auto translated*; *Best guess* when a protected part is missing or doubled or the
number of line breaks differs; answers with unknown tags are discarded. Language variants come
from DeepL's language list (`en` → `en-US`, other English regions → `en-GB`, `pt` → `pt-PT`,
`zh`/`zh-CN` → `zh-Hans`, `zh-TW`/`zh.tra` → `zh-Hant`, Latin American Spanish → `es-419`,
`de-CH` → `de` with `ß` → `ss`); unsupported languages are reported and skipped.

```powershell
susi-cli deepl login                                    # asks for the key, checks and stores it
susi-cli translate -engine:tm,deepl -lang:de,fr app.slp
susi-cli translate -engine:deepl -formality:less -glossary:<id> -lang:de app.slp
$env:DEEPL_AUTH_KEY = "…"; susi-cli translate -engine:deepl app.slp   # CI
```

| Option | Meaning |
|---|---|
| `-engine:S` | `tm` (default), `deepl`, `tm,deepl` |
| `-formality:S` | `default`, `more` (formal), `less` (informal); sent as `prefer_more`/`prefer_less`, so languages without formality are translated normally |
| `-glossary:ID` | Id of a DeepL glossary |
| `-context:B` | Send row comments as context (`true`/`false`) |

Without these options the CLI uses the last choices of the GUI dialog (`settings.json`,
`deepl`). Requests are repeated with growing pauses while DeepL answers 429 or 5xx; 403 (key)
and 456 (quota) stop the translation, translations already received are kept.

### Chat assistant (copy and paste)

Without any API, a chat assistant such as Microsoft 365 Copilot Chat translates the same cells
(*Translation › Translate with chat assistant…*, *Column › Translate with chat assistant…*;
module `susi_deepl::chat`, GUI only):

- The dialog chooses the cells like the DeepL dialog (plus *Characters per prompt*, default 6000)
  and splits them into prompts per language pair. *1. Copy prompt* puts a prompt with rules and a
  JSON list `[{"id", "text", "context"}]` on the clipboard; placeholders and tags are protected as
  for DeepL, with single quotes (`<x id='0'/>`) so they need no escaping in JSON.
- The user pastes the answer into the dialog; *3. Take over answer* writes the translations at once
  (*Auto translated*, *Best guess* when a placeholder is missing or doubled). Answers with an
  unknown tag are not taken over and asked for again in the next prompt.
- Answers are HTML-decoded first (Microsoft 365 Copilot writes `&lt;x id='0'/&gt;`); then only the
  tags of the prompt, in any quotes, are tags, every other `<`, `>`, `&` is text. The prompt shows
  the texts plain (no `&amp;`).
- Every JSON object of the pasted text is read on its own: explanations, code fences and cut-off
  lists do not matter. Ids are unique in the whole translation, so answers may be pasted in any
  order and more than once; if an id occurs several times (prompt copied along), the last counts.
- While prompts are exchanged, a click beside the dialog or `Esc` does not close it.

---

## Git workflow (GitLab, GitHub)

Translators work in a git working copy without knowing git: a developer prepares the working
copy once, and Susi then offers three plain-language actions (GUI menu and toolbar *Workflow*,
`susi-cli workflow`, MCP tools `workflow_*`). It is the workflow of
[Rudi](https://github.com/mcpride/rudi-git) (crates `rudi-git`, `rudi-git-native`) for the files of
a translation project; a repository set up for Susi works with Rudi, too, and vice versa:

| Action                                 | What happens                                                                                                                                   |
|----------------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------|
| **Get translation project**            | `git fetch`, check out the latest commit of the default branch (the base branch of the [workflow](#several-workflows)), clean up. Uncommitted changes go to `git stash`, local commits to a backup branch. |
| **Save changes**                       | Build (optional), save the project, create a personal branch (`l10n/{user}/{date}`) when on the default branch, commit the project files and push. |
| **Prepare publication**                | Create or update a GitLab merge request or GitHub pull request with reviewers (configured names or previous committers).                       |

The status bar shows the state (*Up to date*, *Update available*, *Changes not saved on the server*,
*Saved, not published*, *In review*, *Published*, *Fixed version*) and a hint for the next step;
clicking it asks the server. The last known merge request per branch is remembered in
`.git/susi/merge-requests.json`, so *In review* also shows offline and after further saves.
*Advanced settings* in the dialogs allow another branch, a specific
commit/tag (read-only), another target branch, the commit prefix and CI skipping.

Only the `.slp` file, the sources and outputs referenced by the project, its screenshots and
`content.paths` are committed – never other changes in the working copy. (Rudi, which knows no
projects, saves the files of `content.paths`, without it all changed files.)

*Get translation project* sets submodules that are checked out to the version the project uses, so
they do not show up as changes. A submodule with commits that are not on its server is left alone,
with a warning.

### Setup (developer)

1. Clone the repository, then `susi-cli workflow init app.slp` creates `.config/rudi.toml`;
   adjust and commit it **to the default branch**. The workflow is active when this file (or the working
   copy file below) exists. If the version checked out by *Get translation project* lacks the file,
   it is kept as an uncommitted file and the status warns about it.
2. Susi runs `git` from the `PATH`: on Windows, install Git for Windows with the option *Git from
   the command line and also from 3rd-party software*. Without git, Susi reports it for working
   copies with a workflow configuration (GUI: tab *Output*). Configure git for the translator:
   `git config --global user.name/user.email` and a credential
   helper (`git config --global credential.helper manager` on Windows). For working copies owned by
   another user: `git config --global --add safe.directory <path>`.
3. Create an access token and store it with *Workflow → Sign in to the server…* or
   `susi-cli workflow login app.slp` (reads stdin); a token the server rejects is not kept:
   - **GitLab**: personal access token with the scope `api` (role Developer or higher).
   - **GitHub**: fine-grained personal access token for the repository with the repository
     permissions *Contents* and *Pull requests* (read and write), or a classic token with the
     scope `repo`. Organizations with SAML single sign-on require the token to be authorized for
     the organization. Alternatively `token = "credential"` uses the login of git itself (Git
     Credential Manager signs in to GitHub with a token that may call the API).

### Configuration

Three TOML files with the same structure are merged (later files win):

1. user defaults: `%APPDATA%\susi\workflow.toml`,
2. repository: `.config/rudi.toml` (checked in, shared by the team and with Rudi); if it does not
   exist, `.susi/workflow.toml` of older versions of Susi – never both,
3. working copy: `.git/susi/workflow.local.toml` (inside `.git`, can never be committed).

```toml
[forge]
provider = "auto"          # auto (github.com: github, otherwise gitlab) | gitlab | github | none (git only)
# url = "https://gitlab.example.com"   # default: derived from the remote URL
# project = "group/app"    # GitHub: owner/repo
token = "auto"             # auto | env:VARIABLE | credential | credential:<user> | none

[git]
remote = "origin"
# default_branch = "main"  # default: the remote's default branch
branch_pattern = "l10n/{user}/{date}"   # placeholders {user} {date} {time} {project}

[content]
# paths = ["docs/i18n"]    # further files saved together with the project (patterns like in .gitignore)
# exclude = ["*.bak"]      # never saved

[save]
message = "Update translations ({project})"
semantic_prefix = "fix"    # fix = patch release, feat = minor release, chore = no release, "" = none
ci_skip = false            # GitLab: push option ci.skip, GitHub and others: "[skip ci]" in the message
build = true               # build the localized files before saving (only Susi)

[publish]
title = "Translations: {project} ({user}, {date})"
description = "Translations updated with Susi."
reviewers = []             # user names (GitHub teams: org/team)
assign_as = "reviewers"    # reviewers | assignees | both (GitHub teams can only review)
offer_committers = true
squash = false             # GitLab only (GitHub: repository settings)
remove_source_branch = true
```

`git.paths` of older configurations (files and folders) still works. Settings the file leaves out
have Susi's defaults in Susi and Rudi's in Rudi, e.g. the commit message and the branch pattern;
Rudi does not know the placeholder `{project}`.

### Several workflows

Named workflows (`[workflows.<id>]`) override some of these settings, e.g. to translate on another
base branch than the developers, or only to correct texts during a release phase:

```toml
[workflows.translations]
label = "Translations"
git.default_branch = "develop"

[workflows.rc]
label = "Release 2.4 – corrections only"
description = "Only corrections for the release. New texts go into \"Translations\"."
git.default_branch = "rc/2.4"
```

Which one Susi uses, in this order:

1. the workflow the user chose for this working copy, also the standard one,
2. the workflow with the id `translations`, if it exists and is not `hidden`,
3. the standard workflow (the settings outside of `[workflows]`).

So a developer who adds `[workflows.translations]` needs no action of the translators. Rudi does not
have this convention: it starts with the standard workflow.

- *Get translation project* shows a selection box as soon as there is a choice. The choice is stored
  in `.git/susi/workflow.local.toml` (`workflow = "rc"`, or `"standard"`) when getting the project
  worked. Keeping the preselected workflow stores nothing.
- A personal branch keeps the workflow it was started with, and changes go back to its base branch.
  Choosing another workflow takes effect with the next *Get translation project*.
- With named workflows, the status bar shows the active one, and its tooltip the one the next
  *Get translation project* switches to.

All settings of named workflows are described in the
[documentation of Rudi](https://github.com/mcpride/rudi-git/blob/main/docs/concept-named-workflows.md).

`publish.assign_as` decides how the people chosen in *Prepare publication* (`reviewers`, the
dialog, `-reviewer:`) are entered in the merge request: as **reviewers** (default), as
**assignees** (for teams that work with assignees) or as **both**. When a merge request is
updated, only the configured role changes; the other one stays as it is. GitLab Free keeps only
one reviewer and one assignee per merge request.

### GitHub

With `provider = "auto"` (the default), remotes on `github.com` and GitHub Enterprise Cloud
(`*.ghe.com`) use GitHub; GitHub Enterprise Server needs `provider = "github"` and, if the remote
URL does not show it, `url = "https://github.example.com"` (API: `<url>/api/v3`).

- Pull requests take the place of merge requests (`#12` instead of `!12`); the dialogs and
  messages use GitHub's terms.
- Reviewers are user logins or teams written as `org/team`. Users are checked against the
  repository's collaborators before the pull request is created; the author cannot review their
  own pull request and is left out. Reviewer candidates are the collaborators (or, without push
  access to that list, the users who can be assigned).
- Assignees (`assign_as = "assignees"` or `"both"`) are users only; the author may be assigned. With
  `"both"`, teams are requested as reviewers and not assigned; with `"assignees"`, a team is
  rejected before the pull request is created.
- Squashing and deleting the branch after merging are no per-pull-request settings on GitHub:
  they are chosen when merging and configured in the repository settings (*Automatically
  delete head branches*), so the dialog does not offer them.
- *Skip the CI pipeline* writes `[skip ci]` into the commit message, which GitHub Actions honors.

**Secrets**: configuration files only hold *references* to the token. Values that look like a token
(`glpat-…`, `ghp_…`, `github_pat_…`) are rejected. `auto` uses the environment variable `SUSI_FORGE_TOKEN`, then the
token stored with git's credential helper (Windows Credential Manager); `credential` uses the git
credentials themselves.

### Command line and MCP

```powershell
susi-cli workflow status -online app.slp
susi-cli workflow fetch app.slp
susi-cli workflow workflows app.slp                 # list the workflows (* = selected)
susi-cli workflow fetch -workflow:rc app.slp        # change to a workflow and get the project
susi-cli workflow select -workflow:standard app.slp # only store the choice
susi-cli workflow save -message:"Spanish texts" -prefix:feat app.slp
susi-cli workflow save publish -reviewer:anna app.slp
```

MCP: `workflow_status`, `workflow_list`, `workflow_select`, `workflow_fetch` (optionally with another
`workflow`; refuses to discard unsaved changes unless `discard_changes`), `workflow_save`, `workflow_publish`. On the command line and in the
GUI, git may open the sign-in window of Git Credential Manager when it contacts the server; the MCP
server never does.

---

## Screenshots

Screenshots show translators where a text appears, how much space it has and what it refers to.
A screenshot is linked to one or more rows, optionally with the area where the text appears.

**Storage.** Screenshots are kept next to the project, never in the `.slp`: Sisulizer drops
unknown content when it saves a project, and embedded images would bloat the file.

```
app.slp
app.files/
  screenshots.json             screenshots and their links
  screenshots/
    login-dialog.3f9a2c1d.png
```

Image names contain the first characters of the SHA-256 hash of the content, so an unchanged
image is never copied twice and git sees a replaced image as a new file. The folder is saved
together with the project (also by the [git workflow](#git-workflow-gitlab-github)), and
*Save as* copies it to the new name.

```json
{
  "version": 1,
  "screenshots": [
    {
      "id": "login-dialog",
      "file": "login-dialog.3f9a2c1d.png",
      "title": "Login dialog",
      "width": 1280, "height": 800,
      "created": "20261118101500",
      "origin": "../ui-tests/out/login.png",
      "origin_hash": "3f9a2c1d…",
      "links": [
        { "source": "src\\assets\\i18n\\en.json", "key": "en.json/LOGIN.TITLE", "area": [120, 40, 260, 24] }
      ]
    }
  ]
}
```

- `key` is the context of a row (as in the *Context* column and in exchange files) or a row id;
  the wildcards `*` and `?` select several rows. `source` restricts the key to one source.
- `area` is `[x, y, width, height]` in image pixels.
- `origin` is the file the image was taken from; *Refresh* (`screenshot refresh`) reads changed
  origin files again, the links stay.
- Links to rows that no longer exist (for example after *Remove unused rows*) are shown as
  orphaned; *Clean up* (`screenshot prune`) removes them and unused image files.

**User interface.** The *Screenshots* tab shows the screenshots of the selected row with its area
highlighted (the areas of other rows faintly). Images are added with *Add…*, by pasting
(`Ctrl+V`) or by dropping image files on the window; *Mark area* lets you drag a rectangle over
the image. The context menus of rows and tree nodes add a screenshot to the row, the view or a
node. *Project → Screenshots…* lists all screenshots with title, size and links. A new project
must be saved before it can have screenshots.

**UI tests.** UI tests (e.g. Playwright) can write a manifest with the schema of
`screenshots.json`; `file` is relative to the manifest and is the only required field:

```json
{ "screenshots": [
  { "id": "login", "file": "login.png", "title": "Login dialog",
    "links": [ { "key": "*LOGIN.TITLE", "area": [120, 40, 260, 24] } ] } ] }
```

```powershell
susi-cli screenshot import ui-tests\out\screenshots.json -prune app.slp
```

The import adds or replaces the listed screenshots (importing the same manifest again changes
nothing); `-prune` removes the screenshots that are missing in the manifest. Further actions:
`susi-cli screenshot -h`.

**Export.** Screenshots of the exported rows are included (`-screenshots:`, export dialog):

| Format    | `auto` (default)                                                                                                       | `link`                                                       |
|-----------|------------------------------------------------------------------------------------------------------------------------|--------------------------------------------------------------|
| Excel     | Second worksheet *Screenshots*: each image once with numbered frames around the marked areas and a table *No. / Context / Original*; the *Screenshot* column links to it (`embed`) | *Screenshot* column with links to the images copied to `<name>_screenshots/` |
| CSV, TXT  | *Screenshot* column with relative paths of the images copied to `<name>_screenshots/`                                  | same                                                         |
| XLIFF 1.2 | `<context-group purpose="information">` per trans-unit with `x-screenshot` (path) and `x-screenshot-area`; images copied | same                                                         |
| TMX       | –                                                                                                                      | –                                                            |

`none` turns screenshots off. The import ignores the screenshot column and the second worksheet.

**MCP and validation.** `list_rows` and `get_row` return `screenshots: [{id, title, area}]`, and
`get_screenshot` returns the image itself, so AI agents can look at it before translating. The
validation check `screenshot` reports rows whose screenshot image is missing.

---

## Images and binary data

Like Sisulizer (*Custom Data*), Susi localizes pictures and other binary data of `.resx` files and
shows and translates the picture and binary rows of Sisulizer projects of any source type.

**What a scan finds** (verified against Sisulizer 4.0.374, fixture `testdata/projects/custom-data/`):

| RESX entry | Row |
|---|---|
| String, `ResXFileRef` to a text file (`System.String;…;utf-8`) | Text row with the text (file content) |
| Embedded byte array (`bytearray.base64`: bitmap, icon, `byte[]`) or `ResXFileRef` to another file, whose content is a PNG, JPEG, GIF, BMP, ICO or CUR picture | Picture: `TImageDataNode` with a `TPictureRow` |
| The same with other content | Binary data: `TBinaryDataNode` with a `TBinaryRow` |

- The format is detected by the content, as Sisulizer does for .NET resources; there is no format
  choice per resource (Sisulizer offers it only for Windows resources and database fields and
  discards it for .NET resources). XML and HTML data, which Sisulizer splits into texts, are
  plain binary data in Susi; such nodes of Sisulizer projects are kept untouched.
- Pictures are stored as hex in the `.slp` like Sisulizer does (lines ending in column 78),
  binary data only as a fingerprint (`thumbnail`: first 8 and last 3 bytes); Susi reads the
  original of binary data from the `.resx` when it is shown or saved. A changed original marks
  the row *Changed* and its translations *For review*.
- *Source properties → Excluded data types* (`excludeddatatypes`) skips pictures, binary data or
  text files on the next scan; rows no longer scanned become unused.

**Translating.** The editor tab shows the original and the translation (pictures, otherwise a
hex dump). *Load…* takes a file as translation, *Link to file…* also keeps it linked
(Sisulizer: *Row | Link to File*): a changed linked file is read again when the project is
opened, scanned or built (GUI, CLI, MCP). Susi compares the content, not the file date, so a git
checkout changes nothing. *Save as…* saves the original or the translation, e.g. as a template
for a localized picture. Translations are stored in Sisulizer's form, as hex in `<lang>` plus
`filename` (relative to the project) and `filedate` when linked, so Sisulizer loads and builds
them. Linked files are saved together with the project by the
[git workflow](#git-workflow-gitlab-github). The validation check `data` reports missing linked
files and picture translations with another format or size than the original.

**Building.** A localized `.resx` contains the translated entries only (like Sisulizer's
satellite files): pictures and binary data embedded as byte arrays (also for former file
references, with the type of the reference), text file references as strings. Unlike Sisulizer,
Susi always writes the `mimetype` of embedded data (Sisulizer omits it for former `byte[]` file
references, which .NET then cannot read).

CLI: `scan` and `create` read changed linked files first, `info` counts the pictures and binary
rows. MCP: rows with `data` instead of text, `get_picture` (the picture as image content) and
`load_translation_file`.

## Files and formats

- **Project**: Susi/Sisulizer `.slp` (XML). Unknown elements and attributes are preserved on save.
  A backup `*.~slp` is created before saving.
- **Output**:
  - RESX by default `<body>.<net>.<ext>` (e.g. `Strings.de-DE.resx`), JSON `<sl>\<file>`,
    PO `<iso>\<body>.po` (e.g. `de\messages.po`, with `messages.mo` next to it), TSV: the language
    code in the file name is replaced (`de-core.tsv` → `<iso>-core.<ext>`), otherwise `<iso>\<file>`,
    Java properties `<body>_<iso>.<ext>` (e.g. `Messages_de.properties`, `Messages_pt_BR.properties`),
    Android `<parent>\values-b+<android>\<file>` (e.g. `res\values-b+de\strings.xml`,
    `res\values-b+pt+BR\strings.xml`), RESW `<parent>\<net>\<file>` (e.g.
    `Strings\de\Resources.resw`), ARB: the language code in the file name is replaced
    (`app_en.arb` → `app_<iso>.<ext>`), WebExtension messages `<parent>\<iso>\<file>` (e.g.
    `_locales\pt_BR\messages.json`), Qt TS: the language code in the file name is replaced
    (`app_de.ts` → `app_<iso>.<ext>`), Markdown and AsciiDoc `<body>.<iso>.<ext>` (e.g.
    `README.de.md`).
  - Patterns from the project's `<outputfile>` are evaluated: `<dir>`, `<parent>`, `<file>`,
    `<body>`, `<ext>`, `<sl>`, `<iso>`, `<ish>`, `<net>`, `<tag>`, `<win>`, `<lang>`,
    `<android>` (BCP 47 subtags joined by `+`: `de`, `pt+BR`, `zh+Hans`) and `<androidr>` (legacy
    Android qualifier: `de`, `pt-rBR`, `zh-rCN`, `iw` for Hebrew).
- **Translation memory**: TMX, by default `%APPDATA%\susi\susi-tm.tmx` (configurable). Exact
  matches get the status *Auto translated*, fuzzy matches *Best guess*.
- **Settings**: `%APPDATA%\susi\settings.json`. The directory can be overridden with
  `SUSI_CONFIG_DIR`. The window position, size and maximized state (and thereby the monitor) and
  the arrangement of the panels are restored from `window.ron` in the same directory; on the first
  start the window is fitted to the monitor.
- **Exchange**: Excel `.xlsx`, `.csv`, tab-separated `.txt`, XLIFF 1.2 (`.xlf`, one file per
  language when several languages are exported) and `.tmx`. The columns of a table (Excel, CSV,
  text) are by default: source, context, original, per language the translation with its status
  and comment, then the columns about the row. In the GUI, the tab *Columns* of the export dialog
  lists the columns that are exported with the chosen options; drag one by its handle to move it.
  Screenshot columns always come last. The order is remembered in `settings.json`
  (`export_columns`: keys such as `context`, `text:de`, `status:de`, `comment:de`, `row-comment`;
  empty for the default order) until *Restore default order* is clicked. CLI and MCP export in
  the default order. The import finds the columns by their headers, in any order.
- **Screenshots**: `<project>.files/` next to the project, see [Screenshots](#screenshots).
- **Pictures and binary data** of RESX sources: hex in the `.slp` like Sisulizer, translations
  optionally linked to files, see [Images and binary data](#images-and-binary-data).

---

## PO localization (gettext)

A `.pot` template or a `.po` file is added like any other source (GUI: *Add source*, CLI:
`susi-cli add locale\messages.pot -lang:de;fr app.slp`).

- **Scan**: Each entry becomes a row. The row ID is `msgid` or `msgctxt|msgid`. Plural forms
  appear as `id[0]`, `id[1]`, … (count configurable, default 3, maximum 6). Comments (`#`, `#.`,
  `#:`) are imported as notes. The header fields `Last-Translator` and `Language-Team` are
  translatable as well.
- **Build**: The localized `.po` keeps comments, references and order. `Language`,
  `Content-Type` (UTF-8), `Plural-Forms` (matching the target language) and `PO-Revision-Date` are
  added or updated. Rows with status *For review* or *Best guess* get the `fuzzy` flag.
  Untranslated entries stay empty (gettext then falls back to the original).
- **MO**: With the option *Compile created PO files to binary MO files*, an additional `.mo` file
  is created. Fuzzy entries are skipped, as are incomplete entries unless *Include empty
  translations into MO files* is set. The byte order is selectable.
- **Options** (source properties, *PO options* section): scan comments, compile, use msgstr value
  as original, include empty translations, byte order, number of plural rows. The options are
  stored under the Sisulizer attribute names (`compile`, `scancomments`, `usevalueasoriginal`,
  `includeempty`, `byteorder`, `pluralforms`).

Note: Sisulizer's row ID scheme for PO is unknown. Older Sisulizer projects with PO sources may
therefore get new row IDs on the first scan. This has not been verified for lack of sample
projects.

---

## TSV catalogs

Tab-separated catalogs as used by Susi and PhotoCraft: one entry per line,
`context<TAB>original<TAB>translation`, comments start with `#`, escapes `\n`, `\t`, `\r`, `\\`.
The context `@plural` marks plural entries (`one|other`, translation forms separated by `|`); other
contexts disambiguate equal texts. Sisulizer has no such source type, so the project stores them
with the Susi-specific class `TTsvSource` (Sisulizer 4 cannot open such projects).

- **Scan**: Each entry becomes a row; the row ID is the original as written in the file, prefixed
  by `context|` if there is a context. The comment block heading a section and the context become
  the note. A catalog often already is the translation of one language (`de-core.tsv`: English
  originals, German translations): the scan takes over existing translations from the localized
  files of all project languages, including the original file itself, into empty cells.
- **Build**: Only the third column is rewritten; comments, blank lines, order, BOM and line endings
  are kept. Untranslated entries keep an empty third column, which the Susi catalog loader treats
  as "show the original". The localized file of a language may be the original file itself.

---

## Java properties

Java resource bundles (`Messages.properties` with `Messages_de.properties`, `Messages_pt_BR.properties`
etc. next to it) are stored with Sisulizer's class `TJavaResourceSource`, so Sisulizer projects with
`.properties` sources can be opened, scanned and built. `.java` ListResourceBundles (the same
Sisulizer source type) are preserved but not supported.

- **Scan**: The file is read like `java.util.Properties.load` does (`key=value`, `key: value`,
  `key value`, continuation lines, `#`/`!` comments, escapes including `\uXXXX`). Each key becomes a
  row (row ID = key, as in Sisulizer); the comment lines directly above an entry become its note.
  Entries with empty values are skipped. When the source is added, translations from existing
  localized files (`Messages_de.properties`, …) are taken over into empty cells.
- **Build**: The original is copied with the translated values; comments, blank lines, order,
  separators and line endings are kept. Omitted entries (write method) are removed together with
  their comment lines, so Java falls back to the parent bundle.
- **Encoding** (source properties): *Automatic* keeps the style of the original: raw UTF-8 if it
  contains UTF-8 text, otherwise ASCII with `\uXXXX` escapes, which all Java versions read (Java 8
  and older read `.properties` as ISO-8859-1). *UTF-8* writes non-ASCII characters as they are
  (Java 9+), *ISO-8859-1 with Unicode escapes* always escapes them. The choice is stored in the
  Sisulizer attribute `encoding` (Sisulizer's `windows-1252` means escaped).

---

## Android string resources

An Android values file (usually `app/src/main/res/values/strings.xml`, the default resources) is
added like any other source (GUI: *Add source*, CLI:
`susi-cli add app\src\main\res\values\strings.xml -lang:de;pt-BR app.slp`). It is stored with
Sisulizer's class `TAndroidValuesSource`, the rows in a `TAndroidValuesGroup` node `string`, as
Sisulizer does. Sisulizer's `TAndroidSource` (complete Android projects/APKs) is preserved but not
supported.

- **Localized files** go to the BCP 47 resource directories `values-b+<language>[+<region>]` of
  Android 7.0 (API 24) and newer, as recommended by the Android documentation
  ([Support different languages](https://developer.android.com/training/basics/supporting-devices/languages)):
  `res/values-b+de/strings.xml`, `res/values-b+pt+BR/strings.xml`, `res/values-b+zh+Hans/strings.xml`.
  If the project already has localized copies in legacy directories (`values-de`, `values-pt-rBR`)
  and none in `values-b+…` directories, adding the source chooses the legacy pattern
  `<parent>\values-<androidr>\<file>` instead, because both forms of the same locale would be
  duplicate resources. Further qualifiers of the original directory are kept
  (`values-night` → `values-b+de-night`).
- **Scan**: `<string>` (also `<item type="string">`), the items of `<string-array>` and the
  quantities of `<plurals>` become rows. Row IDs: the resource name, `name[0]`, `name[1]`, … for
  array items, `name[one]`, `name[other]`, … for plurals; a `product` attribute is appended as
  `[product=tablet]`. Skipped: `translatable="false"`, references (`@string/…`, `?attr/…`), empty
  values and all other resource types (colors, dimensions, styles, …). The XML comments directly
  above a resource become its note (a blank line separates file or section comments). When the
  source is added, translations from existing localized files are taken over into empty cells.
- **Texts** are shown the way Android displays them: entities and Android escapes (`\'`, `\"`,
  `\n`, `\t`, `\@`, `\?`, `\uXXXX`) are resolved, double-quoted sections unquoted and whitespace
  collapsed, so translators write `Don't` and line breaks instead of `Don\'t` and `\n`. Values with
  styling tags (`<b>`, `<i>`, …) or `<xliff:g>` placeholders keep their tags; their text stays
  XML-escaped (`&amp;`; a lone `&` is accepted). The build escapes the translations again
  (apostrophes, quotes, line breaks, leading `@`/`?`, leading/trailing/multiple spaces as `\u0020`)
  and keeps CDATA sections.
- **Plurals**: Target languages need other quantities than the original (Polish `one`, `few`,
  `many`, `other`; Japanese only `other`). The scan adds rows for the quantities the project
  languages use (CLDR rules for integers) with the original text of `other`; after adding a
  language, scan again. The build writes exactly the quantities of the target language (unknown
  languages: those of the original).
- **Build**: The original is copied with the translated values; comments, order, indentation,
  BOM and line endings are kept. Non-localizable resources and omitted strings (write method) are
  removed together with their comments, so Android falls back to the default resources. Arrays and
  plurals are written as a whole when at least one of their items is written; items without
  translation keep the original text.

---

## UWP/WinUI resources (`.resw`)

`.resw` files have the RESX schema and are handled like RESX (Sisulizer class
`TNetResourceSource`), but are localized in one directory per language, as UWP and WinUI expect:
`Strings\en-US\Resources.resw` → `Strings\de\Resources.resw`, `Strings\pt-BR\Resources.resw`
(pattern `<parent>\<net>\<file>`; an original outside a language directory gets the language
directories next to it, `<net>\<file>`). Row IDs are the resource names including the property
(`Greeting.Text`). When a RESX or RESW source is added, translations from existing localized files
are taken over into empty cells.

---

## Flutter ARB

The template ARB file (usually `lib/l10n/app_en.arb`, `template-arb-file` in `l10n.yaml`) is added
as a source (`susi-cli add lib\l10n\app_en.arb -lang:de;pt-BR app.slp`) and stored with the class
`TArbSource` (a Susi extension).

- **Scan**: Every string entry is a row (row ID = key); the `description` of its `@key` metadata
  becomes the note. Messages are ICU MessageFormat strings: plurals and selects
  (`{count, plural, one{…} other{…}}`) stay inside one row and are validated as ICU messages
  (checks `icu` and `icucases`). `@@` entries are not translated. When the source is added,
  translations from existing localized files are taken over.
- **Build**: `app_<iso>.arb` (`app_de.arb`, `app_pt_BR.arb`) with the messages, the `@@` entries
  and `@@locale` set to the target language; the `@key` metadata stays in the template, where
  `flutter gen-l10n` reads it. Key order, indentation, BOM and line endings are kept. Omitted
  messages (write method) fall back to the template.

---

## WebExtension messages

The messages of the default locale of a Chrome/Firefox/Edge extension
(`_locales/en/messages.json`, see `default_locale` in `manifest.json`) are recognized by their
location and stored with the class `TWebExtensionSource` (a Susi extension).

- **Scan**: Every entry is a row (row ID = key, text = `message`, note = `description`). The
  placeholders `$NAME$` are checked by the validation like other placeholders. When the source is
  added, translations from existing locales are taken over.
- **Build**: `_locales/<iso>/messages.json` (`de`, `pt_BR`) with the translated `message`;
  `description` and `placeholders` are copied, since every locale file needs the placeholder
  definitions of its messages. Omitted messages fall back to the default locale.

---

## Qt Linguist (`.ts`)

Qt's `lupdate` extracts the texts of the C++/QML code into one TS file per language
(`i18n/app_de.ts`, `i18n/app_pl.ts`); `lrelease` compiles them to `.qm`. Susi works on the TS files,
never on the code: one of them is added as the source and stored with the class `TQtTsSource` (a
Susi extension), e.g. `susi-cli add i18n\app_de.ts -origlang:en -lang:de;pl app.slp`. The original
may be the file of a target language; it is then its own localized file, like the TSV catalogs.

- **Scan**: Every `<message>` is a row. Row ID: `context|source`, with a disambiguation comment
  `context|source|comment`, for ID-based translations (`qsTrId`) the message `id`. The note
  combines the disambiguation comment and the developer comment (`//:`, `<extracomment>`). Plural
  messages (`numerus="yes"`) get one row per numerus form, `…[0]`, `…[1]`, …, as many as the project
  languages need under Qt's rules (German 2, Polish 3, Japanese 1, Arabic 6); after adding a
  language, scan again. Messages marked `vanished` or `obsolete` are skipped. When the source is
  added, finished translations of the existing TS files are taken over as *Translated*,
  unfinished ones with text as *Best guess*.
- **Build**: The language code in the file name is replaced (`app_de.ts` → `app_<iso>.<ext>`:
  `app_pl.ts`, `app_pt_BR.ts`) and `language` is set. Every message is written, whatever the write
  method: finished translations without `type`, best guesses, translations for review and missing
  ones with `type="unfinished"`; plural messages get exactly the numerus forms of the target
  language. Obsolete messages and translator comments stay only in the file of the original's own
  language. The files are formatted the way lupdate writes them (`&apos;`, `<byte value="xa0"/>`,
  empty `<translation></translation>`), so lupdate (after code changes) and Susi (scan, translate,
  build) can update the same files in turn.
- **Validation** compares Qt placeholders (`%1`, `%L1`, `%n`) and `&` mnemonics.
- TypeScript files share the extension `.ts`; adding one reports that it is not a TS file.

---

## Markdown documents

Markdown files (`.md`, `.markdown`) are translated paragraph by paragraph, the way
[mdbook-xgettext](https://github.com/google/mdbook-i18n-helpers) extracts them for gettext, but
without the detour over PO files: Susi scans the document and builds the translated documents
itself. The source is stored with the class `TMarkdownSource` (a Susi extension), e.g.
`susi-cli add docs\README.md -lang:de;fr app.slp`; Susi's own [user guide](#user-guide-docsuser)
is translated this way.

- **Scan**: Every heading, paragraph, list item, table cell, footnote and definition is a row. The
  text is the Markdown of the original with its lines joined (`**bold**`, `` `code` ``,
  `[link](page.md)`, inline HTML such as `<span class="icon lock"></span>`); hard line breaks are
  line breaks of the text. The row ID is the text itself, as in gettext: equal texts of a file
  share one row, and moving or inserting paragraphs keeps the translations of the others. A
  paragraph that changed in place (between the same unchanged neighbours) keeps its row: it is
  marked *Changed* and its translations *For review*.
- **Not translated as a rule**: code blocks, HTML blocks, front matter, link reference definitions
  and, in mdBook, lines such as `{{#include …}}` are rows marked *Do not translate*, with a row
  comment that says what they are (`Code block (sh)`, `HTML block`, `Front matter (YAML)`,
  `Link reference definition`, `mdBook directive`). Switching the mark off localizes one of them
  in a single case (a link target, a picture, a comment in code): the translation is written as it
  is, its lines behind the indentation or quote markers of the original. Changed code keeps its row
  like a changed paragraph, but a row never passes from code to running text or back. Left out:
  texts without letters (icons, numbers) and HTML blocks without text, link or picture (`</div>`,
  comments). The directives of mdbook-i18n-helpers work as well: `<!-- i18n:skip -->` skips the
  next text, `<!-- i18n:comment … -->` becomes the row comment of the next text.
- **Build**: The localized document is a copy of the original in which only the texts are
  replaced: code, HTML, blank lines, BOM and line endings stay as they are. A translated paragraph
  is wrapped to the width of the original paragraph, with the indentation or quote markers of its
  continuation lines (a single line stays a single line); a line never starts with something that
  would begin a new block (`-`, `1.`, `#`). `|` is escaped in table cells. Untranslated texts stay
  in the original language, whatever the write method.
- **Dialect** (*Source properties*, attribute `dialect`, `susi-cli add -dialect:`, MCP
  `add_source` `dialect`):
  *GitHub Flavored Markdown* (`gfm`, default: tables, task lists, strikethrough, footnotes,
  alerts, YAML/TOML front matter), *mdBook* (`mdbook`, chosen when a `book.toml` is found above
  the file: additionally heading attributes `{#id}`, definition lists and directives such as
  `{{#include …}}`) or *CommonMark* (`commonmark`, no extensions), e.g.
  `susi-cli add notes\*.md -dialect:commonmark app.slp`.
- Output by default `<body>.<iso>.<ext>` (`README.md` → `README.de.md`).

---

## AsciiDoc documents

AsciiDoc files (`.adoc`, `.asciidoc`) are translated block by block like
[Markdown documents](#markdown-documents): Susi reads the block structure line by line, as
Asciidoctor does, and builds the translated documents itself. The source is stored with the class
`TAsciiDocSource` (a Susi extension), e.g. `susi-cli add docs\*.adoc -lang:de;fr app.slp`.

- **Scan**: The document and section titles (also two-line titles), block titles (`.Title`),
  paragraphs, admonition paragraphs (`NOTE: …`, without the label), list items, terms and
  descriptions of description lists, table cells, block images (`image::file.png[Alt text]`) and
  the attributes holding texts of Asciidoctor (`:toc-title:`, `:description:`, `:keywords:`, the
  captions `*-caption`, `*-signifier`, `*-refsig` and labels such as `:version-label:`) are rows.
  The text is the AsciiDoc of the original with its lines joined (`*bold*`, `` `code` ``,
  `link:url[text]`, `<<id,text>>`, `{attribute}`); hard line breaks (` +` at the end of a line,
  `[%hardbreaks]`, `:hardbreaks-option:`, verses) are line breaks of the text. Row IDs, equal
  texts and changed paragraphs work as in Markdown documents.
  The cells of a table are read as blocks, so a list in an AsciiDoc cell (`a|`) is translated item
  by item.
- **Not translated as a rule**: listing, literal and passthrough blocks, blocks and paragraphs in a
  verbatim style (`[source]`, `[literal]`, `[stem]`, diagrams such as `[plantuml]`), indented
  (literal) paragraphs, literal cells (`l|`), CSV and DSV tables, `include::` lines, block macros
  without alt text (`image::file.png[]`, `video::…[]`) and the other attribute entries
  (`:imagesdir: images`) are rows marked *Do not translate*, with a row comment such as
  `Code block (ruby)`, `Literal paragraph`, `CSV table`, `Include directive` or `Attribute entry`.
  As in Markdown documents, they can be localized in a single case, e.g. `:imagesdir: images/de`.
  Left out: comment blocks and comments, block attribute lines, the author and revision lines of
  the header, `toc::[]` and texts without letters. Conditional directives stay as they are; the
  texts in both branches of
  `ifdef`/`ifndef` are translated, included files are separate files of the source. The
  directives work as line comments: `// i18n:skip` skips the next text,
  `// i18n:comment …` becomes the row comment of the next text.
- **Build**: As in Markdown documents, only the texts are replaced. Running text keeps the line
  style of the original: wrapped to the width of the paragraph, a single line, or one sentence per
  line if the document is mostly written that way (ventilated prose, as in the Asciidoctor
  documentation); continuation lines of list items are indented like in the original. Hard line
  breaks are written as in the original, and a line is never broken where AsciiDoc would read a
  hard line break (a line ending in ` +`) or a new block. Block syntax at the start of a
  translation (`1.`, `*`, `.`, `[`, `Term::`) is escaped with `{empty}`, cell separators with `\`;
  the underline of a two-line section title gets the length of the translated title.
- Output by default `<body>.<iso>.<ext>` (`index.adoc` → `index.de.adoc`). For documents that
  include other files, a directory per language (e.g. directory `..\l10n`, pattern
  `<iso>\<file>`) keeps the `include::` paths working; otherwise the `include::` rows can be
  localized (`include::intro.de.adoc[]`).

---

## Limitations

- Sources: RESX/RESW, JSON, PO, TSV, Java properties, Android string resources, Flutter ARB,
  WebExtension messages, Qt Linguist TS, Markdown and AsciiDoc. Other Sisulizer source types are
  preserved in the project but are neither scanned nor built.
- No Sisulizer exchange packages (`.sle`/`.slz`) and no merging of projects.
- Machine translation only with DeepL, or with a chat assistant by copy and paste; ICU messages with
  plural or select cases are not sent to them.
- No visual form editor.
- Pictures and binary data only in RESX sources; no user-defined data formats and no XML/HTML data
  split into texts.

## ATTENTION

Before production use on your own risk without warranties, do a trial run with copies of the real projects!
