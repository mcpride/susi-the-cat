//! Susi's wording of Rudi's messages ("translation project" instead of "latest version") and their
//! translation with Susi's catalogs.
//!
//! The literals in `t(…)` are the keys of the catalogs (checked by `cargo test -p susi-core i18n`).
//! A message missing here, e.g. a new one of a later Rudi version, is shown in Rudi's English.

use std::sync::Once;

use susi_core::i18n::t;

use crate::profile::ENV_TOKEN;

/// Connects Rudi's messages with Susi's catalogs, in the language of the calling thread.
pub(crate) fn install() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| rudi_git::i18n::set_translator(translate));
}

/// Susi's text for a message template of Rudi; placeholders keep Rudi's names.
fn translate(text: &str) -> Option<String> {
    reworded(text).or_else(|| unchanged(text).map(str::to_string))
}

/// Messages with the same text in both programs.
fn unchanged(text: &str) -> Option<&'static str> {
    macro_rules! same {
        ($(t($message:literal)),* $(,)?) => {
            match text {
                $($message => Some(t($message)),)*
                _ => None,
            }
        };
    }
    same![
        t("Up to date"),
        t("Update available"),
        t("Changes not saved on the server"),
        t("In review"),
        t("Published"),
        t("Fixed version"),
        t("There are changes that are not yet saved on the server: save the changes."),
        t("Your saved changes are in review. Other changes are not yet saved on the server: save them if they belong to it."),
        t("The pull request is waiting for review. You can still save further changes."),
        t("The merge request is waiting for review. You can still save further changes."),
        t("The server could not be reached: {error}"),
        t("The branch \"{branch}\" does not exist on the server"),
        t("The version \"{version}\" does not exist on the server"),
        t("The branch \"{branch}\" already exists. Choose another name."),
        t("The submodule \"{path}\" has commits that are not on the server; it was left unchanged."),
        t("The submodule \"{path}\" could not be updated: {error}"),
        t("The workflow \"{workflow}\" is not in the configuration of this version. The settings of the standard workflow apply."),
        t("The branch \"{branch}\" of the workflow \"{workflow}\" does not exist on the server (any more). Choose another workflow or ask a developer."),
        t("git does not know your name and e-mail address yet. A developer can set them with git config --global user.name / user.email."),
        t("Describe your changes in a few words."),
        t("Not all changes are saved on the server yet: save the changes first."),
        t("The title must not be empty."),
        t("No server is configured for merge or pull requests (forge.provider = \"none\")."),
        t("The server address cannot be derived from the remote URL \"{url}\"; set forge.url and forge.project."),
        t("Unexpected answer from the server"),
        t("Unknown provider \"{provider}\" (supported: auto, gitlab, github, none)"),
        t("The git remote must not be empty"),
        t("The branch pattern must not be empty"),
        t("Invalid access token"),
        t("Standard"),
        t("Unknown workflow \"{workflow}\" (known: {known})"),
        t(
            "The title and description do not show the most significant change of the saved commits (its type or a breaking change). After the commits are combined, a release tool will not see it."
        ),
        t(
            "The breaking change is in the description, but the server uses only the title when it combines the commits: a release tool will not see it. A maintainer can add the description to the squash commit message in the settings of the project."
        ),
        t(
            "Invalid token reference \"{value}\" (allowed: auto, env:NAME, credential, credential:USER, none). Never put the token itself into a configuration file."
        ),
        t(
            "The token could not be stored: git has no credential helper (git config --global credential.helper manager) - alternatively set the environment variable {env}."
        ),
        t("The GitHub API rate limit is exceeded; try again later."),
        t("The access token is not authorized for the organization's single sign-on (SAML SSO): authorize it in the token settings on GitHub."),
        t("The access token has no permission for this action (repository permissions \"Contents\" and \"Pull requests\": read and write)."),
        t(
            "Repository not found or not accessible with the access token - check forge.url and forge.project in the workflow configuration and the repositories the token may access."
        ),
        t("Reviewer \"{name}\" not found on the server"),
        t("{reference} was created, but the reviewers could not be requested: {error}"),
        t("{reference} was updated, but the reviewers could not be requested: {error}"),
        t("{reference} was created, but the assignees could not be set: {error}"),
        t("{reference} was updated, but the assignees could not be set: {error}"),
        t("The access token has no permission for this action (scope \"api\" and at least the role Developer are required)."),
        t("Project not found - check forge.url and forge.project in the workflow configuration."),
    ]
}

