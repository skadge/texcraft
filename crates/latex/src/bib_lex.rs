//! Highlighting tokens for a `.bib` file (#100), in the shape [`crate::lex`] gives for LaTeX so the
//! Source view colours both the same way.
//!
//! The structure comes from retex-bib's lossless reader ([`crate::bib::syntax`]): an entry's `@` and
//! type are a [`Kind::Command`], its key an [`Kind::Environment`], a field's name (and a `@string`'s)
//! a [`Kind::Special`], the delimiters and the `=`, `,` and `#` between them a [`Kind::Group`], a
//! macro used in a value a [`Kind::Command`]. The text of a braced or quoted value is LaTeX, coloured
//! by [`crate::lex`]. Text between entries, which BibTeX skips, and `@comment`s are comments.
//!
//! The text is read in pieces, each from an `@` that starts a line to the next one, so that an
//! unclosed brace, which makes BibTeX's reader take the rest of the file into one value, colours
//! no further than the next entry, and so that [`BibLexer`] reads again only the pieces an edit
//! changed (reading is some twenty times slower than [`crate::lex`], too slow for every keystroke
//! in a file of thousands of entries). An entry the reader stopped in (a half-typed one) keeps what
//! was read; the rest of it is coloured by a forgiving scan of the same shapes.

use std::collections::HashMap;
use std::ops::Range;

use retex_bib::syntax::{self, Entry, Item, Piece, PieceKind, Value};

use crate::{Kind, Token, lex};

/// Tokens covering all of the `.bib` text `text`, in order and without gaps or overlaps. Adjacent
/// runs of the same kind are merged.
pub fn lex_bib(text: &str) -> Vec<Token> {
    BibLexer::default().lex(text)
}

/// [`lex_bib`] that keeps the tokens of each piece of the text it read last, to read again only the
/// pieces that changed.
#[derive(Debug, Clone, Default)]
pub struct BibLexer {
    /// The tokens of each piece, from its start.
    pieces: HashMap<Box<str>, Vec<Token>>,
}

impl BibLexer {
    /// [`lex_bib`] of `text`.
    pub fn lex(&mut self, text: &str) -> Vec<Token> {
        let mut kept: HashMap<Box<str>, Vec<Token>> = HashMap::new();
        let mut out = Out { text, tokens: Vec::new(), at: 0 };
        for range in pieces(text) {
            let Some(piece) = text.get(range.clone()) else { continue };
            let tokens = match kept.get(piece) {
                Some(tokens) => tokens,
                None => {
                    let tokens = self.pieces.remove(piece).unwrap_or_else(|| lex_piece(piece));
                    kept.entry(piece.into()).or_insert(tokens)
                }
            };
            for t in tokens {
                out.push(t.kind, range.start + t.range.start..range.start + t.range.end);
            }
        }
        out.push(Kind::Text, out.at..text.len());
        self.pieces = kept;
        out.tokens
    }
}

/// The pieces of `text`: from each `@` that only spaces or tabs come before on its line (and from
/// the start) to the next.
fn pieces(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut starts = vec![0];
    let mut line = 0;
    for l in text.split_inclusive('\n') {
        let blank = l.len() - l.trim_start_matches([' ', '\t']).len();
        if line > 0 && l[blank..].starts_with('@') {
            starts.push(line + blank);
        }
        line += l.len();
    }
    starts.push(text.len());
    let mut at = 0;
    starts.into_iter().skip(1).filter_map(move |end| {
        let range = at..end;
        at = end;
        (!range.is_empty()).then_some(range)
    })
}

/// The tokens of one piece.
fn lex_piece(text: &str) -> Vec<Token> {
    let file = syntax::parse(text);
    let mut out = Out { text, tokens: Vec::new(), at: 0 };
    for item in &file.items {
        let span = item.span().range();
        match item {
            Item::Entry(e) => entry(&mut out, e),
            Item::String(s) => {
                let mut scan = Scan { opened: false, keyed: true, after_eq: false };
                if let Some(name) = &s.name {
                    out.gap(name.span.start, &mut scan);
                    out.push(Kind::Special, name.span.range());
                }
                if let Some(v) = &s.value {
                    value(&mut out, v, &mut scan);
                }
                out.gap(span.end, &mut scan);
            }
            Item::Preamble(p) => {
                let mut scan = Scan { opened: false, keyed: true, after_eq: false };
                if let Some(v) = &p.value {
                    value(&mut out, v, &mut scan);
                }
                out.gap(span.end, &mut scan);
            }
            Item::Comment(_) | Item::Text(_) => out.push(Kind::Comment, span),
        }
    }
    let end = text.len();
    out.push(Kind::Text, out.at..end);
    out.tokens
}

fn entry(out: &mut Out<'_>, e: &Entry) {
    let mut scan = Scan { opened: false, keyed: false, after_eq: false };
    out.gap(e.ty.span.start, &mut scan);
    out.push(Kind::Command, e.ty.span.range());
    if let Some(key) = &e.key {
        out.gap(key.span.start, &mut scan);
        out.push(Kind::Environment, key.span.range());
        scan.keyed = true;
    }
    for f in &e.fields {
        out.gap(f.name.span.start, &mut scan);
        out.push(Kind::Special, f.name.span.range());
        value(out, &f.value, &mut scan);
        scan.keyed = true;
        scan.after_eq = false;
    }
    // The rest: the closing delimiter, or what the reader could not read.
    out.gap(e.span.end, &mut scan);
}

