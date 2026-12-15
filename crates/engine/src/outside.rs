//! Files changed outside TeXCraft (docs/design/outside-changes.md): the baseline of each file of
//! the project's folder, the file as TeXCraft last read it there or wrote it, which tells what
//! TeXCraft changed from what something else changed; looking at the folder for changes, taking
//! them in once they settled (reloaded, merged, or in conflict), and settling a conflict.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::SystemTime;

use serde_json::{Value, json};
use similar::{Algorithm, DiffTag, capture_diff_slices_deadline};
use std::time::Instant;
use texcraft_buffer::{Change, Origin, Transaction};
use texcraft_forge::merge::{Merge, Passage, merge_text};
use texcraft_project::{Contents, MAX_FILE_BYTES, MAX_FILES, ProjectPath};

use crate::file_access::Access;
use crate::{Result, Session};

/// A file changed this lately is read at every look, whatever its size and time say: a file
/// system's times are coarse, and a second write within them could keep both.
const RECENT: std::time::Duration = std::time::Duration::from_secs(2);

/// Deepest folder nesting looked at (as `Project::load_dir` reads).
const MAX_DEPTH: usize = 32;

/// How long the diff of an outside change may take before it settles for a coarser one.
const DIFF_TIME: std::time::Duration = std::time::Duration::from_millis(200);

/// Lines changed with more words than this are replaced whole rather than diffed word by word.
const MAX_REFINED: usize = 20_000;

/// The markers Show Both puts around the two sides of a passage, as git writes them.
pub(crate) const MARK_START: &str = "<<<<<<< yours";
pub(crate) const MARK_MIDDLE: &str = "=======";
pub(crate) const MARK_END: &str = ">>>>>>> outside TeXCraft";

/// A file's size and modification time, as a walk of the folder reads them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(m: &std::fs::Metadata) -> Self {
        Self { len: m.len(), modified: m.modified().ok() }
    }

    fn recent(&self) -> bool {
        match self.modified.map(|t| SystemTime::now().duration_since(t)) {
            Some(Ok(age)) => age < RECENT,
            // No time, or one in the future: always read.
            _ => true,
        }
    }
}

/// A file as TeXCraft last read it from the project's folder or wrote it there.
#[derive(Debug, Clone)]
pub(crate) struct Base {
    len: usize,
    hash: u64,
    /// A text file's text: the base of a three-way merge.
    text: Option<String>,
    /// Its size and time in the folder when last seen there; none until a look sees it.
    stamp: Option<Stamp>,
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
        Self { len: bytes.len(), hash: hash(bytes), text, stamp: None }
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

/// A file changed both in TeXCraft and outside it in ways that do not merge: the session keeps its
/// text, and saves leave the file alone until the user chooses.
#[derive(Debug, Clone)]
pub(crate) struct Conflict {
    /// The file as it is in the folder; none when it was deleted there.
    theirs: Option<Contents>,
    /// Where the two texts changed the baseline differently (none for a file that is not text,
    /// or deleted): what settling a conflict passage by passage (C12) will show.
    passages: Vec<Passage>,
}

/// The baselines of the project's files in its folder; the files TeXCraft put there (issue #2: a
/// save removes from the folder those the project no longer has, and no other). And what the
/// looks at the folder found changing, and the files in conflict.
#[derive(Debug, Default)]
pub(crate) struct Disk {
    files: BTreeMap<ProjectPath, Base>,
    /// Files seen changed outside at the last look, as they were then (none: absent): taken in
    /// when the next look sees them the same.
    seen: BTreeMap<ProjectPath, Option<(Stamp, u64)>>,
    conflicts: BTreeMap<ProjectPath, Conflict>,
}

impl Disk {
    /// Every file of `project`, as just read from its folder or written there.
    pub(crate) fn of(project: &texcraft_project::Project) -> Self {
        Self { files: project.files().map(|(p, c)| (p.clone(), Base::of(c))).collect(), ..Default::default() }
    }

