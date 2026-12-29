//! Files in conflict, settled passage by passage (docs/design/conflicts.md): one model whatever
//! the other side is (a forge's branch, a git remote, the project's folder changed outside
//! TeXCraft). Each file holds the merge as pieces, the text both sides agree on and the passages
//! they changed differently, and how each passage is settled. The session's text of the file is
//! never touched until the last passage is settled: then it becomes the merge, as one undoable
//! edit, and what was waiting (a Sync, a save) goes on.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use texcraft_buffer::Origin;
use texcraft_forge::merge::{Passage, Piece, merge_pieces, two_way_pieces};
use texcraft_forge::{Choice, Choices};
use texcraft_project::{Contents, ProjectPath};

use crate::text_diff::edit_between;
use crate::{Result, Session};

/// How many lines of the merged text are shown before and after a passage.
const CONTEXT_LINES: usize = 2;

/// Where theirs comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A forge's branch or a git remote's: `service` the service when known (`gitlab`, `github`,
    /// `overleaf`), `place` the branch (`main`) or the remote's branch (`origin/main`). A Sync
    /// (`project.sync`) is what runs again once its files are settled.
    Remote { service: Option<&'static str>, place: String },
    /// The project's folder, changed outside TeXCraft.
    Outside,
    /// A live project's repository: a commit made outside TeXCraft (plain git, the forge's web
    /// editor) that changed the same passages as the live text. Settling it is an edit, which
    /// reaches the others as any other.
    Live,
}

impl Source {
    /// Theirs in words, in English: "GitLab (main)", "Overleaf", "origin/main", "changed outside
    /// TeXCraft". The window says it in its own words.
    pub fn said(&self) -> String {
        match self {
            Source::Outside => "changed outside TeXCraft".to_owned(),
            Source::Live => "a commit made outside TeXCraft".to_owned(),
            Source::Remote { service: Some("overleaf"), .. } => "Overleaf".to_owned(),
            Source::Remote { service: Some(service), place, .. } => format!("{} ({place})", service_name(service)),
            Source::Remote { service: None, place, .. } => place.clone(),
        }
    }

    fn json(&self) -> Value {
        match self {
            Source::Outside => json!({"kind": "outside", "said": self.said()}),
            Source::Live => json!({"kind": "live", "said": self.said()}),
            Source::Remote { service, place } => json!({"kind": "remote", "service": service, "place": place, "said": self.said()}),
        }
    }
}

fn service_name(id: &str) -> &'static str {
    match id {
        "github" => "GitHub",
        "overleaf" => "Overleaf",
        _ => "GitLab",
    }
}

/// How a passage is settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// Keep Yours.
    Mine,
    /// Take Theirs.
    Theirs,
    /// Keep Both: yours, then theirs.
    Both,
    /// Edit: the user's text.
    Text(String),
}

impl Settled {
    pub fn name(&self) -> &'static str {
        match self {
            Settled::Mine => "mine",
            Settled::Theirs => "theirs",
            Settled::Both => "both",
            Settled::Text(_) => "text",
        }
    }
}

/// Yours, then theirs: a passage within a line gets a space between them, one of lines a line
/// ending.
fn both(ours: &str, theirs: &str) -> String {
    if ours.is_empty() || theirs.is_empty() || ours.ends_with('\n') {
        return format!("{ours}{theirs}");
    }
    if ours.contains('\n') || theirs.contains('\n') {
        return format!("{ours}\n{theirs}");
    }
    let spaced = ours.ends_with(char::is_whitespace) || theirs.starts_with(char::is_whitespace);
    if spaced { format!("{ours}{theirs}") } else { format!("{ours} {theirs}") }
}

/// The commits a file is in conflict with ([`FileConflict::steps`]).
pub(crate) type Steps = Vec<(u64, Option<String>)>;

