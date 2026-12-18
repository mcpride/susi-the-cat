//! Files belonging to a translation project.

use std::path::{Path, PathBuf};

use susi_core::Project;
use susi_core::ops;

/// Absolute paths of the project file, the original source files, all localized files and the
/// files translated pictures and binary data are linked to.
pub fn project_files(p: &Project) -> Vec<PathBuf> {
    let mut files = Vec::new();
    if let Some(path) = &p.path {
        files.push(path.clone());
    }
    let langs = p.language_ids();
    for si in 0..p.sources.len() {
        for f in ops::source_files(p, si).unwrap_or_default() {
            files.extend(langs.iter().filter_map(|l| ops::output_path(p, si, &f, l)));
            files.push(f);
        }
    }
    files.extend(susi_core::custom_data::linked_files(p).into_iter().map(|(_, _, path)| path));
    files.into_iter().map(|f| std::path::absolute(&f).unwrap_or(f)).collect()
}

/// Folders belonging to project `slp`: `<stem>.files/` (screenshots).
pub fn project_dirs(slp: &Path) -> Vec<PathBuf> {
    vec![susi_core::screenshots::files_dir(slp)]
}
