//! [`Workflow`]: Rudi's workflow for one Susi project.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use rudi_git::config::STANDARD;
use rudi_git::git::{Git, parse_snapshot};
use rudi_git::{Config, Error, Forge, GetLatestOptions, GetLatestReport, Profile, PublishOptions, PublishReport, Result, SaveOptions, SaveReport, User};
use rudi_git::{Provider, Status, StatusOptions, WorkflowItem};
use rudi_git_native::{NativeHost, block_on};
use susi_core::Project;
use susi_core::i18n::t;

use crate::{messages, paths, profile};

type WorkingCopy = rudi_git::WorkingCopy<NativeHost>;

/// Message after publishing, in the server's terms (merge request, pull request).
pub fn published_message(provider: Option<Provider>, created: bool) -> &'static str {
    match (provider == Some(Provider::GitHub), created) {
        (true, true) => t("Pull request created:"),
        (true, false) => t("Pull request updated:"),
        (false, true) => t("Merge request created:"),
        (false, false) => t("Merge request updated:"),
    }
}

/// The id to name a workflow with; the standard workflow has the reserved one [`STANDARD`].
pub fn workflow_id(w: &WorkflowItem) -> &str {
    w.id.as_deref().unwrap_or(STANDARD)
}

fn not_configured(slp: &Path) -> Error {
    Error::Workflow(format!("{} {}", t("The project is not in a git working copy configured for the translation workflow:"), slp.display()))
}

fn io_error(path: &Path, e: &std::io::Error) -> Error {
    Error::Io(format!("{}: {e}", path.display()))
}

/// A git working copy configured for the translation workflow, for one project file.
///
/// The actions read the configuration and the branch again, because both can have changed in the
/// meantime ("get translation project" checks out another version); the accessors answer from
/// the last action.
pub struct Workflow {
    slp: PathBuf,
    root: PathBuf,
    host: NativeHost,
    profile: Profile,
    current: Mutex<Arc<WorkingCopy>>,
    log: Mutex<Vec<String>>,
}

/// Programs and settings folder of Susi; `interactive`: git may show the sign-in window of Git
/// Credential Manager.
fn host(interactive: bool) -> NativeHost {
    NativeHost::new(interactive).with_config_dir(Some(susi_core::settings::config_dir()))
}

/// Absolute path of the project file and its folder, `None` if that does not exist.
fn locate(slp: &Path) -> Option<(PathBuf, PathBuf)> {
    let slp = std::path::absolute(slp).unwrap_or_else(|_| slp.to_path_buf());
    let dir = slp.parent().filter(|d| d.is_dir())?.to_path_buf();
    Some((slp, dir))
}

impl Workflow {
    /// Workflow for the project file `slp`, `None` if it is not in a configured git working copy.
    pub fn detect(slp: &Path) -> Result<Option<Workflow>> {
        Self::detect_with(slp, host(true))
    }

    /// Like [`Workflow::detect`] with another [`NativeHost`] (tests: without the user's settings).
    pub fn detect_with(slp: &Path, host: NativeHost) -> Result<Option<Workflow>> {
        messages::install();
        let Some((slp, dir)) = locate(slp) else { return Ok(None) };
        let profile = profile::susi();
        let Some(wc) = block_on(WorkingCopy::detect_configured(host.clone(), &dir, &profile))? else { return Ok(None) };
        let root = wc.root().to_path_buf();
        let wc = prepare(wc, &slp, None)?;
        Ok(Some(Workflow { slp, root, host, profile, current: Mutex::new(Arc::new(wc)), log: Mutex::default() }))
    }

    /// Workflow for the project file `slp`, an error if it is not in a configured git working copy.
    pub fn open(slp: &Path) -> Result<Workflow> {
        Self::detect(slp)?.ok_or_else(|| not_configured(slp))
    }

    /// Like [`Workflow::open`] without a user in front of the screen (MCP): git never asks for a password.
    pub fn open_unattended(slp: &Path) -> Result<Workflow> {
        Self::detect_with(slp, host(false))?.ok_or_else(|| not_configured(slp))
    }

    /// Writes the configuration template `.config/rudi.toml` into the working copy containing `slp`.
    pub fn init(slp: &Path) -> Result<PathBuf> {
        messages::install();
        let Some((_, dir)) = locate(slp) else { return Err(not_configured(slp)) };
        let wc = block_on(WorkingCopy::detect(host(true), &dir, &profile::susi()))?;
        block_on(wc.init_config())
    }