/// A file in conflict.
#[derive(Debug, Clone)]
pub struct FileConflict {
    pub source: Source,
    /// Why it does not merge, in English (`overlap`, `binary`, `deleted on the branch`…).
    pub why: &'static str,
    pub(crate) base: Option<String>,
    /// Theirs, when both sides are text; none for a file deleted there or not text.
    pub(crate) theirs: Option<String>,
    /// The blob id of theirs (a remote's).
    theirs_id: Option<String>,
    /// For commits made outside a live project, in order: the replica that writes each in the
    /// shared document, and the file's text after it. Once one is there, someone merged that
    /// commit, and what is in conflict is what came after it; after the last, nothing.
    pub(crate) steps: Steps,
    /// The session's text the pieces were made from.
    mine: Option<String>,
    pieces: Vec<Piece>,
    settled: Vec<Option<Settled>>,
    undo: Vec<(usize, Option<Settled>)>,
    redo: Vec<(usize, Option<Settled>)>,
}

/// A passage of a file in conflict, as the view and `conflict.list` show it.
#[derive(Debug, Clone)]
pub struct PassageView<'a> {
    /// From 0.
    pub index: usize,
    pub passage: &'a Passage,
    pub settled: Option<&'a Settled>,
    /// The merged text's lines just before and after it.
    pub before: String,
    pub after: String,
    /// What it would be in the file now: as settled, or yours.
    pub text: String,
}

impl FileConflict {
    pub(crate) fn new(
        source: Source,
        why: &'static str,
        base: Option<String>,
        mine: Option<String>,
        theirs: Option<String>,
        theirs_id: Option<String>,
    ) -> Self {
        let mut out = Self {
            source,
            why,
            base,
            theirs,
            theirs_id,
            steps: Steps::new(),
            mine: None,
            pieces: Vec::new(),
            settled: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        };
        out.merge(mine);
        out
    }

    /// The pieces made again from `mine` (yours as it is now).
    fn merge(&mut self, mine: Option<String>) {
        self.pieces = match (&mine, &self.theirs) {
            (Some(m), Some(t)) => match &self.base {
                Some(b) => merge_pieces(b.as_bytes(), m.as_bytes(), t.as_bytes()).unwrap_or_else(|| two_way_pieces(m, t)),
                None => two_way_pieces(m, t),
            },
            _ => Vec::new(),
        };
        self.settled = vec![None; self.passages().count()];
        self.mine = mine;
    }

    /// The file again with yours now `mine`: each passage whose three texts are the same keeps its
    /// choice.
    fn rebuilt(&self, mine: String) -> Self {
        let mut out = self.clone();
        out.merge(Some(mine));
        out.undo.clear();
        out.redo.clear();
        let old: Vec<(&Passage, &Option<Settled>)> = self.passages().zip(self.settled.iter()).collect();
        let kept: Vec<Option<Settled>> = out
            .passages()
            .map(|p| {
                old.iter()
                    .find(|(q, _)| q.base_text == p.base_text && q.ours_text == p.ours_text && q.theirs_text == p.theirs_text)
                    .and_then(|(_, s)| (*s).clone())
            })
            .collect();
        out.settled = kept;
        out
    }

    /// Whether the merge had a base: else the passages are where the two files differ.
    pub fn has_base(&self) -> bool {
        self.base.is_some()
    }

    /// Whether both sides are text, so that it is settled passage by passage.
    pub fn is_text(&self) -> bool {
        self.mine.is_some() && self.theirs.is_some()
    }

    pub fn passages(&self) -> impl Iterator<Item = &Passage> {
        self.pieces.iter().filter_map(|p| match p {
            Piece::Conflict(p) => Some(p),
            Piece::Same(_) => None,
        })
    }

    pub fn count(&self) -> usize {
        self.settled.len()
    }

    pub fn settled_count(&self) -> usize {
        self.settled.iter().filter(|s| s.is_some()).count()
    }

    pub fn settled(&self, index: usize) -> Option<&Settled> {
        self.settled.get(index).and_then(Option::as_ref)
    }

    /// Passage `index` as it would be in the file: settled, or yours.
    pub fn text_of(&self, index: usize) -> Option<String> {
        let p = self.passages().nth(index)?;
        Some(Self::apply(p, self.settled(index)))
    }

    fn apply(p: &Passage, settled: Option<&Settled>) -> String {
        match settled {
            None | Some(Settled::Mine) => p.ours_text.clone(),
            Some(Settled::Theirs) => p.theirs_text.clone(),
            Some(Settled::Both) => both(&p.ours_text, &p.theirs_text),
            Some(Settled::Text(t)) => t.clone(),
        }
    }