    /// `path` is in the folder as `contents`.
    pub(crate) fn record(&mut self, path: ProjectPath, contents: &Contents) {
        self.files.insert(path, Base::of(contents));
    }

    /// `path` was seen in the folder as `contents`, with `stamp`.
    fn record_seen(&mut self, path: ProjectPath, contents: &Contents, stamp: Option<Stamp>) {
        let mut base = Base::of(contents);
        base.stamp = stamp;
        self.files.insert(path, base);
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

    /// The files in conflict, each with the folder's file (none: deleted there).
    pub(crate) fn conflict_sides(&self) -> impl Iterator<Item = (&ProjectPath, Option<&Contents>)> {
        self.conflicts.iter().map(|(p, c)| (p, c.theirs.as_ref()))
    }

    /// The baseline's text of `path`, the base of a merge.
    pub(crate) fn base_text(&self, path: &ProjectPath) -> Option<String> {
        self.files.get(path).and_then(|b| b.text.clone())
    }

    pub(crate) fn base(&self, path: &ProjectPath) -> Option<Base> {
        self.files.get(path).cloned()
    }

    /// `path`'s conflict is settled (passage by passage).
    pub(crate) fn settled(&mut self, path: &ProjectPath) {
        self.conflicts.remove(path);
    }

    /// `path` in conflict again, as before it was settled: its baseline `base`, the folder's file
    /// `theirs`.
    pub(crate) fn reopen(&mut self, path: &ProjectPath, base: Option<Base>, theirs: Option<Contents>, passages: Vec<Passage>) {
        match base {
            Some(base) => {
                self.files.insert(path.clone(), base);
            }
            None => {
                self.files.remove(path);
            }
        }
        self.conflicts.insert(path.clone(), Conflict { theirs, passages });
    }

    pub(crate) fn in_conflict(&self, path: &ProjectPath) -> bool {
        self.conflicts.contains_key(path)
    }

    pub(crate) fn conflicts(&self) -> impl Iterator<Item = &ProjectPath> {
        self.conflicts.keys()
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

/// What a look at the folder took in.
#[derive(Debug, Default)]
pub(crate) struct Report {
    pub reloaded: Vec<ProjectPath>,
    pub merged: Vec<ProjectPath>,
    /// Files that came into conflict at this look.
    pub conflicts: Vec<ProjectPath>,
    pub added: Vec<ProjectPath>,
    pub deleted: Vec<ProjectPath>,
    /// Files changed outside that may still be changing: taken in once they settle.
    pub settling: Vec<ProjectPath>,
    /// The versions made before a merge.
    pub versions: Vec<String>,
    pub problems: Vec<String>,
}

/// Every regular file under `dir` (hidden entries and files too large for a project left out),
/// with its stamp; the folders that could not be read go to `unreadable`.
fn walk(dir: &Path, prefix: &str, depth: usize, out: &mut BTreeMap<ProjectPath, Stamp>, unreadable: &mut Vec<String>) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        unreadable.push(prefix.to_owned());
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_FILES {
            return;
        }
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        let rel = if prefix.is_empty() { name.to_owned() } else { format!("{prefix}/{name}") };
        if kind.is_dir() {
            walk(&entry.path(), &rel, depth + 1, out, unreadable);
        } else if kind.is_file()
            && let Ok(meta) = entry.metadata()
            && meta.len() <= MAX_FILE_BYTES as u64
            && let Ok(path) = ProjectPath::new(&rel)
        {
            out.insert(path, Stamp::of(&meta));
        }
    }
}

/// Whether `path` looks like a program's temporary file (an editor's backup, a file written before
/// it is renamed into place): one made outside is not added to the project.
fn temporary(path: &ProjectPath) -> bool {
    let name = path.file_name();
    name.ends_with('~') || name.starts_with('#') || [".tmp", ".swp", ".swx", ".part", ".crdownload"].iter().any(|e| name.ends_with(e))
}

/// The edit that turns `old` into `new`, as small as a diff by line, then by word within the lines
/// changed, finds: what did not change stays out of it, so positions in it (the caret, the
/// selection, the view, comments' anchors) keep their place.
pub(crate) fn edit_between(old: &str, new: &str) -> Transaction {
    if old == new {
        return Transaction::default();
    }
    let deadline = Instant::now().checked_add(DIFF_TIME);
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let starts = char_starts(&a);
    let mut changes = Vec::new();
    for op in capture_diff_slices_deadline(Algorithm::Myers, &a, &b, deadline) {
        let (tag, ra, rb) = op.as_tag_tuple();
        let (start, end) = (starts[ra.start], starts[ra.end]);
        let text: String = b[rb].concat();
        match tag {
            DiffTag::Equal => {}
            DiffTag::Replace => refine(&a[ra].concat(), &text, start, deadline, &mut changes),
            DiffTag::Delete | DiffTag::Insert => changes.push(Change { start, end, text }),
        }
    }
    Transaction::new(changes).unwrap_or_else(|_| Transaction::diff(old, new))
}

/// The changes, word by word, that turn `old` (at char `at` of the text) into `new`.
fn refine(old: &str, new: &str, at: usize, deadline: Option<Instant>, out: &mut Vec<Change>) {
    let (a, b) = (words(old), words(new));
    if a.len().max(b.len()) > MAX_REFINED {
        let whole = Transaction::diff(old, new);
        out.extend(whole.changes().iter().map(|c| Change { start: at + c.start, end: at + c.end, text: c.text.clone() }));
        return;
    }
    let starts = char_starts(&a);
    for op in capture_diff_slices_deadline(Algorithm::Myers, &a, &b, deadline) {
        let (tag, ra, rb) = op.as_tag_tuple();
        if tag != DiffTag::Equal {
            out.push(Change { start: at + starts[ra.start], end: at + starts[ra.end], text: b[rb].concat() });
        }
    }
}

/// Where each piece starts, in chars, and one more for the end.
fn char_starts(pieces: &[&str]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(pieces.len() + 1);
    let mut n = 0;
    starts.push(0);
    for p in pieces {
        n += p.chars().count();
        starts.push(n);
    }
    starts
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

/// Which side of a file in conflict to keep ([`Session::resolve_outside`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keep {
    /// The session's text, saved over the folder's.
    Mine,
    /// The folder's file.
    Theirs,
    /// Both, each passage in conflict between git's markers.
    Both,
}

impl Session {
    /// Looks at the project's folder and takes in what changed there since TeXCraft last read or
    /// wrote it (`project.check_outside`), once it settled: the same at two looks in a row.
    pub(crate) fn check_outside(&mut self) -> Result<Report> {
        let mut report = Report::default();
        let Some(dir) = self.dir.clone().filter(|_| self.library.is_none()) else { return Ok(report) };
        if let Some(roots) = &self.roots {
            roots.check(&dir, Access::Read)?;
        }
        // A folder gone (unmounted, moved) is not every file deleted.
        std::fs::read_dir(&dir).map_err(|e| format!("The project's folder {} cannot be read: {e}", dir.display()))?;
        let mut found = BTreeMap::new();
        let mut unreadable = Vec::new();
        walk(&dir, "", 0, &mut found, &mut unreadable);
        let mut paths: BTreeSet<ProjectPath> = self.disk.files.keys().cloned().collect();
        paths.extend(found.keys().cloned());
        paths.extend(self.disk.conflicts.keys().cloned());
        self.disk.seen.retain(|p, _| paths.contains(p));
        for path in paths {
            let now = found.get(&path).copied();
            let unseen = now.is_none() && unreadable.iter().any(|u| u.is_empty() || path.as_str().starts_with(&format!("{u}/")));
            if !unseen {
                self.look(&dir, &path, now, &mut report);
            }
        }
        // Taken in from the folder: a `git pull` or `git checkout` outside TeXCraft leaves the
        // project as its repository's latest commit, with nothing to send (#177).
        if !(report.reloaded.is_empty() && report.added.is_empty() && report.deleted.is_empty()) {
            crate::cmd::history::versioned_if_committed(self);
        }
        Ok(report)
    }

