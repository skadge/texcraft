//! The files a presentation's slides name beside the PDF (their videos). A PDF is not to be trusted
//! with the user's files, so what a build may read is what is found here: a path from the main
//! document's folder that stays in the project, not one reached through a symbolic link, and for an
//! agent one within its roots.

use std::io::Read;
use std::path::PathBuf;
use std::sync::Arc;

use texcraft_compile::search::{folder_of, resolve};
use texcraft_project::ProjectPath;

use crate::Session;
use crate::file_access::Access;

/// Where a slide's file is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlideFile {
    Disk(PathBuf),
    /// A project without a folder.
    Memory(Arc<Vec<u8>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlideFileProblem {
    /// An absolute path, or one that leaves the project's folder.
    Outside,
    Missing,
    /// Not a path a project may have, or outside an agent's roots: why.
    Refused(String),
}

impl Session {
    /// The file a slide names as `written`.
    pub fn slide_file(&self, written: &str) -> Result<SlideFile, SlideFileProblem> {
        let project = self.project();
        let base = project.main().map_or("", |m| folder_of(m.as_str()));
        let drive = written.as_bytes().get(1) == Some(&b':');
        if drive || written.starts_with(['/', '\\', '~']) {
            return Err(SlideFileProblem::Outside);
        }
        let path = resolve(base, written).ok_or(SlideFileProblem::Outside)?;
        let path = ProjectPath::new(&path).map_err(|e| SlideFileProblem::Refused(e.to_string()))?;
        let Some(dir) = self.dir() else {
            let contents = project.get(&path).ok_or(SlideFileProblem::Missing)?;
            return Ok(SlideFile::Memory(Arc::new(contents.as_bytes().to_vec())));
        };
        let file = dir.join(path.as_str());
        let real = std::fs::canonicalize(&file).map_err(|_| SlideFileProblem::Missing)?;
        if !std::fs::canonicalize(dir).is_ok_and(|d| real.starts_with(d)) {
            return Err(SlideFileProblem::Outside);
        }
        // Not a folder, nor a pipe or a device, which could be waited for without end.
        if !real.is_file() {
            return Err(SlideFileProblem::Missing);
        }
        if let Some(roots) = self.roots() {
            roots.check(&real, Access::Read).map_err(SlideFileProblem::Refused)?;
        }
        Ok(SlideFile::Disk(real))
    }
}

impl SlideFile {
    /// Its first `n` bytes, to tell what it is.
    pub fn head(&self, n: usize) -> Vec<u8> {
        let mut head = Vec::new();
        match self {
            Self::Memory(bytes) => head.extend(bytes.iter().take(n)),
            Self::Disk(path) => {
                if let Ok(f) = std::fs::File::open(path) {
                    let _ = f.take(n as u64).read_to_end(&mut head);
                }
            }
        }
        head
    }
}