    pub fn views(&self) -> Vec<PassageView<'_>> {
        let mut out = Vec::new();
        let mut index = 0;
        for (i, piece) in self.pieces.iter().enumerate() {
            let Piece::Conflict(passage) = piece else { continue };
            let before = match i.checked_sub(1).and_then(|j| self.pieces.get(j)) {
                Some(Piece::Same(text)) => last_lines(text, CONTEXT_LINES),
                _ => String::new(),
            };
            let after = match self.pieces.get(i + 1) {
                Some(Piece::Same(text)) => first_lines(text, CONTEXT_LINES),
                _ => String::new(),
            };
            let settled = self.settled(index);
            out.push(PassageView { index, passage, settled, before, after, text: Self::apply(passage, settled) });
            index += 1;
        }
        out
    }

    /// Settles passage `index`; Undo takes it back.
    pub(crate) fn settle(&mut self, index: usize, how: Settled) -> Result<()> {
        let Some(slot) = self.settled.get_mut(index) else {
            return Err(format!("There is no conflict {} in the file: it has {}.", index + 1, self.settled.len()));
        };
        let was = slot.replace(how);
        self.undo.push((index, was));
        self.redo.clear();
        Ok(())
    }

    /// Takes back the last choice: the passage it settled.
    pub(crate) fn undo(&mut self) -> Option<usize> {
        let (index, was) = self.undo.pop()?;
        let now = std::mem::replace(self.settled.get_mut(index)?, was);
        self.redo.push((index, now));
        Some(index)
    }

    pub(crate) fn redo(&mut self) -> Option<usize> {
        let (index, how) = self.redo.pop()?;
        let was = std::mem::replace(self.settled.get_mut(index)?, how);
        self.undo.push((index, was));
        Some(index)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// The file with every passage as settled, once they all are.
    pub fn result(&self) -> Option<String> {
        if self.settled.iter().any(Option::is_none) || !self.is_text() {
            return None;
        }
        let mut out = String::new();
        let mut index = 0;
        for piece in &self.pieces {
            match piece {
                Piece::Same(text) => out.push_str(text),
                Piece::Conflict(p) => {
                    out.push_str(&Self::apply(p, self.settled(index)));
                    index += 1;
                }
            }
        }
        Some(out)
    }

    fn json(&self, path: &ProjectPath) -> Value {
        let passages: Vec<Value> = self
            .views()
            .iter()
            .map(|v| {
                json!({
                    "passage": v.index + 1,
                    "base": v.passage.base_text,
                    "mine": v.passage.ours_text,
                    "theirs": v.passage.theirs_text,
                    "before": v.before,
                    "after": v.after,
                    "settled": v.settled.map(Settled::name),
                    "text": v.text,
                })
            })
            .collect();
        json!({
            "path": path.as_str(),
            "theirs": self.source.json(),
            "why": self.why,
            "by_passage": self.is_text(),
            "passages": passages,
            "settled": self.settled_count(),
            "can_undo": self.can_undo(),
            "can_redo": self.can_redo(),
        })
    }
}

fn last_lines(text: &str, n: usize) -> String {
    let body = text.strip_suffix('\n').unwrap_or(text);
    let start = body.rmatch_indices('\n').nth(n.saturating_sub(1)).map_or(0, |(i, _)| i + 1);
    text[start..].to_owned()
}

fn first_lines(text: &str, n: usize) -> String {
    // The rest of the passage's line first, then n lines.
    let end = text.match_indices('\n').nth(n).map_or(text.len(), |(i, _)| i + 1);
    text[..end].to_owned()
}

/// A file resolved: what an Undo of the resolving edit needs to put it back in conflict.
#[derive(Debug, Clone)]
struct Finished {
    conflict: FileConflict,
    /// Yours before it was resolved.
    mine: String,
    /// A remote's conflict as the refusal listed it.
    listed: Option<texcraft_forge::Conflict>,
    /// The folder's: the baseline before, and theirs.
    #[cfg(not(target_arch = "wasm32"))]
    outside: Option<(Option<crate::outside::Base>, Option<Contents>)>,
}