/// Messages in Susi's words.
fn reworded(text: &str) -> Option<String> {
    Some(match text {
        "Saved, not yet in review" => t("Saved, not published").into(),
        "Everything is up to date. Edit the files, then save your changes." => {
            t("The translation project is up to date. Translate, then save your changes.").into()
        }
        "A newer version is available on the server: get the latest version." => {
            t("A newer version is available on the server: get the translation project.").into()
        }
        "Your changes are saved on the server. When you are done, ask for a review." => {
            t("Your changes are saved on the server. When you are done, prepare the publication.").into()
        }
        // "Prepare publication" saves such changes first.
        "Some changes are not yet saved on the server: save them, or ask for a review of the changes already saved." => {
            t("There are changes that are not yet saved on the server: save the changes.").into()
        }
        "Your changes were accepted. Get the latest version to continue." => {
            t("Your changes were accepted. Get the translation project to continue with the latest version.").into()
        }
        "A fixed version is checked out. Get the latest version to continue working." => {
            t("A fixed version is checked out. Get the translation project to continue working.").into()
        }
        "You selected the workflow \"{workflow}\": get the latest version to start with it." => {
            // Not "you selected": it can also be the preferred one.
            t("The workflow \"{workflow}\" applies to this project: get the translation project to start with it.").into()
        }
        "The title or description of the review no longer fits the saved changes. Ask for a review again to update them." => {
            t("The title or description of the review no longer fits the saved changes. Prepare the publication again to update them.").into()
        }
        "The branch \"{branch}\" was already published and removed on the server. Get the latest version first." => {
            t("The branch \"{branch}\" was already published and removed on the server. Get the translation project first.").into()
        }
        "Save your changes first: a review needs your own branch." => t("Save your changes first: publishing needs your own branch.").into(),
        "Invalid branch name \"{branch}\"" => t("Invalid branch name \"{name}\"").replace("{name}", "{branch}"),
        "{file} already exists" => t("{path} already exists").replace("{path}", "{file}"),
        "The workflow configuration {file} is not committed. A developer should commit it to the default branch." => {
            t("The workflow configuration {path} is not committed. A developer should commit it to the default branch.").replace("{path}", "{file}")
        }
        "Connection to {server} failed: {error}" => t("Connection to {url} failed: {error}").replace("{url}", "{server}"),
        "GitHub can only assign users, not teams (\"{team}\"); teams can only be requested as reviewers." => {
            t("GitHub can only assign users, not teams (\"{name}\"); teams can only be requested as reviewers.").replace("{name}", "{team}")
        }
        _ => return setup(text),
    })
}