    /// One file of the folder at a look ([`Session::check_outside`]).
    fn look(&mut self, dir: &Path, path: &ProjectPath, now: Option<Stamp>, report: &mut Report) {
        let in_project = self.project.get(path).is_some();
        let known = self.disk.files.get(path);
        let conflict = self.disk.conflicts.contains_key(path);
        // Removed in TeXCraft, still in the folder until the next save takes it away.
        if known.is_some() && !in_project {
            self.disk.seen.remove(path);
            return;
        }
        let quiet = match (known, now) {
            (Some(base), Some(stamp)) => base.stamp == Some(stamp) && !stamp.recent(),
            (None, None) => true,
            _ => false,
        };
        if quiet && !conflict {
            self.disk.seen.remove(path);
            return;
        }
        let bytes = match now {
            Some(_) => match read(&dir.join(path.as_str())) {
                Ok(bytes) => bytes,
                // Being replaced, or not readable now: looked at again next time.
                Err(_) => return,
            },
            None => None,
        };
        // As TeXCraft left it: its time moved, not its contents.
        if let (Some(base), Some(bytes)) = (self.disk.files.get_mut(path), &bytes)
            && base.same(bytes)
        {
            base.stamp = now;
            self.disk.seen.remove(path);
            self.disk.conflicts.remove(path);
            return;
        }
        // Already as the session has it (a pull, the same change made in both places).
        if let (Some(contents), Some(bytes)) = (self.project.get(path), &bytes)
            && contents.as_bytes() == bytes.as_slice()
        {
            let contents = contents.clone();
            self.disk.record_seen(path.clone(), &contents, now);
            self.disk.seen.remove(path);
            self.disk.conflicts.remove(path);
            return;
        }
        // In conflict with this very version already.
        if self.disk.conflicts.get(path).is_some_and(|c| c.theirs.as_ref().map(Contents::as_bytes) == bytes.as_deref()) {
            return;
        }
        if !in_project && bytes.is_some() && temporary(path) {
            return;
        }
        // Settled: seen the same at the look before.
        let key = bytes.as_deref().zip(now).map(|(b, stamp)| (stamp, hash(b)));
        if self.disk.seen.get(path) != Some(&key) {
            self.disk.seen.insert(path.clone(), key);
            report.settling.push(path.clone());
            return;
        }
        self.disk.seen.remove(path);
        let theirs = bytes.map(Contents::from_bytes);
        if let Err(e) = self.take_in(path, theirs, now, report) {
            report.problems.push(format!("{path} changed outside TeXCraft and could not be taken in: {e}"));
        }
    }

