//! Word count (#141): the words a reader reads in a document, and its headings, floats and
//! formulas.
//!
//! The words are those of the [`prose`]: text, and the arguments of the commands whose arguments
//! are text. Commands, the arguments that are names and keys (`\label{…}`, `\cite{…}`), option
//! lists, environment names, comments, formulas and verbatim text are not words. A word is a run
//! of characters between spaces with at least one letter or digit in it, so a dash or a lone
//! punctuation mark is not one.
//!
//! Characters are counted in the same text: those of the words and of the punctuation between
//! them, without spaces, and with one space between each two the source spaces apart
//! (`characters_with_spaces`), as the text reads typeset whatever its line breaks and indentation
//! in the source. Closing punctuation after a command (`see \cite{a}.`) takes no space.
//!
//! Words are counted apart where they are read: in the text, in headings (and the document's
//! title), and in captions and notes (footnotes and margin notes). A heading's or caption's short
//! form, its optional argument for the table of contents or the list of figures, repeats it and is
//! not counted.
//!
//! [`document`] counts a document from its main file, the files it `\input`s and `\include`s in
//! its body counted where they are read, as [`crate::document`] follows them.

use std::ops::Range;
use std::sync::Arc;

use crate::prose;
use crate::tree::{self, Kind, Node};

/// What a document, a file or a passage holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Counts {
    /// Words in the text.
    pub text_words: usize,
    /// Words in headings and the title.
    pub heading_words: usize,
    /// Words in captions, footnotes and margin notes.
    pub caption_words: usize,
    /// Sectioning commands, from `\part` to `\subparagraph`, starred ones too.
    pub headings: usize,
    /// Figures and tables.
    pub floats: usize,
    /// Formulas in the text: `$…$`, `\(…\)`.
    pub inline_formulas: usize,
    /// Displayed formulas: `\[…\]`, `$$…$$` and the math environments.
    pub displayed_formulas: usize,
    /// Characters of the words and the punctuation, without spaces.
    pub characters: usize,
    /// The same, with a space between each two runs of them.
    pub characters_with_spaces: usize,
}

impl Counts {
    /// All the words.
    pub fn words(&self) -> usize {
        self.text_words + self.heading_words + self.caption_words
    }

    fn add(&mut self, o: &Counts) {
        self.text_words += o.text_words;
        self.heading_words += o.heading_words;
        self.caption_words += o.caption_words;
        self.headings += o.headings;
        self.floats += o.floats;
        self.inline_formulas += o.inline_formulas;
        self.displayed_formulas += o.displayed_formulas;
        self.characters += o.characters;
        self.characters_with_spaces += o.characters_with_spaces;
    }
}

/// A whole document's count.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct Document {
    pub counts: Counts,
    /// The files counted, the main file first, each once.
    pub files: Vec<String>,
    /// Includes that were not counted, as written: no project file has the name, the file is
    /// being read already (a loop), or it is included too deeply.
    pub not_counted: Vec<String>,
}

/// How deep includes are followed, as in the outline.
const DEEPEST: usize = 16;

fn heading(name: &str) -> bool {
    matches!(name, "part" | "chapter" | "section" | "subsection" | "subsubsection" | "paragraph" | "subparagraph")
}

/// Commands whose text is a caption or a note.
fn note(name: &str) -> bool {
    matches!(name, "caption" | "footnote" | "thanks" | "endnote" | "pagenote" | "marginpar" | "marginnote" | "sidenote")
}

fn float(name: &str) -> bool {
    matches!(
        name,
        "figure"
            | "figure*"
            | "table"
            | "table*"
            | "wrapfigure"
            | "wraptable"
            | "sidewaysfigure"
            | "sidewaystable"
            | "sidewaysfigure*"
            | "sidewaystable*"
    )
}

/// Commands whose arguments are definitions, not the document's text.
fn definition(name: &str) -> bool {
    matches!(name, "newcommand" | "renewcommand" | "providecommand")
}

/// What one file holds, in byte ranges and positions.
#[derive(Default)]
struct Found {
    headings: Vec<usize>,
    floats: Vec<usize>,
    inline: Vec<usize>,
    displayed: Vec<usize>,
    /// The text of headings and the title.
    heading_text: Vec<Range<usize>>,
    /// The text of captions and notes.
    note_text: Vec<Range<usize>>,
    /// Short forms: the optional arguments of headings, captions and notes.
    short: Vec<Range<usize>>,
    /// The names `\input` and `\include` in the body read, as written, in order.
    includes: Vec<String>,
}

impl Found {
    fn of(text: &str) -> Found {
        let nodes = tree::parse(text);
        // In a file with a document environment, the preamble has no headings, floats, formulas
        // or includes of the document's: its formulas are in definitions.
        let body = nodes.iter().find(|n| matches!(&n.kind, Kind::Environment { name, .. } if name == "document")).map_or(0, |n| n.range.start);
        let mut found = Found::default();
        found.visit(text, &nodes, body);
        found
    }

