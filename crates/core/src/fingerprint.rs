//! Versions of a file on disk, to notice that another program has changed it.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Modification time and size of a file; cheap enough to be polled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

impl Stamp {
    /// `None` if the file does not exist or cannot be accessed.
    pub fn of(path: &Path) -> Option<Self> {
        let m = std::fs::metadata(path).ok()?;
        Some(Self { modified: m.modified().ok(), len: m.len() })
    }
}

/// One version of a file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint {
    path: PathBuf,
    stamp: Stamp,
    hash: u64,
}

impl Fingerprint {
    /// Reads the file; `None` if it cannot be read.
    pub fn of(path: &Path) -> Option<Self> {
        let stamp = Stamp::of(path)?;
        let bytes = std::fs::read(path).ok()?;
        let mut h = DefaultHasher::new();
        bytes.hash(&mut h);
        Some(Self { path: path.to_path_buf(), stamp, hash: h.finish() })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn stamp(&self) -> Stamp {
        self.stamp
    }

    /// Whether both versions have the same content, whenever they were written.
    pub fn same_content(&self, other: &Self) -> bool {
        self.hash == other.hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn content_decides_not_the_time() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("app.slp");
        assert!(Fingerprint::of(&file).is_none(), "missing file");

        std::fs::write(&file, "one").unwrap();
        let first = Fingerprint::of(&file).unwrap();
        assert_eq!(first.path(), file);
        let f = std::fs::File::options().write(true).open(&file).unwrap();
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
        drop(f);
        let touched = Fingerprint::of(&file).unwrap();
        assert!(touched.stamp() != first.stamp() && touched.same_content(&first));

        // Same size, other content.
        std::fs::write(&file, "two").unwrap();
        assert!(!Fingerprint::of(&file).unwrap().same_content(&first));
    }
}