    /// Takes in `theirs`, the settled contents of `path` in the folder (none: deleted there).
    fn take_in(&mut self, path: &ProjectPath, theirs: Option<Contents>, stamp: Option<Stamp>, report: &mut Report) -> Result<()> {
        let was_dirty = self.dirty;
        let Some(ours) = self.project.get(path).cloned() else {
            // Made outside.
            if let Some(theirs) = theirs {
                self.project.add(path.clone(), theirs.clone()).map_err(|e| e.to_string())?;
                self.touch();
                self.dirty = was_dirty;
                self.disk.record_seen(path.clone(), &theirs, stamp);
                report.added.push(path.clone());
            }
            return Ok(());
        };
        if self.disk.unchanged(path, &ours) {
            // Nothing to keep of TeXCraft's: the folder's file is the project's.
            match theirs {
                Some(theirs) => {
                    self.take_contents(path, &ours, &theirs, Origin::External)?;
                    self.disk.record_seen(path.clone(), &theirs, stamp);
                    report.reloaded.push(path.clone());
                }
                None => {
                    self.drop_file(path)?;
                    report.deleted.push(path.clone());
                }
            }
            self.dirty = was_dirty;
            self.disk.conflicts.remove(path);
            return Ok(());
        }
        let base = self.disk.files.get(path).and_then(|b| b.text.clone()).unwrap_or_default();
        let merged = match (&ours, &theirs) {
            (Contents::Text(o), Some(Contents::Text(t))) => merge_text(base.as_bytes(), o.as_bytes(), t.as_bytes()),
            _ => Merge::NotText,
        };
        match (merged, theirs, &ours) {
            (Merge::Clean(bytes), Some(theirs), Contents::Text(ours)) => {
                let merged = String::from_utf8(bytes).map_err(|_| "the merge is not text".to_owned())?;
                // Both sides kept in a version first, as before a Sync.
                match crate::cmd::history::version_before_outside(self) {
                    Ok(Some(id)) => report.versions.push(id),
                    Ok(None) => {}
                    Err(e) => {
                        report.problems.push(format!("{path} was merged with a change made outside TeXCraft, but no version was made first: {e}"))
                    }
                }
                self.apply_edit(path, &edit_between(ours, &merged), Origin::External)?;
                self.disk.record_seen(path.clone(), &theirs, stamp);
                self.disk.conflicts.remove(path);
                report.merged.push(path.clone());
            }
            (Merge::Conflicts(passages), theirs, _) => self.in_conflict(path, Conflict { theirs, passages }, report),
            (_, theirs, _) => self.in_conflict(path, Conflict { theirs, passages: Vec::new() }, report),
        }
        Ok(())
    }

