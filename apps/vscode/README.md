# Susi the CAT for VS Code

Opens translation projects of [Susi the CAT](https://github.com/mcpride/susi-the-cat) and
Sisulizer 4 (`.slp`) in a translation sheet: translate, scan the sources, build the localized files
and validate the translations. The extension runs in VS Code on the desktop and in the browser,
without any other program. The user interface is in English and German.

## Translating

Open an `.slp` file. The language and the search are above the sheet.

| Key | Effect |
|---|---|
| `Enter`, `F2`, double click | edit the text; texts with several lines are edited in the panel **Susi Text** |
| typing | replaces the text |
| `Enter`, `Tab` in a cell | take over the text and go to the next row; `Tab` edits it at once |
| `Esc` in a cell | discard the text |
| `Delete` | clear the translations of the selected rows |
| `Shift` or `Ctrl` with a click, `Ctrl+A` | select several rows |
| `Ctrl+Enter`, `Ctrl+Shift+Enter` in **Susi Text** | next, previous row |

The context menu of a row sets the status, copies the original or marks the row as
"do not translate". Undo, redo and save work as in every editor of VS Code.
Saving by hand also sets the date of the project; auto save, which is on in the browser, does not.

The dividers in the header change the width of the column to their left; a double click restores
the default width.

- **Side bar "Susi":** the sources and languages of the project and the filter by status. The `+`
  of a list adds a source or a language, the menu of an entry removes it. The gear of a source
  opens its properties: original language, output directory, file pattern and the options of its
  file format.
- **Panel "Susi Text":** original, translation and comments of the current row.
- **Panel "Susi Results":** validation results, comments and statistics. A click shows the row.
  `Ctrl+C` or the button at the top copies the selected entries, without a selection all of them.

*Reopen as text* in the menu of the editor shows the XML of the project, for example to resolve a
merge conflict.

## Scan, build and validate

The buttons are at the top right of the sheet. *Scan* takes over new and changed texts from the
source files as one undoable change of the project. *Build* writes the localized files. Both read
and write files next to the project and therefore need a trusted workspace.

*Exclude* in the menu of a validation result switches this check off for the row, in all languages.
*Excluded original validations…* and *Excluded translation validations…* list these checks to
switch them on again. As in Susi and Sisulizer they are stored in the `.sds` file next to the project.

In the browser, only files of the open repository can be reached. Sources outside of it are
reported as missing.

## Not included

Translation memory, machine translation, git workflow, screenshots, export and import, and
adding languages or sources. Use the desktop application or `susi-cli` for them.

## Installation

Download `susi-the-cat-<version>.vsix` from the
[releases](https://github.com/mcpride/susi-the-cat/releases) and run *Extensions: Install from
VSIX...* in VS Code.
