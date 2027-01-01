//! Help texts (modeled on `SlMake -h` / `SlMake <task> -h`).
//!
//! Layout, syntax lines, option names, keywords and examples stay in code; descriptions are translated.

use susi_core::i18n::t;
use susi_core::tf;

/// Column of option/task descriptions.
const INDENT: usize = 14;

/// One task or option line: name padded to the description column, continuation lines indented.
fn item(name: &str, desc: &str) -> String {
    let mut s = String::new();
    for (i, line) in desc.lines().enumerate() {
        if i == 0 {
            s += &format!(" {name:<w$} {line}\n", w = INDENT - 2);
        } else {
            s += &format!("{:INDENT$}{line}\n", "");
        }
    }
    s
}

/// Task line of a susi extension (not in SlMake), marked with "(susi)".
fn susi_item(name: &str, desc: &str) -> String {
    item(name, &format!("{desc:<46} (susi)"))
}

pub fn general(version: &str) -> String {
    let tasks = [
        ("add", t("Add a source (creates the project if needed)")),
        ("create", t("Create localized files (alias: build, make)")),
        ("duplicate", t("Translate duplicate strings")),
        ("export", t("Export data to a file (.xlsx, .csv, .txt, .xlf, .tmx)")),
        ("fillpseudo", t("Insert pseudo translation")),
        ("import", t("Import translations from a file")),
        ("remove", t("Remove unused items")),
        ("removepseudo", t("Remove pseudo translation")),
        ("report", t("Create a project report (.html, .txt, .json)")),
        ("scan", t("Scan the project")),
        ("translate", t("Translate with the translation memory or DeepL")),
        ("validate", t("Validate translations")),
    ];
    let susi_tasks = [
        ("savetotm", t("Save translations to the translation memory")),
        ("info", t("Show languages, sources and progress")),
        ("mcp", t("Start the MCP server (stdio) for AI agents")),
        ("workflow", t("Git workflow: get, save and publish translations")),
        ("screenshot", t("Manage screenshots of rows (context for translators)")),
        ("copy", t("Copy the original or another language")),
        ("deepl", t("DeepL API key, characters used and languages")),
    ];
    let options = [
        ("-q", t("Quiet mode. Only errors are shown.")),
        ("-a", t("ANSI mode (accepted; susi always writes UTF-8).")),
        ("-w", t("Result code 2 on errors, 1 on warnings, otherwise 0.\nWithout -w: 1 on errors, otherwise 0.")),
        ("-e", t("Show detailed error information.")),
        ("-h", t("Show help for a task, e.g. susi-cli export -h")),
        ("-nosave", t("Do not save the project file, even if it was changed.")),
        ("-forcesave", t("Save the project file even after an error.")),
        (
            "-uilang:X",
            t(
                "Language of help and messages: en, de or auto (SUSI_LANG or system language).\nDefault: environment variable SUSI_LANG, then the language setting of\nthe Susi GUI, then the system language.",
            ),
        ),
    ];
    let mut s = tf!("susi-cli {version} – Susi the CAT (SlMake compatible)", version = version);
    s += "\n\nSyntax: susi-cli <tasks> project.slp [-q] [-a] [-w] [-e] [-h] [-uilang:X]\n\n";
    s += t("<tasks> contains one or more tasks with their options:");
    s += "\n";
    s.extend(tasks.iter().map(|(n, d)| item(n, d)));
    s.extend(susi_tasks.iter().map(|(n, d)| susi_item(n, d)));
    s += t("Without a task, 'create' is run.");
    s += "\n\n";
    s += t("Options:");
    s += "\n";
    s.extend(options.iter().map(|(n, d)| item(n, d)));
    s += "\n";
    s += t("Options can also be given in the form --lang=de,fr.");
    s += "\n";
    s
}

fn lang_opt() -> String {
    item("-lang:X", t("Language codes separated by ; (e.g. de;fr-CA). Default: all languages."))
}

fn status_opt() -> String {
    item("-status:S", &format!("{}\nuntranslated, best, auto, translated, review, complete", t("Translation statuses, separated by ;:")))
}

