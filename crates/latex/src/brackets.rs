//! Brackets and their matches, for the source editor: which bracket closes which, and which ones
//! lack theirs.
//!
//! Braces pair as TeX pairs them. Round and square brackets are only text to TeX, so they pair
//! within one brace group: in text each kind with its own, in a formula the two together, as in
//! the interval `[0,1)`. One that finds no match is reported only when nothing usual explains it:
//! not `a)` in front of an item, nor `]0,1[`, nor the lone bracket of `\bigl{(}`. An escaped
//! bracket (`\{`) is none. Those of a comment, or of verbatim text, pair among themselves and are
//! never said to lack a match.

use crate::{MATH_ENVIRONMENTS, control_sequence_end, environment_name, tree};
use std::ops::Range;

/// A bracket that has a match, or lacks one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bracket {
    /// Its byte offset.
    pub at: usize,
    /// Its match's; `None` when it is missing.
    pub mate: Option<usize>,
}

/// Brackets left over this near each other (in bytes), one of them square, are an interval's.
const INTERVAL: usize = 80;

/// The brackets of `text`, in order: those with a match and those that lack one. One with no
/// match that may well be meant so is left out. `%` starts a comment when `comments` is set (it
/// does not in a `.bib` file).
pub fn brackets(text: &str, comments: bool) -> Vec<Bracket> {
    let mut s = Scan { text, comments, out: Vec::new(), frames: vec![Frame::new(Kind::Root, false)], comment: Loose::default() };
    s.run();
    s.out.sort_unstable_by_key(|b| b.at);
    s.out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Root,
    /// A group, from its `{`. `raw`: an argument read as it is (`\url{a%20b}`).
    Brace {
        at: usize,
        raw: bool,
    },
    Math(Close),
}

/// What ends a formula.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Close {
    Dollar,
    Dollars,
    Paren,
    Bracket,
    Environment,
}

/// An opening bracket waiting for its match; no place for a delimiter that is not one of ours
/// (`\left.`, `\left\{`), which its `\right` closes all the same.
struct Open {
    at: Option<usize>,
    left: bool,
}

/// A group or a formula being read.
struct Frame {
    kind: Kind,
    math: bool,
    /// Open brackets: round and square apart in text, all in the first in a formula.
    open: [Vec<Open>; 2],
    /// How many of them are `\left`'s.
    lefts: usize,
    /// Brackets that found no match in it.
    stray: Vec<usize>,
}

impl Frame {
    fn new(kind: Kind, math: bool) -> Self {
        Self { kind, math, open: [Vec::new(), Vec::new()], lefts: 0, stray: Vec::new() }
    }
}

/// Open brackets of text that is not read as LaTeX, by kind.
type Loose = [Vec<usize>; 3];

struct Scan<'a> {
    text: &'a str,
    comments: bool,
    out: Vec<Bracket>,
    /// The root, then the groups and formulas the scan is in.
    frames: Vec<Frame>,
    /// The open brackets of the comment lines just read, one after the other.
    comment: Loose,
}

