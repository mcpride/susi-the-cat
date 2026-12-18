//! Secrets in git's credential helper (on Windows Git Credential Manager keeps them in the Windows
//! Credential Manager), for other services than the server of the repository, e.g. the DeepL API key.

use rudi_git::Result;
use rudi_git::git::Git;
use rudi_git::secret;
use rudi_git_native::{NativeHost, block_on};

/// `git` outside of any working copy; it never asks the user.
fn git() -> Git<NativeHost> {
    crate::messages::install();
    Git::new(NativeHost::new(false), std::env::temp_dir())
}

/// The secret stored for `user` at the server `url`.
pub fn fill(url: &str, user: &str) -> Option<String> {
    block_on(secret::fill(&git(), url, user))
}

/// Stores `secret` for `user` at `url` and checks it can be read back; `env` names the environment
/// variable to use instead when git has no credential helper.
pub fn store_as(url: &str, user: &str, secret: &str, env: &str) -> Result<()> {
    block_on(secret::store_as(&git(), url, user, secret, env))
}

/// Removes the secret stored for `user` at `url`.
pub fn forget_as(url: &str, user: &str) -> Result<()> {
    block_on(secret::forget_as(&git(), url, user))
}
