//! The review in the shared document (docs/collaboration.md §5.1): each thread a map of parts,
//! so that the others see a comment, a reply, a suggestion or its accepting as it is made, and
//! the passage's ends as sticky positions, so that a thread made on one copy lands on the same
//! passage on another copy that was typing meanwhile.
//!
//! Parts: `head` (the thread's state and suggestion), `anchor` (its file, quote and placement;
//! the range is the sticky ends') and `m:<id>` for each message. Each is set whole by whoever
//! wrote it last; messages are never taken out (a deleted one is marked so), so two replies made
//! at once are both kept. Only copies that may edit write the review: a watcher's own changes
//! stay out of the document, as its typing does (and the review commands refuse it).
//!
//! A suggestion two copies accepted at once would leave its replacement twice in the text: the
//! document keeps one of the two accepts (the same everywhere), and the copy whose accept was
//! not kept takes its own replacement back out when it learns of the other.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;
use texcraft_buffer::{Change, Origin, Transaction};
use texcraft_collab::SharedThread;
use texcraft_review::{Id, Placement, State, Thread};

use super::Kept;
use crate::{Result, Session};

/// The head's field naming the message that opened the thread.
const FIRST: &str = "first";

/// A thread's parts, as the document holds them.
fn parts_of(thread: &Thread) -> Option<BTreeMap<String, String>> {
    let mut v = serde_json::to_value(thread).ok()?;
    let obj = v.as_object_mut()?;
    obj.remove("messages");
    obj.remove("id");
    let mut anchor = obj.remove("anchor")?;
    // The range is the sticky ends'; here it would change with every edit.
    anchor["start"] = Value::from(0);
    anchor["end"] = Value::from(0);
    // Which message opened the thread: ids made in the same millisecond on two copies sort at
    // random, and the first message says whose thread it is.
    if let Some(first) = thread.messages.first() {
        obj.insert(FIRST.to_owned(), Value::from(first.id.to_string()));
    }
    let mut parts = BTreeMap::new();
    parts.insert("head".to_owned(), serde_json::to_string(&v).ok()?);
    parts.insert("anchor".to_owned(), serde_json::to_string(&anchor).ok()?);
    for m in &thread.messages {
        parts.insert(format!("m:{}", m.id), serde_json::to_string(m).ok()?);
    }
    Some(parts)
}

/// The thread the document holds as `shared`, its passage in `text` (its file's text here).
fn thread_of(id: Id, shared: &SharedThread, text: Option<&str>) -> Option<Thread> {
    let mut v: Value = serde_json::from_str(shared.parts.get("head")?).ok()?;
    let first = v.as_object_mut()?.remove(FIRST).and_then(|f| f.as_str().map(str::to_owned));
    v["id"] = Value::from(id.to_string());
    v["anchor"] = serde_json::from_str(shared.parts.get("anchor")?).ok()?;
    // Its file may have been renamed since the thread was written.
    if let Some((path, _)) = &shared.anchor {
        v["anchor"]["path"] = Value::from(path.as_str());
    }
    let mut messages: Vec<Value> =
        shared.parts.iter().filter(|(k, _)| k.starts_with("m:")).filter_map(|(_, m)| serde_json::from_str(m).ok()).collect();
    // Ids are time-ordered; the message that opened the thread stays first.
    messages.sort_by_key(|m| (m["id"].as_str() != first.as_deref(), m["id"].as_str().map(str::to_owned)));
    v["messages"] = Value::from(messages);
    let mut thread: Thread = serde_json::from_value(v).ok()?;
    match (shared.anchor.as_ref().and_then(|(_, at)| *at), text) {
        // Where the document has it, whatever a copy that could not find it said.
        (Some((start, end)), Some(_)) => {
            thread.anchor.start = start;
            thread.anchor.end = end;
            thread.anchor.placement = placement_at(&thread.anchor.quote.exact, start, end);
        }
        // No sticky ends here: found again by its quote, as when a file is read.
        (_, Some(text)) => thread.anchor.place(text),
        (_, None) => thread.anchor.placement = Placement::Unanchored,
    }
    Some(thread)
}

/// How a passage quoted `exact`, now at `start..end`, is placed.
fn placement_at(exact: &str, start: usize, end: usize) -> Placement {
    if start < end || exact.is_empty() { Placement::Anchored } else { Placement::Removed }
}