    fn visit(&mut self, text: &str, nodes: &[Node], body: usize) {
        for n in nodes {
            let in_body = n.range.start >= body;
            match &n.kind {
                Kind::Command { name, args, .. } => {
                    if definition(name) {
                        continue;
                    }
                    let text_of = |a: &tree::Arg| a.inner.clone();
                    if heading(name) || name == "title" || note(name) {
                        for a in args {
                            if a.optional {
                                self.short.push(a.range.clone());
                            } else if note(name) {
                                self.note_text.push(text_of(a));
                            } else {
                                self.heading_text.push(text_of(a));
                            }
                        }
                    }
                    if in_body && heading(name) && args.iter().any(|a| !a.optional) {
                        self.headings.push(n.range.start);
                    }
                    if in_body
                        && matches!(name.as_str(), "input" | "include")
                        && let Some(a) = args.iter().find(|a| !a.optional)
                        && let Some(file) = text.get(a.inner.clone())
                    {
                        self.includes.push(file.trim().to_owned());
                    }
                    for a in args {
                        self.visit(text, &a.body, body);
                    }
                }
                Kind::Group { body: inner, .. } => self.visit(text, inner, body),
                Kind::Environment { name, args, body: inner, .. } => {
                    if prose::code_environment(name) {
                        continue;
                    }
                    if in_body && float(name) {
                        self.floats.push(n.range.start);
                    }
                    for a in args {
                        self.visit(text, &a.body, body);
                    }
                    self.visit(text, inner, body);
                }
                Kind::Math { display, .. } if in_body => {
                    if *display {
                        self.displayed.push(n.range.start);
                    } else {
                        self.inline.push(n.range.start);
                    }
                }
                _ => {}
            }
        }
    }

    /// The counts of what starts in `within`.
    fn counts(&self, text: &str, within: &Range<usize>) -> Counts {
        let inside = |at: &usize| within.contains(at);
        let in_any = |ranges: &[Range<usize>], at: usize| ranges.iter().any(|r| r.contains(&at));
        let mut c = Counts {
            headings: self.headings.iter().filter(|a| inside(a)).count(),
            floats: self.floats.iter().filter(|a| inside(a)).count(),
            inline_formulas: self.inline.iter().filter(|a| inside(a)).count(),
            displayed_formulas: self.displayed.iter().filter(|a| inside(a)).count(),
            ..Counts::default()
        };
        let mut tokens = Vec::new();
        for r in prose::ranges(text, prose::Options::default()) {
            runs(text, r, &mut tokens);
        }
        let mut spaces = 0;
        let mut last: Option<usize> = None;
        for run in tokens.into_iter().filter(|r| inside(&r.start)) {
            if in_any(&self.short, run.start) {
                continue;
            }
            let between = last.and_then(|end| text.get(end..run.start)).unwrap_or_default();
            if between.contains(char::is_whitespace) && !text.get(run.start..).is_some_and(|t| t.starts_with(closing)) {
                spaces += 1;
            }
            last = Some(run.end);
            c.characters += run.chars;
            if !run.word {
                continue;
            }
            // A footnote in a heading is a note; a heading's other words are the heading's.
            if in_any(&self.note_text, run.start) {
                c.caption_words += 1;
            } else if in_any(&self.heading_text, run.start) {
                c.heading_words += 1;
            } else {
                c.text_words += 1;
            }
        }
        c.characters_with_spaces = c.characters + spaces;
        c
    }
}

/// Punctuation that follows what it closes without a space.
fn closing(c: char) -> bool {
    matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '\u{2019}' | '\u{201D}')
}

/// A run of characters between spaces in the prose.
struct Run {
    /// Its first byte, and the byte after it.
    start: usize,
    end: usize,
    /// How many characters it has.
    chars: usize,
    /// Whether it is a word: it has a letter or a digit.
    word: bool,
}

/// The runs of `text[r]`.
fn runs(text: &str, r: Range<usize>, out: &mut Vec<Run>) {
    let Some(s) = text.get(r.clone()) else { return };
    let mut run: Option<Run> = None;
    for (i, c) in s.char_indices().chain(std::iter::once((s.len(), ' '))) {
        if c.is_whitespace() {
            out.extend(run.take().map(|run| Run { end: r.start + i, ..run }));
        } else {
            let run = run.get_or_insert(Run { start: r.start + i, end: r.start + i, chars: 0, word: false });
            run.chars += 1;
            run.word |= c.is_alphanumeric();
        }
    }
}

/// The counts of one file's text, or of the passage `within` of it (byte offsets): what starts
/// in the passage. Includes are not followed.
pub fn count(text: &str, within: Option<Range<usize>>) -> Counts {
    Found::of(text).counts(text, &within.unwrap_or(0..text.len()))
}

/// The count of the document whose main file is `main`: `read` gives a project file's text,
/// `exists` whether it is one.
pub fn document(main: &str, read: &dyn Fn(&str) -> Option<Arc<str>>, exists: &dyn Fn(&str) -> bool) -> Document {
    let mut walk = Walk { main, read, exists, open: Vec::new(), out: Document::default() };
    walk.file(main);
    walk.out
}

struct Walk<'a> {
    main: &'a str,
    read: &'a dyn Fn(&str) -> Option<Arc<str>>,
    exists: &'a dyn Fn(&str) -> bool,
    /// The files being read, from the main file down.
    open: Vec<String>,
    out: Document,
}

impl Walk<'_> {
    fn file(&mut self, path: &str) {
        let Some(text) = (self.read)(path) else { return };
        let found = Found::of(&text);
        self.out.counts.add(&found.counts(&text, &(0..text.len())));
        if !self.out.files.iter().any(|f| f == path) {
            self.out.files.push(path.to_owned());
        }
        self.open.push(path.to_owned());
        for name in &found.includes {
            match crate::numbers::resolve(self.main, name, self.exists) {
                Some(file) if !self.open.contains(&file) && self.open.len() < DEEPEST => self.file(&file),
                _ => self.out.not_counted.push(name.clone()),
            }
        }
        self.open.pop();
    }
}
