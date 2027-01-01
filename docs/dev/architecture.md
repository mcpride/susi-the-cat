# Architecture overview

This document describes how Susi the CAT is structured: the applications, the library crates
they are built from, the main data flows and the cross-cutting design decisions. It is aimed at
developers who want to find their way around the code base. For usage and file format details see
the [README](../../README.md); the help for translators is in [docs/user](../user/).

Contents:

1. [System context](#1-system-context)
2. [Workspace layout](#2-workspace-layout)
3. [Core library (`susi-core`)](#3-core-library-susi-core)
4. [Desktop GUI (`susi`)](#4-desktop-gui-susi)
5. [Command line (`susi-cli`)](#5-command-line-susi-cli)
6. [MCP server (`susi-mcp`)](#6-mcp-server-susi-mcp)
7. [Git workflow (`susi-workflow`)](#7-git-workflow-susi-workflow)
8. [Machine translation (`susi-deepl`)](#8-machine-translation-susi-deepl)
9. [Cross-cutting concerns](#9-cross-cutting-concerns)
10. [Testing](#10-testing)
11. [Build, CI and release](#11-build-ci-and-release)
12. [VS Code extension (`apps/vscode`, `susi-wasm`)](#12-vs-code-extension-appsvscode-susi-wasm)

---

## 1. System context

Susi is a set of local, offline-first programs that read and write Sisulizer-compatible project
files (`.slp`) and the source and localized files those projects reference. There is no Susi
server and no database: all state lives in files. Network access only happens for the optional git
workflow (git remote and the GitLab/GitHub REST API) and the optional machine translation with
the DeepL API.

```mermaid
flowchart LR
    translator(["Translator"])
    developer(["Developer /<br/>build pipeline"])
    agent(["AI agent<br/>VS Code, Copilot CLI, ..."])

    subgraph apps["Susi the CAT"]
        gui["susi<br/>desktop GUI"]
        cli["susi-cli<br/>SlMake-compatible CLI"]
        mcp["susi-cli mcp<br/>MCP server on stdio"]
    end

    subgraph fs["Local file system"]
        slp[(".slp project")]
        src[("Source files<br/>RESX, JSON, PO, ...")]
        out[("Localized files")]
        xchg[("Exchange files<br/>XLSX, CSV, XLIFF, TMX")]
        tm[("Translation memory<br/>susi-tm.tmx")]
        cfg[("settings.json,<br/>workflow.toml, rudi.toml")]
    end

    gitbin["git CLI and<br/>credential helper"]
    remote[("Git remote")]
    forge["GitLab / GitHub<br/>REST API"]
    deepl["DeepL API"]

    translator --> gui
    developer --> cli
    agent -- "JSON-RPC over stdio" --> mcp
    apps --> fs
    apps -- "optional workflow" --> gitbin
    apps -- "HTTPS, optional workflow" --> forge
    apps -- "HTTPS, optional machine translation" --> deepl
    gitbin -- "fetch / push" --> remote
```

| Program        | Users                              | Purpose                                                                       |
|----------------|------------------------------------|-------------------------------------------------------------------------------|
| `susi`         | Translators, project managers      | Desktop GUI modeled on Sisulizer: project tree, translation grid, filter, dialogs |
| `susi-cli`     | Developers, CI pipelines           | Headless tasks (scan, build, export, import, validate, ...), SlMake syntax and exit codes |
| `susi-cli mcp` | AI agents                          | Model Context Protocol server exposing the same operations as tools           |
| VS Code extension | Translators and developers      | Translation sheet, scan, build and validation in VS Code, also in the browser (see [12](#12-vs-code-extension-appsvscode-susi-wasm)) |

---

## 2. Workspace layout

The repository is a single Cargo workspace (edition 2024, Rust ≥ 1.95). All business logic lives
in library crates; the two binaries are thin front ends over them.

```mermaid
flowchart TB
    subgraph apps_dir["apps/"]
        gui["susi<br/>bin: egui / eframe, rfd"]
        cli["susi-cli<br/>bin + lib: tokio"]
    end
    subgraph crates_dir["crates/"]
        mcp["susi-mcp<br/>rmcp, tokio, schemars"]
        wf["susi-workflow<br/>rudi-git, rudi-git-native"]
        dl["susi-deepl<br/>ureq + rustls"]
        core["susi-core<br/>quick-xml, serde_json, calamine,<br/>rust_xlsxwriter, chrono, glob"]
    end
    xtask["xtask<br/>build automation: resvg, ico"]

    gui --> core
    gui --> wf
    gui --> dl
    cli --> core
    cli --> wf
    cli --> dl
    cli --> mcp
    mcp --> core
    mcp --> wf
    mcp --> dl
    dl --> wf
    dl --> core
    wf --> core
    xtask --> core
```

| Path            | Crate           | Responsibility                                                                                   |
|-----------------|-----------------|--------------------------------------------------------------------------------------------------|
| `crates/core`   | `susi-core`     | Project model, `.slp` persistence, file formats (scan/build), TM, exchange, validation, statistics, pseudo translation, filters, settings, UI localization |
| `crates/workflow` | `susi-workflow` | Git workflow for translators: Rudi's workflow (`rudi-git`) for the files of a project          |
| `crates/deepl`  | `susi-deepl`    | Machine translation with the DeepL API: protected placeholders and markup, key in the credential manager; copy and paste bridge to chat assistants |
| `crates/mcp`    | `susi-mcp`      | MCP server (rmcp) exposing a project session as tools                                            |
| `crates/wasm`   | `susi-wasm`     | `susi-core` as WebAssembly: a project session for the VS Code extension                          |
| `apps/susi`     | `susi`          | Desktop GUI (egui immediate mode)                                                                |
| `apps/susi-cli` | `susi-cli`      | Command line front end; also hosts the MCP server (`mcp` task)                                   |
| `apps/vscode`   | –               | VS Code extension in TypeScript (not a crate)                                                    |
| `xtask`         | `xtask`         | `cargo xtask ci / dist / help / sbom / icons / vscode / set-version / fmt / lint / test`; `help` uses `susi-core` to scan and build the translation project of the user guide |
| `assets/`       | –               | App icon master (`susi.svg`) and rendered `.ico`/`.png`, embedded by `apps/*/build.rs`; poses of the animated cat (`mascot/`) |
| `testdata/`     | –               | Anonymized fixtures: demo projects and 193 further `.slp` files for round-trip tests             |

Dependency rules:

- `susi-core` depends on no other workspace crate. Everything else builds on it.
- `susi-wasm` uses only `susi-core`.
- `susi-workflow` connects the project model of `susi-core` (which files belong to a project) with
  `rudi-git`; it knows nothing about the GUI, CLI or MCP. No other crate uses `rudi-git` directly.
- `susi-deepl` uses the project model of `susi-core` and only the credential helper access of
  `susi-workflow` (`secret`); it knows nothing about the front ends either.
- The front ends (`susi`, `susi-cli`, `susi-mcp`) orchestrate: they call `susi-core` operations and
  `susi-workflow` actions, but contain no format or git logic of their own.
- `xtask` is a build helper and is not linked into any shipped binary; it uses `susi-core` for
  the translated pages of the user guide.

---

## 3. Core library (`susi-core`)

### 3.1 Modules

```mermaid
flowchart TB
    subgraph ops_layer["Operations - called by GUI, CLI and MCP"]
        ops["ops<br/>add source, scan, build,<br/>copy and clear cells"]
        exchange["exchange<br/>XLSX, CSV/TXT, XLIFF, TMX"]
        tm["tm<br/>translation memory"]
        validate["validate<br/>checks, JUnit report"]
        stats["stats<br/>statistics, reports"]
        pseudo["pseudo<br/>pseudo translation"]
        filter["filter<br/>row filters, date ranges"]
        screenshots["screenshots<br/>images linked to rows"]
        custom_data["custom_data<br/>pictures and binary data"]
        keys["keys<br/>rows by context or id"]
    end
    subgraph formats_layer["File formats - formats/"]
        formats["json, resx, po + mo, tsv, properties,<br/>android, arb, webext, ts,<br/>markdown, asciidoc + doc"]
    end
    subgraph model_layer["Project model and persistence"]
        model["model<br/>Project, Source, Node, Row, Translation"]
        slp["slp<br/>.slp read / write"]
        status["status<br/>translation and row status"]
        xml["xml<br/>order-preserving DOM"]
    end
    subgraph infra_layer["Infrastructure"]
        lang["lang<br/>language ids, output patterns"]
        icu["icu<br/>ICU MessageFormat parser"]
        i18n["i18n<br/>UI texts, TSV catalogs"]
        settings["settings<br/>settings.json"]
        fingerprint["fingerprint<br/>versions of a file"]
        error["error"]
    end

    ops_layer --> formats_layer
    ops_layer --> model_layer
    formats_layer --> model_layer
    model_layer --> infra_layer
    formats_layer --> infra_layer
    ops_layer --> infra_layer
```

| Module      | Purpose                                                                                           |
|-------------|---------------------------------------------------------------------------------------------------|
| `model`     | Typed in-memory project; untyped parts kept verbatim (see [3.2](#32-project-model))               |
| `slp`       | Parse and serialize `.slp` files byte-faithfully (BOM, CRLF, entities, Sisulizer's `#c`/`#l` line-break coding); backup `*.~slp` on save |
| `xml`       | Small DOM on top of `quick-xml` that keeps attribute order, unknown elements and whitespace       |
| `status`    | `TranslationStatus` (Not translated … Complete) and `RowStatus` (New, Changed, Unused, In use) with their `.slp` encodings |
| `ops`       | `add_source`, `scan_source`/`scan_project`, `merge_rows`, `build_project`, output path resolution; cell commands for many rows: `copy_cells` (from the original or another language, with `copy_targets` as dry run) and `clear_translations` |
| `merge`     | Three-way merge of two versions of a project by languages, sources, rows and cells: conflicts with a suggestion and its reason, `check_sources` (which original is in the source file), `split_conflicts` (versions from git's conflict markers) |
| `formats::*`| One module per source type with `scan`, `build` and (where applicable) `translations` to import existing localized files; `formats::doc` is the format-neutral part of the document formats (Markdown, AsciiDoc, see [3.3](#33-file-formats-and-the-scanbuild-pipeline)) |
| `tm`        | TMX 1.4 translation memory: exact and fuzzy lookup, `translate_project`, `save_to_tm`             |
| `exchange`  | Export/import of a project table to Excel, delimited text, XLIFF 1.2 and TMX, including the screenshots of the exported rows; an export writes the columns of a table in the order asked for (`ExportOptions::column_order`, `export_columns`; screenshot columns always last), an import detects them from their headers (`detect_columns`) or takes them from the caller (`import_columns`) |
| `screenshots` | `ScreenshotStore`: screenshots linked to rows (with areas) in `<project>.files/`, never in the `.slp`; manifest import, refresh, prune; `ScreenshotIndex` resolves links to rows |
| `keys`      | `RowKeys`: rows by context, row id or wildcard pattern (screenshot links, MCP)                    |
| `custom_data` | Pictures and binary data (Sisulizer *Custom Data*): hex codec and 78-column wrapping, `thumbnail`, picture formats and sizes, `merge_data` for the data nodes of a scan, linked translation files (`load_translation_file`, `refresh_linked`), the `data` check |
| `validate`  | Placeholder, tag, whitespace, punctuation, length, hotkey, duplicate, control character and ICU checks; JUnit XML; `remove_excluded` drops the findings excluded in the desktop file |
| `sds`       | Sisulizer desktop file `<project>.sds` (`Project::desktop`), loaded and saved with the `.slp`: excluded validations per scope (original/translation), everything else kept as read |
| `icu`       | Light ICU MessageFormat parser (arguments, plural/select cases) used by validation                |
| `stats`     | Per-language statistics; text/HTML/JSON reports                                                   |
| `pseudo`    | Pseudo translation and pseudo languages                                                           |
| `filter`    | `RowFilter` shared by the GUI filter panel, CLI options and the MCP `list_rows` tool               |
| `lang`      | Language ids, display names and the output file name pattern language (`<iso>`, `<net>`, `<android>`, ...) |
| `i18n`      | Localization of Susi's own UI (`t`, `tf!`, `trn`), catalogs `i18n/*.tsv`                          |
| `settings`  | User settings (`settings.json`), config directory resolution                                      |
| `fingerprint` | Version of a file on disk (time, size, content hash): the GUI and the MCP server use it to notice a project changed by another program |

### 3.2 Project model

The model is deliberately *partially typed*: Susi interprets what it needs (languages, sources,
nodes, rows, translations) and keeps everything else as raw XML elements and ordered attribute
lists. This is what allows Susi to open a project written by Sisulizer, change a few cells and
save it without touching anything else, including source types Susi cannot scan or build.

```mermaid
classDiagram
    direction LR
    class Project {
        path: Option~PathBuf~
        attrs: Attrs
        languages: Vec~Language~
        sources: Vec~Source~
        pre: Vec~Element~
        post: Vec~Element~
    }
    class Language {
        attrs: Attrs
        children: Vec~Element~
        id() str
        is_pseudo() bool
    }
    class Source {
        attrs: Attrs
        items: Vec~Item~
        kind() SourceKind
        write_method() WriteMethod
        output_pattern()
    }
    class Item {
        <<enumeration>>
        Node
        Row
        Other
    }
    class Node {
        tag: String
        attrs: Attrs
        items: Vec~Item~
    }
    class Row {
        attrs: Attrs
        native: Option~String~
        translations: Vec~Translation~
        extra: Vec~Element~
    }
    class Translation {
        attrs: Attrs
        text: String
        status() TranslationStatus
    }
    Project "1" *-- "*" Language
    Project "1" *-- "*" Source
    Source "1" *-- "*" Item
    Item <|-- Node
    Item <|-- Row
    Node "1" *-- "*" Item
    Row "1" *-- "*" Translation
```

- `Attrs` is an ordered list of `(name, value)` pairs; `Element` is a verbatim XML subtree.
  `Item::Other`, `Project::pre/post`, `Language::children` and `Row::extra` hold everything Susi
  does not interpret.
- Rows are addressed by `RowRef { source, path }` (source index plus the index path through nested
  nodes); containers by `NodeRef`. GUI selection, filters, validation issues and exchange all use
  these references.
- The *context* of a row (node names and row id joined by `/`) is the human-readable key used by
  the GUI's context column, the exchange files and the MCP tools.
- Timestamps (row created, original changed, translated per language) are stored as attributes in
  local time, as Sisulizer does, and drive the date filter. The `date` of a source (modification
  time of its file) is the exception: Sisulizer writes and compares it in UTC, rounded up to even
  seconds, so Susi does too.
- Pictures and binary data are rows of the classes `TPictureRow` (original and translations as
  hex) and `TBinaryRow` (original only as `thumbnail`), each in a data node (`TImageDataNode`,
  `TBinaryDataNode`) named like the resource. `Row::data_kind` tells them apart; text features
  (TM, pseudo, exchange, statistics, *Copy from* for columns) skip them. `slp` writes their hex the
  way Sisulizer does (wrapped to column 78 for the depth, inline without translations), so a
  translation added by Susi looks like one added by Sisulizer.

### 3.3 File formats and the scan/build pipeline

Every source has a `SourceKind`, derived from its Sisulizer class name (`TNetResourceSource`,
`TJsonSource`, ...) or, when a source is added, from the file extension and location. `ops`
dispatches on it in two places: `scan_file` and `build_content`.

| `SourceKind`   | Class (`.slp`)          | Module               | Typical original                     |
|----------------|-------------------------|----------------------|--------------------------------------|
| `Resx`         | `TNetResourceSource`    | `formats::resx`      | `Strings.resx`, `Strings/en-US/Resources.resw` |
| `Json`         | `TJsonSource`           | `formats::json`      | `assets/i18n/en.json`                |
| `Po`           | `TPoSource`             | `formats::po`, `formats::mo` | `locale/messages.pot`        |
| `Tsv`          | `TTsvSource` *(Susi)*   | `formats::tsv`       | `de-core.tsv`                        |
| `Properties`   | `TJavaResourceSource`   | `formats::properties`| `Messages.properties`                |
| `Android`      | `TAndroidValuesSource`  | `formats::android`   | `res/values/strings.xml`             |
| `Arb`          | `TArbSource` *(Susi)*   | `formats::arb`       | `lib/l10n/app_en.arb`                |
| `WebExtension` | `TWebExtensionSource` *(Susi)* | `formats::webext` | `_locales/en/messages.json`        |
| `QtTs`         | `TQtTsSource` *(Susi)*  | `formats::ts`        | `i18n/app_de.ts`                     |
| `Markdown`     | `TMarkdownSource` *(Susi)* | `formats::markdown`, `formats::doc` | `README.md`, `docs/user/src/*.md` |
| `AsciiDoc`     | `TAsciiDocSource` *(Susi)* | `formats::asciidoc`, `formats::doc` | `docs/modules/ROOT/pages/*.adoc` |
| `Other`        | any other class         | –                    | preserved, neither scanned nor built |

```mermaid
flowchart LR
    orig[("Original file")]
    existing[("Existing localized files")]
    scanner["Format scanner<br/>formats::kind::scan"]
    merge["ops::merge_rows"]
    project[("Project in memory")]
    slpfile[(".slp file")]
    builder["Format builder<br/>formats::kind::build"]
    localized[("Localized file<br/>per language")]

    orig -- "bytes" --> scanner
    scanner -- "ScannedString: id, text, comment" --> merge
    existing -.->|"translations, when a source is added"| merge
    merge -- "new: New / changed: Changed + For review / missing: Unused" --> project
    project <-- "slp::load / slp::save" --> slpfile
    project -- "rows by id, write method" --> builder
    orig -- "template bytes" --> builder
    builder -- "output pattern, TextStyle: BOM, CRLF" --> localized
```

- **Scan** turns an original file into a flat list of `ScannedString { id, text, comment }` and
  merges it into the source's rows: new ids become *New* rows, a changed original marks the row
  *Changed* and its translations *For review*, ids no longer present become *Unused*.
- **RESX** additionally yields custom data (`resx::scan_all`: embedded byte arrays and file
  references, `ScannedData`), which `custom_data::merge_data` keeps in one data node per
  resource (picture or binary by content, like Sisulizer); text file references become strings.
  The build embeds translated data (`build_bytes`) and writes text references as strings.
- **Build** never generates a file from scratch: it copies the original and substitutes the
  translated values (`select_output` applies the write method *All / Translated / Different*).
  Comments, order, indentation, BOM and line endings of the original are preserved, so diffs of
  localized files stay minimal.
- **Documents** (Markdown, AsciiDoc) are split into segments instead of keyed entries:
  `markdown::segments` walks the pulldown-cmark events with their byte ranges, `asciidoc::segments`
  reads the block structure line by line as Asciidoctor does (delimited blocks, lists, tables
  with cell specifiers, preprocessor directives as plain lines). Both return a `doc::Segment` per
  heading, paragraph, list item and table cell (text with joined lines, `Layout` of the original).
  Code, literal text, front matter, CSV tables, `include::` lines and attribute entries are
  segments with `Layout::Verbatim` (the prefix of their continuation lines): `ScannedString::locked`
  makes `merge_rows` mark their new rows *Do not translate*, with a row comment that says what they
  are, and the build writes a translation of them as it is. The row id is the text, so the scan
  first calls `doc::rekey`: a row whose text vanished takes the id of a new text of the same kind
  (verbatim or not) between the same unchanged neighbours, and the merge then sees a changed
  original (*For review*) instead of a new row. The build splices the translations into the ranges
  of a copy of the original (`doc::splice`), wrapping running text like the original
  (`doc::wrap`); `doc::directive` reads the `i18n:skip`/`i18n:comment` directives of both formats.
  Everything format-specific (parser, dialect, block starts, escaping, hard line breaks) stays in
  the format module. `asciidoc` also keeps the line style of the document: it counts the
  paragraphs written one sentence per line against the others and writes translations alike
  (`doc::wrap` with width 0 and the sentence ends as the only break points).
- Output paths are computed from the source's `<outputfile>` pattern (`lang::expand_pattern`).
- Pseudo languages are built from on-the-fly pseudo translations of untranslated cells.

Adding a new source type therefore means: a `formats::<name>` module with `scan`/`build`
(and `translations` for import of existing files), a `SourceKind` variant with its class name and
detection rule, the two `match` arms in `ops`, a default output pattern, and the type keyword in
the CLI `add -type:` option. Settings that must be known before the first scan (the Markdown
dialect: CLI `add -dialect:`, MCP `add_source` `dialect`) go into `ops::AddOptions` for
`ops::add_source_with`.

---

## 4. Desktop GUI (`susi`)

The GUI is an [egui](https://github.com/emilk/egui)/eframe immediate-mode application. All state
lives in one struct, `SusiApp` (`app.rs`); the UI is re-rendered from that state on every frame.

| Module           | Responsibility                                                                  |
|------------------|---------------------------------------------------------------------------------|
| `main.rs`        | Window setup, starts `SusiApp` with an optional `.slp` argument                 |
| `window.rs`      | Window geometry restored from `window.ron` (eframe persistence), window fitted to the monitor on the first start |
| `theme.rs`       | Look: the elegance theme chosen in the settings for the light and the dark variant (`light_theme`: frost or paper, `dark_theme`: slate or charcoal), made compact for dense sheets; the options preview it |
| `help.rs`        | Context help: `F1` maps the open dialog or the pointed pane (output tab) to a page of the user guide (`docs/user`), local guide first, then online |
| `app.rs`         | `SusiApp` state: project, TM, selection, filter, sort, log, issues, dialogs, settings |
| `panels.rs`      | Menu bar, toolbar (in a narrow window its groups break into further rows, by the widths measured in the last frame), project tree, filter panel, status bar; the row and column commands shared with the context menus |
| `dock.rs`        | Body of the window: an `elegance::Dock` of panes (`Pane`: tree, sheet, filter, each `BottomTab`), default layout, reopening closed panes, layout saved in `window.ron` |
| `grid.rs`        | Translation sheet with its toolbar: columns, in-cell editing, sorting, column widths, context menus of cells and column headers |
| `bottom.rs`      | Tabs of the output area: output, validation, search, statistics, comments, editor with TM suggestions |
| `list.rs`        | Reusable scrollable/resizable list used by the output tabs                      |
| `dialogs.rs`     | Modal dialogs: languages, add source, source/row properties, TM, pseudo, options |
| `export_ui.rs`   | Export dialog: options and, for tables, the tab *Columns* with the exported columns in the order of the file (`exchange::export_columns`), rearranged by dragging in an `elegance::SortableList`; the order is remembered in the settings |
| `import_ui.rs`   | Import dialog: options and, for tables, the tab *Columns* that assigns the file's columns to the project's fields (`ColumnAssignment`, prefilled from `exchange::detect_columns`); imports the table read when the dialog opened |
| `pairing.rs`     | One-to-one pairing widget (columns ↔ fields): a copy of `elegance::Pairing` without its limit of 64 items per side, with `Esc` that does not close the dialog, text cut to the node and a column that stays put while a pairing is pending; to be replaced by elegance's widget once it has these |
| `actions.rs`     | `Action` enum and `run_actions`: the only place that mutates the project         |
| `workflow_ui.rs` | Git workflow state display, background jobs and the workflow dialogs           |
| `deepl_ui.rs`    | DeepL: dialog *Translate with DeepL* (also for a column), translating the selected cells, group *DeepL* of the options (key looked up in a background thread, endpoint), background job with progress and cancel in the status bar, suggestion in the editor; `Selection`, the options shared with the chat dialog |
| `chat_ui.rs`     | Dialog *Translate with chat assistant*: options, then prompt to copy and answer to paste per part; stays open on clicks beside it while prompts are exchanged |
| `shots.rs`       | Screenshots: bottom tab with marked areas, paste and drag & drop, screenshot manager |
| `data_ui.rs`     | Pictures and binary data: editor tab with previews or hex dump, load/link/save files, cell texts |
| `watch.rs`       | Watch of the open `.slp`: a background thread polls modification time and size, the UI compares content hashes and asks to reload (*Project changed*) |
| `tests.rs`       | Headless rendering tests against real projects                                   |

The panes of the dock draw with `&mut SusiApp`, so `dock::show` takes the layout out of the app
while it draws. `SusiApp::show_tab` brings a tab of the output area to the front or opens it
again; requests made while the dock draws (a double click in the sheet opens the editor) wait in
`dock_requests` until the layout is back.

### 4.1 Frame loop and action queue

Widgets never call `susi-core` directly. Menus, toolbar buttons, context menus and shortcuts push
an `Action` (e.g. `Scan`, `Build`, `SetStatus(..)`, `Workflow(..)`) into a queue; `run_actions`
executes the queue at the end of the frame. This keeps rendering free of side effects, gives one
place for the unsaved-changes guard and makes the GUI testable headlessly.

Row and column commands are built by the same functions (`panels::row_menu_items`,
`panels::column_items`), so they have the same names and order in the menus *Row*, *Column* and
*Edit* and in the context menus of cells and column headers. Row actions change the selected cell;
column actions (`SetStatusIn`, `CopyInColumn`, `ClearColumn`) take the visible rows and open a
dialog with the affected cell counts or a confirmation before calling `ops`.

```mermaid
flowchart TD
    start(["eframe calls SusiApp::ui"]) --> lang["Set UI language for this thread"]
    lang --> close["handle_close_request<br/>unsaved-changes guard"]
    close --> keys["handle_shortcuts<br/>push Actions"]
    keys --> poll["workflow_ui::poll, deepl_ui::poll<br/>collect finished git and DeepL jobs"]
    poll --> watch["watch::poll<br/>project file changed by another program?"]
    watch --> stale{"rows_stale?"}
    stale -- yes --> refresh["refresh_rows<br/>apply RowFilter and sort"]
    stale -- no --> panels
    refresh --> panels["panels::show<br/>menu, toolbar, status bar, dock::show (tree, grid, filter, output tabs)"]
    panels --> dialogs["dialogs::show"]
    dialogs --> run["run_actions<br/>drain Action queue, call susi-core"]
    run --> title["Update window title"]
```

### 4.2 Background git jobs

Git and server calls can take seconds, so the workflow runs them on a worker thread. Only one job
runs at a time; read-only jobs (status refresh) may be replaced, write jobs block new ones.

```mermaid
sequenceDiagram
    participant UI as SusiApp (UI thread)
    participant W as Worker thread
    participant WF as susi-workflow
    participant G as git CLI
    participant F as GitLab / GitHub
    UI->>UI: run_actions handles Action::Workflow
    UI->>W: spawn worker thread with shared Workflow and UI language
    W->>WF: status / fetch / save / publish
    WF->>G: git fetch, switch, add, commit, push
    WF->>F: list, create or update merge request
    W-->>UI: Done (mpsc channel)
    UI->>UI: poll() on next frame: log, status bar, reload project
```

---

## 5. Command line (`susi-cli`)

`susi-cli` is a library (`lib.rs`, used by the integration tests) plus a five-line `main.rs`.
It follows SlMake's syntax (`-opt:value`, also `--opt=value`), task names and exit codes, so it
can replace SlMake in existing build pipelines.

| Module        | Responsibility                                                              |
|---------------|-----------------------------------------------------------------------------|
| `args.rs`     | Parses tasks, project path and options into an `Invocation`                 |
| `help.rs`     | General and per-task help texts                                             |
| `tasks.rs`    | One function per task; `Output` message sink with SlMake semantics          |
| `workflow.rs` | `workflow` task: `init`, `config`, `status`, `workflows`, `select`, `fetch`, `save`, `publish`, `login`, `logout` |
| `screenshot.rs` | `screenshot` task: `list`, `add`, `link`, `unlink`, `remove`, `prune`, `refresh`, `import` |
| `deepl.rs`    | `deepl` task: `status`, `login`, `logout`, `languages` (needs no project); `translate -engine:deepl` is in `tasks.rs` |

```mermaid
flowchart TD
    invoke["susi-cli tasks project.slp options"] --> lang["Resolve UI language<br/>-uilang, SUSI_LANG, settings, system"]
    lang --> parse["args::parse into Invocation"]
    parse --> help{"-h or no task?"}
    help -- yes --> helptext["Print help"]
    help -- no --> mcp{"task mcp?"}
    mcp -- yes --> serve["tokio runtime:<br/>susi_mcp::serve_stdio"]
    mcp -- no --> state["State: project loaded lazily on first use"]
    state --> tasks["tasks::run_task for each task in order<br/>add, scan, create, export, import, translate,<br/>validate, report, remove, workflow, ..."]
    tasks --> save{"Project or screenshots changed?<br/>no errors or -forcesave,<br/>not -nosave"}
    save -- yes --> write["slp::save,<br/>ScreenshotStore::save"]
    save -- no --> code
    write --> code["Exit code<br/>-w: 2 errors, 1 warnings / else: 1 errors"]
```

Tasks share one `State`, so `susi-cli scan create validate app.slp` loads the project once and
saves it once at the end. A failing task stops the chain; the project is then not saved unless
`-forcesave` is given.

Tasks call the same `susi-core` functions as the GUI commands, so both follow the same rules; for
example `copy` (`-from:de -lang:de-CH`) uses `ops::copy_cells` like *Copy from* in the GUI.

---

## 6. MCP server (`susi-mcp`)

`susi-cli mcp [project.slp]` starts a [Model Context Protocol](https://modelcontextprotocol.io)
server on stdin/stdout, built with the official Rust SDK `rmcp`. The crate is split into a thin
protocol layer and a transport-independent session that holds the actual logic.

```mermaid
flowchart LR
    client["MCP client<br/>AI agent"]
    subgraph susi_mcp["susi-mcp"]
        server["SusiServer<br/>rmcp tool router,<br/>JSON schemas via schemars"]
        session["Session<br/>open project, dirty flag, TM, screenshots"]
    end
    core["susi-core"]
    wf["susi-workflow"]

    client <-- "JSON-RPC 2.0 over stdio" --> server
    server -- "Arc + Mutex" --> session
    session --> core
    session --> wf
```

- `server.rs` declares the 33 tools with `#[tool]` attributes and input structs deriving
  `JsonSchema`; each tool locks the session and delegates.
- `session.rs` returns `serde_json::Value` results and is unit-testable without a transport.
  `get_screenshot` is the only tool with image content (base64 PNG/JPEG plus a JSON text).
- Rows are addressed by their context key (plus the source index if ambiguous), resolved by
  `susi_core::keys::RowKeys`.
- Tool output is always English, regardless of the user's UI language. Nothing but protocol
  messages may be written to stdout.
- The session remembers the version of the `.slp` it loaded or saved (`susi_core::fingerprint`).
  `save_project` and `workflow_save` fail if another program has changed the file since then.

| Group         | Tools                                                                       |
|---------------|-----------------------------------------------------------------------------|
| Project       | `open_project`, `create_project`, `save_project`, `project_info`, `add_language`, `add_source` |
| Rows          | `list_rows`, `get_row`, `set_translations`, `set_status`, `set_row_properties`, `copy_translations` |
| Screenshots   | `get_screenshot`, `attach_screenshot`, `detach_screenshot`                  |
| Pictures, binary data | `get_picture`, `load_translation_file`                            |
| Operations    | `scan`, `build`, `validate`, `statistics`, `fill_pseudo`                    |
| TM / exchange | `tm_translate`, `tm_lookup`, `tm_save`, `export`, `import`                  |
| Machine translation | `deepl_translate`, `deepl_usage`                                      |
| Git workflow  | `workflow_status`, `workflow_list`, `workflow_select`, `workflow_fetch`, `workflow_save`, `workflow_publish` |

---

## 7. Git workflow (`susi-workflow`)

The workflow lets translators work in a git working copy without knowing git. A developer
prepares the working copy and commits `.config/rudi.toml`; translators then use three actions:
*Get translation project*, *Save changes* and *Prepare publication*. GUI, CLI and MCP all call the
same `Workflow` facade.

The workflow itself comes from [Rudi](https://github.com/mcpride/rudi-git), which took it over from
Susi and generalized it: `rudi-git` (state, git commands, configuration, GitLab and GitHub, access
tokens; no I/O of its own) and `rudi-git-native` (git as a process, HTTP, files). Changes of the
workflow belong there; `susi-workflow` only adds what is special about translation projects.

```mermaid
flowchart TB
    callers["GUI, CLI, MCP"] --> wf["Workflow<br/>detect, status, fetch, save, publish"]
    wf --> paths["paths<br/>files belonging to the project"]
    wf --> profile["profile<br/>names, defaults, template"]
    wf --> messages["messages<br/>wording, translation"]
    deepl["susi-deepl"] --> secret["secret<br/>credential helper"]
    wf --> rudi["rudi-git<br/>WorkingCopy, config, Forge"]
    secret --> rudi
    rudi --> native["rudi-git-native<br/>ureq, rustls, OS certificate store"]
    native --> gitexe[["git executable"]]
    native --> server[("GitLab / GitHub server")]
```

| Module      | Responsibility                                                                                     |
|-------------|----------------------------------------------------------------------------------------------------|
| `flow`      | `Workflow` facade without `async`. Every action opens the working copy again (configuration and branch may have changed) and sets the files of the project as Rudi's content |
| `paths`     | Files of a project: the `.slp`, its sources and outputs, linked files, the screenshot folder        |
| `profile`   | Susi's `Profile`: `.susi/workflow.toml` as a fallback for `.config/rudi.toml`, `.git/susi/`, `SUSI_FORGE_TOKEN`, `susi-token`, `refs/susi/backup`, default texts and branch pattern, the preferred workflow `translations`, template of `workflow init` |
| `messages`  | Translator hook of `rudi-git`: Susi's words ("translation project") and the catalog `de-workflow.tsv`. A message missing there appears in Rudi's English |
| `secret`    | Other secrets in git's credential helper (DeepL API key)                                            |

The configuration can have several named workflows. `Profile::preferred_workflow` of `rudi-git`
implements Susi's order: the workflow the user chose (stored in `.git/susi/workflow.local.toml`, also
`standard`), then `translations`, then the standard workflow. A personal branch keeps its workflow.
`Workflow::workflows` lists them, `select_workflow` only stores a choice. `fetch_workflow` (dialog
*Get translation project*, `fetch -workflow:`, MCP) gets the project with another workflow first and
stores the choice after that, so a failed fetch leaves the previous selection.

### 7.1 Workflow state

The status bar shows a state derived from the working copy and, when online, from the server.
`Detached` is entered when a specific commit or tag is checked out (read-only).

```mermaid
stateDiagram-v2
    [*] --> UpToDate
    UpToDate --> UpdateAvailable: newer commit on default branch
    UpdateAvailable --> UpToDate: Get translation project
    UpToDate --> Modified: project files changed
    Modified --> Saved: Save changes, commit and push to personal branch
    Saved --> InReview: Prepare publication
    Saved --> Modified: further changes
    InReview --> Modified: further changes
    Modified --> InReview: Save changes while request is open
    InReview --> Published: request merged or branch deleted
    Published --> UpToDate: Get translation project
    UpToDate --> Detached: Get a specific commit or tag
    Detached --> UpToDate: Get translation project
```

| State             | Label in the UI                    |
|-------------------|------------------------------------|
| `UpToDate`        | Up to date                         |
| `UpdateAvailable` | Update available                   |
| `Modified`        | Changes not saved on the server    |
| `Saved`           | Saved, not published               |
| `InReview`        | In review                          |
| `Published`       | Published                          |
| `Detached`        | Fixed version                      |

### 7.2 Save and publish

```mermaid
sequenceDiagram
    actor T as Translator
    participant App as GUI / CLI / MCP
    participant Core as susi-core
    participant WF as Workflow
    participant Git as git
    participant Forge as GitLab / GitHub
    T->>App: Save changes
    opt save.build = true
        App->>Core: ops::build_project
    end
    App->>Core: slp::save
    App->>WF: save(project, options)
    WF->>Git: status snapshot
    alt on default branch
        WF->>Git: switch -c personal branch from branch_pattern
    end
    WF->>Git: add and commit project paths only
    WF->>Git: push -u (GitLab with ci.skip push option if requested)
    T->>App: Prepare publication
    App->>WF: publish(options)
    WF->>Forge: merge_requests for the branch
    alt request already open
        WF->>Forge: update_merge_request
    else no open request
        WF->>Forge: create_merge_request
    end
    WF->>WF: remember request in .git/susi/merge-requests.json
```

*Get translation project* runs `git fetch`, sets uncommitted changes aside with `git stash` and
unpushed commits in a backup ref (`refs/susi/backup/...`), then switches to the latest commit of
the default branch. Nothing a translator did is lost silently.

---

## 8. Machine translation (`susi-deepl`)

`susi-deepl` translates project cells with the [DeepL API](https://developers.deepl.com/) (Free
keys ending in `:fx` use `api-free.deepl.com`, others `api.deepl.com`). GUI, CLI and MCP share it.

| Module         | Responsibility                                                                 |
|----------------|--------------------------------------------------------------------------------|
| `client.rs`    | `POST /v2/translate`, `GET /v2/usage`, `GET /v3/languages` (fallback `/v2/languages`); repeats requests on 429/5xx with doubling pauses (`Retry-After` respected); maps 403/456 to typed errors; server: `SUSI_DEEPL_URL`, the configured endpoint, otherwise by the key's plan; no `Authorization` header without key |
| `key.rs`       | API key: `DEEPL_AUTH_KEY`, otherwise git's credential helper (user `susi-deepl`, host `api.deepl.com`, via `susi_workflow::secret`); `client(endpoint)` works without key only for a custom endpoint |
| `langs.rs`     | Project language → DeepL code from the live language list (`en` → `en-US`, `pt` → `pt-PT`, `zh.tra` → `zh-Hant`, `es-MX` → `es-419`, `de-CH` → `de`); `ß` → `ss` for `de-CH`/`de-LI` |
| `markup.rs`    | Texts as XML for `tag_handling=xml`: placeholders, escapes, entities and single tags become `<x id="N"/>`, tag pairs `<g id="N">…</g>`; white space and `&` hotkeys (RESX, Qt) are removed and re-applied; the answer is checked (every id once, same number of line breaks) |
| `translate.rs` | `plan` → `run` → `apply` (below); `suggest` for a single text                   |
| `chat.rs`      | Copy and paste instead of `run`: `Bridge` splits a `Plan` into prompts per language pair (JSON list, tags with single quotes), reads pasted answers object by object (HTML-decoded, only the prompt's tags are tags; ids unique in the bridge, the last occurrence counts) and returns an `Outcome` with the new translations for `apply` |

```mermaid
sequenceDiagram
    participant UI as Front end (UI thread)
    participant W as Worker thread
    participant D as DeepL API
    UI->>UI: plan(project, options, rows): cells, same original sent once, ICU plural/select skipped
    UI->>W: spawn with the Plan (no access to the project)
    W->>D: GET /v3/languages (once per client)
    loop per (source, target, context): requests of up to 50 texts
        W->>D: POST /v2/translate (tag_handling=xml, preserve_formatting, formality prefer_*)
        D-->>W: translations, billed characters
        W->>W: restore placeholders and tags; Progress.done += n; stop if Progress.cancel
    end
    W-->>UI: Outcome (mpsc channel)
    UI->>UI: apply: write Auto translated / Best guess, skip cells changed meanwhile
```

- Rows marked *Do not translate*, excluded rows and pictures/binary data are skipped like in the
  TM. With row comments as context, a commented row gets its own request (DeepL's `context`
  parameter applies to a whole request and is not billed).
- Errors after which no request can succeed (no key, 403, 456, connection) stop the run; if
  translations were already received, they are applied and the error is listed. Other errors
  (e.g. a glossary without the language pair) stop only that language.
- `susi-cli translate -engine:tm,deepl` and the GUI option *Take exact matches of the translation
  memory first* pass the cells the TM had no match for (`TranslateReport::missed`) to
  `plan_cells`.
- Tests use a local HTTP stand-in (`crates/deepl/tests/deepl.rs`; `SUSI_DEEPL_URL` for the CLI
  executable) and never reach DeepL.

---

## 9. Cross-cutting concerns

### 9.1 File fidelity

Compatibility with existing Sisulizer projects is the central constraint:

- `.slp` files written by Sisulizer 4.0.353 or newer are reproduced byte for byte when nothing was
  changed; the round-trip test covers all fixtures in `testdata/`.
- `xml` keeps attribute order, unknown elements and whitespace; `model` stores everything it does
  not interpret verbatim.
- Builders copy the original file and only replace values; `TextStyle` restores BOM, CRLF and the
  trailing newline of the original.
- Before overwriting a project, `slp::save` keeps the previous version as `*.~slp`.
- Data Sisulizer does not know stays out of the `.slp`: Sisulizer drops unknown elements and
  attributes when it saves a project (verified with SlMake 4.0.374). Screenshots therefore live
  in `<project>.files/`, and their links address rows by source and context so they survive
  scans; links to vanished rows are reported as orphaned.
- Pictures and binary data, by contrast, are stored like Sisulizer stores them (hex in the
  `.slp`, translations linked via `filename`/`filedate`), verified against SlMake 4.0.374 with the
  fixture `testdata/projects/custom-data/`. Linked files are compared by content, so checkouts do
  not change the project.

### 9.2 User interface localization

- Texts in the code are English and serve as lookup keys: `t("...")`, `tf!("... {x}", x = ..)`,
  `trn(n, one, other)`, `tr_ctx(context, ...)`.
- The German catalogs `crates/core/src/i18n/de-*.tsv` are embedded with `include_str!`; missing
  entries fall back to English. A unit test checks completeness, orphans and placeholders.
- The current language is thread-local. The GUI sets it every frame and passes it to worker
  threads; the MCP server keeps English.
- Susi maintains its own catalogs as a Susi project (`i18n/susi-i18n.slp` with TSV sources).

### 9.3 Configuration and stored data

| What                     | Location                                         | Written by                |
|--------------------------|--------------------------------------------------|---------------------------|
| User settings            | `%APPDATA%\susi\settings.json` (override: `SUSI_CONFIG_DIR`) | GUI                |
| Window layout            | `%APPDATA%\susi\window.ron` (position, size, maximized, dock layout) | GUI (eframe) |
| Translation memory       | `%APPDATA%\susi\susi-tm.tmx` (configurable, CLI `-tm:`) | GUI, CLI, MCP      |
| Workflow configuration   | `%APPDATA%\susi\workflow.toml`, `.config/rudi.toml` (older: `.susi/workflow.toml`), `.git/susi/workflow.local.toml` | developer, `workflow init` |
| Merge request cache      | `.git/susi/merge-requests.json`                  | `susi-workflow`           |
| Forge token              | git credential helper (Windows Credential Manager) or `SUSI_FORGE_TOKEN` | *Sign in*, `workflow login` |
| DeepL API key            | git credential helper (user `susi-deepl`, `https://api.deepl.com`) or `DEEPL_AUTH_KEY` | Options, tab *Translation providers*; `deepl login` |
| DeepL endpoint, last choices | `settings.json` (`deepl`: `endpoint`, `formality`, `glossary`, `use_comments`, `tm_first`; never the key); `SUSI_DEEPL_URL` overrides the endpoint | GUI |
| UI language override     | `SUSI_LANG`, CLI `-uilang:`                      | user                      |
| Screenshots              | `<project>.files/screenshots.json` and `screenshots/` next to the `.slp` | GUI, CLI, MCP (with the project) |
| Linked translation files | anywhere, `filename` relative to the `.slp` (pictures and binary data) | translator; read by GUI, CLI, MCP |

### 9.4 Error handling and code rules

- Library errors are typed (`susi_core::Error`, `susi_workflow::Error` = `rudi_git::Error`) and
  converted to messages at the front ends.
- `susi-core` and `susi-workflow` deny `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!` and
  `unreachable!`; `unsafe` code is forbidden workspace-wide.
- Clippy denies high cognitive complexity, too many arguments and wildcard imports.

### 9.5 Security

- Configuration files hold only token *references*; values that look like tokens (`glpat-…`,
  `ghp_…`, `github_pat_…`) are rejected.
- Git never asks on a terminal (`GIT_TERMINAL_PROMPT=0`). The sign-in window of Git Credential
  Manager may open in the GUI and CLI for commands that contact the server, never for MCP
  (`GCM_INTERACTIVE=never`). Recorded commands never include credentials.
- HTTPS uses rustls with the operating system's certificate store, so self-hosted servers with
  company CAs work without extra configuration.
- The workflow commits only files that belong to the project (and `content.paths`), never other
  changes in the working copy.
- The DeepL API key is never written to a file of Susi; error messages and `Debug` output show it
  shortened (`279a…42a0:fx`). A key is stored only after DeepL accepted it (`/v2/usage`).
- Texts leave the machine only when the user starts a DeepL translation (or suggestion); the
  original, its row comment (optional context) and nothing else of the project are sent.

### 9.6 Concurrency

| Front end | Model                                                                                     |
|-----------|-------------------------------------------------------------------------------------------|
| GUI       | Single UI thread; at most one git worker thread and one DeepL worker thread, results returned through `mpsc` channels; one thread polling the project file, which only wakes the UI (`request_repaint`) |
| CLI       | Sequential tasks on the main thread                                                       |
| MCP       | Multi-threaded tokio runtime; tool calls serialized by `Arc<Mutex<Session>>`              |

`susi-core` itself is synchronous and has no global mutable state apart from the thread-local UI
language.

---

## 10. Testing

| Level             | Location                          | What it covers                                                        |
|-------------------|-----------------------------------|-----------------------------------------------------------------------|
| Unit tests        | `#[cfg(test)]` in most modules    | Parsers, builders, patterns, filters, status logic, i18n catalogs     |
| Core integration  | `crates/core/tests/ops.rs`        | Scan/build of the demo projects, expected drift, RESX build vs. Sisulizer output |
| Round trip        | `crates/core/tests/samples.rs`    | Load and save all `.slp` fixtures, byte-identical or stable           |
| Custom data       | `crates/core/tests/custom_data.rs` | RESX pictures and binary data: scan and build compared with Sisulizer's results, linked files, excluded types |
| Workflow          | `crates/workflow/tests/flow.rs`   | End to end with real git repositories (bare "server", developer and translator clones) and a fake `Forge` |
| DeepL             | `crates/deepl/tests/deepl.rs`     | Translating projects against a local HTTP stand-in for the DeepL API (batches, retries, errors, options) |
| MCP               | `crates/mcp/tests/mcp.rs`         | rmcp client against `SusiServer` over an in-memory duplex stream      |
| CLI               | `apps/susi-cli/tests/cli.rs`      | Task chains and exit codes through `susi_cli::run_with`               |
| GUI               | `apps/susi/src/tests.rs`          | Headless frames of the full UI against real projects                  |
| WebAssembly       | `crates/wasm/tests/session.rs`    | Session of the VS Code extension: edits as line changes, scan and build with files in memory compared with files on disk |
| Merge             | `crates/core/tests/merge.rs`, `crates/wasm/tests/merge.rs` | Conflicts, suggestions and decisions; changes of one side to every project in `testdata` give exactly that side; versions from git and from conflict markers |
| VS Code extension | `apps/vscode/test`                | `wasm.test.mjs`: WebAssembly in Node; `suite/`: extension host on the desktop (with a real merge conflict of git) and in the browser; `ui.mjs`: keyboard and mouse with Playwright |

All tests work on copies in temporary directories; `testdata/` is never modified. `cargo xtask ci`
runs rustfmt, clippy (`-D warnings`) and all tests.

---

## 11. Build, CI and release

```mermaid
flowchart LR
    trigger["Push or pull request"] --> test["test<br/>cargo xtask ci<br/>Windows, Linux, macOS"]
    trigger --> help["user guide<br/>cargo xtask help --check"]
    trigger --> vscode["VS Code extension<br/>cargo xtask vscode, tests"]
    test -- "push to main" --> release["semantic-release<br/>version from Conventional Commits,<br/>CHANGELOG, set-version, tag, draft release"]
    help -- "push to main" --> release
    vscode -- "push to main" --> release
    release -- "new version" --> build["build<br/>cargo xtask dist + sbom<br/>windows-x64, linux-x64, macos-arm64"]
    release -- "new version" --> extension["extension<br/>cargo xtask vscode (.vsix)"]
    extension --> publish
    build --> publish["publish<br/>draft becomes latest release"]
    publish --> pages["online help<br/>user guide to GitHub Pages"]
```

- `xtask` bundles the build automation: `ci`, `fmt`, `lint`, `test`, `dist` (release build with
  embedded icon and version info, user guide in `dist/help/`), `help` (user guide, see
  [maintaining the user guide](user-guide.md)), `sbom` (CycloneDX per application via
  cargo-cyclonedx), `icons` (renders `susi.svg` to `.ico`/`.png`) and `set-version`.
- `apps/*/build.rs` embed icon and version resources into the Windows executables via `winresource`.
- Release archives contain `susi`, `susi-cli`, their SBOMs, the user guide (`help/en`, `help/de`),
  `README.md` and `CHANGELOG.md`, each with a `.sha256` checksum.

---

## 12. VS Code extension (`apps/vscode`, `susi-wasm`)

The extension is a second user interface for the same rules. It is one bundle for the desktop and
the browser (web worker), without Node modules, and has no logic about projects of its own: that is
`susi-core`, compiled to WebAssembly by `crates/wasm`. The reasons for this design are in the
[concept](vscode-extension-concept.md).

```mermaid
flowchart LR
    subgraph webviews["Webviews"]
        sheet["sheet<br/>visible rows only"]
        text["Susi Text"]
    end
    subgraph host["Extension host or web worker"]
        ext["model.ts, trees.ts,<br/>listView.ts, commands"]
        wasm["SusiProject<br/>(susi-wasm, susi-core)"]
    end
    doc[("TextDocument<br/>.slp")]
    files[("workspace.fs")]

    sheet <-- "messages (protocol.ts)" --> ext
    text <--> ext
    ext -- "edit, scan, rows (JSON)" --> wasm
    wasm -- "changed lines" --> ext
    ext -- "WorkspaceEdit" --> doc
    doc -- "text changed" --> ext
    ext <-- "missing files" --> files
```

- **The document belongs to VS Code.** Undo, redo, save, hot exit and comparing work as for every
  text file. `SusiProject` returns a change as one block of replaced lines, so that an edit is one
  undo step. After every change of the document `sync` compares the text; if it is not the expected
  one (undo, git, another editor), the project is read again. Rows are addressed by an id that is
  only valid for one revision; an edit with an older revision is refused.
- **Files for scan, build and validation.** WebAssembly cannot wait for a file. `susi_core::files`
  is the only access to source and localized files: native programs use the disk, the extension a
  `Memory`. A file that is not in it is recorded as missing; the extension loads all missing files
  and repeats the operation until nothing is missing. It works on a copy of the project until then.
- **Validation results and comments** are webviews with a table (`listView.ts`, `webview/list.ts`),
  because tree views have no columns and no horizontal scroll bar. They share the columns with the
  sheet (`webview/columns.ts`). Excluded validations are written to the `.sds` file at once.
- **Undo in the sheet** goes through the queue of the edits (`Model.undo`); the undo of VS Code could
  overtake an edit that is still on its way to the document.
- **Merge conflicts.** A project with conflict markers cannot be read, so the sheet shows the
  conflicts instead (`merge.ts`, `webview/merge.ts`). The versions come from the index of git through
  the git extension of VS Code, without it from the markers. `SusiMerge` keeps the decisions and
  merges again after each one (`susi_core::merge`); conflicts have ids that stay the same. Applying replaces the
  document in one undo step.
- **Texts of the user interface** come from the catalogs of `susi-core` (`uiTexts`), only those that
  VS Code needs before the start (`package.nls*.json`) or for messages of the extension (`l10n/`)
  are in `apps/vscode`.
- **Version:** `package.json` has `0.0.0`; `cargo xtask vscode` packages with the workspace version.