impl Session {
    /// Opening the project again with its kept document: each thread as the document has it (its
    /// passage follows the text's edits, which the thread's file does not), with what its file
    /// has and the document does not yet: a reply written just before the page went.
    pub(crate) fn adopt_threads(&mut self, doc: &mut Kept) -> Result<()> {
        for id in doc.shared.thread_ids() {
            let (Some(tid), Some(shared)) = (Id::parse(&id), doc.shared.thread(&id)) else { continue };
            let Some(filed) = self.review.review.get(tid).cloned() else { continue };
            let path = shared.anchor.as_ref().map_or(&filed.anchor.path, |(path, _)| path);
            let text = texcraft_project::ProjectPath::new(path).ok().and_then(|p| self.project.text(&p).ok().map(str::to_owned));
            let Some(kept) = thread_of(tid, &shared, text.as_deref()) else { continue };
            let (mut thread, other) =
                if filed.updated() > kept.updated() { (Thread { anchor: kept.anchor.clone(), ..filed }, kept) } else { (kept, filed) };
            for m in other.messages {
                if !thread.messages.iter().any(|t| t.id == m.id) {
                    let at = thread.messages.iter().position(|t| t.id > m.id).unwrap_or(thread.messages.len()).max(1).min(thread.messages.len());
                    thread.messages.insert(at, m);
                }
            }
            if self.review.review.get(tid) != Some(&thread) {
                self.review.review.insert(thread);
                self.review_changed(tid)?;
            }
        }
        Ok(())
    }

    /// Puts every comment where the document has it: each copy moves its comments with the edits it
    /// sees, in the order it sees them, which can end a word apart; the document's positions are the
    /// same for all.
    pub(crate) fn threads_follow_document(&mut self) {
        let Some(doc) = &self.doc else { return };
        let mut moved = Vec::new();
        for t in self.review.review.threads() {
            let a = &t.anchor;
            let id = t.id.to_string();
            let (path, start, end, placement) = match doc.shared.thread_place(&id) {
                Some((path, (start, end))) => (path.to_owned(), start, end, placement_at(&a.quote.exact, start, end)),
                // The document does not say: found by its quote in the text all have.
                None => {
                    let Some(shared) = doc.shared.thread(&id) else { continue };
                    let path = shared.anchor.as_ref().map_or(&a.path, |(path, _)| path);
                    let text = texcraft_project::ProjectPath::new(path).ok().and_then(|p| self.project.text(&p).ok());
                    let Some(found) = thread_of(t.id, &shared, text) else { continue };
                    (found.anchor.path, found.anchor.start, found.anchor.end, found.anchor.placement)
                }
            };
            if (&a.path, a.start, a.end, a.placement) != (&path, start, end, placement) {
                let anchor = texcraft_review::Anchor { path, start, end, placement, ..a.clone() };
                moved.push(Thread { anchor, ..t.clone() });
            }
        }
        for t in moved {
            self.review.review.insert(t);
        }
    }

    /// Brings the review's changes since the last bridging into the document (`doc`); returns the
    /// updates that made. The first time, threads only the document has come into the review.
    pub(crate) fn doc_take_review(&mut self, doc: &mut Kept) -> Vec<Vec<u8>> {
        if self.live_watching() || doc.review_rev == Some(self.review.revision) {
            return Vec::new();
        }
        let first = doc.review_rev.is_none();
        let mut out = Vec::new();
        let mut here = HashSet::new();
        let mut behind = Vec::new();
        for t in self.review.review.threads() {
            here.insert(t.id);
            let Some(parts) = parts_of(t) else { continue };
            let id = t.id.to_string();
            let a = &t.anchor;
            let anchor = (a.placement != Placement::Unanchored && doc.shared.text(&a.path).is_some()).then_some((a.path.as_str(), a.start, a.end));
            if let Some(update) = doc.shared.thread_set(&id, &parts, anchor) {
                out.push(update);
            }
            // The document has more of it (a reply this copy has not seen): it comes here.
            if doc.shared.thread(&id).is_some_and(|s| s.parts.len() > parts.len()) {
                behind.push(id);
            }
        }
        // Threads deleted here since the last bridging; never those this copy has not seen.
        for gone in doc.review_ids.difference(&here) {
            if let Some(update) = doc.shared.thread_remove(&gone.to_string()) {
                out.push(update);
            }
        }
        if first {
            behind.extend(doc.shared.thread_ids().into_iter().filter(|id| Id::parse(id).is_some_and(|id| !here.contains(&id))));
        }
        for id in behind {
            if let Err(e) = self.take_thread(doc, &id) {
                self.review.problems.push(e);
            }
        }
        doc.review_ids = self.review.review.threads().iter().map(|t| t.id).collect();
        doc.review_rev = Some(self.review.revision);
        out
    }

