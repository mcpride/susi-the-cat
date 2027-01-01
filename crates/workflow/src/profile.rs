//! What distinguishes Susi from Rudi: names of files, variables and credentials, and the defaults.
//!
//! Both programs read the same repository configuration, `.config/rudi.toml`. Working copies set up
//! with an older Susi keep their `.susi/workflow.toml`, which is read when that file does not exist.

use rudi_git::Profile;

/// Repository configuration, relative to the working copy root.
pub const REPO_FILE: &str = ".config/rudi.toml";
/// Repository configuration of older versions.
pub const OLD_REPO_FILE: &str = ".susi/workflow.toml";
/// Environment variable with an access token for `token = "auto"`.
pub const ENV_TOKEN: &str = "SUSI_FORGE_TOKEN";

/// Id of the named workflow that applies until the user chooses one; without it the standard
/// workflow applies.
pub const PREFERRED_WORKFLOW: &str = "translations";

/// Template for `.config/rudi.toml` (written by `susi-cli workflow init`). Settings with other
/// defaults in Rudi are comments, so that each program keeps its own.
pub const TEMPLATE: &str = r#"# Git workflow for Susi and Rudi (see README of Susi, "Git workflow").
# Checked in with the repository - never put secrets here, only references to them.
# Personal overrides: .git/susi/workflow.local.toml; user defaults: %APPDATA%\susi\workflow.toml

[forge]
provider = "auto"          # auto (github.com: github, otherwise gitlab) | gitlab | github | none (git only)
# url = "https://gitlab.example.com"   # default: derived from the remote URL
# project = "group/app"                # default: derived from the remote URL (GitHub: owner/repo)
token = "auto"             # auto | env:VARIABLE | credential | credential:<user> | none

[git]
remote = "origin"
# default_branch = "main"              # default: the remote's default branch
# branch_pattern = "l10n/{user}/{date}"

[content]
# paths = ["docs/i18n"]                # further files saved together with the project

[save]
# message = "Update translations ({project})"
# semantic_prefix = "fix"  # fix = new patch version, feat = new minor version, chore = no release, "" = none
ci_skip = false
build = true               # build the localized files before saving

[publish]
# title = "Translations: {project} ({user}, {date})"
# description = "Translations updated with Susi."
# target_branch = "main"
reviewers = []             # user names (GitHub teams: org/team)
assign_as = "reviewers"    # reviewers | assignees | both (GitHub teams can only review)
offer_committers = true
squash = false             # GitLab only (GitHub: repository settings)
remove_source_branch = true

# Named workflows override some of these settings. Susi uses the one called "translations" until
# the user chooses another one.
# [workflows.translations]
# label = "Translations"
# git.default_branch = "develop"
"#;

/// The profile of Susi.
pub fn susi() -> Profile {
    let mut p = Profile::rudi();
    p.config_file = REPO_FILE.into();
    p.fallback_config_files = vec![OLD_REPO_FILE.into()];
    p.user_file = "workflow.toml".into();
    p.git_dir_name = "susi".into();
    p.local_file = "workflow.local.toml".into();
    p.token_env = ENV_TOKEN.into();
    p.credential_user = "susi-token".into();
    p.backup_prefix = "susi backup".into();
    p.backup_refs = "refs/susi/backup".into();
    p.template = TEMPLATE.into();
    p.preferred_workflow = Some(PREFERRED_WORKFLOW.into());
    p.defaults.git.branch_pattern = "l10n/{user}/{date}".into();
    p.defaults.save.message = "Update translations ({project})".into();
    p.defaults.save.semantic_prefix = "fix".into();
    p.defaults.publish.title = "Translations: {project} ({user}, {date})".into();
    p.defaults.publish.description = "Translations updated with Susi.".into();
    p
}
