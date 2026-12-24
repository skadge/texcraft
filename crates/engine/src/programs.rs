//! The permission for a project's documents to run programs while they are built (#195), which
//! LaTeX calls the shell escape: packages such as pyluatex need it, and a document that has it can
//! run any program with the user's rights. So:
//!
//! - It is off unless a person allows it for one project, in the window's question
//!   ([`Session::allow_programs`]). It is on purpose the one change of the session that no command
//!   makes (AGENTS.md rule 14): agents and scripts run commands. `project.programs` reads it and
//!   takes it back; `view.allow_programs` opens the question.
//! - It is kept in the user's preferences, never in the project: what is in a project's folder
//!   (`.retex/texcraft-project.toml`, a comment, a `latexmkrc`) may have come with a download.
//! - It is for the folder at its place on this computer: a copy, a clone or a moved folder does
//!   not have it, nor does a new folder made later at the same place (told by when the folder was
//!   made, where the system says).

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use texcraft_compile::Outcome;

use crate::{Result, Session};

/// A folder whose project may run programs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allowed {
    /// The folder's canonical path.
    pub folder: String,
    /// When the folder was made, in nanoseconds from 1970, where the system says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub made: Option<i64>,
}

impl Allowed {
    /// The folder `dir` as it is now; `None` when it is not there, or its path is not Unicode.
    fn of(dir: &Path) -> Option<Self> {
        let folder = std::fs::canonicalize(dir).ok()?;
        let made = std::fs::metadata(&folder).ok()?.created().ok();
        let made = made.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).and_then(|d| i64::try_from(d.as_nanos()).ok());
        Some(Self { folder: folder.to_str()?.to_owned(), made })
    }
}

#[derive(Debug, Default)]
pub(crate) struct State {
    folders: Vec<Allowed>,
    /// Allowed by the person who started this program, for as long as it runs (`texcraft-cli
    /// compile --shell-escape`).
    this_run: bool,
    /// The last build started could run programs.
    pub(crate) building: bool,
    /// The last build lacked the permission.
    lacked: bool,
}

impl Session {
    /// The folders allowed before, from the preferences.
    pub fn restore_program_folders(&mut self, folders: Vec<Allowed>) {
        self.programs.folders = folders;
    }

    /// The folders allowed, for the preferences.
    pub fn program_folders(&self) -> &[Allowed] {
        &self.programs.folders
    }

    /// Whether documents could run programs here at all, or why not.
    fn programs_available(&self) -> Result<()> {
        if cfg!(target_arch = "wasm32") {
            return Err("A web page cannot run programs, so documents cannot in the browser: TeXCraft for the desktop can let them.".to_owned());
        }
        if self.roots.is_some() {
            return Err("Agents confined to folders cannot let documents run programs.".to_owned());
        }
        if texcraft_compile::programs::in_flatpak() {
            return Err("This TeXCraft is a Flatpak, whose sandbox does not reach the programs installed on the computer, so documents cannot run them. TeXCraft's other downloads can let them.".to_owned());
        }
        Ok(())
    }

    /// Whether the person can allow the open project to run programs, or why not.
    pub fn programs_possible(&self) -> Result<()> {
        self.programs_available()?;
        if self.dir.is_none() {
            return Err("Save the project in a folder first: the permission is kept for its folder.".to_owned());
        }
        Ok(())
    }

    /// The open project's folder as the permission names it, for the question to show and hand
    /// back to [`Session::allow_programs`].
    pub fn programs_folder(&self) -> Option<String> {
        self.dir.as_deref().and_then(Allowed::of).map(|a| a.folder)
    }

    /// Whether builds of the open project may run programs now.
    pub fn programs_allowed(&self) -> bool {
        if (self.programs.folders.is_empty() && !self.programs.this_run) || self.programs_available().is_err() {
            return false;
        }
        self.programs.this_run || self.dir.as_deref().and_then(Allowed::of).is_some_and(|here| self.programs.folders.contains(&here))
    }

    /// Lets the open project's documents run programs. **Only for the window, once the person
    /// agreed in its question**: never reached from a command. `folder` is the folder the
    /// question named: refused when another project is open by the time it is answered.
    pub fn allow_programs(&mut self, folder: &str) -> Result<()> {
        self.programs_possible()?;
        let here =
            self.dir.as_deref().and_then(Allowed::of).ok_or("The project's folder cannot be read, so the permission cannot be kept for it.")?;
        if here.folder != folder {
            return Err("Another project is open now: nothing was allowed.".to_owned());
        }
        self.programs.folders.retain(|f| f.folder != here.folder);
        self.programs.folders.push(here);
        self.built_revision = None;
        Ok(())
    }

    /// Lets every build of this process run programs: **only for a command line whose person
    /// typed so**.
    pub fn allow_programs_this_run(&mut self) -> Result<()> {
        self.programs_available()?;
        self.programs.this_run = true;
        self.built_revision = None;
        Ok(())
    }

    /// Takes the permission back from the open project, and stops a build that has it. Whether
    /// the project had it.
    pub fn revoke_programs(&mut self) -> bool {
        let had = self.programs_allowed();
        self.programs.this_run = false;
        if let Some(dir) = self.dir.clone() {
            self.forget_programs_of(&dir);
        }
        if self.programs.building {
            self.stop_build();
        }
        if had {
            self.built_revision = None;
        }
        had
    }

    /// Forgets the permission of the folder `dir`, whose contents are about to be another
    /// project's, or are not there any more.
    pub(crate) fn forget_programs_of(&mut self, dir: &Path) {
        if self.programs.folders.is_empty() {
            return;
        }
        let folder = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
        self.programs.folders.retain(|f| Path::new(&f.folder) != folder);
    }

    /// Says in a build that lacked the permission what to do about it.
    pub(crate) fn program_messages(&mut self, outcome: &mut Outcome) {
        self.programs.lacked = false;
        if self.programs.building {
            return;
        }
        let advice = match self.programs_available() {
            Ok(()) => "TeXCraft runs no program a document asks for unless you allow it for the project, in File › Project Settings…, Running programs. Allow it only if you trust every file of the project: its documents can then run any program on this computer".to_owned(),
            Err(why) => why,
        };
        self.programs.lacked = texcraft_compile::programs::advise(outcome, &advice);
    }

    /// Whether the last build lacked the permission to run programs.
    pub fn programs_lacked(&self) -> bool {
        self.programs.lacked && self.last.is_some()
    }

    /// What `project.programs` says.
    pub(crate) fn programs_info(&self) -> Value {
        json!({"allowed": self.programs_allowed(), "possible": self.programs_possible().is_ok(), "why": self.programs_possible().err(), "lacked": self.programs_lacked()})
    }
}
