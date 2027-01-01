//! Git workflow for translators: a developer prepares a git working copy and `.config/rudi.toml`;
//! translators then use three plain-language actions:
//!
//! * **Get translation project** ([`Workflow::fetch`]): backs up local changes and resets the
//!   working copy to the latest version of the default branch.
//! * **Save changes** ([`Workflow::save`]): commits the project files (`.slp`, sources, localized
//!   files) to a personal branch (created from a pattern when on the default branch) and pushes it.
//! * **Prepare publication** ([`Workflow::publish`]): creates or updates a merge request (GitLab)
//!   or pull request (GitHub) with reviewers.
//!
//! The configuration can have several named workflows, e.g. for a release phase
//! ([`Workflow::workflows`]). The one the user chose applies, otherwise "translations"
//! ([`profile::PREFERRED_WORKFLOW`]), otherwise the standard workflow.
//!
//! The workflow itself (git, configuration files, servers, access tokens) is the one of Rudi, the
//! crates `rudi-git` and `rudi-git-native`. This crate adds what is special about Susi:
//!
//! * [`paths`]: which files belong to a project,
//! * [`profile`]: Susi's names, defaults and the configuration of older projects,
//! * `messages`: Susi's wording of the messages and their translation,
//! * [`Workflow`]: the facade for the GUI, the CLI and MCP, without `async`.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod flow;
mod messages;
pub mod paths;
pub mod profile;
pub mod secret;

pub use flow::{Workflow, published_message, workflow_id};
pub use rudi_git::config::STANDARD;
pub use rudi_git::forge::{self, MergeRequestQuery};
pub use rudi_git::{
    Config, Error, FileChange, Forge, GetLatestOptions as FetchOptions, GetLatestReport as FetchReport, MergeRequest, MergeRequestDraft, MergeRequestState,
    Provider, PublishOptions, PublishReport, Result, SaveOptions, SaveReport, State, Status, StatusOptions, User, WorkflowInfo, WorkflowItem,
};