fn filter_opts() -> String {
    item("-include:\"S\"", t("Only these sources (names, separated by ;).")) + &item("-exclude:\"S\"", t("Skip these sources."))
}

fn date_opts() -> String {
    item("-since:D", t("Only rows changed since D: 2026-11-01, \"2026-11-01 14:30\", today, yesterday, 7d (days), 12h (hours)."))
        + &item("-until:D", t("Only rows changed until D (a date without time includes the whole day)."))
        + &item("-datetype:S", &format!("{}\nany (default), created, changed, translated", t("Timestamp checked by -since/-until:")))
}

fn overwrite_opt() -> String {
    item("-overwrite", t("Replace existing translations."))
}

/// Help text: syntax line, description paragraph, option lines and optional examples.
fn page(syntax: &str, desc: &str, opts: &str, examples: &[&str]) -> String {
    let mut s = format!("Syntax: {syntax}\n{desc}\n");
    if !opts.is_empty() {
        s += "\n";
        s += opts;
    }
    if !examples.is_empty() {
        s += "\n";
        s += if examples.len() == 1 { t("Example:") } else { t("Examples:") };
        s += "\n";
        for e in examples {
            s += &format!("  {e}\n");
        }
    }
    s
}

fn workflow() -> String {
    let actions = item("status", t("State of the working copy (-online: also ask the server)."))
        + &item("workflows", t("Lists the workflows of the configuration (* = selected)."))
        + &item("select", t("Selects the workflow -workflow:ID for this working copy; the next\nfetch switches to it."))
        + &item("fetch", t("Get translation project: sets local changes aside and checks out\nthe latest version of the default branch."))
        + &item("save", t("Save changes: builds the localized files, saves the project and\ncommits and pushes the project files to a personal branch."))
        + &item("publish", t("Prepare publication: creates or updates the merge request (GitLab)\nor pull request (GitHub)."))
        + &item("init", t("Creates the configuration template .config/rudi.toml."))
        + &item("config", t("Shows the effective configuration."))
        + &item("login", t("Stores the access token (read from stdin) with git's credential helper."))
        + &item("logout", t("Removes the stored access token."));
    let opts = item("-online", t("status: run git fetch and query merge/pull requests."))
        + &item(
            "-workflow:W",
            t(
                "select, fetch: id of the workflow (standard: the standard workflow).\nDefault: the selected one, otherwise \"translations\", otherwise standard.",
            ),
        )
        + &item("-branch:B", t("fetch: check out branch B; save: save to the new branch B."))
        + &item("-commit:C", t("fetch: check out commit, tag or branch C read-only."))
        + &item("-message:M", t("save: commit message (default: configuration)."))
        + &item("-prefix:P", t("save: semantic-release prefix (fix, feat, chore; empty: none)."))
        + &item("-ciskip[:0]", t("save: skip (or run) the CI pipeline."))
        + &item("-nobuild", t("save: do not build the localized files first."))
        + &item("-title:T", t("publish: title of the merge/pull request."))
        + &item("-description:D", t("publish: description of the merge/pull request."))
        + &item("-reviewer:R", t("publish: reviewers (usernames, GitHub teams as org/team; separated by ;)."))
        + &item("-target:B", t("publish: target branch."));
    let mut s = page(
        "susi-cli workflow [action ...] [options] project.slp",
        t("Git workflow for translators (configuration: .config/rudi.toml, see README).\nActions are run in the given order (default: status):"),
        &(actions + "\n" + &opts),
        &[
            "susi-cli workflow fetch app.slp",
            "susi-cli workflow fetch -workflow:rc app.slp",
            "susi-cli workflow save publish -reviewer:anna app.slp",
            "susi-cli workflow status -online app.slp",
        ],
    );
    s += t("Never put access tokens into configuration files; susi only stores references to them.");
    s += "\n";
    s
}