    fn in_conflict(&mut self, path: &ProjectPath, conflict: Conflict, report: &mut Report) {
        if self.disk.conflicts.insert(path.clone(), conflict).is_none() {
            report.conflicts.push(path.clone());
        }
    }

    /// Makes `path`'s contents `theirs` (from `ours`): the smallest edit for a text, with `origin`.
    fn take_contents(&mut self, path: &ProjectPath, ours: &Contents, theirs: &Contents, origin: Origin) -> Result<()> {
        match (ours, theirs) {
            (Contents::Text(o), Contents::Text(t)) => self.apply_edit(path, &edit_between(o, t), origin),
            _ => {
                self.project.set(path, theirs.clone()).map_err(|e| e.to_string())?;
                self.touch();
                Ok(())
            }
        }
    }

    /// Removes `path`, deleted in the folder, from the project and the editor's tabs.
    fn drop_file(&mut self, path: &ProjectPath) -> Result<()> {
        self.project.remove(path).map_err(|e| e.to_string())?;
        self.disk.forget(path);
        self.open.retain(|p| p != path);
        if self.current.as_ref() == Some(path) {
            self.current = self.open.first().cloned().or_else(|| self.project.main().cloned());
        }
        self.touch();
        Ok(())
    }

    /// The files in conflict: changed in TeXCraft and outside it in ways that do not merge, each
    /// with whether the folder's file was deleted.
    pub fn outside_conflicts(&self) -> Vec<(ProjectPath, bool)> {
        self.disk.conflicts.iter().map(|(p, c)| (p.clone(), c.theirs.is_none())).collect()
    }

