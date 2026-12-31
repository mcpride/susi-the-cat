# Susi the CAT for VS Code

Opens translation projects of [Susi the CAT](https://github.com/mcpride/susi-the-cat) and
Sisulizer 4 (`.slp`) in a translation sheet: translate, scan the sources, build the localized files
and validate the translations. The extension runs in VS Code on the desktop and in the browser,
without any other program. The user interface is in English and German.

![Translation sheet with the side bar and the panel Susi Text](https://raw.githubusercontent.com/mcpride/susi-the-cat/main/apps/vscode/images/sheet.png)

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

*Reopen as text* in the menu of the editor shows the XML of the project.

## Merge conflicts

If git reports a conflict in an `.slp` file, open the file in the sheet. From the text editor, the
merge button at the top right or *Susi: Resolve merge conflicts* does this. Instead of the
translations you see the conflicts.

The projects are merged by languages, sources, rows and translations, not by lines. What only one
side has changed is already taken over, and dates and counters are no conflicts. For the rest you choose
the **current** version (your branch; in a rebase, the branch you rebase onto), the **incoming** one
or, for texts, write your own. There is a suggestion if there is a reason for one:

- The newer translation, by the dates in the project. They are in the local time of the computer
  that wrote them, so changes from different time zones can be in the wrong order.
- The original text and the rows that are in the source file (only in a trusted workspace).
- A translation that was made for the original text that is kept. If only the other one is left, it
  is marked *For review*.

![Conflicts of a project with the current and the incoming version](https://raw.githubusercontent.com/mcpride/susi-the-cat/main/apps/vscode/images/merge.png)

*Apply merge* is available when everything without a suggestion is decided. It is one undo step.
Check the result, then *Save and stage* marks the file as resolved in git.

The versions come from git. In the browser they come from the conflict markers in the file; then,
without `git config merge.conflictStyle diff3`, the common version is unknown and more has to be
decided. Conflicts that you have already resolved by hand in the text are merged again from the
versions of git.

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

Creating projects, translation memory, machine translation, git workflow, screenshots, and export
and import. Use the desktop application or `susi-cli` for them.

## Installation

Search for **Susi the CAT** in the Extensions view of VS Code. Without the Marketplace, download
`susi-the-cat-<version>.vsix` from the [releases](https://github.com/mcpride/susi-the-cat/releases)
and run *Extensions: Install from VSIX...*.