pub fn task(name: &str) -> String {
    match name {
        "add" => page(
            "susi-cli add file [options] project.slp",
            t(
                "Adds sources (.json, .resx/.resw, .po/.pot, .tsv, .properties, Android .xml, .arb, Qt .ts,\n_locales/<lang>/messages.json, Markdown .md, AsciiDoc .adoc; wildcards * and ? allowed) and\nscans them. If the project does not exist, it is created.",
            ),
            &(lang_opt()
                + &item("-origlang:X", t("Original language of the source (default: en)."))
                + &item("-type:X", t("json, resx, po, tsv, properties, android, arb, webext, ts, md or adoc (default: by file name)."))
                + &item("-dialect:X", t("Markdown: gfm, mdbook or commonmark (default: mdbook if a book.toml is found above the file, otherwise gfm)."))),
            &[
                "susi-cli add src\\i18n\\en.json -origlang:en -lang:de;fr app.slp",
                "susi-cli add *.resx app.slp",
                "susi-cli add locale\\messages.pot -lang:de;fr app.slp",
                "susi-cli add i18n\\de-gui.tsv -origlang:en -lang:de;fr app.slp",
                "susi-cli add app\\src\\main\\res\\values\\strings.xml -lang:de;pt-BR app.slp",
                "susi-cli add App\\Strings\\en-US\\Resources.resw -origlang:en-US -lang:de app.slp",
                "susi-cli add lib\\l10n\\app_en.arb -lang:de;pt-BR app.slp",
                "susi-cli add extension\\_locales\\en\\messages.json -lang:de;fr app.slp",
                "susi-cli add i18n\\app_de.ts -origlang:en -lang:de;pl app.slp",
                "susi-cli add docs\\README.md -lang:de;fr app.slp",
                "susi-cli add docs\\*.md -dialect:commonmark -lang:de app.slp",
            ],
        ),
        "create" => page(
            "susi-cli create [options] project.slp",
            t("Creates the localized files (Project | Build)."),
            &(lang_opt() + &filter_opts()),
            &["susi-cli create -lang:de;ja app.slp"],
        ),
        "duplicate" => page(
            "susi-cli duplicate [options] project.slp",
            t("Translates duplicate strings with existing translations of the same original."),
            &(lang_opt() + &overwrite_opt()),
            &[],
        ),
        "export" => page(
            "susi-cli export file [options] project.slp",
            t(
                "Exports rows to a file: .xlsx (Excel), .csv, .txt (tab separated), .xlf/.xliff, .tmx.\nXLIFF with several languages creates one file per language (name.<language>.xlf).",
            ),
            &(lang_opt()
                + &status_opt()
                + &item("-rowstatus:S", &format!("{} new, unused, inuse, changed", t("Row status:")))
                + &item("-readonly:S", t("true = also export \"Do not translate\" rows"))
                + &filter_opts()
                + &date_opts()
                + &item(
                    "-screenshots:S",
                    &format!(
                        "{}\nauto, none, link, embed",
                        t(
                            "Screenshots of the exported rows: auto (default) embeds them in Excel on a second\nworksheet and copies them next to other formats (<name>_screenshots/):"
                        )
                    ),
                )),
            &[
                "susi-cli export Translation.xlsx -lang:fi;de app.slp",
                "susi-cli export de.xlf -lang:de -status:untranslated;review app.slp",
                "susi-cli export Review.xlsx -lang:de -since:7d -datetype:translated app.slp",
            ],
        ),
        "import" => page(
            "susi-cli import file [options] project.slp",
            t(
                "Imports translations from .xlsx, .csv, .txt, .xlf/.xliff or .tmx.\nRows are matched by source+context, then context, then original text.\nRows marked \"Do not translate\" and excluded rows are skipped.",
            ),
            &(lang_opt()
                + &item("-overwrite:X", t("Overwrite existing translations: 0 = never, 1..3 = yes (default)"))
                + &item(
                    "-setstatus:X",
                    t(
                        "Status of imported texts without a status column:\n1 = Best guess, 2 = Auto translated, 3 = Translated (default),\n4 = For review, 5 = Complete",
                    ),
                )
                + &item("-nomatch", t("Import even if the original has changed."))
                + &item("-tcomment:X", t("Import translation comments: 0 = no, 1 = yes (default)"))
                + &item("-rcomment:X", t("Import row comments (.xlsx, .csv, .txt): 0 = no (default), 1 = yes"))),
            &["susi-cli import Translation.xlsx -lang:de -overwrite:3 app.slp"],
        ),
        "fillpseudo" => page(
            "susi-cli fillpseudo [options] project.slp",
            t("Fills empty cells with pseudo translations (Column | Pseudo translation).\nUnknown languages are added as pseudo languages."),
            &(lang_opt() + &item("-overwrite", t("Also replace existing translations."))),
            &[],
        ),
        "removepseudo" => page("susi-cli removepseudo [options] project.slp", t("Removes pseudo translations."), &lang_opt(), &[]),
        "remove" => page("susi-cli remove project.slp", t("Removes unused rows (Project | Remove unused items)."), "", &[]),
        "report" => page(
            "susi-cli report [file] project.slp",
            t("Creates a project report. Format by extension: .html, .txt, .json; without a file: output to stdout."),
            &date_opts(),
            &[],
        ),
        "scan" => page("susi-cli scan [options] project.slp", t("Scans the sources (new, changed and unused strings)."), &filter_opts(), &[]),
        "translate" => page(
            "susi-cli translate [options] project.slp",
            t(
                "Translates untranslated rows from the translation memory (TMX) or with DeepL.\nExact TM matches get the status \"Auto translated\", fuzzy ones \"Best guess\".\nDeepL translations get \"Auto translated\", or \"Best guess\" if placeholders, tags or\nline breaks did not come back exactly. ICU plural and select messages are not sent.",
            ),
            &(lang_opt()
                + &item(
                    "-engine:S",
                    t("tm (default), deepl, or tm,deepl: the translation memory first, DeepL\nfor the rest. DeepL needs an API key (see: susi-cli deepl -h)."),
                )
                + &item("-tm:file", t("TMX file (default: settings, %APPDATA%\\susi\\susi-tm.tmx)"))
                + &item("-fuzzy:N", t("Use fuzzy matches from N % (50..100)."))
                + &item("-formality:S", t("DeepL: default, more (formal) or less (informal).\nDefault: the last choice in the Susi GUI."))
                + &item("-glossary:ID", t("DeepL: id of a DeepL glossary."))
                + &item("-context:B", t("DeepL: send row comments as context (true/false).\nDefault: the last choice in the Susi GUI."))
                + &overwrite_opt()),
            &["susi-cli translate -engine:tm,deepl -lang:de,fr app.slp", "susi-cli translate -engine:deepl -formality:less -lang:de app.slp"],
        ),
        "deepl" => page(
            "susi-cli deepl [action...]",
            t(
                "DeepL API key and account. The key is taken from the environment variable\nDEEPL_AUTH_KEY, otherwise from git's credential helper (Windows Credential Manager);\nit is never written to a file. Free keys (ending in :fx) use api-free.deepl.com; another\nserver is set in the options of the GUI (Translation providers) or with SUSI_DEEPL_URL.",
            ),
            &(item("status", t("Shows the key in use and the characters used (default)."))
                + &item("login", t("Asks for a key, checks it with DeepL and stores it in the\ncredential manager."))
                + &item("logout", t("Removes the stored key."))
                + &item("languages", t("Lists the languages DeepL translates from and into."))),
            &["susi-cli deepl login", "susi-cli deepl status", "susi-cli translate -engine:deepl -lang:de app.slp"],
        ),
        "validate" => page(
            "susi-cli validate [options] project.slp",
            t(
                "Validates translations (placeholders, tags, spaces, line breaks, punctuation, length, ...).\nErrors and warnings determine the result code (see -w).",
            ),
            &(lang_opt()
                + &item("-all", t("All checks (including missing translations)."))
                + &item("-default", t("Default checks."))
                + &item(
                    "-check:S",
                    &format!(
                        "{}\nmissing, format, tags, whitespace, newline, period, colon,\nexclamation, question, length, allspaces, hotkey, duplicate, control, icu, icucases,\nscreenshot, data",
                        t("Specific checks:")
                    ),
                )
                + &item(
                    "-junit:file",
                    t(
                        "Also writes the result to a JUnit XML file (e.g. for GitLab CI):\nerrors as failed tests, with -w warnings too; without findings\nthe file contains no tests.",
                    ),
                )
                + &date_opts()),
            &["susi-cli validate -since:yesterday -datetype:translated app.slp", "susi-cli validate -junit:susi-junit.xml -w app.slp"],
        ),
        "savetotm" => page(
            "susi-cli savetotm [options] project.slp",
            t("Saves translations to the translation memory."),
            &(lang_opt() + &item("-tm:file", t("TMX file")) + &status_opt() + &format!("{:INDENT$}{} translated;complete\n", "", t("Default:"))),
            &[],
        ),
        "info" => page("susi-cli info project.slp", t("Shows languages, sources and the translation progress."), "", &[]),
        "mcp" => {
            let mut s =
                page("susi-cli mcp [project.slp] [-tm:file]", t("Starts the MCP server (Model Context Protocol) on stdin/stdout for AI agents."), "", &[]);
            s += t("Example configuration (mcp.json):");
            s += "\n  {\"servers\": {\"susi\": {\"command\": \"susi-cli\", \"args\": [\"mcp\"]}}}\n";
            s
        }
        "workflow" => workflow(),
        "screenshot" => screenshot(),
        "copy" => page(
            "susi-cli copy -lang:X [options] project.slp",
            t(
                "Copies the original or the translations of another language into the given languages\n(Row/Column | Copy from), e.g. to fill de-CH from de. Only empty cells are filled unless\n-overwrite is given. Rows marked \"Do not translate\", excluded rows and rows without text to\ncopy are skipped; the status changes as when editing a cell.",
            ),
            &(item("-lang:X", t("Target languages, separated by ; (required)."))
                + &item("-from:X", t("Language to copy from (default: the original)."))
                + &overwrite_opt()
                + &filter_opts()
                + &date_opts()),
            &["susi-cli copy -from:de -lang:de-CH;de-AT app.slp", "susi-cli copy -lang:en-GB -include:\"web.json\" create -lang:en-GB app.slp"],
        ),
        _ => tf!("Unknown task '{name}'.", name = name) + "\n",
    }
}