/// The session's files in conflict.
#[derive(Debug, Default)]
pub(crate) struct Conflicts {
    files: BTreeMap<ProjectPath, FileConflict>,
    finished: BTreeMap<ProjectPath, Finished>,
    /// The choices for the next pull or Sync, made by settling files of a remote.
    chosen: Choices,
}

/// What `conflict.resolve_file` keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whole {
    Mine,
    Theirs,
}

impl Session {
    /// The files in conflict, by path.
    pub fn conflict_files(&self) -> &BTreeMap<ProjectPath, FileConflict> {
        &self.conflicts.files
    }

    pub fn conflict(&self, path: &ProjectPath) -> Option<&FileConflict> {
        self.conflicts.files.get(path)
    }

    /// Whether files of a remote were settled, for the next Sync to send.
    pub fn has_settled_for_sync(&self) -> bool {
        !self.conflicts.chosen.is_empty()
    }

    /// The choices made by settling files of a remote, with `given` (a `resolve` parameter) over
    /// them.
    pub(crate) fn choices_with_settled(&self, given: Choices) -> Choices {
        let mut out = self.conflicts.chosen.clone();
        out.extend(given);
        out
    }

    /// Brings the files in conflict up to date: the folder's conflicts each have their file, and
    /// one whose text changed in the session is merged again. One that no longer has a passage in
    /// conflict is resolved.
    pub fn refresh_conflicts(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        self.outside_conflicts_in();
        let paths: Vec<ProjectPath> = self.conflicts.files.keys().cloned().collect();
        for path in paths {
            let now = match self.project.get(&path) {
                Some(Contents::Text(t)) => Some(t.clone()),
                _ => None,
            };
            let Some(c) = self.conflicts.files.get(&path) else { continue };
            if !c.is_text() || c.mine == now {
                continue;
            }
            let Some(now) = now else { continue };
            let rebuilt = c.rebuilt(now);
            let done = rebuilt.count() == 0;
            self.conflicts.files.insert(path.clone(), rebuilt);
            if done && let Err(e) = self.finish_conflict(&path) {
                log::warn!("{path} merges now, but could not be resolved: {e}");
            }
        }
    }
    /// [`Session::refresh_conflicts`], when a live project's file is in conflict; one whose file
    /// was deleted is not any more.
    pub(crate) fn refresh_live_conflicts(&mut self) {
        if self.conflicts.files.values().any(|c| c.source == Source::Live) {
            let project = &self.project;
            let doc = self.doc.as_ref();
            self.conflicts.files.retain(|p, c| {
                if c.source != Source::Live {
                    return true;
                }
                if project.get(p).is_none() {
                    return false;
                }
                let Some(merged) = doc.and_then(|d| c.steps.iter().rposition(|(replica, _)| d.shared.holds(*replica))) else { return true };
                c.base = c.steps.drain(..=merged).next_back().and_then(|(_, text)| text);
                if let (false, Ok(mine)) = (c.steps.is_empty(), project.text(p)) {
                    *c = c.rebuilt(mine.to_owned());
                    return true;
                }
                false
            });
            self.refresh_conflicts();
        }
    }

    /// The folder's conflicts as files in conflict (theirs from the folder, the base the
    /// baseline), and none left of those settled another way.
    #[cfg(not(target_arch = "wasm32"))]
    fn outside_conflicts_in(&mut self) {
        let listed: Vec<(ProjectPath, Option<Contents>)> = self.disk.conflict_sides().map(|(p, t)| (p.clone(), t.cloned())).collect();
        self.conflicts.files.retain(|p, c| c.source != Source::Outside || listed.iter().any(|(q, _)| q == p));
        for (path, theirs) in listed {
            let theirs_text = match &theirs {
                Some(Contents::Text(t)) => Some(t.clone()),
                _ => None,
            };
            if let Some(c) = self.conflicts.files.get(&path)
                && c.source == Source::Outside
                && c.theirs == theirs_text
            {
                continue;
            }
            let mine = match self.project.get(&path) {
                Some(Contents::Text(t)) => Some(t.clone()),
                _ => None,
            };
            let why = match &theirs {
                None => "deleted outside TeXCraft",
                Some(Contents::Binary(_)) => "binary",
                Some(Contents::Text(_)) if mine.is_none() => "binary",
                Some(Contents::Text(_)) => "overlap",
            };
            let base = self.disk.base_text(&path);
            let made = FileConflict::new(Source::Outside, why, base, mine, theirs_text, None);
            // Theirs changed again: the choices whose passages are the same stay.
            let made = match self.conflicts.files.get(&path) {
                Some(old) if old.source == Source::Outside => carry(old, made),
                _ => made,
            };
            self.conflicts.files.insert(path, made);
        }
    }

