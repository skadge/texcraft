//! Files changed outside TeXCraft (docs/design/outside-changes.md): the baseline of each file of
//! the project's folder, the file as TeXCraft last read it there or wrote it, which tells what
//! TeXCraft changed from what something else changed.

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::Path;

use texcraft_project::{Contents, ProjectPath};

/// A file as TeXCraft last read it from the project's folder or wrote it there.
#[derive(Debug, Clone)]
pub(crate) struct Base {
    len: usize,
    hash: u64,
    /// A text file's text: the base of a three-way merge.
    text: Option<String>,
}

fn hash(bytes: &[u8]) -> u64 {
    // SipHash with fixed keys: the same bytes give the same hash in this process, which is all a
    // baseline needs (a text file is compared whole).
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

impl Base {
    pub(crate) fn of(contents: &Contents) -> Self {
        let bytes = contents.as_bytes();
        let text = match contents {
            Contents::Text(t) => Some(t.clone()),
            Contents::Binary(_) => None,
        };
        Self { len: bytes.len(), hash: hash(bytes), text }
    }

    /// Whether `bytes` are the file's contents as in the baseline.
    pub(crate) fn same(&self, bytes: &[u8]) -> bool {
        if bytes.len() != self.len {
            return false;
        }
        match &self.text {
            Some(text) => text.as_bytes() == bytes,
            None => hash(bytes) == self.hash,
        }
    }
}

/// The baselines of the project's files in its folder; the files TeXCraft put there (issue #2: a
/// save removes from the folder those the project no longer has, and no other).
#[derive(Debug, Default)]
pub(crate) struct Disk {
    files: BTreeMap<ProjectPath, Base>,
}

impl Disk {
    /// Every file of `project`, as just read from its folder or written there.
    pub(crate) fn of(project: &texcraft_project::Project) -> Self {
        Self { files: project.files().map(|(p, c)| (p.clone(), Base::of(c))).collect() }
    }

    /// `path` is in the folder as `contents`.
    pub(crate) fn record(&mut self, path: ProjectPath, contents: &Contents) {
        self.files.insert(path, Base::of(contents));
    }

    pub(crate) fn forget(&mut self, path: &ProjectPath) {
        self.files.remove(path);
    }

    pub(crate) fn paths(&self) -> impl Iterator<Item = &ProjectPath> {
        self.files.keys()
    }

    /// Whether the session's `contents` of `path` are as in the folder when last read or written:
    /// TeXCraft did not change it.
    pub(crate) fn unchanged(&self, path: &ProjectPath, contents: &Contents) -> bool {
        self.files.get(path).is_some_and(|b| b.same(contents.as_bytes()))
    }

    /// Whether the folder's file `now` (none: there is none) is as in the baseline of `path` (none:
    /// TeXCraft never had it there): nothing else changed it.
    pub(crate) fn as_left(&self, path: &ProjectPath, now: Option<&[u8]>) -> bool {
        match (self.files.get(path), now) {
            (Some(base), Some(bytes)) => base.same(bytes),
            (None, None) => true,
            _ => false,
        }
    }
}

/// The bytes of the regular file at `path`, none when there is no file there (or a folder).
pub(crate) fn read(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_file() => std::fs::read(path).map(Some),
        Ok(_) => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}