fn screenshot() -> String {
    let actions = item("list", t("Lists the screenshots and their links (default)."))
        + &item("add F...", t("Adds image files (PNG, JPEG); with -key also links them."))
        + &item("link ID", t("Links screenshot ID to the rows given by -key."))
        + &item("unlink ID", t("Removes the links of screenshot ID to the rows given by -key."))
        + &item("remove ID...", t("Removes screenshots."))
        + &item("prune", t("Removes links to rows that no longer exist and unused image files."))
        + &item("refresh [ID...]", t("Reads changed origin files again (links stay)."))
        + &item(
            "import F",
            t(
                "Imports a manifest of a UI test run (schema of screenshots.json, file paths\nrelative to the manifest); importing again replaces the screenshots.",
            ),
        );
    let opts = item("-key:K", t("Rows: contexts or row ids separated by ;, wildcards * and ? allowed."))
        + &item("-source:S", t("Only rows of this source."))
        + &item("-id:X", t("add: id of the screenshot (default: from the file name; an existing id\ngets the new image)."))
        + &item("-title:T", t("add: title."))
        + &item("-area:x,y,w,h", t("add/link: area of the text in the image (pixels)."))
        + &item("-prune", t("import: removes screenshots missing in the manifest."));
    page(
        "susi-cli screenshot [action] [arguments] [options] project.slp",
        t(
            "Screenshots as context for translators. They are stored next to the project in\n<project>.files/ (screenshots.json and the images); the project file stays unchanged.",
        ),
        &(actions + "\n" + &opts),
        &[
            "susi-cli screenshot add login.png -key:*LOGIN.* -title:\"Login dialog\" app.slp",
            "susi-cli screenshot link login -key:LOGIN.TITLE -area:120,40,260,24 app.slp",
            "susi-cli screenshot import ui-tests\\out\\screenshots.json -prune app.slp",
            "susi-cli export Translation.xlsx -lang:de -screenshots:embed app.slp",
        ],
    )
}
