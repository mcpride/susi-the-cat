# Options

*Tools › Options…* contains the personal settings. They apply to all projects.

## General

| Setting | Meaning |
|---|---|
| *Translation memory (TMX)* | The file of the [translation memory](translation-memory.md). Empty: the default file in the settings folder of Susi. |
| *Minimum fuzzy match* | How similar a text must be, in percent, to be offered as a suggestion from the translation memory. |
| *User interface language* | *Automatic (system language)*, *English* or *Deutsch*. Takes effect immediately. |
| *Theme (light)*,<br>*Theme (dark)* | The colors of the light and of the dark theme: *Frost* or *Paper*, *Slate* or *Charcoal*. |
| *Automatically save translated texts<br>to the translation memory when saving* | Adds your translations to the translation memory every time you save the project. |
| *Show "Context" column*,<br>*Show "Row comment" column*,<br>*Show "Translated on" column* | The optional columns of the [translation sheet](sheet.md). |
| *Dark theme* | The dark theme instead of the light one. |
| *Animate the cat in the top right corner* | Every 15 to 30 seconds, the cat next to the toolbar blinks, winks, flicks its ears or twitches its whiskers. Off: the cat sits still until you click it. |

The themes and *Dark theme* change the colors while the dialog is open, so you can try them out;
*Cancel* brings back the previous colors.

The columns and the dark theme can also be switched in the menu *View*, the user interface
language in *Tools › User interface language*.

## Translation providers

The group *DeepL* holds the API key and the endpoint for
[machine translation with DeepL](machine-translation.md):

| Setting | Meaning |
|---|---|
| *New key*, *Check and store* | Susi checks the key with DeepL and stores it in the credential manager of the operating system, not in the settings. |
| *Endpoint* | Empty: the server of DeepL that fits the key. Otherwise another server, for example a regional endpoint or a proxy. |
| *Show characters used* | How many characters of the current billing period are used. |
| *Remove stored key* | Removes the key from the credential manager. |

## Where Susi keeps its settings

Susi keeps the settings, the default translation memory and the size and position of its window
in a settings folder of your user account:

- Windows: `%APPDATA%\susi`
- Linux and macOS: `~/.config/susi`
