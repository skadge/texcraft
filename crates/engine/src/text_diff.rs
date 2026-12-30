//! The smallest edit that turns one text into another, so that what did not change keeps its
//! place: the caret, comments' passages, and what others are typing.

use similar::{Algorithm, DiffTag, capture_diff_slices_deadline};
use std::time::Instant;
use texcraft_buffer::{Change, Transaction};

/// How long the diff may take before it settles for a coarser one.
#[cfg(not(target_arch = "wasm32"))]
const DIFF_TIME: std::time::Duration = std::time::Duration::from_millis(200);

/// Lines changed with more words than this are replaced whole rather than diffed word by word;
/// fewer when there is no limit of time.
const MAX_REFINED: usize = 20_000;
const MAX_REFINED_ANYWHERE: usize = 2_000;

/// Texts with more lines than this are not diffed line by line without a limit of time.
const MAX_LINES: usize = 10_000;

/// The edit that turns `old` into `new`, as small as a diff by line, then by word within the lines
/// changed, finds: what did not change stays out of it, so positions in it (the caret, the
/// selection, the view, comments' anchors) keep their place.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn edit_between(old: &str, new: &str) -> Transaction {
    diff(old, new, Instant::now().checked_add(DIFF_TIME))
}

/// In the browser, which has no such clock: [`edit_between_anywhere`].
#[cfg(target_arch = "wasm32")]
pub(crate) fn edit_between(old: &str, new: &str) -> Transaction {
    edit_between_anywhere(old, new)
}

/// [`edit_between`] with no limit of time, so that two computers find the same edit: what a live
/// project's shared document is changed with. Texts too long for that are compared by their ends.
pub(crate) fn edit_between_anywhere(old: &str, new: &str) -> Transaction {
    if old.lines().count().max(new.lines().count()) > MAX_LINES { Transaction::diff(old, new) } else { diff(old, new, None) }
}

fn diff(old: &str, new: &str, deadline: Option<Instant>) -> Transaction {
    if old == new {
        return Transaction::default();
    }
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
    if a.len().max(b.len()) > if deadline.is_some() { MAX_REFINED } else { MAX_REFINED_ANYWHERE } {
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
