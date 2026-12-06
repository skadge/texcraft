//! Snippets (docs/design/snippets.md, #83, #85): the user's own pieces of LaTeX, with marks for
//! where the selection, the caret, fields to fill in and the clipboard go.
//!
//! A body's marks are written `${selection}`, `${caret}`, `${1}` or `${1:default}` and
//! `${clipboard}`. Only `${` followed by one of these is a mark, so LaTeX's `$x$` and `${\alpha}$`
//! stay text; `$${` is a literal `${`. [`expand`] makes the text to insert, with where the caret
//! and the fields end up in it; it is pure, the window and `snippet.insert` both use it.

use std::ops::Range;

use serde::{Deserialize, Serialize};

/// One snippet. Its shortcut is the keymap's (the window binds `snippet.insert` with its id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snippet {
    /// Stable, made from the name when the snippet is added; never shown.
    pub id: String,
    pub name: String,
    pub body: String,
    /// A word that offers the snippet in the completion list; empty for none.
    #[serde(default)]
    pub abbreviation: String,
    /// Listed in Insert › My Snippets.
    #[serde(default = "yes")]
    pub in_menu: bool,
}

fn yes() -> bool {
    true
}

/// A mark in a body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mark {
    Selection,
    Caret,
    /// A field to fill in: its number (from 1) and its default text.
    Field(u32, String),
    Clipboard,
}

/// A body read: its text and its marks, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Piece {
    Text(String),
    Mark(Mark),
}

/// The pieces of `body`.
pub fn parse(body: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut rest = body;
    while let Some(at) = rest.find("${") {
        // `$${` is a literal `${`.
        if at > 0 && rest[..at].ends_with('$') {
            text.push_str(&rest[..at - 1]);
            text.push_str("${");
            rest = &rest[at + 2..];
            continue;
        }
        let after = &rest[at + 2..];
        let mark = after.find('}').and_then(|end| mark(&after[..end]).map(|m| (m, end)));
        match mark {
            Some((m, end)) => {
                text.push_str(&rest[..at]);
                if !text.is_empty() {
                    out.push(Piece::Text(std::mem::take(&mut text)));
                }
                out.push(Piece::Mark(m));
                rest = &after[end + 1..];
            }
            None => {
                text.push_str(&rest[..at + 2]);
                rest = after;
            }
        }
    }
    text.push_str(rest);
    if !text.is_empty() {
        out.push(Piece::Text(text));
    }
    out
}

/// The mark written `${inner}`, if it is one.
fn mark(inner: &str) -> Option<Mark> {
    match inner {
        "selection" => return Some(Mark::Selection),
        "caret" => return Some(Mark::Caret),
        "clipboard" => return Some(Mark::Clipboard),
        _ => {}
    }
    let (number, default) = inner.split_once(':').unwrap_or((inner, ""));
    let n: u32 = number.parse().ok().filter(|n| *n > 0 && number.bytes().all(|b| b.is_ascii_digit()))?;
    Some(Mark::Field(n, default.to_owned()))
}

/// `pieces` written back as a body.
pub fn write(pieces: &[Piece]) -> String {
    let mut out = String::new();
    for p in pieces {
        match p {
            Piece::Text(t) => out.push_str(&t.replace("${", "$${")),
            Piece::Mark(Mark::Selection) => out.push_str("${selection}"),
            Piece::Mark(Mark::Caret) => out.push_str("${caret}"),
            Piece::Mark(Mark::Clipboard) => out.push_str("${clipboard}"),
            Piece::Mark(Mark::Field(n, d)) if d.is_empty() => out.push_str(&format!("${{{n}}}")),
            Piece::Mark(Mark::Field(n, d)) => out.push_str(&format!("${{{n}:{d}}}")),
        }
    }
    out
}

/// A body expanded for one insertion: its text, where the caret goes, and its fields, each with
/// the places it fills (one field may be in several places), in their numbers' order. Offsets are
/// characters of `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expanded {
    pub text: String,
    pub caret: usize,
    pub fields: Vec<(u32, Vec<Range<usize>>)>,
}

/// `body` expanded around `selection` (empty for none), with `clipboard`, its lines after the
/// first indented by `indent` (the indentation of the line it goes on).
pub fn expand(body: &str, selection: &str, clipboard: &str, indent: &str) -> Expanded {
    let mut text = String::new();
    let mut chars = 0;
    let mut caret = None;
    let mut at_selection = None;
    let mut fields: Vec<(u32, Vec<Range<usize>>)> = Vec::new();
    let push = |text: &mut String, chars: &mut usize, s: &str, indent_lines: bool| {
        for (i, line) in s.split('\n').enumerate() {
            if i > 0 {
                text.push('\n');
                *chars += 1;
                if indent_lines && !line.is_empty() {
                    text.push_str(indent);
                    *chars += indent.chars().count();
                }
            }
            text.push_str(line);
            *chars += line.chars().count();
        }
    };
    for piece in parse(body) {
        match piece {
            Piece::Text(t) => push(&mut text, &mut chars, &t, true),
            // The selection keeps its own lines as they were.
            Piece::Mark(Mark::Selection) => {
                at_selection.get_or_insert(chars);
                push(&mut text, &mut chars, selection, false);
            }
            Piece::Mark(Mark::Clipboard) => push(&mut text, &mut chars, clipboard, false),
            Piece::Mark(Mark::Caret) => {
                caret.get_or_insert(chars);
            }
            Piece::Mark(Mark::Field(n, default)) => {
                // A field met again takes the text its first place has.
                let shown = fields
                    .iter()
                    .find(|(m, _)| *m == n)
                    .and_then(|(_, places)| places.first())
                    .map(|r| text.chars().skip(r.start).take(r.len()).collect::<String>());
                let start = chars;
                push(&mut text, &mut chars, shown.as_deref().unwrap_or(&default), false);
                match fields.iter_mut().find(|(m, _)| *m == n) {
                    Some((_, places)) => places.push(start..chars),
                    None => fields.push((n, std::iter::once(start..chars).collect())),
                }
            }
        }
    }
    fields.sort_by_key(|(n, _)| *n);
    let caret = caret.or(if selection.is_empty() { at_selection } else { None }).unwrap_or(chars);
    Expanded { text, caret, fields }
}

/// The snippets an empty list starts with (design: starter snippets).
pub fn starters() -> Vec<Snippet> {
    vec![
        Snippet {
            id: "environment".to_owned(),
            name: "Environment".to_owned(),
            body: "\\begin{${1:name}}\n  ${selection}\n\\end{${1:name}}".to_owned(),
            abbreviation: "env".to_owned(),
            in_menu: true,
        },
        Snippet {
            id: "bold".to_owned(),
            name: "Bold".to_owned(),
            body: "\\textbf{${selection}}".to_owned(),
            abbreviation: String::new(),
            in_menu: true,
        },
    ]
}

/// An id for a snippet named `name`, not one of `taken`.
pub fn new_id<'a>(name: &str, taken: impl Iterator<Item = &'a str> + Clone) -> String {
    let base: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "snippet" } else { base };
    let mut id = base.to_owned();
    let mut n = 2;
    while taken.clone().any(|t| t == id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}
