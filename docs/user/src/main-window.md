# The main window

![The main window](images/main-window.jpg)

The window has these parts:

| Part | What it is for |
|---|---|
| Menu bar | All commands, sorted by topic. |
| Toolbar | Frequently used commands and the current language. |
| [Project tree](project-tree.md) (left) | The files of the project and their structure. A click shows only the texts of that part. |
| [Translation sheet](sheet.md)<br>(center) | The texts with original, translations and status. This is where you translate. |
| [Filter bar](filter.md) (right) | Shows only the texts you need, for example only the untranslated ones. |
| Output area (bottom) | Tabs for the [output](output.md), [validation results](validation.md), [search results](search.md), [statistics](statistics.md), [comments](comments.md), the [text editor](text-editor.md) and [screenshots](screenshots.md). |
| Status bar | The selected row, an active filter, unsaved changes and the file of the selected text. |

## Arranging the panels

The project tree, the translation sheet, the filter bar and every tab of the output area are
panels with a tab at the top. The table above shows where they are at first. You can arrange
them as you like:

- **Move**: drag a tab into the tab row of another panel. It becomes one more tab there.
- **Split**: drag a tab onto an edge of a panel. The panel is split and the tab gets the new half,
  for example to see the validation results next to the output.
- **Resize**: drag the gap between two panels.
- **Close**: click the × of a tab. The translation sheet cannot be closed. Its tab *Sheet* shows
  a dot while the project has unsaved changes.

The menu *View* shows and hides the project tree and the filter bar, and under *Output area*
each tab of the output area. A panel opens again beside the translation sheet, a tab of the
output area next to the other ones. Commands that show results open their tab too, for example
*Validation › Validate*. *View › Reset panel layout* restores the arrangement of the first
start. Susi remembers the arrangement for the next start.

## The toolbar

| Button | Command |
|---|---|
| <span class="icon file-plus"></span> <span class="icon folder-open"></span> <span class="icon save"></span> | New project, open project, save |
| <span class="icon plus"></span> Source | Add a file with original texts |
| <span class="icon refresh-cw"></span> Scan | Read the source files again and take over the changes (`F5`) |
| <span class="icon hammer"></span> Build | Write the translated files (`F9`) |
| Language | The current language, the language you translate into |
| All languages | Show all languages side by side, or only the current language |
| <span class="icon circle-check"></span> Validate | Check the translations |
| <span class="icon database"></span> TM | Translate with the translation memory |
| <span class="icon languages"></span> DeepL | Translate with [DeepL](machine-translation.md) |
| <span class="icon chart-column"></span> | Statistics |

If the project is part of a prepared git working copy, the toolbar also shows the buttons of the
[git workflow](git-workflow.md).

If the window is too narrow for all buttons, the toolbar continues in further rows. Buttons that
belong together stay in one row.

## The status bar

- `12 / 340`: the selected row and the number of rows shown.
- *Filter active*: not all rows are shown, because a filter is set or a part of the project tree
  is selected.
- *Modified*: the project has unsaved changes.
- At the end: the file of the selected text, otherwise the project file.

With the git workflow, the status bar also shows its state, see [Git workflow](git-workflow.md).
While DeepL translates, it shows how many texts are done and a button *Cancel*, see
[Machine translation with DeepL](machine-translation.md).
