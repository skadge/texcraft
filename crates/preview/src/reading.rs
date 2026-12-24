//! The text of a page as it reads, for finding in it (issue #231): the glyphs drawn put back into
//! words. Ligatures are their letters, an accent drawn over its letter makes one character with
//! it, gaps and line breaks are one space, and a word hyphenated at the end of a line reads both
//! whole and with its hyphen. Each character knows the glyphs it came from, so what is found can
//! be shown where it is on the page.

use std::borrow::Cow;
use std::ops::Range;

use unicode_normalization::UnicodeNormalization as _;
use unicode_normalization::char::{compose, is_combining_mark};

use crate::text::Glyph;

/// A page's text and where it is on the page.
#[derive(Debug, Clone, Default)]
pub struct PageText {
    /// The page on one line, with the hyphens at the ends of its lines.
    text: String,
    /// Where in `text` are the hyphens that may only be there because the line ended (bytes, in
    /// order): `exam-ple` may be `example`, or a word such as `well-known`.
    hyphens: Vec<u32>,
    /// The glyphs of each character of `text`, but the spaces put between words.
    chars: Vec<Char>,
    boxes: Vec<GlyphBox>,
}

#[derive(Debug, Clone, Copy)]
struct Char {
    /// Its byte in the text.
    at: u32,
    /// The first and last glyphs it is drawn with.
    first: u32,
    last: u32,
}

#[derive(Debug, Clone, Copy)]
struct GlyphBox {
    /// Left, top, right, bottom, in points from the page's top left corner.
    rect: [f32; 4],
    /// Goes on from the glyph before it, on the same line: one box holds both.
    joins: bool,
}

/// Something found on a page.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// What was found, as it reads: without the hyphen a line's end put in a word.
    pub text: String,
    /// Where it is in [`PageText::text`].
    pub range: Range<usize>,
    /// Where it is on the page, a box for each line it is on: left, top, right, bottom, in points
    /// from the page's top left corner as displayed.
    pub rects: Vec<[f32; 4]>,
}

/// How a glyph follows the one before it.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    /// Right after it.
    Next,
    /// After a gap, on the same line.
    Gap,
    /// On another line.
    Line,
}

impl PageText {
    pub(crate) fn new(glyphs: &[Glyph]) -> Self {
        let mut page = PageText::default();
        let mut last: Option<&Glyph> = None;
        let mut i = 0;
        while let Some(g) = glyphs.get(i) {
            let accent = accent(&g.text);
            // An accent under or after its letter: it joins the letter already read.
            if let (Some(mark), Some(letter)) = (accent, last)
                && over(g, letter)
                && page.add_mark(mark, i)
            {
                page.boxes.push(GlyphBox { rect: g.rect, joins: true });
                i += 1;
                continue;
            }
            // An accent drawn before its letter, as TeX does: read with it.
            let accented = accent.and_then(|mark| {
                let letter = glyphs.get(i + 1).filter(|letter| over(g, letter))?;
                Some((letter, with_mark(single(&letter.text)?, mark)?))
            });
            let letter = accented.map_or(g, |(letter, _)| letter);
            let step = last.map_or(Step::Next, |p| step(p, letter));
            match step {
                Step::Next => {}
                Step::Gap => page.space(),
                Step::Line => page.line_end(accented.map(|(_, c)| c).or_else(|| letter.text.chars().next())),
            }
            page.boxes.push(GlyphBox { rect: g.rect, joins: step != Step::Line && straight(letter) });
            match accented {
                Some((letter, c)) => {
                    page.boxes.push(GlyphBox { rect: letter.rect, joins: true });
                    page.push(c, i, i + 1);
                    i += 1;
                }
                None => g.text.chars().for_each(|c| page.read(c, i)),
            }
            last = Some(letter);
            i += 1;
        }
        page.text.truncate(page.text.trim_end().len());
        page.text.shrink_to_fit();
        page.hyphens.shrink_to_fit();
        page.chars.shrink_to_fit();
        page.boxes.shrink_to_fit();
        page
    }

    /// The page's text on one line, with the hyphens at the ends of its lines.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// About how much memory it takes, in bytes.
    pub fn size(&self) -> usize {
        self.text.capacity() + 4 * self.hyphens.capacity() + size_of::<Char>() * self.chars.capacity() + size_of::<GlyphBox>() * self.boxes.capacity()
    }

