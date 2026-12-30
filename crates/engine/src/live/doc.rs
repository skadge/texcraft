//! The project's shared document (docs/collaboration.md §5.4): the yrs document a live session
//! edits and a live project keeps on disk, and the bridge between it and the session's project.
//!
//! The session's edit log is the way in: the edits made since the last bridging go into the
//! document as edits; a file whose text differs from the document's anyway (replaced whole, an
//! edit log that overflowed, a change made on disk) is brought in by a diff. The others' updates
//! come back as edits of origin `Remote`, which the editor follows.

use std::collections::{HashMap, HashSet};

use texcraft_buffer::Origin;
use texcraft_collab::{Change, Shared};
use texcraft_project::{Contents, ProjectPath};

use crate::{Result, Session};

const NOT_LOST: &str = "There is no such deleted file to bring back: someone may have settled it already.";

/// The project's shared document, and how far the project is in it.
pub(crate) struct Kept {
    pub(crate) shared: Shared,
    /// The session revision whose edits are in the document.
    seen: u64,
    /// The binary files in the document, by path: their length and a hash, to see a change.
    blobs: HashMap<String, (usize, u64)>,
    /// The review revision whose threads are in the document (`None`: not bridged yet).
    pub(crate) review_rev: Option<u64>,
    /// The threads the review had at the last bridging, to tell one deleted here from one not
    /// seen here yet.
    pub(crate) review_ids: HashSet<texcraft_review::Id>,
    /// Updates made while the others' were taken in, for the others.
    pub(crate) outbox: Vec<Vec<u8>>,
    /// The text changed since the comments were put where the document has them, and when that
    /// was.
    pub(crate) threads_moved: bool,
    pub(crate) threads_at: f64,
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Kept").field("shared", &self.shared).field("seen", &self.seen).finish_non_exhaustive()
    }
}

/// A new replica id: random, 32 bits as Yjs's (texcraft_collab::Shared::new). Each loaded
/// document takes a new one, so a crash that lost its last updates never reuses a clock.
pub(crate) fn random_id() -> Result<u64> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random source for the shared document: {e}"))?;
    Ok(u64::from_le_bytes(bytes) & u64::from(u32::MAX))
}

