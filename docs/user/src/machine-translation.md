# Machine translation with DeepL

Susi can have texts translated by [DeepL](https://www.deepl.com/pro-api). This saves typing for
a first version: DeepL fills in the cells, you check and correct them. You need an API key of
DeepL API Free or DeepL API Pro. The texts are sent to DeepL and count towards the characters of
your DeepL plan.

## Storing the API key

1. Create an API key in your DeepL account (*API Keys*). A key of DeepL API Free ends in `:fx`.
2. In Susi, choose *Tools › Options…*, tab *Translation providers*. In the group *DeepL*, paste
   the key into *New key* and click *Check and store*.

Susi checks the key with DeepL and stores it in the credential manager of the operating system
(on Windows the Windows Credential Manager, through git). The key is not stored in the project or
in the settings, so it never ends up in a repository. *Show characters used* shows how many
characters of the current billing period are used, *Remove stored key* removes the key again.

Storing the key needs git (Git for Windows) with a credential helper. Without git, or on a build
server, set the environment variable `DEEPL_AUTH_KEY` to the key instead. If it is set, Susi uses
it instead of a stored key.

## Another server

Without an *Endpoint*, Susi sends the texts to the server of DeepL that fits the key:
`api-free.deepl.com` for keys ending in `:fx`, otherwise `api.deepl.com`. Enter another server,
for example a regional endpoint of DeepL or a proxy of your company, as *Endpoint*. If no key is
stored, Susi then sends the texts to it without a key: this suits a proxy that adds the key, or a
server compatible with DeepL that needs none. The servers of DeepL itself always need a key.

## Translating many texts at once

*Translation › Translate with DeepL…* (toolbar: <span class="icon languages"></span> DeepL) translates the empty cells:

| Option | Meaning |
|---|---|
| *Replace existing<br>translations* | Also translates cells that already have a translation. Without it, only empty cells are filled. |
| *Take exact matches<br>of the translation<br>memory first* | Takes over equal texts from the [translation memory](translation-memory.md) first. Only the rest is sent to DeepL: this saves characters and keeps your own wording. |
| *Only rows of the<br>current view* | Only the rows the sheet shows now. |
| *Only current language* | Only the current language instead of all languages. On by default. |
| *Formality* | Formal or informal address, for example "Sie" or "du" in German, for the languages DeepL supports it for. Other languages are translated as usual. |
| *Glossary ID* | ID of a glossary in your DeepL account (optional): DeepL then uses its terms. |
| *Send row comments<br>as context* | The row comment helps DeepL to understand a short text such as "Open", for example "Button that opens a file". The comment is not translated and not charged. |

The dialog shows how many cells and characters are sent at most. An equal text is sent only once
per language.

The translation runs in the background. The status bar shows how far it is; *Cancel* stops it
after the current request. You can keep working meanwhile: cells you change during the
translation stay as you changed them. Rows marked *Do not translate*, excluded rows, pictures and
binary data are skipped.

## Translating selected cells or a column

- *Row › Translate with DeepL*, also in the context menu of a cell: translates the selected cells
  of the current language at once. Like *Copy from*, it replaces translations that are already
  there. It uses the formality, glossary and row comment choices of the last translation with the
  dialog.
- *Column › Translate with DeepL…*, also in the context menu of a column header: opens the dialog
  for the rows the sheet shows in this column.

## What DeepL does not change

Susi protects the parts of a text that must not be translated:

- placeholders such as `{0}`, `{name}`, `{{count}}`, `%s`, `%1$d` or `%1`,
- tags such as `<b>…</b>` or `<br/>`; DeepL may move them to the right place in the sentence,
- spaces at the beginning and at the end, and line breaks,
- hotkeys (`&File`) in Windows and Qt texts: Susi sets the `&` before the same letter of the
  translation if it occurs, otherwise before the first letter. Check whether the hotkeys of a menu
  are still unique.

## Statuses of the results

- *Auto translated*: the translation has all placeholders, tags and line breaks of the original.
- *Best guess*: a placeholder, a tag or a line break is missing or appears twice. Check these
  texts first; the [validation](validation.md) shows what is wrong.

Find the results with the filter for *Auto translated* and *Best guess*, check them and set them
to *Translated*.

## Texts that are not sent

- ICU messages with plural or select cases, such as `{count, plural, one {# file} other {# files}}`
  in Flutter ARB files: DeepL would translate their keywords. Translate them yourself; the output
  says how many there are.
- Texts without words: only placeholders, numbers or punctuation.
- Pseudo languages, and languages DeepL does not support (the output names them).
- The header fields *Last-Translator* and *Language-Team* of gettext (PO) files: they hold your
  name and the name of your team, not a translation. Enter them yourself.

Susi chooses the variant DeepL offers for a language: English becomes American English (British
English for the other English regions), Portuguese European Portuguese, Chinese simplified
Chinese, Chinese (Taiwan) and Chinese (Traditional) traditional Chinese. For German (Switzerland)
Susi writes "ss" instead of "ß".

For gettext (PO) files, Susi also passes on the context of a text (`msgctxt`, for example
`female`) and, for plural messages, the numbers a plural form is used for in the target language.
Plural forms the target language does not have are left out.

## Suggestion in the text editor

In the [text editor](text-editor.md), *Suggest a translation* in the section *DeepL* translates
the selected text only. *Apply* takes over the suggestion as the translation.

## On the command line

`susi-cli translate -engine:deepl -lang:de app.slp` translates with DeepL; `-engine:tm,deepl`
takes exact matches of the translation memory first. `susi-cli deepl login` stores the API key,
`susi-cli deepl status` shows the characters used. Details: `susi-cli translate -h` and
`susi-cli deepl -h`.