    /// A pull or a Sync refused over `files`: each becomes a file in conflict with `source` (the
    /// choices made for the same passages before stay), and the remote's files in conflict before
    /// that are not any more go.
    pub(crate) fn remote_conflicts(&mut self, files: &[texcraft_forge::Conflict], source: &Source) {
        self.conflicts.files.retain(|p, c| !matches!(c.source, Source::Remote { .. }) || files.iter().any(|f| f.path == p.as_str()));
        for f in files {
            let Ok(path) = ProjectPath::new(&f.path) else { continue };
            self.conflicts.chosen.remove(&f.path);
            self.conflicts.finished.remove(&path);
            let mine = match self.project.get(&path) {
                Some(Contents::Text(t)) => Some(t.clone()),
                _ => None,
            };
            let text = |b: &[u8]| String::from_utf8(b.to_vec()).ok();
            let (base, theirs, id) = match &f.sides {
                Some(s) => (s.base.as_deref().and_then(text), text(&s.theirs), Some(s.theirs_id.clone())),
                None => (None, None, None),
            };
            let made = FileConflict::new(source.clone(), f.kind.as_str(), base, mine, theirs, id);
            let made = match self.conflicts.files.get(&path) {
                Some(old) => carry(old, made),
                None => made,
            };
            self.conflicts.files.insert(path, made);
        }
    }

    /// A pull or a Sync went through: the choices made for it were taken, and nothing is in
    /// conflict with the remote any more.
    pub(crate) fn remote_done(&mut self) {
        self.conflicts.files.retain(|_, c| !matches!(c.source, Source::Remote { .. }));
        self.conflicts.finished.retain(|_, f| !matches!(f.conflict.source, Source::Remote { .. }));
        self.conflicts.chosen.clear();
    }