    /// Takes thread `id` as the document holds it into the review (or out of it, when the
    /// document has it no more), and writes its file.
    pub(crate) fn take_thread(&mut self, doc: &mut Kept, id: &str) -> Result<()> {
        let Some(tid) = Id::parse(id) else { return Ok(()) };
        match doc.shared.thread(id) {
            None => {
                doc.review_ids.remove(&tid);
                if self.review.drop_file(&texcraft_review::format::file_name(tid)).is_some() {
                    self.review_changed(tid)?;
                }
            }
            Some(mut shared) => {
                // Two copies that put the thread in the document at once leave one of the two
                // there, without what only the other had: messages are never taken out, so those
                // of this copy go back in. So does a part that was replaced by one that
                // cannot arrive any more (its page died, and an update before it was lost).
                let lost: BTreeMap<String, String> =
                    self.review.review.get(tid).and_then(parts_of).into_iter().flatten().filter(|(k, _)| !shared.parts.contains_key(k)).collect();
                if !lost.is_empty() && !self.live_watching() {
                    doc.outbox.extend(doc.shared.thread_set(id, &lost, None));
                    shared.parts.extend(lost);
                }
                let written = || serde_json::from_str::<Value>(shared.parts.get("anchor")?).ok()?["path"].as_str().map(str::to_owned);
                let path = shared.anchor.as_ref().map(|(path, _)| path.clone()).or_else(written);
                let text = path.and_then(|p| texcraft_project::ProjectPath::new(&p).ok()).and_then(|p| self.project.text(&p).ok().map(str::to_owned));
                let Some(thread) = thread_of(tid, &shared, text.as_deref()) else {
                    return Err(format!("A review thread from the others could not be read ({id})."));
                };
                doc.review_ids.insert(tid);
                let before = self.review.review.get(tid).cloned();
                if before.as_ref() != Some(&thread) {
                    if let Some(before) = &before {
                        self.drop_double_accept(doc, before, &thread)?;
                    }
                    self.review.review.insert(thread);
                    self.review_changed(tid)?;
                }
            }
        }
        Ok(())
    }

    /// This copy accepted `before`'s suggestion, and the document kept someone else's accept of it
    /// (`after`): both replacements are in the text, side by side, and this copy's goes.
    fn drop_double_accept(&mut self, doc: &mut Kept, before: &Thread, after: &Thread) -> Result<()> {
        let (Some(me), State::Accepted { by: mine, .. }, State::Accepted { by: theirs, .. }) = (&self.author, &before.state, &after.state) else {
            return Ok(());
        };
        if !mine.is(me) || theirs.is(mine) {
            return Ok(());
        }
        let Some(replacement) = after.suggestion.as_ref().map(|s| s.replacement.clone()).filter(|r| !r.is_empty()) else { return Ok(()) };
        let path = texcraft_project::ProjectPath::new(&before.anchor.path).map_err(|e| e.to_string())?;
        let Ok(text) = self.project.text(&path) else { return Ok(()) };
        let chars: Vec<char> = text.chars().collect();
        let n = replacement.chars().count();
        let is_copy = |at: usize| chars.get(at..at + n).is_some_and(|c| c.iter().copied().eq(replacement.chars()));
        let (start, end) = (before.anchor.start, before.anchor.end);
        let twice = if is_copy(end) {
            Some(end)
        } else if start >= n && is_copy(start - n) {
            Some(start - n)
        } else {
            None
        };
        let Some(at) = twice else { return Ok(()) };
        let tx = Transaction::new(vec![Change { start: at, end: at + n, text: String::new() }]).map_err(|e| e.to_string())?;
        self.apply_edit(&path, &tx, Origin::Review)?;
        // Made while the others' updates are taken in, which the document counts as its own
        // already: it goes into the document and to the others here.
        let update = doc.shared.edit(path.as_str(), &tx).map_err(|e| e.to_string())?;
        doc.outbox.push(update);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use texcraft_review::{Anchor, Author, Message, Thread};

    use super::*;

    fn message(id: Id, name: &str) -> Message {
        Message::new(id, Author::new(name, format!("key-{name}")), chrono::Utc::now(), format!("{name} writes"))
    }

    /// A reply made in the same millisecond as the comment, on another copy, can have the smaller
    /// id: the thread is still the comment's author's.
    #[test]
    fn a_reply_sorting_before_the_comment_does_not_take_the_thread() -> std::result::Result<(), String> {
        let comment = message(Id::new(1_000, u128::MAX), "Ada");
        let reply = message(Id::new(1_000, 0), "Bob");
        let thread = Thread {
            id: Id::new(1_000, 7),
            anchor: Anchor::new("main.tex", "Hello", 0, 5),
            state: State::Open,
            suggestion: None,
            messages: vec![comment, reply],
            pdf: None,
        };
        let parts = parts_of(&thread).ok_or("no parts")?;
        let shared = SharedThread { parts, anchor: None };
        let back = thread_of(thread.id, &shared, Some("Hello")).ok_or("not read back")?;
        assert_eq!(back.author().map(|a| a.name.as_str()), Some("Ada"));
        assert_eq!(back.messages.len(), 2);
        Ok(())
    }
}