impl Scan<'_> {
    fn byte(&self, at: usize) -> Option<u8> {
        self.text.as_bytes().get(at).copied()
    }

    fn top(&self) -> Kind {
        self.frames.last().map_or(Kind::Root, |f| f.kind)
    }

    fn in_formula(&self) -> bool {
        matches!(self.top(), Kind::Math(_))
    }

    fn pair(&mut self, a: usize, z: usize) {
        self.out.extend([Bracket { at: a, mate: Some(z) }, Bracket { at: z, mate: Some(a) }]);
    }

    fn run(&mut self) {
        let mut i = 0;
        while let Some(c) = self.byte(i) {
            let raw = matches!(self.top(), Kind::Brace { raw: true, .. });
            if c == b'%' && self.comments && !raw {
                let end = self.text[i..].find('\n').map_or(self.text.len(), |n| i + n);
                let mut open = std::mem::take(&mut self.comment);
                self.loose(i..end, &mut open);
                self.comment = open;
                i = end;
                continue;
            }
            if !c.is_ascii_whitespace() {
                self.comment.iter_mut().for_each(Vec::clear);
            }
            match c {
                b'\\' => {
                    i = self.command(i, raw);
                    continue;
                }
                b'{' => self.open_brace(i, raw),
                b'}' => self.close_brace(i),
                b'(' | b'[' => self.open(i),
                b')' | b']' => self.close(i),
                b'$' if !raw => {
                    let double = self.byte(i + 1) == Some(b'$');
                    match self.top() {
                        Kind::Math(Close::Dollar) => self.finish(true),
                        Kind::Math(Close::Dollars) if double => {
                            self.finish(true);
                            i += 1;
                        }
                        // Not a delimiter there.
                        Kind::Math(_) => {}
                        _ => {
                            self.open_math(if double { Close::Dollars } else { Close::Dollar });
                            i += usize::from(double);
                        }
                    }
                }
                // A blank line ends a formula: its end is what is missing.
                b'\n' if self.in_formula() && self.blank_after(i) => self.finish(false),
                _ => {}
            }
            i += 1;
        }
        // With a group left open, what else is open says nothing.
        let whole = !self.frames.iter().any(|f| matches!(f.kind, Kind::Brace { .. }));
        while !self.frames.is_empty() {
            let kind = self.top();
            if let Kind::Brace { at, .. } = kind {
                self.out.push(Bracket { at, mate: None });
            }
            self.finish(whole && kind == Kind::Root);
        }
    }

    /// Whether the line after the line break at `at` is blank.
    fn blank_after(&self, at: usize) -> bool {
        self.text.as_bytes()[at + 1..].iter().find(|b| !matches!(b, b' ' | b'\t' | b'\r')) == Some(&b'\n')
    }

    /// Reads the command at `at`, and returns where to go on.
    fn command(&mut self, at: usize, raw: bool) -> usize {
        let end = control_sequence_end(self.text, at);
        if raw {
            return end;
        }
        match &self.text[at + 1..end] {
            "(" if !self.in_formula() => self.open_math(Close::Paren),
            "[" if !self.in_formula() => self.open_math(Close::Bracket),
            ")" if self.top() == Kind::Math(Close::Paren) => self.finish(true),
            "]" if self.top() == Kind::Math(Close::Bracket) => self.finish(true),
            name @ ("begin" | "end") => {
                let Some((env, after)) = environment_name(self.text, end) else { return end };
                self.pair(env.start - 1, after - 1);
                let env = &self.text[env];
                if name == "begin" && tree::VERBATIM_ENVIRONMENTS.contains(&env) {
                    let close = self.text[after..].find(&format!("\\end{{{env}}}")).map_or(self.text.len(), |n| after + n);
                    self.loose(after..close, &mut Loose::default());
                    return close;
                }
                if MATH_ENVIRONMENTS.contains(&env) {
                    match (name, self.top()) {
                        ("begin", kind) if !matches!(kind, Kind::Math(_)) => self.open_math(Close::Environment),
                        ("end", Kind::Math(Close::Environment)) => self.finish(true),
                        _ => {}
                    }
                }
                return after;
            }
            "url" | "nolinkurl" | "path" | "href" | "lstinline" if self.byte(end) == Some(b'{') => {
                self.open_brace(end, true);
                return end + 1;
            }
            "verb" | "verb*" | "lstinline" => {
                // Up to the same character again, on the line.
                let Some(delimiter) = self.text[end..].chars().next().filter(|c| !c.is_whitespace() && *c != '[') else { return end };
                let start = end + delimiter.len_utf8();
                let line = self.text[start..].split('\n').next().unwrap_or_default();
                let Some(n) = line.find(delimiter) else { return end };
                self.loose(start..start + n, &mut Loose::default());
                return start + n + delimiter.len_utf8();
            }
            name @ ("left" | "right") if self.frames.last().is_some_and(|f| f.math) => {
                let left = name == "left";
                let next = end + self.text[end..].bytes().take_while(|b| *b == b' ').count();
                let (delimiter, after) = match self.byte(next) {
                    Some(b'(' | b'[' | b')' | b']') => (Some(next), next + 1),
                    Some(b'\\') => (None, control_sequence_end(self.text, next)),
                    _ => (None, next),
                };
                if left {
                    self.left(delimiter)
                } else {
                    self.right(delimiter)
                }
                return after;
            }
            _ => {}
        }
        end
    }

    /// Pairs the brackets of `range`, whose text is not read as LaTeX, with those `open` before.
    fn loose(&mut self, range: Range<usize>, open: &mut Loose) {
        let mut i = range.start;
        while i < range.end {
            match self.text.as_bytes()[i] {
                b'\\' => i += 1,
                c @ (b'(' | b'[' | b'{') => open[loose_kind(c)].push(i),
                c @ (b')' | b']' | b'}') => {
                    if let Some(a) = open[loose_kind(c)].pop() {
                        self.pair(a, i);
                    }
                }
                _ => {}
            }
            i += 1;
        }
    }

    fn open_math(&mut self, close: Close) {
        self.frames.push(Frame::new(Kind::Math(close), true));
    }

    fn open_brace(&mut self, at: usize, raw: bool) {
        let math = self.frames.last().is_some_and(|f| f.math);
        self.frames.push(Frame::new(Kind::Brace { at, raw }, math));
    }

    fn close_brace(&mut self, at: usize) {
        // A formula left open in the group ends with it (one is never right inside another).
        let below = self.frames.len().checked_sub(2).and_then(|n| self.frames.get(n)).map(|f| f.kind);
        if self.in_formula() && matches!(below, Some(Kind::Brace { .. })) {
            self.finish(false);
        }
        if let Kind::Brace { at: open, raw } = self.top() {
            self.pair(open, at);
            self.finish(!raw);
        } else {
            self.out.push(Bracket { at, mate: None });
        }
    }

    /// Which of a frame's stacks the bracket at `at` is of.
    fn slot(&self, at: usize, math: bool) -> usize {
        usize::from(!math && self.is_square(at))
    }

    fn is_square(&self, at: usize) -> bool {
        matches!(self.byte(at), Some(b'[' | b']'))
    }

    fn open(&mut self, at: usize) {
        let slot = self.slot(at, self.frames.last().is_some_and(|f| f.math));
        if let Some(f) = self.frames.last_mut() {
            f.open[slot].push(Open { at: Some(at), left: false });
        }
    }

    fn close(&mut self, at: usize) {
        let slot = self.slot(at, self.frames.last().is_some_and(|f| f.math));
        let Some(f) = self.frames.last_mut() else { return };
        // A `\left` waits for its `\right`.
        match f.open[slot].pop_if(|o| !o.left).and_then(|o| o.at) {
            Some(open) => self.pair(open, at),
            None => f.stray.push(at),
        }
    }

    fn left(&mut self, at: Option<usize>) {
        if let Some(f) = self.frames.last_mut() {
            f.open[0].push(Open { at, left: true });
            f.lefts += 1;
        }
    }

    fn right(&mut self, at: Option<usize>) {
        let Some(f) = self.frames.last_mut() else { return };
        if f.lefts == 0 {
            f.stray.extend(at);
            return;
        }
        while let Some(o) = f.open[0].pop() {
            if o.left {
                f.lefts -= 1;
                if let (Some(open), Some(at)) = (o.at, at) {
                    self.pair(open, at);
                }
                return;
            }
            f.stray.extend(o.at);
        }
    }

    /// Ends the innermost group or formula. What is left open in it lacks its match, when it
    /// ended as it should (`whole`).
    fn finish(&mut self, whole: bool) {
        let Some(f) = self.frames.pop() else { return };
        if !whole {
            return;
        }
        let mut rest = f.stray;
        rest.extend(f.open.into_iter().flatten().filter_map(|o| o.at));
        rest.sort_unstable();
        // `$(a$ and $b)$`: round brackets may close outside their formula.
        if matches!(f.kind, Kind::Math(_)) && !rest.iter().any(|at| self.is_square(*at)) {
            for at in rest {
                if self.byte(at) == Some(b'(') { self.open(at) } else { self.close(at) }
            }
            return;
        }
        for (k, &at) in rest.iter().enumerate() {
            let near = |other: Option<&usize>| other.is_some_and(|o| o.abs_diff(at) <= INTERVAL && (self.is_square(*o) || self.is_square(at)));
            let interval = near(k.checked_sub(1).and_then(|p| rest.get(p))) || near(rest.get(k + 1));
            if !interval && !self.meant_alone(at, f.math) {
                self.out.push(Bracket { at, mate: None });
            }
        }
    }

    /// Whether the bracket at `at` is likely meant to have no match: shown for itself (`{(}`,
    /// `$[$`, `\bigl{[}`), after an item's label (`a)`), a smiley's, or looked for by a macro
    /// (`\@ifnextchar[`).
    fn meant_alone(&self, at: usize, math: bool) -> bool {
        let before = &self.text[..at];
        let letters = |c: char| c.is_ascii_alphabetic() || c == '@';
        let word = before.trim_end_matches(letters);
        let command = word.strip_suffix('\\').filter(|_| word.len() < before.len());
        if before.trim_end_matches(' ').ends_with("ifnextchar") {
            return true;
        }
        if command.unwrap_or(before).ends_with(['{', '$', '`', '\'', '"']) && matches!(self.byte(at + 1), Some(b'}' | b'$' | b'\'' | b'"')) {
            return true;
        }
        if math || self.byte(at) != Some(b')') {
            return false;
        }
        let label = before.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
        let starts = label.is_empty() || label.ends_with(|c: char| c.is_whitespace() || matches!(c, '{' | '[' | '$' | '~'));
        before.ends_with([':', ';', '-']) || (starts && (1..=4).contains(&(before.len() - label.len())))
    }
}

/// Which of [`Loose`]'s stacks a bracket is of.
fn loose_kind(c: u8) -> usize {
    match c {
        b'(' | b')' => 0,
        b'[' | b']' => 1,
        _ => 2,
    }
}