pub(crate) fn hash(bytes: &[u8]) -> u64 {
    // FNV-1a: enough to notice a changed figure.
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

impl Kept {
    /// An empty document, which the project is not in yet.
    pub(crate) fn empty() -> Result<Self> {
        Ok(Self {
            shared: Shared::new(random_id()?),
            seen: 0,
            blobs: HashMap::new(),
            review_rev: None,
            review_ids: HashSet::new(),
            outbox: Vec::new(),
            threads_moved: false,
            threads_at: 0.0,
        })
    }

    /// Whether everything up to the project's and the review's revisions `at` is in the document.
    pub(crate) fn is_at(&self, at: (u64, u64)) -> bool {
        self.seen == at.0 && self.review_rev.is_none_or(|r| r == at.1)
    }

    /// What the document holds, as a number.
    pub(crate) fn digest(&self) -> u64 {
        self.shared.digest(&self.blobs)
    }

    /// [`Kept::digest`] of a document whose binary files were not looked at yet.
    pub(crate) fn whole_digest(&mut self) -> u64 {
        self.note_blobs();
        self.digest()
    }

    fn note_blobs(&mut self) {
        for path in self.shared.blob_paths() {
            if let Some(b) = self.shared.blob(&path) {
                self.blobs.insert(path, (b.len(), hash(&b)));
            }
        }
    }

    /// A document loaded from `state` (a snapshot or update), with a new replica id. The project
    /// is compared with it whole at the next bridging.
    pub(crate) fn load(state: &[u8]) -> Result<Self> {
        let mut kept = Self::empty()?;
        kept.shared.apply(state).map_err(|e| e.to_string())?;
        kept.note_blobs();
        Ok(kept)
    }
}

impl Kept {
    fn rename_blob(&mut self, from: &str, to: &str) {
        self.blobs.remove(to);
        if let Some(mark) = self.blobs.remove(from) {
            self.blobs.insert(to.to_owned(), mark);
        }
    }
}

impl Session {
    /// The project's document: the one there is, or one made now of the project's files.
    pub(crate) fn doc_or_make(&mut self) -> Result<()> {
        if self.doc.is_some() {
            return Ok(());
        }
        if self.project.not_loaded().next().is_some() {
            return Err("Some of the project's files are too large to load, so they cannot be shared live.".to_owned());
        }
        let mut kept = Kept::empty()?;
        for (path, contents) in self.project.files() {
            match contents {
                Contents::Text(t) => {
                    kept.shared.put_text(path.as_str(), t);
                }
                Contents::Binary(b) => {
                    kept.shared.put_blob(path.as_str(), b);
                    kept.blobs.insert(path.as_str().to_owned(), (b.len(), hash(b)));
                }
            }
        }
        if let Some(main) = self.project.main() {
            kept.shared.set_main(main.as_str());
        }
        kept.seen = self.revision;
        self.doc = Some(kept);
        Ok(())
    }

    /// Brings what changed in the project since the last bridging into the document; returns the
    /// updates that made, for the others in a session.
    pub(crate) fn doc_take_local(&mut self) -> Vec<Vec<u8>> {
        let Some(mut doc) = self.doc.take() else { return Vec::new() };
        let mut out = std::mem::take(&mut doc.outbox);
        if doc.seen != self.revision {
            doc.threads_moved = true;
            if doc.seen != 0 {
                // Before the edits, which are kept under their files' paths as they are now.
                for (from, to) in self.renames_since(doc.seen) {
                    if let Some(update) = doc.shared.rename(from.as_str(), to.as_str()) {
                        doc.rename_blob(from.as_str(), to.as_str());
                        out.push(update);
                    }
                }
            }
            if doc.seen != 0
                && let Some(edits) = self.edits.all_since(doc.seen)
            {
                for e in edits.into_iter().filter(|e| e.origin != Origin::Remote) {
                    if let Ok(update) = doc.shared.edit(e.path.as_str(), &e.changes) {
                        out.push(update);
                    }
                }
            }
            out.extend(self.doc_compare(&mut doc));
            doc.seen = self.revision;
        }
        // After the texts, so that new passages are in the document.
        out.extend(self.doc_take_review(&mut doc));
        self.doc = Some(doc);
        out
    }

    /// Whatever the edits did not account for: each file compared with the document's.
    fn doc_compare(&self, doc: &mut Kept) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut here: Vec<&str> = Vec::new();
        for (path, contents) in self.project.files() {
            let p = path.as_str();
            here.push(p);
            match contents {
                Contents::Text(text) => match doc.shared.text(p) {
                    Some(shared) if shared == text => {}
                    Some(shared) => {
                        let tx = crate::text_diff::edit_between_anywhere(shared, text);
                        if let Ok(update) = doc.shared.edit(p, &tx) {
                            out.push(update);
                        }
                    }
                    None => out.push(doc.shared.put_text(p, text)),
                },
                Contents::Binary(bytes) => {
                    let mark = (bytes.len(), hash(bytes));
                    if doc.blobs.get(p) != Some(&mark) {
                        out.push(doc.shared.put_blob(p, bytes));
                        doc.blobs.insert(p.to_owned(), mark);
                    }
                }
            }
        }
        let gone: Vec<String> =
            doc.shared.texts().keys().map(|p| (*p).to_owned()).chain(doc.blobs.keys().cloned()).filter(|p| !here.contains(&p.as_str())).collect();
        for p in gone {
            doc.blobs.remove(&p);
            out.push(doc.shared.remove(&p));
        }
        if let Some(main) = self.project.main()
            && doc.shared.main() != Some(main.as_str())
        {
            out.push(doc.shared.set_main(main.as_str()));
        }
        out
    }

    /// Applies an update from the others: into the document, then the project (edits of origin
    /// `Remote`).
    pub(crate) fn doc_apply(&mut self, update: &[u8]) -> Result<()> {
        // Afterwards everything here counts as in the document: a change made since the last
        // bridging (a commit made outside, merged into another file) goes in first.
        if self.doc.as_ref().is_some_and(|d| d.seen != 0 && d.seen != self.revision) && !self.live_watching() {
            let made = self.doc_take_local();
            if let Some(doc) = &mut self.doc {
                doc.outbox = made;
            }
        }
        let Some(mut doc) = self.doc.take() else { return Err("There is no shared document.".to_owned()) };
        let changes = doc.shared.apply(update).map_err(|e| e.to_string());
        let changes = match changes {
            Ok(c) => c,
            Err(e) => {
                self.doc = Some(doc);
                return Err(e);
            }
        };
        // The review's own changes all bridged: what arrives does not need bridging back.
        let synced = doc.review_rev == Some(self.review.revision);
        let mut failed = None;
        for change in changes {
            if let Err(e) = self.take_change(&mut doc, change) {
                failed = Some(e);
            }
        }
        self.live_digest_stale();
        // What arrived is in the document already.
        doc.seen = self.revision;
        if synced {
            doc.review_rev = Some(self.review.revision);
        }
        self.doc = Some(doc);
        failed.map_or(Ok(()), Err)
    }

    fn take_change(&mut self, doc: &mut Kept, change: Change) -> Result<()> {
        let path = |p: &str| ProjectPath::new(p).map_err(|e| e.to_string());
        match change {
            Change::Edit { path: p, tx } => self.apply_edit(&path(&p)?, &tx, Origin::Remote)?,
            Change::Text { path: p, text } => {
                let p = path(&p)?;
                if self.project.get(&p).is_some() {
                    self.write_text(&p, text, Origin::Remote)?;
                } else {
                    self.project.add(p, Contents::Text(text)).map_err(|e| e.to_string())?;
                    self.touch();
                }
            }
            Change::Blob { path: p, bytes } => {
                doc.blobs.insert(p.clone(), (bytes.len(), hash(&bytes)));
                let p = path(&p)?;
                let contents = Contents::Binary(bytes);
                if self.project.get(&p).is_some() { self.project.set(&p, contents) } else { self.project.add(p, contents) }
                    .map_err(|e| e.to_string())?;
                self.touch();
            }
            Change::Removed { path: p } => {
                doc.blobs.remove(&p);
                let p = path(&p)?;
                if self.project.get(&p).is_some() {
                    self.project.remove(&p).map_err(|e| e.to_string())?;
                    crate::cmd::file_close_tab(self, &p);
                    self.touch();
                }
            }
            Change::Renamed { from, to } => {
                doc.rename_blob(&from, &to);
                self.rename_file(&path(&from)?, &path(&to)?)?;
            }
            Change::Main { path: p } => {
                let p = path(&p)?;
                if self.project.get(&p).is_some() {
                    self.project.set_main(&p).map_err(|e| e.to_string())?;
                    self.touch();
                }
            }
            Change::Thread { id } => self.take_thread(doc, &id)?,
        }
        Ok(())
    }

    /// The files someone deleted that hold what they had not seen, to have back or let go.
    pub fn live_lost(&self) -> &[texcraft_collab::Lost] {
        self.doc.as_ref().map_or(&[], |d| d.shared.lost())
    }

    /// The files that go by another path than the one given to them, as another file was given it
    /// at the same time: that path, and theirs.
    pub fn live_doubled(&self) -> &[(String, String)] {
        self.doc.as_ref().map_or(&[], |d| d.shared.doubled())
    }

    pub(crate) fn live_lost_json(&self) -> serde_json::Value {
        self.live_lost().iter().map(|l| serde_json::json!({"id": l.id, "path": l.path, "text": l.text})).collect()
    }

    pub(crate) fn live_doubled_json(&self) -> serde_json::Value {
        self.live_doubled().iter().map(|(name, path)| serde_json::json!({"name": name, "path": path})).collect()
    }

    /// Brings deleted file `id` (of [`Session::live_lost`]) back, for everyone; its path.
    pub(crate) fn live_restore(&mut self, id: &str) -> Result<ProjectPath> {
        self.live_send_edits();
        let mut doc = self.doc.take().ok_or(NOT_LOST)?;
        let done = self.restore_in(&mut doc, id);
        doc.seen = self.revision;
        self.doc = Some(doc);
        let (path, update) = done?;
        self.live_digest_stale();
        self.live_forward(&update);
        self.threads_follow_document();
        Ok(path)
    }

    fn restore_in(&mut self, doc: &mut Kept, id: &str) -> Result<(ProjectPath, Vec<u8>)> {
        let (update, path) = doc.shared.restore(id).ok_or(NOT_LOST)?;
        let text = doc.shared.text(&path).unwrap_or_default().to_owned();
        self.take_change(doc, Change::Text { path: path.clone(), text })?;
        Ok((ProjectPath::new(&path).map_err(|e| e.to_string())?, update))
    }

    /// Lets deleted file `id` (of [`Session::live_lost`]) go with what was typed in it, for everyone.
    pub(crate) fn live_discard(&mut self, id: &str) -> Result<()> {
        let update = self.doc.as_mut().and_then(|d| d.shared.discard(id)).ok_or(NOT_LOST)?;
        self.live_digest_stale();
        self.live_forward(&update);
        Ok(())
    }

    /// Opening the project again with its kept document (`doc`): which of the two counts, file by
    /// file. `written` is what TeXCraft last wrote of the project (a hash by path). A file that is
    /// still so was not touched since, so the document counts, which may have more of the others'
    /// work than the file: taking the file's text for an edit would undo theirs, for everyone. In
    /// the browser nobody else writes the files. A file edited elsewhere is merged with the
    /// document, or, when it cannot be, is in conflict with it.
    pub(crate) fn adopt_document(&mut self, doc: &mut Kept, written: &std::collections::BTreeMap<String, u64>) -> Result<()> {
        let ours_only = self.library.is_some();
        let touched = |path: &str, bytes: &[u8]| if written.is_empty() { !ours_only } else { written.get(path) != Some(&hash(bytes)) };
        // As the forge had it when the project was opened from there (again), or at its last
        // checkpoint: nobody's edit, whatever the document kept is of.
        let sent = self.forge.as_ref().map(|l| l.files.clone()).unwrap_or_default();
        let sent = |path: &str, bytes: &[u8]| sent.get(path).is_some_and(|id| texcraft_forge::blob_id(bytes).is_ok_and(|b| b == *id));
        let mut head: Option<HashMap<String, Vec<u8>>> = None;
        let mut changes = Vec::new();
        let mut merges = Vec::new();
        let texts: Vec<(String, String)> = doc.shared.texts().into_iter().map(|(p, t)| (p.to_owned(), t.to_owned())).collect();
        for (path, text) in texts {
            let here = ProjectPath::new(&path).ok().and_then(|p| self.project.get(&p)).map(|c| c.as_bytes().to_vec());
            match here {
                // Deleted elsewhere, or added by the others after the files were written.
                None if written.contains_key(&path) && !ours_only => {}
                None => changes.push(Change::Text { path, text }),
                Some(bytes) if bytes == text.as_bytes() => {}
                Some(bytes) if !touched(&path, &bytes) => changes.push(Change::Text { path, text }),
                // Only the file changed since they were both written.
                Some(_) if written.get(&path) == Some(&hash(text.as_bytes())) => {}
                Some(bytes) if sent(&path, &bytes) => changes.push(Change::Text { path, text }),
                Some(bytes) if !written.is_empty() => {
                    // As the repository's last commit has it (a pull): its edits come with the
                    // others' updates. Otherwise edited on top of that commit.
                    let base = head.get_or_insert_with(|| self.files_at_head()).get(&path).cloned();
                    if base.as_deref() == Some(bytes.as_slice()) {
                        changes.push(Change::Text { path, text });
                    } else {
                        merges.push((path, text, base, bytes));
                    }
                }
                Some(_) => {}
            }
        }
        for path in doc.shared.blob_paths() {
            let here = ProjectPath::new(&path).ok().and_then(|p| self.project.get(&p)).map(|c| c.as_bytes().to_vec());
            let ours = match &here {
                None => ours_only || !written.contains_key(&path),
                Some(bytes) => !touched(&path, bytes),
            };
            if ours && let Some(bytes) = doc.shared.blob(&path).filter(|b| Some(b) != here.as_ref()) {
                changes.push(Change::Blob { path, bytes });
            }
        }
        // Removed by the others after the files were written.
        for (p, c) in self.project.files() {
            let path = p.as_str();
            if doc.shared.text(path).is_none() && !doc.blobs.contains_key(path) && !written.is_empty() && !touched(path, c.as_bytes()) {
                changes.push(Change::Removed { path: path.to_owned() });
            }
        }
        if let Some(main) = doc.shared.main() {
            changes.push(Change::Main { path: main.to_owned() });
        }
        for change in changes {
            self.take_change(doc, change)?;
        }
        for (path, text, base, theirs) in merges {
            let path = ProjectPath::new(&path).map_err(|e| e.to_string())?;
            let merged = base.as_ref().and_then(|b| texcraft_forge::merge::merge3(b, text.as_bytes(), &theirs));
            let utf8 = |b: Vec<u8>| String::from_utf8(b).ok();
            match merged.and_then(utf8) {
                Some(merged) => self.write_text(&path, merged, Origin::External)?,
                None => {
                    self.write_text(&path, text, Origin::External)?;
                    self.live_conflict(&path, base.and_then(utf8), utf8(theirs), Vec::new());
                }
            }
        }
        self.adopt_threads(doc)
    }

    /// The project's files at its repository's last commit; none without a repository.
    fn files_at_head(&self) -> HashMap<String, Vec<u8>> {
        let read = || {
            let history = self.history.as_ref()?;
            history.files_at(&history.head().ok()??).ok()
        };
        read().unwrap_or_default().into_iter().collect()
    }

    /// Makes the project what the document holds (starting from a live branch's document: the
    /// document is the truth, never the files).
    pub(crate) fn doc_to_project(&mut self) -> Result<()> {
        let Some(mut doc) = self.doc.take() else { return Ok(()) };
        let texts: Vec<(String, String)> = doc.shared.texts().into_iter().map(|(p, t)| (p.to_owned(), t.to_owned())).collect();
        let mut changes: Vec<Change> = texts.iter().map(|(p, t)| Change::Text { path: p.clone(), text: t.clone() }).collect();
        for p in doc.shared.blob_paths() {
            if let Some(bytes) = doc.shared.blob(&p) {
                changes.push(Change::Blob { path: p, bytes });
            }
        }
        let keep: Vec<String> = texts.iter().map(|(p, _)| p.clone()).chain(doc.shared.blob_paths()).collect();
        let gone: Vec<String> = self.project.files().map(|(p, _)| p.as_str().to_owned()).filter(|p| !keep.contains(p)).collect();
        changes.extend(gone.into_iter().map(|path| Change::Removed { path }));
        if let Some(main) = doc.shared.main() {
            changes.push(Change::Main { path: main.to_owned() });
        }
        let mut failed = None;
        for change in changes {
            let same = match &change {
                Change::Text { path, text } => ProjectPath::new(path).ok().and_then(|p| self.project.text(&p).ok()) == Some(text.as_str()),
                _ => false,
            };
            if !same && let Err(e) = self.take_change(&mut doc, change) {
                failed = Some(e);
            }
        }
        for id in doc.shared.thread_ids() {
            if let Err(e) = self.take_thread(&mut doc, &id) {
                failed = Some(e);
            }
        }
        doc.seen = self.revision;
        self.doc = Some(doc);
        failed.map_or(Ok(()), Err)
    }
}