    /// The folder's conflict of `path` was settled per file (`file.resolve_outside`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn conflicts_settled_outside(&mut self, path: &ProjectPath) {
        if self.conflicts.files.get(path).is_some_and(|c| c.source == Source::Outside) {
            self.conflicts.files.remove(path);
        }
    }

    /// A live project's file that a commit made outside TeXCraft changed in the same passages as
    /// the live text: in conflict, the live text kept until settled.
    /// `steps`: see [`FileConflict::steps`].
    pub(crate) fn live_conflict(&mut self, path: &ProjectPath, base: Option<String>, theirs: Option<String>, steps: Steps) {
        let mine = match self.project.get(path) {
            Some(Contents::Text(t)) => Some(t.clone()),
            _ => None,
        };
        let why = if theirs.is_none() { "deleted" } else { "overlap" };
        let mut made = FileConflict::new(Source::Live, why, base, mine, theirs, None);
        made.steps = steps;
        self.conflicts.files.insert(path.clone(), made);
    }

    /// File `from` is `to` now: its conflict with a commit made outside TeXCraft too.
    pub(crate) fn live_conflict_renamed(&mut self, from: &ProjectPath, to: &ProjectPath) {
        if self.conflicts.files.get(from).is_some_and(|c| c.source == Source::Live)
            && let Some(c) = self.conflicts.files.remove(from)
        {
            self.conflicts.files.insert(to.clone(), c);
        }
        if self.conflicts.finished.get(from).is_some_and(|f| f.conflict.source == Source::Live)
            && let Some(f) = self.conflicts.finished.remove(from)
        {
            self.conflicts.finished.insert(to.clone(), f);
        }
    }

    /// The project was replaced: nothing of the old one is in conflict.
    pub(crate) fn forget_conflicts(&mut self) {
        self.conflicts = Conflicts::default();
    }

    fn conflict_mut(&mut self, path: &ProjectPath) -> Result<&mut FileConflict> {
        self.conflicts.files.get_mut(path).ok_or_else(|| format!("{path} is not in conflict."))
    }

    /// Settles passage `index` of `path` (`conflict.resolve`); the last one resolves the file.
    pub(crate) fn settle_passage(&mut self, path: &ProjectPath, index: usize, how: Settled) -> Result<Value> {
        self.refresh_conflicts();
        let c = self.conflict_mut(path)?;
        if !c.is_text() {
            return Err(format!("{path} cannot be settled passage by passage ({}): keep yours or take theirs.", c.why));
        }
        c.settle(index, how)?;
        let (settled, count) = (c.settled_count(), c.count());
        let mut out = json!({"path": path.as_str(), "passage": index + 1, "settled": settled, "passages": count, "resolved": false});
        if settled == count {
            out["resolved"] = json!(true);
            out["done"] = self.finish_conflict(path)?;
        }
        Ok(out)
    }

    /// Takes back (`redo`: makes again) the last choice made in `path`.
    pub(crate) fn conflict_undo(&mut self, path: &ProjectPath, redo: bool) -> Result<Value> {
        let c = self.conflict_mut(path)?;
        let index = if redo { c.redo() } else { c.undo() };
        let Some(index) = index else {
            return Err(format!("There is no choice to {} in {path}.", if redo { "make again" } else { "take back" }));
        };
        let (settled, count) = (c.settled_count(), c.count());
        let mut out = json!({"path": path.as_str(), "passage": index + 1, "settled": settled, "passages": count, "resolved": false});
        if settled == count {
            out["resolved"] = json!(true);
            out["done"] = self.finish_conflict(path)?;
        }
        Ok(out)
    }

    /// Every passage of `path` is settled: its text becomes the merge, and what waited goes on.
    fn finish_conflict(&mut self, path: &ProjectPath) -> Result<Value> {
        let c = self.conflicts.files.get(path).cloned().ok_or_else(|| format!("{path} is not in conflict."))?;
        let (Some(result), Some(mine)) = (c.result(), c.mine.clone()) else {
            return Err(format!("{path} still has passages in conflict."));
        };
        let mut out = json!({"path": path.as_str()});
        #[cfg(not(target_arch = "wasm32"))]
        let mut outside = None;
        match &c.source {
            Source::Outside => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let theirs = c.theirs.clone().map(Contents::Text);
                    // Both sides in versions first.
                    let message = format!("{path} as changed outside TeXCraft");
                    out["versions"] = json!([
                        version_said(crate::cmd::history::version_with(
                            self,
                            path,
                            Some(&Contents::Text(mine.clone())),
                            &format!("{path} in TeXCraft, before its conflict was settled")
                        )),
                        version_said(crate::cmd::history::version_with(self, path, theirs.as_ref(), &message)),
                    ]);
                    outside = Some((self.disk.base(path), theirs.clone()));
                    self.apply_edit(path, &edit_between(&mine, &result), Origin::Local)?;
                    match &theirs {
                        Some(t) => self.disk.record(path.clone(), t),
                        None => self.disk.forget(path),
                    }
                    self.disk.settled(path);
                    // Not saved yet: the next save writes it over theirs.
                    self.touch();
                }
            }
            Source::Live => self.apply_edit(path, &edit_between(&mine, &result), Origin::Local)?,
            Source::Remote { .. } => {
                self.apply_edit(path, &edit_between(&mine, &result), Origin::Local)?;
                let choice = c.theirs_id.clone().map_or(Choice::Mine, Choice::Merged);
                self.conflicts.chosen.insert(path.as_str().to_owned(), choice);
            }
        }
        let listed = self.unlist_remote_conflict(path);
        self.conflicts.files.remove(path);
        self.conflicts.finished.insert(
            path.clone(),
            Finished {
                conflict: c,
                mine,
                listed,
                #[cfg(not(target_arch = "wasm32"))]
                outside,
            },
        );
        out["left"] = json!(self.conflicts.files.len());
        Ok(out)
    }

    /// Takes `path` off the list of files the last pull or Sync found in conflict.
    fn unlist_remote_conflict(&mut self, path: &ProjectPath) -> Option<texcraft_forge::Conflict> {
        let Some(crate::cmd::forge::Problem::Conflicts(list)) = &mut self.forge_problem else { return None };
        let at = list.iter().position(|c| c.path == path.as_str())?;
        let taken = list.remove(at);
        if list.is_empty() {
            self.forge_problem = None;
        }
        Some(taken)
    }

    /// Keeps all of yours or takes all of theirs in `path` (`conflict.resolve_file`).
    pub(crate) fn resolve_whole(&mut self, path: &ProjectPath, whole: Whole) -> Result<Value> {
        self.refresh_conflicts();
        let c = self.conflicts.files.get(path).cloned().ok_or_else(|| format!("{path} is not in conflict."))?;
        match c.source {
            Source::Outside => self.resolve_whole_outside(path, whole),
            Source::Live => {
                if let (Whole::Theirs, Some(theirs), Some(mine)) = (whole, &c.theirs, &c.mine) {
                    self.apply_edit(path, &edit_between(mine, theirs), Origin::Local)?;
                }
                self.conflicts.files.remove(path);
                Ok(json!({"path": path.as_str(), "keep": if whole == Whole::Mine { "mine" } else { "theirs" }, "left": self.conflicts.files.len()}))
            }
            Source::Remote { .. } => {
                let choice = match (whole, &c.theirs_id, &c.theirs, &c.mine) {
                    (Whole::Mine, Some(id), ..) => Choice::Merged(id.clone()),
                    (Whole::Mine, None, ..) => Choice::Mine,
                    (Whole::Theirs, Some(id), Some(theirs), Some(mine)) => {
                        self.apply_edit(path, &edit_between(mine, theirs), Origin::Local)?;
                        let listed = self.unlist_remote_conflict(path);
                        self.conflicts.finished.insert(
                            path.clone(),
                            Finished {
                                conflict: c.clone(),
                                mine: mine.clone(),
                                listed,
                                #[cfg(not(target_arch = "wasm32"))]
                                outside: None,
                            },
                        );
                        Choice::Merged(id.clone())
                    }
                    // Not text, or deleted on a side: the pull takes theirs.
                    (Whole::Theirs, ..) => Choice::Theirs,
                };
                self.unlist_remote_conflict(path);
                self.conflicts.chosen.insert(path.as_str().to_owned(), choice);
                self.conflicts.files.remove(path);
                Ok(json!({"path": path.as_str(), "keep": if whole == Whole::Mine { "mine" } else { "theirs" }, "left": self.conflicts.files.len()}))
            }
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn resolve_whole_outside(&mut self, path: &ProjectPath, whole: Whole) -> Result<Value> {
        let keep = if whole == Whole::Mine { crate::outside::Keep::Mine } else { crate::outside::Keep::Theirs };
        self.resolve_outside(path, keep)
    }

    #[cfg(target_arch = "wasm32")]
    fn resolve_whole_outside(&mut self, _: &ProjectPath, _: Whole) -> Result<Value> {
        Err("Projects in the browser are not stored in folders.".to_owned())
    }

    /// After an edit of `path`: an Undo that takes back the edit that resolved
    /// a file in conflict puts it back in conflict, with its last choice taken back.
    pub(crate) fn conflict_after_edit(&mut self, path: &ProjectPath, origin: Origin) {
        if origin != Origin::Undo {
            return;
        }
        let Some(f) = self.conflicts.finished.get(path) else { return };
        if self.project.text(path).ok() != Some(f.mine.as_str()) {
            return;
        }
        let Some(f) = self.conflicts.finished.remove(path) else { return };
        let mut c = f.conflict;
        match &c.source {
            // The settling edit taken back: in conflict again, nothing else to undo.
            Source::Live => {}
            Source::Remote { .. } => {
                self.conflicts.chosen.remove(path.as_str());
                if let Some(listed) = f.listed {
                    match &mut self.forge_problem {
                        Some(crate::cmd::forge::Problem::Conflicts(list)) => list.push(listed),
                        _ => self.forge_problem = Some(crate::cmd::forge::Problem::Conflicts(vec![listed])),
                    }
                }
            }
            Source::Outside => {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let Some((base, theirs)) = f.outside else { return };
                    // Saved since: the folder has the resolved text, which is not undone there.
                    let as_set = match &theirs {
                        Some(t) => self.disk.unchanged(path, t),
                        None => !self.disk.paths().any(|p| p == path),
                    };
                    if !as_set {
                        return;
                    }
                    self.disk.reopen(path, base, theirs, c.passages().cloned().collect());
                }
            }
        }
        c.undo();
        c.redo.clear();
        self.conflicts.files.insert(path.clone(), c);
    }

    /// `conflict.list`.
    pub(crate) fn conflicts_json(&self, only: Option<&ProjectPath>) -> Value {
        let files: Vec<Value> = self.conflicts.files.iter().filter(|(p, _)| only.is_none_or(|o| o == *p)).map(|(p, c)| c.json(p)).collect();
        let waiting: Vec<&str> = self.conflicts.chosen.keys().map(String::as_str).collect();
        json!({"files": files, "settled_for_next_sync": waiting})
    }
}