    /// Settles the conflict of `path` (`file.resolve_outside`): keeps the session's text, takes
    /// the folder's, or puts both in the text. A version holds the side that is not kept.
    pub(crate) fn resolve_outside(&mut self, path: &ProjectPath, keep: Keep) -> Result<Value> {
        let conflict =
            self.disk.conflicts.get(path).cloned().ok_or_else(|| format!("{path} is not in conflict with a change made outside TeXCraft."))?;
        let ours = self.project.get(path).cloned().ok_or_else(|| format!("there is no file `{path}` in the project"))?;
        let mut result = json!({"path": path.as_str(), "keep": format!("{keep:?}").to_lowercase()});
        match keep {
            Keep::Mine => {
                let message = format!("{path} as changed outside TeXCraft");
                result["version"] = version_result(crate::cmd::history::version_with(self, path, conflict.theirs.as_ref(), &message));
                match &conflict.theirs {
                    Some(theirs) => self.disk.record(path.clone(), theirs),
                    None => self.disk.forget(path),
                }
                // Not saved yet: the next save writes it over theirs.
                self.touch();
            }
            Keep::Theirs => {
                let message = format!("{path} in TeXCraft, before the version changed outside it was taken");
                result["version"] = version_result(crate::cmd::history::version_with(self, path, Some(&ours), &message));
                match &conflict.theirs {
                    Some(theirs) => {
                        self.take_contents(path, &ours, theirs, Origin::Local)?;
                        self.disk.record(path.clone(), theirs);
                    }
                    None => self.drop_file(path)?,
                }
            }
            Keep::Both => {
                let (Some(Contents::Text(theirs)), Contents::Text(mine)) = (&conflict.theirs, &ours) else {
                    return Err(format!("{path} cannot show both versions: one of them is not text, or was deleted. Keep yours or take theirs."));
                };
                let base = self.disk.files.get(path).and_then(|b| b.text.clone()).unwrap_or_default();
                let (text, complete) = both(&base, mine, theirs, &conflict.passages);
                self.apply_edit(path, &edit_between(mine, &text), Origin::Local)?;
                self.disk.record(path.clone(), &Contents::Text(theirs.clone()));
                result["passages"] = json!(conflict.passages.len());
                if !complete {
                    result["note"] = json!("Their other changes to the file did not merge with yours: only the passages in conflict show theirs.");
                }
            }
        }
        self.disk.conflicts.remove(path);
        self.conflicts_settled_outside(path);
        Ok(result)
    }
}

fn version_result(made: Result<Option<String>>) -> Value {
    match made {
        Ok(id) => json!(id),
        Err(e) => json!({"error": e}),
    }
}

/// `ours` with each passage in conflict holding both texts between git's markers, and theirs'
/// other changes merged in; whether those merged (else only the passages show theirs).
fn both(base: &str, ours: &str, theirs: &str, passages: &[Passage]) -> (String, bool) {
    let line = |s: &str| if s.is_empty() || s.ends_with('\n') { s.to_owned() } else { format!("{s}\n") };
    let block = |p: &Passage| format!("{MARK_START}\n{}{MARK_MIDDLE}\n{}{MARK_END}\n", line(&p.ours_text), line(&p.theirs_text));
    let marked = |text: &str, range: fn(&Passage) -> std::ops::Range<usize>| {
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for p in passages {
            let r = range(p);
            if r.start < at || r.end > text.len() || !text.is_char_boundary(r.start) || !text.is_char_boundary(r.end) {
                return None;
            }
            out.push_str(&text[at..r.start]);
            // The markers start a line.
            if !(out.is_empty() || out.ends_with('\n')) {
                out.push('\n');
            }
            out.push_str(&block(p));
            at = r.end;
        }
        out.push_str(&text[at..]);
        Some(out)
    };
    let Some(mine) = marked(ours, |p| p.ours.clone()) else { return (ours.to_owned(), false) };
    let Some(other) = marked(theirs, |p| p.theirs.clone()) else { return (mine, false) };
    match merge_text(base.as_bytes(), mine.as_bytes(), other.as_bytes()) {
        Merge::Clean(bytes) => match String::from_utf8(bytes) {
            Ok(text) => (text, true),
            Err(_) => (mine, false),
        },
        _ => (mine, false),
    }
}