    /// What `ranges` finds in the page (byte ranges of the text it is given, in order and apart):
    /// in the text with the words hyphenated at the end of a line made whole, and in the text with
    /// their hyphens for what holds one of those (`well-known`). What goes over one of each is not
    /// found.
    pub fn find(&self, mut ranges: impl FnMut(&str) -> Vec<Range<usize>>) -> Vec<Found> {
        let whole = self.whole();
        let mut found: Vec<Found> = ranges(&whole)
            .into_iter()
            .filter(|r| !r.is_empty())
            .filter_map(|r| {
                let text = whole.get(r.clone())?.to_owned();
                Some(self.found(text, self.kept(r.start)..self.kept(r.end - 1) + 1))
            })
            .collect();
        if self.hyphens.is_empty() {
            return found;
        }
        let mut hyphenated = Vec::new();
        for r in ranges(&self.text) {
            let next = self.hyphens.partition_point(|h| (*h as usize) < r.start);
            let holds_one = self.hyphens.get(next).is_some_and(|h| (*h as usize) < r.end);
            // The first of those that end after its start.
            let near = found.get(found.partition_point(|f| f.range.end <= r.start));
            if holds_one
                && near.is_none_or(|f| f.range.start >= r.end)
                && let Some(text) = self.text.get(r.clone())
            {
                hyphenated.push(self.found(text.to_owned(), r));
            }
        }
        if !hyphenated.is_empty() {
            found.append(&mut hyphenated);
            found.sort_by_key(|f| f.range.start);
        }
        found
    }

    /// The text with the words hyphenated at the end of a line made whole.
    fn whole(&self) -> Cow<'_, str> {
        if self.hyphens.is_empty() {
            return Cow::Borrowed(&self.text);
        }
        let mut whole = String::with_capacity(self.text.len());
        let mut from = 0;
        for h in self.hyphens.iter().map(|h| *h as usize) {
            whole.push_str(self.text.get(from..h).unwrap_or_default());
            from = h + 1;
        }
        whole.push_str(self.text.get(from..).unwrap_or_default());
        Cow::Owned(whole)
    }

    /// Where byte `at` of [`PageText::whole`] is in the text.
    fn kept(&self, at: usize) -> usize {
        // The hyphens left out before it: hyphen `i` was at its place less the `i` before it.
        let (mut low, mut high) = (0, self.hyphens.len());
        while low < high {
            let mid = (low + high) / 2;
            if self.hyphens[mid] as usize - mid <= at { low = mid + 1 } else { high = mid }
        }
        at + low
    }

    fn found(&self, text: String, range: Range<usize>) -> Found {
        let of = |byte: usize| self.chars.partition_point(|c| (c.at as usize) < byte);
        let chars = self.chars.get(of(range.start)..of(range.end)).unwrap_or_default();
        let first = chars.iter().map(|c| c.first).min().unwrap_or(0) as usize;
        let end = chars.iter().map(|c| c.last + 1).max().unwrap_or(0) as usize;
        let mut rects: Vec<[f32; 4]> = Vec::new();
        for b in self.boxes.get(first..end).unwrap_or_default() {
            match rects.last_mut().filter(|_| b.joins) {
                Some([l, t, r, bottom]) => {
                    *l = l.min(b.rect[0]);
                    *t = t.min(b.rect[1]);
                    *r = r.max(b.rect[2]);
                    *bottom = bottom.max(b.rect[3]);
                }
                None => rects.push(b.rect),
            }
        }
        Found { text, range, rects }
    }

    fn space(&mut self) {
        if !self.text.is_empty() && !self.text.ends_with(' ') {
            self.text.push(' ');
        }
    }

    /// The line ends, `next` the first character of the next one: a space, but in a word broken at
    /// a hyphen, which a word goes on after.
    fn line_end(&mut self, next: Option<char>) {
        let mut before = self.text.chars().rev();
        let (hyphen, letter) = (before.next(), before.next());
        if hyphen != Some('-') || !letter.is_some_and(char::is_alphanumeric) || !next.is_some_and(char::is_alphanumeric) {
            self.space();
        } else if letter.is_some_and(char::is_alphabetic) && next.is_some_and(|c| c.is_alphabetic() && !c.is_uppercase()) {
            self.hyphens.push(self.text.len() as u32 - 1);
        }
    }

    /// Character `c` of glyph `i`, as it reads.
    fn read(&mut self, c: char, i: usize) {
        if let Some(letters) = ligature(c) {
            letters.chars().for_each(|c| self.push(c, i, i));
        } else if c.is_whitespace() || c.is_control() {
            self.space();
        } else if is_combining_mark(c) && self.add_mark(c, i) || invisible(c) {
            // Read with its letter, or nothing to read.
        } else {
            self.push(plain_hyphen(c), i, i);
        }
    }

    fn push(&mut self, c: char, first: usize, last: usize) {
        self.chars.push(Char { at: self.text.len() as u32, first: first as u32, last: last as u32 });
        self.text.push(c);
    }

    /// Puts the accent `mark`, glyph `i`, on the last character; false when there is no such
    /// character.
    fn add_mark(&mut self, mark: char, i: usize) -> bool {
        let Some(c) = self.text.chars().next_back().and_then(|c| with_mark(c, mark)) else { return false };
        self.text.pop();
        self.text.push(c);
        if let Some(entry) = self.chars.last_mut() {
            entry.last = i as u32;
        }
        true
    }
}