/// `made` with the choices of `old` for the passages whose three texts are the same.
fn carry(old: &FileConflict, mut made: FileConflict) -> FileConflict {
    let old: Vec<(&Passage, Option<&Settled>)> = old.passages().enumerate().map(|(i, p)| (p, old.settled(i))).collect();
    let kept: Vec<Option<Settled>> = made
        .passages()
        .map(|p| {
            old.iter()
                .find(|(q, _)| q.base_text == p.base_text && q.ours_text == p.ours_text && q.theirs_text == p.theirs_text)
                .and_then(|(_, s)| s.cloned())
        })
        .collect();
    made.settled = kept;
    made
}

#[cfg(not(target_arch = "wasm32"))]
fn version_said(made: Result<Option<String>>) -> Value {
    match made {
        Ok(id) => json!(id),
        Err(e) => json!({"error": e}),
    }
}

/// How a word of a side of a passage differs from what it is compared with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Same,
    /// The side has it, the other text not.
    Added,
    /// The other text has it, the side not.
    Removed,
}

/// `side` word by word against `from` (the base, or for a file with no base the other side):
/// the words in order, each with how it changed. Removed words are where they were.
pub fn word_changes(from: &str, side: &str) -> Vec<(Change, String)> {
    let (a, b) = (words(from), words(side));
    let mut out: Vec<(Change, String)> = Vec::new();
    let mut push = |change: Change, text: &str| match out.last_mut() {
        Some((c, t)) if *c == change => t.push_str(text),
        _ => out.push((change, text.to_owned())),
    };
    for op in similar::capture_diff_slices(similar::Algorithm::Myers, &a, &b) {
        let (tag, ra, rb) = op.as_tag_tuple();
        match tag {
            similar::DiffTag::Equal => push(Change::Same, &b[rb].concat()),
            similar::DiffTag::Delete => push(Change::Removed, &a[ra].concat()),
            similar::DiffTag::Insert => push(Change::Added, &b[rb].concat()),
            similar::DiffTag::Replace => {
                push(Change::Removed, &a[ra].concat());
                push(Change::Added, &b[rb].concat());
            }
        }
    }
    out
}

/// `text` cut into words, runs of spaces, and single other characters.
fn words(text: &str) -> Vec<&str> {
    let class = |c: char| {
        if c.is_alphanumeric() {
            0
        } else if c.is_whitespace() {
            1
        } else {
            2
        }
    };
    let mut out = Vec::new();
    let mut start = 0;
    let mut last = None;
    for (i, c) in text.char_indices() {
        let k = class(c);
        if last.is_some_and(|l| l != k || k == 2) {
            out.push(&text[start..i]);
            start = i;
        }
        last = Some(k);
    }
    if start < text.len() {
        out.push(&text[start..]);
    }
    out
}
