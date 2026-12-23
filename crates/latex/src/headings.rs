//! The sectioning commands of a source and their arguments: the star, up to two optional titles
//! (`\chapter[⟨contents⟩][⟨page header⟩]{⟨title⟩}`; memoir takes both, the other classes the
//! first) and the title in braces. The syntax tree reads a heading's arguments with [`arguments`],
//! and the outline, the folds and the labels find the headings with [`headings`], so they agree on
//! what a heading is (issue #242).
//!
//! As TeX reads them, spaces, one line end and comments may stand before each argument. The
//! outline has to stay whole while a text is being typed, so it does not come from the tree, where
//! a formula or an environment not closed yet swallows the headings after it.

use std::ops::Range;

use crate::tree::control_end;
use crate::view::heading_level;

/// How many optional titles a sectioning command takes.
const OPTIONAL_TITLES: usize = 2;

/// Environments whose body is read as it is, whose `\section` is no heading.
const VERBATIM: &[&str] = &["verbatim", "verbatim*", "Verbatim", "lstlisting", "minted", "comment", "filecontents", "filecontents*"];

/// A sectioning command with a title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Heading {
    /// 0 for `\part` down to 6 for `\subparagraph`.
    pub level: u8,
    /// The byte of its `\`.
    pub start: usize,
    /// Its line, from 0.
    pub line: u32,
    /// The source of its title: inside the braces, or to the end of the line when they are not
    /// closed.
    pub title: Range<usize>,
}

/// What follows the name of a sectioning command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Arguments {
    pub star: bool,
    /// The optional titles, with their brackets.
    pub optional: Vec<Range<usize>>,
    /// The `{` of the title.
    pub title: Option<usize>,
    /// After what is read of them, the title excepted.
    pub end: usize,
}

/// The arguments of the sectioning command whose name (and star, if it is right after it) ends at
/// `at`. A `[` that does not close before the paragraph ends, or before another heading, is text.
pub(crate) fn arguments(text: &str, at: usize) -> Arguments {
    let byte = |i: usize| text.as_bytes().get(i).copied();
    let mut out = Arguments { star: at > 0 && byte(at - 1) == Some(b'*'), optional: Vec::new(), title: None, end: at };
    let mut next = skip_blank(text, at);
    if !out.star && byte(next) == Some(b'*') {
        out.star = true;
        out.end = next + 1;
        next = skip_blank(text, out.end);
    }
    while out.optional.len() < OPTIONAL_TITLES && byte(next) == Some(b'[') {
        let Some(close) = close_of(text, next) else { return out };
        out.optional.push(next..close + 1);
        out.end = close + 1;
        next = skip_blank(text, out.end);
    }
    out.title = (byte(next) == Some(b'{')).then_some(next);
    out
}

/// After spaces, comments and at most one line end: a blank line ends the arguments.
fn skip_blank(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let mut i = from;
    let mut line_end = false;
    while let Some(b) = bytes.get(i) {
        match b {
            b' ' | b'\t' | b'\r' => i += 1,
            b'\n' if !line_end => {
                line_end = true;
                i += 1;
            }
            // A comment goes with its line end.
            b'%' => {
                line_end = true;
                i = text[i..].find('\n').map_or(text.len(), |n| i + n + 1);
            }
            _ => break,
        }
    }
    i
}

/// Where the `[` or `{` at `open` closes: its `]` or `}`. `None` when the paragraph ends, or
/// another heading starts, first; so reading every heading of a text takes time in proportion to
/// its length, whatever is left open. Brackets in braces are not counted; those outside nest if
/// they are balanced, else the first `]` closes, as in TeX (`[Over [0,1[]`).
fn close_of(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let square = bytes.get(open) == Some(&b'[');
    let (mut braces, mut brackets) = (0usize, 0usize);
    let mut first = None;
    let mut i = open + 1;
    while let Some(b) = bytes.get(i) {
        match b {
            b'\\' => {
                let end = control_end(text, i);
                let name = text[i + 1..end].trim_end_matches('*');
                if heading_level(name).is_some() || (square && matches!(name, "begin" | "end")) {
                    break;
                }
                i = end;
                continue;
            }
            b'%' => {
                i = text[i..].find('\n').map_or(text.len(), |n| i + n);
                continue;
            }
            b'\n' if text[i + 1..].trim_start_matches([' ', '\t', '\r']).starts_with('\n') => break,
            b'{' => braces += 1,
            b'}' if braces > 0 => braces -= 1,
            b'}' if square => break,
            b'}' => return Some(i),
            b'[' if square && braces == 0 => brackets += 1,
            b']' if square && braces == 0 => {
                if brackets == 0 {
                    return Some(i);
                }
                first.get_or_insert(i);
                brackets -= 1;
            }
            _ => {}
        }
        i += 1;
    }
    first
}

/// The sectioning commands of `text` that have a title, in order: outside comments and verbatim
/// text. One whose braces are empty has none yet.
pub(crate) fn headings(text: &str) -> Vec<Heading> {
    let mut out = Vec::new();
    let (mut line, mut counted) = (0u32, 0usize);
    let mut i = 0;
    while let Some(n) = text.get(i..).and_then(|rest| rest.find(['\\', '%'])) {
        let start = i + n;
        if text.as_bytes()[start] == b'%' {
            i = text[start..].find('\n').map_or(text.len(), |n| start + n);
            continue;
        }
        let end = control_end(text, start);
        i = end;
        let name = text[start + 1..end].trim_end_matches('*');
        if name == "begin" {
            i = verbatim_end(text, end).unwrap_or(end);
            continue;
        }
        let Some(level) = heading_level(name) else { continue };
        let Some(open) = arguments(text, end).title else { continue };
        let close = close_of(text, open);
        let title = open + 1..close.unwrap_or_else(|| text[open..].find('\n').map_or(text.len(), |n| open + n));
        // What is in a title left open is still read: the next heading may be on its line.
        i = close.unwrap_or(open);
        if text[title.clone()].trim().is_empty() {
            continue;
        }
        line = line.saturating_add(u32::try_from(text[counted..start].matches('\n').count()).unwrap_or(u32::MAX));
        counted = start;
        out.push(Heading { level, start, line, title });
    }
    out
}

/// The end of the verbatim environment whose `\begin` ends at `at`, the text's when it is not
/// closed; `None` for any other environment.
fn verbatim_end(text: &str, at: usize) -> Option<usize> {
    let (name, rest) = text.get(at..)?.strip_prefix('{')?.split_once('}')?;
    if !VERBATIM.contains(&name) {
        return None;
    }
    let close = format!("\\end{{{name}}}");
    Some(rest.find(&close).map_or(text.len(), |n| text.len() - rest.len() + n + close.len()))
}
