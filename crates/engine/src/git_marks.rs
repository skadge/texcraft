//! Which of the project's files git does not track (#179): those a version leaves out, because
//! the ignore rules do or because, in someone else's repository, git was never told to add them.
//! The file tree shows them apart, and Add to Git (`file.add_to_git`) adds them.
//!
//! Kept in the session and read again only when something may have changed it (a command that
//! changes the session, a change to a file, a git operation's end, a look at the folder) and,
//! then, only when the repository's HEAD, index or ignore files or the files on disk changed: a
//! window asks for it every frame without reading git every frame.

use std::collections::BTreeMap;

use texcraft_history::Tracking;
use texcraft_project::ProjectPath;

use crate::Session;

/// The marks, and what they were read at.
#[derive(Debug)]
pub(crate) struct Marks {
    /// Something may have changed them: [`Session::refresh_git_marks`] looks again.
    stale: bool,
    /// What they were read at: the repository's stamp and the files on disk.
    key: Option<String>,
    marks: BTreeMap<ProjectPath, Tracking>,
}

impl Default for Marks {
    fn default() -> Self {
        Self { stale: true, key: None, marks: BTreeMap::new() }
    }
}

impl Session {
    /// Why no version holds file `path`, as last read ([`Session::refresh_git_marks`]): none for
    /// a file git tracks, one not yet saved to the folder, or a project in no repository.
    pub fn git_mark(&self, path: &ProjectPath) -> Option<Tracking> {
        self.git_marks.marks.get(path).copied()
    }

    /// Reads which files git does not track again, when something may have changed it since:
    /// cheap when nothing did, so a window calls it each frame before it asks [`Session::git_mark`].
    pub fn refresh_git_marks(&mut self) {
        if !self.git_marks.stale {
            return;
        }
        self.git_marks.stale = false;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(history) = self.history.as_ref().filter(|_| self.library.is_none()) else {
                self.git_marks.key = None;
                self.git_marks.marks.clear();
                return;
            };
            // A file not yet in the folder goes to git when a save first writes it.
            let on_disk: Vec<String> = self.disk.paths().filter(|p| self.project.get(p).is_some()).map(|p| p.as_str().to_owned()).collect();
            let key = format!("{} {}", history.stamp(), on_disk.join("\n"));
            if self.git_marks.key.as_deref() == Some(key.as_str()) {
                return;
            }
            match history.tracking(&on_disk) {
                Ok(found) => {
                    self.git_marks.marks = found.into_iter().filter_map(|(p, t)| ProjectPath::new(&p).ok().map(|p| (p, t))).collect();
                    self.git_marks.key = Some(key);
                }
                Err(e) => {
                    log::warn!("{e}");
                    self.git_marks.marks.clear();
                    self.git_marks.key = None;
                }
            }
        }
    }

    /// Something may have changed which files git tracks: the next refresh looks again.
    pub(crate) fn git_marks_stale(&mut self) {
        self.git_marks.stale = true;
    }
}
