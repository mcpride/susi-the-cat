# Maintaining the user guide

The user guide for translators and reviewers lives in [`docs/user`](../user/). It is written in
English as Markdown and built with [mdBook](https://rust-lang.github.io/mdBook/). The translations
are maintained with Susi itself: the pages are the Markdown source of a Susi project, which
translates them paragraph by paragraph (headings, paragraphs, list items, table cells) and builds
the translated pages.

```
docs/user/
  book.toml              mdBook configuration
  src/                   English pages (SUMMARY.md: table of contents)
  susi-help.slp          Susi project: Markdown source src\*.md (dialect mdBook), language de,
                         output ..\..\..\target\help-src\<iso>\<file>
  theme/                 language switcher (language.js), styles (susi.css) and the icons of the
                         app (icons.css, generated from assets/icons by `cargo xtask help`)
  language-select.html   start page of the online help (chooses the browser language)
```

The translated pages are not committed: `cargo xtask help` builds them into
`target/help-src/<lang>/` (with copies of the pictures of `src/`) and builds every language as a
book of its own from there.

## Tools

```powershell
cargo install mdbook --version 0.5.4 --locked
```

The version is pinned in `.github/workflows/ci.yml` as well; update both places together.

## Building

```powershell
cargo xtask help            # updates theme/icons.css, scans susi-help.slp, builds target/help/en/, target/help/de/
cargo xtask help --check    # as in CI: fails if theme/icons.css or susi-help.slp was out of date
cargo xtask dist            # release build; the guide goes to dist/help/ (next to susi.exe)
```

`target/help/index.html` is the start page of the online help. A development build of `susi`
in `target/debug` finds the guide in `target/help` as well, so `F1` can be tried without a
release build. To preview while writing, run `mdbook serve docs/user` (English) or, for German
after `cargo xtask help`, `$env:MDBOOK_BOOK__SRC = "$PWD\target\help-src\de"; mdbook serve docs/user`.

## Changing the English text

1. Edit the pages in `docs/user/src`. Write for translators, not developers: short sentences,
   menu paths in italics with `›` (*File › Open…*), keys as code (`Ctrl+S`), the exact labels of
   the user interface.
2. Link to pages, not to headings: the anchors of headings are derived from the translated
   text and differ per language.
3. Show a button by its icon as in the app: `<span class="icon lock"></span>`, with the name of
   the Lucide icon in `assets/icons`, not with a symbol of a font. The colours of the statuses are
   `<span class="swatch not-translated"></span>` (`best-guess`, `auto-translated`, `translated`,
   `for-review`, `complete`). The test `help::tests::guide_shows_the_icons_of_the_app` checks this.
4. Run `cargo xtask help`: it scans `susi-help.slp`, so new texts become rows *New* and a changed
   paragraph keeps its row and translation, marked *For review*. Commit the project with the
   change.
5. Update the translation (next section). `cargo test -p susi` fails until `susi-help.slp`
   matches the pages.

To keep a text untranslated, put `<!-- i18n:skip -->` before it; `<!-- i18n:comment … -->`
before a text becomes its row comment. Code blocks and HTML blocks are never translated.

## Translating

1. Open `docs/user/susi-help.slp` in Susi. If the pages changed since the last
   `cargo xtask help`, *Project › Scan for changes* (`F5`) or `susi-cli scan
   docs/user/susi-help.slp`. Each page is a node of the project tree (`SUMMARY.md`,
   `sheet.md`, …).
2. Translate. Keep Markdown as it is: `*italic*`, `**bold**`, `` `code` ``, links
   `[text](page.md)` with the target unchanged, and icons `<span class="icon lock"></span>`. Line
   breaks are not needed: Susi wraps a paragraph like the English one. Use the labels and key
   names of the German user interface (`crates/core/src/i18n/de-gui.tsv`, `Strg+S`).
3. Run `cargo xtask help` and check `target/help/de/`. Texts without a translation appear in
   English; translations *For review* or *Best guess* are used as they are. *Project › Build*
   (`F9`) writes the German pages into `target/help-src/de/` as well.
4. Commit the project.

The test `help::tests::translations_match_the_susi_project` checks that the project is up to date
with the pages and builds every page.

## Adding a language

1. Add the language to `susi-help.slp` (*Project › Languages…*) and translate it.
2. Add it to `HELP_LANGUAGES` in `xtask/src/main.rs` (with the book title), to `languages` in
   `docs/user/theme/language.js`, to `language-select.html` and to `LANGUAGES` in
   `apps/susi/src/help.rs`.

## Context help (F1)

`apps/susi/src/help.rs` maps the open dialog, the tab of the output area or the panel under the
mouse pointer to a page (`topic`). The pages are file names in `docs/user/src` without `.md`; the
tests check that every page exists and is listed in `SUMMARY.md`. Susi opens
`help/<lang>/<page>.html` next to the executable (the guide of this version), otherwise the online
help `https://mcpride.github.io/susi-the-cat/<lang>/<page>.html` (the latest release).

## Publishing

The release workflow attaches the guide to every archive (`help/`) and deploys the guide of the
release to GitHub Pages (job *online help*). This requires *Settings › Pages › Source: GitHub
Actions* in the repository, once. The search of the online and offline help works per language:
every language is a book with its own search index.
