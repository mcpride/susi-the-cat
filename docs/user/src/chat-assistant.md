# Translating with a chat assistant

If you use a chat assistant like Microsoft 365 Copilot Chat, it can translate your text without any setup: Susi writes a prompt with the text, you paste it into the chat, and then paste the response back into Susi. You don’t need an API key or an administrator. The text is forwarded to the chat assistant you’re using, according to the rules your chat assistant is configured for.

## Translating

1. Choose *Translation › Translate with chat assistant…*. For the rows the sheet shows in one
   language column, choose *Column › Translate with chat assistant…* or use the context menu of the
   column header.
2. Choose the options and click *Start*. They are the same as for
   [DeepL](machine-translation.md): *Replace existing translations*, *Take exact matches of the
   translation memory first*, *Only rows of the current view*, *Only current language* (on by
   default), *Formality* and *Send row comments as context*.
3. Click *1. Copy prompt* and paste the prompt into the chat assistant.
4. Copy the answer, best with the copy button of the code block in the answer, and paste it into
   the field below *2. Paste the answer of the chat assistant*.
5. Click *3. Take over answer*. The translations are written at once, and Susi offers the next
   prompt until all texts are translated.

Larger translations are split into several prompts. *Characters per prompt* sets their size:
lower it if the chat assistant cuts off long messages or answers.

While you work in the chat, the dialog stays open; close it with *Close*. You can close it at any
time: the translations taken over stay, the other texts remain untranslated.

## What Susi checks

- Every text has a number. Susi matches the answer by these numbers, so their order does not
  matter, and it does no harm to paste the prompt along with the answer, or an answer twice.
- Placeholders and tags are protected like for DeepL, as `<x id='0'/>`. A translation with all of
  them gets the status *Auto translated*, one with a missing or doubled placeholder *Best guess*.
  A translation with a tag that was not in the prompt is not taken over; Susi asks for the text
  again in the next prompt.
- If the chat assistant cuts off its answer, Susi takes the complete translations and asks for
  the rest again.
- Like for DeepL, ICU messages with plural or select cases, texts without words, rows marked
  *Do not translate*, excluded rows, pictures, binary data and the header fields of gettext (PO)
  files are not sent. For gettext files the context (`msgctxt`) and, for plural messages, the
  numbers of each plural form go with the text.
- Chat assistants like to answer with `&lt;` instead of `<`. Susi reads such answers correctly.

## Tips

- Start a new chat for every translation, so that earlier messages do not influence it.
- Check the results with the filter for *Auto translated* and *Best guess* and with the
  [validation](validation.md).
