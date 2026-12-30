//! File access of scan, build and linked files: the disk, or files held in memory.
//!
//! The VS Code extension runs `susi-core` as WebAssembly, where files can only be loaded
//! asynchronously. [`with_memory`] runs an operation on the files in a [`Memory`]. What the
//! operation asks for and the memory does not know is collected in [`Memory::missing`]: the caller
//! discards the result, loads these files and folders and runs the operation again until nothing
//! is missing. Without a memory (GUI, CLI, MCP server) everything goes to the disk.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A loaded file.
#[derive(Debug, Clone, Default)]
pub struct MemoryFile {
    pub bytes: Vec<u8>,
    /// `None` if the file system does not tell the time (GitHub repositories on vscode.dev).
    pub modified: Option<SystemTime>,
}

/// An entry of a loaded folder.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DirEntry {
    pub path: PathBuf,
    pub is_dir: bool,
}

/// Something an operation needs that is not loaded yet.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Missing {
    File(PathBuf),
    Dir(PathBuf),
}

/// Files and folders in memory. `None` stands for one that is known not to exist.
#[derive(Debug, Default)]
pub struct Memory {
    files: BTreeMap<PathBuf, Option<MemoryFile>>,
    dirs: BTreeMap<PathBuf, Option<Vec<DirEntry>>>,
    missing: BTreeSet<Missing>,
    written: BTreeMap<PathBuf, Vec<u8>>,
}

impl Memory {
    pub fn add_file(&mut self, path: &Path, file: Option<MemoryFile>) {
        self.files.insert(crate::ops::normalize(path), file);
    }

    /// `entries`: names in the folder and whether they are folders themselves.
    pub fn add_dir(&mut self, path: &Path, entries: Option<Vec<(String, bool)>>) {
        let dir = crate::ops::normalize(path);
        let entries = entries.map(|e| e.into_iter().map(|(name, is_dir)| DirEntry { path: dir.join(name), is_dir }).collect());
        self.dirs.insert(dir, entries);
    }

    /// What the last operation needed and did not find in the memory.
    pub fn missing(&self) -> impl Iterator<Item = &Missing> {
        self.missing.iter()
    }

    /// Files the last operation wrote. They are only valid if nothing was missing.
    pub fn take_written(&mut self) -> BTreeMap<PathBuf, Vec<u8>> {
        std::mem::take(&mut self.written)
    }

    fn file(&mut self, path: &Path) -> io::Result<&MemoryFile> {
        let path = crate::ops::normalize(path);
        if !self.files.contains_key(&path) {
            self.missing.insert(Missing::File(path));
            return Err(io::ErrorKind::NotFound.into());
        }
        self.files.get(&path).and_then(Option::as_ref).ok_or_else(|| io::ErrorKind::NotFound.into())
    }

    fn dir(&mut self, path: &Path) -> io::Result<Vec<DirEntry>> {
        let path = crate::ops::normalize(path);
        if !self.dirs.contains_key(&path) {
            self.missing.insert(Missing::Dir(path));
            return Err(io::ErrorKind::NotFound.into());
        }
        self.dirs.get(&path).cloned().flatten().ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

thread_local! {
    static MEMORY: RefCell<Option<Memory>> = const { RefCell::new(None) };
}

/// Runs `f` on the files in `memory` instead of the disk (current thread only).
pub fn with_memory<R>(memory: &mut Memory, f: impl FnOnce() -> R) -> R {
    /// Puts the memory back even if `f` panics.
    struct Guard<'a> {
        memory: &'a mut Memory,
        outer: Option<Memory>,
    }
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            *self.memory = MEMORY.replace(self.outer.take()).unwrap_or_default();
        }
    }
    memory.missing.clear();
    memory.written.clear();
    let outer = MEMORY.replace(Some(std::mem::take(memory)));
    let _guard = Guard { memory, outer };
    f()
}

/// Result of `f` for the memory, `None` if the disk is used.
fn memory<R>(f: impl FnOnce(&mut Memory) -> R) -> Option<R> {
    MEMORY.with_borrow_mut(|m| m.as_mut().map(f))
}

pub(crate) fn read(path: &Path) -> io::Result<Vec<u8>> {
    memory(|m| m.file(path).map(|f| f.bytes.clone())).unwrap_or_else(|| std::fs::read(path))
}

pub(crate) fn modified(path: &Path) -> io::Result<SystemTime> {
    memory(|m| m.file(path)?.modified.ok_or_else(|| io::ErrorKind::Unsupported.into())).unwrap_or_else(|| std::fs::metadata(path)?.modified())
}

pub(crate) fn exists(path: &Path) -> bool {
    memory(|m| m.file(path).is_ok()).unwrap_or_else(|| path.exists())
}

/// Entries of a folder, sorted by path.
pub(crate) fn read_dir(path: &Path) -> io::Result<Vec<DirEntry>> {
    let mut entries = match memory(|m| m.dir(path)) {
        Some(entries) => entries?,
        None => std::fs::read_dir(path)?
            .flatten()
            .map(|e| {
                let path = e.path();
                DirEntry { is_dir: path.is_dir(), path }
            })
            .collect(),
    };
    entries.sort();
    Ok(entries)
}

/// In memory, a folder that does not exist is an error: otherwise a scan with a wildcard would
/// find nothing and look like a success.
pub(crate) fn require_dir(path: &Path) -> crate::Result<()> {
    match memory(|m| m.dir(path)) {
        Some(Err(e)) => Err(crate::Error::io(path, e)),
        _ => Ok(()),
    }
}

pub(crate) fn write(path: &Path, data: &[u8]) -> crate::Result<()> {
    memory(|m| {
        m.written.insert(crate::ops::normalize(path), data.to_vec());
    })
    .map_or_else(|| crate::error::write_file(path, data), Ok)
}