    /// The working copy as of the last action.
    fn current(&self) -> Arc<WorkingCopy> {
        Arc::clone(&self.current.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The working copy as it is now, with the files of `p` as the content.
    fn reopen(&self, p: Option<&Project>) -> Result<Arc<WorkingCopy>> {
        let dir = self.slp.parent().unwrap_or(&self.root);
        let wc = block_on(WorkingCopy::detect_configured(self.host.clone(), dir, &self.profile))?.ok_or_else(|| not_configured(&self.slp))?;
        let wc = Arc::new(prepare(wc, &self.slp, p)?);
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = Arc::clone(&wc);
        Ok(wc)
    }

    /// Runs an action on the current state of the working copy and keeps its git commands.
    fn act<T>(&self, p: Option<&Project>, action: impl FnOnce(&WorkingCopy) -> Result<T>) -> Result<T> {
        let wc = self.reopen(p)?;
        self.run(&wc, action)
    }

    fn run<T>(&self, wc: &WorkingCopy, action: impl FnOnce(&WorkingCopy) -> Result<T>) -> Result<T> {
        let result = action(wc);
        self.log.lock().unwrap_or_else(PoisonError::into_inner).extend(wc.take_log());
        result
    }

    pub fn slp(&self) -> &Path {
        &self.slp
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn config(&self) -> Config {
        self.current().config().clone()
    }

    /// Build the localized files before saving (`save.build`, a setting only Susi knows).
    pub fn build_before_saving(&self) -> bool {
        self.current().config().value("save.build").and_then(|v| v.as_bool()).unwrap_or(true)
    }

    /// Configuration files in use: user, repository, working copy.
    pub fn config_files(&self) -> Vec<PathBuf> {
        self.current().config_files().all().cloned().collect()
    }

    /// git commands run since the last call (for the output window).
    pub fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Default branch: configured, else the remote's HEAD, else `main`/`master`.
    pub fn default_branch(&self) -> String {
        block_on(self.current().default_branch())
    }

    /// Branches on the server (for the advanced options).
    pub fn remote_branches(&self) -> Vec<String> {
        block_on(self.current().remote_branches())
    }

    /// The workflows to choose from, the standard one first.
    pub fn workflows(&self) -> Vec<WorkflowItem> {
        block_on(self.current().workflows())
    }

    /// Whether there are named workflows, so that the active one is worth showing.
    pub fn has_named_workflows(&self) -> bool {
        self.workflows().iter().any(|w| w.id.is_some())
    }

    /// Chooses a workflow for this working copy (its id, or [`STANDARD`]). Only the setting changes;
    /// "get translation project" then switches to its base branch.
    pub fn select_workflow(&self, id: &str) -> Result<()> {
        self.act(None, |wc| block_on(wc.select_workflow(Some(id))))?;
        self.reopen(None).map(|_| ())
    }

    /// Default options of "save changes" (from the configuration).
    pub fn save_defaults(&self) -> SaveOptions {
        block_on(self.current().save_defaults())
    }

    /// Default options of "prepare publication" (from the configuration).
    pub fn publish_defaults(&self) -> PublishOptions {
        block_on(self.current().publish_defaults())
    }

    /// Kind of server: configured, or for `auto` derived from its address; `None` for git only.
    pub fn provider(&self) -> Option<Provider> {
        block_on(self.current().provider())
    }

    /// Web address and project path of the server.
    pub fn forge_location(&self) -> Result<(String, String)> {
        block_on(self.current().forge_location())
    }

    /// Whether an access token is available.
    pub fn has_token(&self) -> bool {
        block_on(self.current().has_token())
    }

    /// Stores the access token with git's credential helper and returns its user; a token the
    /// server rejects is not kept.
    pub fn sign_in(&self, token: &str) -> Result<User> {
        block_on(self.current().sign_in(token))
    }

    /// Removes the stored access token.
    pub fn sign_out(&self) -> Result<()> {
        block_on(self.current().sign_out())
    }

    /// Current state. With `online`, merge requests are read from the server (errors become warnings).
    pub fn status(&self, p: &Project, opts: StatusOptions) -> Result<Status> {
        self.act(Some(p), |wc| block_on(wc.status(opts)))
    }

    /// "Get translation project": sets local changes aside and checks out the latest version of the
    /// base branch of the selected workflow (or the given branch/commit).
    pub fn fetch(&self, opts: &GetLatestOptions) -> Result<GetLatestReport> {
        self.fetch_with(|| self.act(None, |wc| block_on(wc.get_latest(opts))))
    }

    /// Chooses a workflow (its id, or [`STANDARD`]) and gets the translation project with it. The
    /// choice is stored only after that worked; otherwise the previous one stays.
    pub fn fetch_workflow(&self, id: &str, opts: &GetLatestOptions) -> Result<GetLatestReport> {
        self.fetch_with(|| {
            let dir = self.slp.parent().unwrap_or(&self.root);
            let wc = block_on(WorkingCopy::detect_with(self.host.clone(), dir, &self.profile, Some(id)))?;
            self.run(&wc, |wc| {
                let report = block_on(wc.get_latest(opts))?;
                block_on(wc.select_workflow(Some(id)))?;
                Ok(report)
            })
        })
    }

    fn fetch_with(&self, get_latest: impl FnOnce() -> Result<GetLatestReport>) -> Result<GetLatestReport> {
        let config = self.current().config_files().repo.clone().and_then(|f| std::fs::read(&f).ok().map(|bytes| (f, bytes)));
        let report = get_latest()?;
        // The version now checked out can have another configuration. Without any, keep the old one
        // (not committed, the status warns about it): otherwise the workflow would be gone for the
        // translator, with no way back. The chosen workflow alone (in the working copy file) is not enough.
        let lost = match self.reopen(None) {
            Ok(wc) => wc.config_files().repo.is_none(),
            Err(e) => matches!(e, Error::Workflow(_)),
        };
        if lost && let Some((file, bytes)) = config {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir).map_err(|e| io_error(dir, &e))?;
            }
            std::fs::write(&file, bytes).map_err(|e| io_error(&file, &e))?;
            self.reopen(None)?;
        }
        Ok(report)
    }

    /// "Save changes": commits the changed project files (on a new personal branch when on the
    /// default branch) and pushes them. The project file must have been saved before.
    pub fn save(&self, p: &Project, opts: &SaveOptions) -> Result<SaveReport> {
        self.act(Some(p), |wc| block_on(wc.save(opts)))
    }

    /// "Prepare publication": creates or updates the merge request of the current branch.
    pub fn publish(&self, opts: &PublishOptions) -> Result<PublishReport> {
        self.act(None, |wc| {
            block_on(async {
                let forge = wc.forge().await?;
                wc.publish(&forge, opts).await
            })
        })
    }

    /// Like [`Workflow::publish`] on another server client (tests).
    pub fn publish_on<F: Forge>(&self, forge: &F, opts: &PublishOptions) -> Result<PublishReport> {
        self.act(None, |wc| block_on(wc.publish(forge, opts)))
    }

    /// Reviewer candidates: project members, previous committers of the changed files first.
    pub fn reviewer_candidates(&self) -> Result<Vec<User>> {
        let wc = self.current();
        block_on(async {
            let forge = wc.forge().await?;
            wc.reviewer_candidates(&forge).await
        })
    }

    /// Like [`Workflow::reviewer_candidates`] on another server client (tests).
    pub fn reviewer_candidates_on<F: Forge>(&self, forge: &F) -> Result<Vec<User>> {
        block_on(self.current().reviewer_candidates(forge))
    }
}

/// Sets what Rudi does not know: the project name and the files of the project.
fn prepare(mut wc: WorkingCopy, slp: &Path, p: Option<&Project>) -> Result<WorkingCopy> {
    wc.set_var("project", &slp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    let mut files: Vec<String> = wc.content_path(slp).into_iter().collect();
    if let Some(p) = p {
        files.extend(paths::project_files(p).iter().filter_map(|f| wc.content_path(f)));
        files.extend(changed_below(&wc, &folders(&wc, slp))?);
    }
    wc.set_content_files(files);
    Ok(wc)
}

/// Files and folders saved with the project as a whole: its screenshots and `git.paths` of older
/// configurations (now `content.paths`, which Rudi adds itself).
fn folders(wc: &WorkingCopy, slp: &Path) -> Vec<String> {
    let mut folders: Vec<String> = paths::project_dirs(slp).iter().filter_map(|d| wc.content_path(d)).collect();
    if let Some(extra) = wc.config().value("git.paths").and_then(|v| v.as_array()) {
        folders.extend(extra.iter().filter_map(|v| v.as_str()).filter_map(|f| wc.content_path(Path::new(f.trim().trim_matches(['/', '\\'])))));
    }
    folders
}

/// Changed files in `folders` (working copy paths), also deleted ones.
fn changed_below(wc: &WorkingCopy, folders: &[String]) -> Result<Vec<String>> {
    if folders.is_empty() {
        return Ok(Vec::new());
    }
    let magic = if cfg!(windows) { ":(top,literal,icase)" } else { ":(top,literal)" };
    let specs: Vec<String> = folders.iter().map(|f| format!("{magic}{f}")).collect();
    let mut args = vec!["status", "--porcelain=v2", "-z", "--untracked-files=all", "--"];
    args.extend(specs.iter().map(String::as_str));
    let git = Git::new(wc.host().clone(), wc.root());
    let out = block_on(git.query(&args))?;
    Ok(parse_snapshot(&out).changes.into_iter().map(|c| c.path).collect())
}