/// `text`, typed to be found literally, as [`PageText`] reads: accents on their letters, ligatures
/// as their letters, any space as one space.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.nfc().filter(|c| !invisible(*c)) {
        match ligature(c) {
            Some(letters) => out.push_str(letters),
            None if c.is_whitespace() => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            }
            None => out.push(plain_hyphen(c)),
        }
    }
    out
}

fn ligature(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{fb00}' => "ff",
        '\u{fb01}' => "fi",
        '\u{fb02}' => "fl",
        '\u{fb03}' => "ffi",
        '\u{fb04}' => "ffl",
        '\u{fb05}' | '\u{fb06}' => "st",
        _ => return None,
    })
}

/// The hyphens fonts name otherwise (soft, unbreakable) as the one that is typed.
fn plain_hyphen(c: char) -> char {
    if matches!(c, '\u{ad}' | '\u{2010}' | '\u{2011}') { '-' } else { c }
}

/// Joiners and marks of the text's direction, which are not drawn.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}')
}

fn single(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// The combining form of an accent drawn as a glyph of its own.
fn accent(text: &str) -> Option<char> {
    Some(match single(text)? {
        '`' | '\u{2cb}' => '\u{300}',
        '\u{b4}' | '\u{2ca}' => '\u{301}',
        '^' | '\u{2c6}' => '\u{302}',
        '~' | '\u{2dc}' => '\u{303}',
        '\u{af}' | '\u{2c9}' => '\u{304}',
        '\u{2d8}' => '\u{306}',
        '\u{2d9}' => '\u{307}',
        '\u{a8}' => '\u{308}',
        '\u{b0}' | '\u{2da}' => '\u{30a}',
        '\u{2dd}' => '\u{30b}',
        '\u{2c7}' => '\u{30c}',
        '\u{b8}' => '\u{327}',
        '\u{2db}' => '\u{328}',
        c if is_combining_mark(c) => c,
        _ => return None,
    })
}

/// `letter` with the accent `mark`, as one character when there is one. TeX draws accents over
/// letters without their dot.
fn with_mark(letter: char, mark: char) -> Option<char> {
    let letter = match letter {
        'ı' => 'i',
        'ȷ' => 'j',
        c => c,
    };
    compose(letter, mark)
}

fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn length(a: [f32; 2]) -> f32 {
    dot(a, a).sqrt()
}

/// Whether two glyphs are on lines turned the same way.
fn same_way(a: &Glyph, b: &Glyph) -> bool {
    dot(a.advance, b.advance) > 0.9 * length(a.advance) * length(b.advance)
}

/// Whether a glyph's line goes along or across the page, so that a box around several of its
/// glyphs holds little else.
fn straight(g: &Glyph) -> bool {
    let [x, y] = g.advance.map(f32::abs);
    x.min(y) <= 0.02 * x.max(y)
}

/// Where the middle of `g` is from the origin of `of`: along its advance, and up in ems.
fn middle(g: &Glyph, of: &Glyph) -> (f32, f32) {
    let v: [f32; 2] = std::array::from_fn(|k| g.origin[k] + g.advance[k] / 2.0 + g.up[k] * 0.3 - of.origin[k]);
    let along = |by: [f32; 2]| dot(v, by) / dot(by, by).max(f32::EPSILON);
    (along(of.advance), along(of.up))
}

/// Whether the accent `mark` is drawn over (or under) `letter`, not beside it.
fn over(mark: &Glyph, letter: &Glyph) -> bool {
    let (along, up) = middle(mark, letter);
    same_way(mark, letter) && (0.0..=1.0).contains(&along) && (-0.3..=1.2).contains(&up)
}

/// How `g` follows `p`: a gap is wider than a sixth of an em, as for the text copied.
fn step(p: &Glyph, g: &Glyph) -> Step {
    let (_, up) = middle(g, p);
    if !same_way(p, g) || !(-0.2..=0.8).contains(&up) {
        return Step::Line;
    }
    let size = length(p.up).max(length(g.up));
    let end: [f32; 2] = std::array::from_fn(|k| g.origin[k] - p.origin[k] - p.advance[k]);
    let gap = dot(end, p.advance) / length(p.advance).max(f32::EPSILON);
    if gap < -2.0 * size {
        // Back to the left at the same height: another column, a margin.
        Step::Line
    } else if gap > size / 6.0 {
        Step::Gap
    } else {
        Step::Next
    }
}