fn value(out: &mut Out<'_>, v: &Value, scan: &mut Scan) {
    for piece in &v.pieces {
        out.gap(piece.span.start, scan);
        self::piece(out, piece);
    }
    scan.after_eq = false;
}

fn piece(out: &mut Out<'_>, p: &Piece) {
    let (span, content) = (p.span.range(), p.content.range());
    match p.kind {
        PieceKind::Braced | PieceKind::Quoted => {
            out.push(Kind::Group, span.start..content.start);
            out.latex(content.clone());
            out.push(Kind::Group, content.end..span.end);
        }
        PieceKind::Number => out.push(Kind::Text, span),
        PieceKind::Macro => out.push(Kind::Command, span),
    }
}

/// The tokens made so far and where they end.
struct Out<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    at: usize,
}

impl Out<'_> {
    /// Adds a run from `at` (which must not go back) to `range.end`, merging it with the last one of
    /// the same kind. A range that goes back over tokens already made, or out of the text, is
    /// skipped.
    fn push(&mut self, kind: Kind, range: Range<usize>) {
        let end = range.end.min(self.text.len());
        if range.start != self.at || end <= self.at || !self.text.is_char_boundary(end) {
            return;
        }
        if let Some(last) = self.tokens.last_mut()
            && last.kind == kind
            && last.range.end == range.start
        {
            last.range.end = end;
        } else {
            self.tokens.push(Token { kind, range: range.start..end });
        }
        self.at = end;
    }

    /// `range` as LaTeX.
    fn latex(&mut self, range: Range<usize>) {
        let Some(inner) = self.text.get(range.clone()) else { return };
        for t in lex(inner) {
            self.push(t.kind, range.start + t.range.start..range.start + t.range.end);
        }
    }

    /// The text from `at` to `end` that the reader gave no span to, scanned forgivingly.
    fn gap(&mut self, end: usize, scan: &mut Scan) {
        let end = end.min(self.text.len());
        while self.at < end {
            let start = self.at;
            let Some(rest) = self.text.get(start..end) else { return };
            let Some(c) = rest.chars().next() else { return };
            let next = start + c.len_utf8();
            match c {
                c if c.is_whitespace() => {
                    let n = rest.find(|c: char| !c.is_whitespace()).unwrap_or(rest.len());
                    self.push(Kind::Text, start..start + n);
                }
                '@' if !scan.opened => self.push(Kind::Command, start..next),
                '{' | '(' if !scan.opened => {
                    scan.opened = true;
                    self.push(Kind::Group, start..next);
                }
                '{' | '"' => {
                    let (close, closed) = closing(rest, c);
                    let close = start + close;
                    self.push(Kind::Group, start..next);
                    self.latex(next..close);
                    if closed {
                        self.push(Kind::Group, close..close + 1);
                    }
                    scan.after_eq = false;
                }
                '=' | '#' => {
                    scan.after_eq = true;
                    self.push(Kind::Group, start..next);
                }
                ',' => {
                    scan.after_eq = false;
                    self.push(Kind::Group, start..next);
                }
                '}' | ')' => self.push(Kind::Group, start..next),
                _ => {
                    let n = rest.find(|c: char| c.is_whitespace() || "@{}()\",=#".contains(c)).unwrap_or(rest.len());
                    let word = &rest[..n];
                    let follows = rest[n..].trim_start().chars().next();
                    let kind = if !scan.opened {
                        Kind::Command
                    } else if scan.after_eq {
                        scan.after_eq = false;
                        if word.bytes().all(|b| b.is_ascii_digit()) { Kind::Text } else { Kind::Command }
                    } else if follows == Some('=') {
                        scan.keyed = true;
                        Kind::Special
                    } else if !scan.keyed && matches!(follows, Some(',') | None) {
                        scan.keyed = true;
                        Kind::Environment
                    } else {
                        Kind::Text
                    };
                    self.push(kind, start..start + n.max(c.len_utf8()));
                }
            }
            if self.at == start {
                // Nothing was made (a span out of step with the text): move on as plain text.
                self.push(Kind::Text, start..next);
            }
        }
    }
}

/// What the forgiving scan of an entry has seen.
struct Scan {
    /// Its opening delimiter.
    opened: bool,
    /// Its key.
    keyed: bool,
    /// An `=` or `#`, so a word is a value.
    after_eq: bool,
}

/// Where the value `rest` opens with `open` (`{` or `"`) ends, in `rest`, and whether a delimiter
/// closes it there: braces nest, and a quote closes only outside them. An unbalanced `}` ends a
/// quoted value too (it closes the entry).
fn closing(rest: &str, open: char) -> (usize, bool) {
    let mut depth = 0usize;
    for (i, c) in rest.char_indices().skip(1) {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => return (i, true),
            '}' => depth -= 1,
            '"' if depth == 0 && open == '"' => return (i, true),
            _ => {}
        }
    }
    (rest.len(), false)
}