/// Messages about git, the configuration and signing in, with Susi's commands and names.
fn setup(text: &str) -> Option<String> {
    Some(match text {
        "git was not found. Install git (on Windows: Git for Windows with the option \"Git from the command line and also from 3rd-party software\") and start the program again." => {
            git_not_found().into()
        }
        "git does not trust the working copy (it belongs to another user). If you trust it, allow it with: git config --global --add safe.directory \"{folder}\"" => {
            t("git does not trust the working copy (it belongs to another user). A developer can allow it with: git config --global --add safe.directory \"{dir}\"")
                .replace("{dir}", "{folder}")
        }
        "{dir} is not inside a git working copy. Open the folder of a repository or get (clone) one first." => {
            format!("{} {{dir}}", t("The project is not in a git working copy configured for the translation workflow:"))
        }
        "{path}: \"{key}\" looks like an access token. Configuration files must not contain secrets; use a reference such as token = \"credential\" or token = \"env:NAME\"." => {
            t(
                "{path}: \"{key}\" looks like an access token. Configuration files must not contain secrets; use a reference such as token = \"credential\" or token = \"env:SUSI_FORGE_TOKEN\".",
            )
            .into()
        }
        "No access token for {server}. Sign in to the server first or set the environment variable {env}." => {
            t("No access token for {url}. Store one (Workflow > Sign in to the server…, susi-cli workflow login) or set {env}.").replace("{url}", "{server}")
        }
        "The access token is missing, invalid or expired. Sign in again with a fine-grained token with the repository permissions \"Contents\" and \"Pull requests\" (read and write)." => {
            t(
                "The access token is missing, invalid or expired. Store a fine-grained token with the repository permissions \"Contents\" and \"Pull requests\" (read and write) or a classic token with the scope \"repo\" (Workflow > Sign in to the server…), or set {env}.",
            )
            .replace("{env}", ENV_TOKEN)
        }
        "The access token is missing, invalid or expired. Sign in again with a token with the scope \"api\"." => {
            t("The access token is missing, invalid or expired. Store a token with the scope \"api\" (Workflow > Sign in to the server…) or set {env}.")
                .replace("{env}", ENV_TOKEN)
        }
        _ => return None,
    })
}

/// What to do without git, in terms of the translator's platform.
fn git_not_found() -> &'static str {
    if cfg!(windows) {
        t(
            "git was not found, so the git workflow is not available. Install Git for Windows with the option \"Git from the command line and also from 3rd-party software\" and restart Susi.",
        )
    } else {
        t("git was not found, so the git workflow is not available. Install git (the git command must be on the PATH) and restart Susi.")
    }
}

#[cfg(test)]
mod tests {
    use rudi_git::forge::Provider;
    use rudi_git::{Error, State};
    use susi_core::i18n::{Lang, set_current};

    use super::*;

    const STATES: [State; 7] = [State::UpToDate, State::UpdateAvailable, State::Modified, State::Saved, State::InReview, State::Published, State::Detached];

    /// Every state has a German text: fails when Rudi changes its wording.
    #[test]
    fn states_in_susis_words() {
        install();
        set_current(Lang::EN);
        assert_eq!(State::Saved.label(), "Saved, not published");
        let english: Vec<String> = STATES.iter().flat_map(|s| [s.label(), s.hint(None), s.hint(Some(Provider::GitHub))]).collect();
        assert!(!english.iter().any(|s| s.contains("latest version.") && !s.contains("translation project")), "{english:?}");
        set_current(Lang::DE);
        let german: Vec<String> = STATES.iter().flat_map(|s| [s.label(), s.hint(None), s.hint(Some(Provider::GitHub))]).collect();
        for (en, de) in english.iter().zip(&german) {
            assert_ne!(en, de);
        }
        set_current(Lang::EN);
    }

    #[test]
    fn placeholders_keep_the_names_of_rudi() {
        install();
        set_current(Lang::EN);
        let e = Error::Untrusted("C:/work".into()).to_string();
        assert!(e.contains("A developer can allow it") && e.ends_with("safe.directory \"C:/work\""), "{e}");
        assert!(Error::GitNotFound.to_string().contains("restart Susi"));
        let e = Error::NotARepository("C:/x".into()).to_string();
        assert!(e.ends_with("translation workflow: C:/x"), "{e}");
        for (rudi, name) in [("{file} already exists", "{file}"), ("Invalid branch name \"{branch}\"", "{branch}")] {
            assert!(translate(rudi).unwrap().contains(name));
        }
        assert_eq!(translate("A message of a later version"), None);
    }
}
