//! The browser has no git on disk: a folder is never in a repository there (projects of the
//! library keep their history in [`crate::store`]).

use std::path::Path;

use crate::{Amended, Configured, Entry, Owner, Person, Result, Snapshot};

const NOT_YET: &str = "A folder's git repository cannot be reached in the browser.";

/// Never made in the browser: [`History::find`] finds none and the rest refuse.
pub struct History(());

/// The browser reads no git configuration.
pub fn global_configured() -> Configured {
    Configured::default()
}

impl History {
    pub fn configured(&self) -> Configured {
        Configured::default()
    }

    pub fn find(_dir: &Path) -> Result<Option<Self>> {
        Ok(None)
    }

    pub fn open_or_init(_dir: &Path) -> Result<Self> {
        Err(NOT_YET.to_owned())
    }

    pub fn init_for_clone(_dir: &Path, _branch: &str) -> Result<Self> {
        Err(NOT_YET.to_owned())
    }

    pub fn owner(&self) -> Owner {
        Owner::Theirs
    }

    pub fn git_dir(&self) -> &Path {
        Path::new("")
    }

    pub fn work_dir(&self) -> std::path::PathBuf {
        std::path::PathBuf::new()
    }

    pub fn prefix(&self) -> &str {
        ""
    }

    pub fn branch(&self) -> Option<String> {
        None
    }

    pub fn head(&self) -> Result<Option<String>> {
        Err(NOT_YET.to_owned())
    }

    pub fn left_out(&self, _: &Snapshot) -> Result<std::collections::BTreeSet<String>> {
        Err(NOT_YET.to_owned())
    }

    pub fn add(&self, _: &[String]) -> Result<Vec<String>> {
        Err(NOT_YET.to_owned())
    }

    pub fn tracking(&self, _: &[String]) -> Result<std::collections::BTreeMap<String, crate::Tracking>> {
        Ok(std::collections::BTreeMap::new())
    }

    pub fn stamp(&self) -> String {
        String::new()
    }

    pub fn commit(&self, _: &Snapshot, _: &str, _: Option<&Person>, _: chrono::DateTime<chrono::Utc>) -> Result<Option<String>> {
        Err(NOT_YET.to_owned())
    }

    pub fn amend(&self, _: &str, _: &Snapshot, _: &str, _: Option<&Person>, _: chrono::DateTime<chrono::Utc>) -> Result<Amended> {
        Err(NOT_YET.to_owned())
    }

    pub fn shared(&self, _id: &str) -> Result<bool> {
        Err(NOT_YET.to_owned())
    }

    pub fn log(&self, _limit: usize) -> Result<Vec<Entry>> {
        Err(NOT_YET.to_owned())
    }

    pub fn file_at(&self, _commit: &str, _path: &str) -> Result<Option<Vec<u8>>> {
        Err(NOT_YET.to_owned())
    }

    pub fn parent_of(&self, _commit: &str) -> Result<Option<String>> {
        Err(NOT_YET.to_owned())
    }

    pub fn message_of(&self, _commit: &str) -> Result<String> {
        Err(NOT_YET.to_owned())
    }

    pub fn files_at(&self, _commit: &str) -> Result<Vec<(String, Vec<u8>)>> {
        Err(NOT_YET.to_owned())
    }

    pub fn ids_at(&self, _commit: &str) -> Result<Vec<(String, String)>> {
        Err(NOT_YET.to_owned())
    }
}
