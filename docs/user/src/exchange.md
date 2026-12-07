# Exchanging files

Not everybody who translates has Susi. You can export the texts into a file, send it to a
translator or an agency, and import the translated file again.

## Formats

| Format | Extension | Good for |
|---|---|---|
| Excel workbook | `.xlsx` | Translators who work in Excel; screenshots can be embedded. |
| CSV | `.csv` | Other spreadsheet programs (separated by semicolons). |
| Text | `.txt` | Simple tools (separated by tabs). |
| XLIFF 1.2 | `.xlf` | Translation tools of agencies (one file per language). |
| TMX | `.tmx` | Translation memories of other tools. |

## Exporting

1. Set a filter if you want to export only some rows, for example only *Not translated*.
2. Choose *File › Export (Excel, CSV, XLIFF, TMX)…* and enter a file name. The extension decides
   the format.
3. Choose the options and click *Export*:

| Option | Meaning |
|---|---|
| *Languages* | The languages to export. *All languages* above the list selects or clears all of them at once. |
| *Only rows of the<br>current view* | Only the rows the sheet shows now, otherwise all rows. |
| *"Original" column* | The original texts (Excel, CSV and text; XLIFF always contains them). Without them, the import cannot recognize originals that have changed since the export. |
| *Status columns*,<br>*Translation comment<br>columns* | A status and a translation comment column for every language. |
| *Row status column*,<br>*Row comment column*,<br>*"Max. characters" column* | More information on the rows. |
| *Include<br>"Do not translate" rows* | Also exports the rows that must not be translated. |
| *Language of<br>column headers<br>and status values* | The language of the column titles and status values: English unless you choose another one, for example the language of the user interface. |
| *Screenshots* | Whether screenshots are embedded (Excel, on a second worksheet), copied as files next to the export with links, or left out. |

Tell the translators to keep the columns *Source*, *Context* and *Original* unchanged: Susi needs
them to find the rows again.

### Arranging the columns

For Excel, CSV and text files the dialog has a second tab, *Columns*. It lists the columns the
file gets with the options you chose, from the first to the last. Each entry shows the column and,
below it, its header in the file.

- To move a column, drag it by the handle on its left to its new place. Near the upper or lower
  edge the list scrolls.
- `Esc` cancels a move you started.
- *Restore default order* brings back the order Susi uses by default.

A column you switch on later takes its place next to the columns it belongs to, for example the
status of a language behind its translation. Screenshot columns always come last. Susi remembers
the order for the next export. The import finds the columns by their headers, whatever their
order.

## Importing

Choose *File › Import…* and select the translated file. Then decide:

| Option | Meaning |
|---|---|
| *Overwrite existing<br>translations* | Replaces translations that are already in the project. Without it, only empty cells are filled. |
| *Skip rows whose<br>original has changed* | Ignores rows whose original has changed since the export, because the translation may no longer fit. |
| *Import translation<br>comments* | Takes over the translation comments of the file. |
| *Import row comments* | Takes over the row comments of the file as well (Excel, CSV and text files). Off by default. |
| *Status for imported<br>texts without a status* | The status for translations that come without a status column. |

Rows marked *Do not translate* and excluded rows stay unchanged, even if the file contains
translations or comments for them.

The tab *Output* shows how many translations were imported, kept or skipped. Column headers and
status values are recognized in every language of the user interface.

### Assigning the columns

For Excel, CSV and text files the dialog has a second tab, *Columns*. On the left it shows the
columns of the file with their first values, on the right the fields of the project. A line
connects a column with the field it is imported into. Susi draws the lines for the column headers
it recognizes. Columns without a line are not imported.

Columns with translation comments or row comments get their line only while the option to import
them is on. If you connect such a column yourself, Susi switches the option on.

- To connect a column, click it and then click the field, or the other way round.
- To connect a column with another field, click the column or its field: the line comes loose and
  follows the mouse pointer. Then click the new partner.
- A click on a line removes it. `Esc` or a click on an empty spot cancels a line you started.
- *Restore detected assignment* brings back the lines Susi recognized.

One column must be connected with *Context* or *Original*: with it, Susi finds the rows of the
project. If none is, or if Susi does not recognize a column, the dialog opens on the tab *Columns*.
