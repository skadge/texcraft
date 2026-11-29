//! A presentation's slides as the formatted view arranges them (docs/ROADMAP.md, F6): beamer's
//! top-level frames among the other blocks of the document's body, a new frame after one, and a
//! frame moved before or after another block (a frame, a section's heading).
//!
//! The body is read as a sequence of [`Unit`]s, one per top-level block of the [view](crate::view).
//! A unit's [`core`](Unit::core) is the lines it takes: from the start of its first line, the
//! comment lines directly above it included (no blank line between: a comment that says what the
//! frame is goes with it), to the end of its last line, line end included, a comment after its
//! end on that line included. A unit that shares a line with another block has no core: it does
//! not move, and nothing moves next to it.
//!
//! A move is one edit of two changes: the frame's lines taken out with the blank lines on one side
//! of them, and put in at the other place with those blank lines, so the frames keep the spacing
//! the document has. Everything else stays byte for byte.

use std::ops::Range;

use crate::edit::Change;
use crate::view::{self, Block, BlockKind};

/// A top-level block of the body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unit {
    /// The block's source.
    pub range: Range<usize>,
    /// The lines it takes, with the comments directly above it; `None` when it shares a line.
    pub core: Option<Range<usize>>,
    /// A closed beamer `frame`.
    pub frame: bool,
    /// A sectioning command (`\section`, `\subsection`…).
    pub heading: bool,
}

/// Why a frame cannot be moved there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The position is not in a top-level frame.
    NoFrame,
    /// The frame, or the block it would go next to, shares a line with other text.
    SharesLine,
    /// It is the first (moving up) or the last (moving down) block already.
    AtEdge,
    /// The place given is not at a top-level block.
    NoTarget,
}

impl Refusal {
    /// In English, for agents.
    pub fn describe(self) -> &'static str {
        match self {
            Refusal::NoFrame => "there is no slide (a beamer frame at the top level of the document) at that position",
            Refusal::SharesLine => "the slide, or the block it would go next to, shares a line with other text: put each on lines of its own first",
            Refusal::AtEdge => "the slide is at that end of the document already",
            Refusal::NoTarget => "there is no block of the document at the place to move the slide to",
        }
    }
}

/// A frame moved or added: the changes (in order, of the text before), and where the frame's
/// `\begin` is in the text after them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub changes: Vec<Change>,
    pub start: usize,
}

/// The top-level blocks of `text`'s body, from its view.
pub fn units(text: &str) -> Vec<Unit> {
    units_of(text, &view::view(text))
}

/// The top-level blocks of the body of `text` whose view is `blocks`.
pub fn units_of(text: &str, blocks: &[Block]) -> Vec<Unit> {
    let body = text.find("\\end{document}").unwrap_or(text.len());
    let shown: Vec<&Block> = blocks.iter().filter(|b| !matches!(b.kind, BlockKind::Preamble) && b.range.start < body).collect();
    let mut out: Vec<Unit> = Vec::with_capacity(shown.len());
    for (i, b) in shown.iter().enumerate() {
        let floor = i.checked_sub(1).and_then(|p| shown.get(p)).map_or(0, |p| p.range.end);
        let ceiling = shown.get(i + 1).map_or(text.len(), |n| n.range.start);
        let core = core(text, &b.range, floor, ceiling);
        let frame = is_frame(text, b);
        let heading = matches!(b.kind, BlockKind::Heading { .. });
        out.push(Unit { range: b.range.clone(), core, frame, heading });
    }
    out
}

/// Whether `b` is a closed `frame` environment.
fn is_frame(text: &str, b: &Block) -> bool {
    let src = text.get(b.range.clone()).unwrap_or_default();
    src.starts_with("\\begin{frame}") && src.trim_end().ends_with("\\end{frame}")
}

/// The start of the line holding byte `at`.
fn line_start(text: &str, at: usize) -> usize {
    text.get(..at).and_then(|s| s.rfind('\n')).map_or(0, |i| i + 1)
}

/// The end of the line holding byte `at`, after its line end (or the text's end).
fn line_end(text: &str, at: usize) -> usize {
    text.get(at..).and_then(|s| s.find('\n')).map_or(text.len(), |i| at + i + 1)
}

/// The lines block `r` takes ([`Unit::core`]), not reaching before `floor` (the block before's
/// end) or after `ceiling` (the next one's start).
fn core(text: &str, r: &Range<usize>, floor: usize, ceiling: usize) -> Option<Range<usize>> {
    let mut start = line_start(text, r.start);
    if start < floor || !text.get(start..r.start)?.trim().is_empty() {
        return None;
    }
    // A block's source that ends with its line end ends its line.
    let end = if r.end > r.start && text.get(..r.end)?.ends_with('\n') { r.end } else { line_end(text, r.end) };
    let rest = text.get(r.end.min(end)..end)?.trim_start();
    if end > ceiling.max(r.end) || !(rest.is_empty() || rest.starts_with('%')) {
        return None;
    }
    // The comment lines right above it.
    while start > 0 {
        let above = line_start(text, start - 1);
        let line = text.get(above..start)?.trim();
        if above < floor || !line.starts_with('%') {
            break;
        }
        start = above;
    }
    Some(start..end)
}

/// The blank lines right after byte `at` (a line's start): up to the next line with text.
fn blank_after(text: &str, at: usize) -> usize {
    let mut end = at;
    while end < text.len() {
        let next = line_end(text, end);
        if next == end || !text.get(end..next).unwrap_or_default().trim().is_empty() {
            break;
        }
        end = next;
    }
    end
}

/// The blank lines right before byte `at` (a line's start): back to the last line with text.
fn blank_before(text: &str, at: usize) -> usize {
    let mut start = at;
    while start > 0 {
        let above = line_start(text, start - 1);
        if !text.get(above..start).unwrap_or_default().trim().is_empty() {
            break;
        }
        start = above;
    }
    start
}

/// The unit holding byte `at`: in its lines, or in its source (its end included).
pub fn unit_at(units: &[Unit], at: usize) -> Option<usize> {
    if let Some(i) = units.iter().position(|u| u.range.start == at) {
        return Some(i);
    }
    units.iter().position(|u| {
        let lines = u.core.clone().unwrap_or_else(|| u.range.clone());
        (lines.start <= at && at < lines.end) || (u.range.start <= at && at <= u.range.end)
    })
}

/// The top-level frame holding byte `at`.
pub fn frame_at(units: &[Unit], at: usize) -> Option<usize> {
    unit_at(units, at).filter(|i| units.get(*i).is_some_and(|u| u.frame))
}

/// Unit `k` (a frame) put before unit `g`, or after the last unit when `g` is their number.
fn moved(text: &str, units: &[Unit], k: usize, g: usize) -> Result<Placed, Refusal> {
    let unit = units.get(k).ok_or(Refusal::NoFrame)?;
    let c = unit.core.clone().ok_or(Refusal::SharesLine)?;
    if g == k || g == k + 1 {
        return Ok(Placed { changes: Vec::new(), start: unit.range.start });
    }
    let n = units.len();
    // Where it goes, in the text before.
    let (at, at_end) = if g < n {
        (units.get(g).and_then(|u| u.core.clone()).ok_or(Refusal::SharesLine)?.start, false)
    } else {
        (units.last().and_then(|u| u.core.clone()).ok_or(Refusal::SharesLine)?.end, true)
    };
    // The blank lines that go with it: those after it while a block follows, else those before.
    let (after, before) = (blank_after(text, c.end), blank_before(text, c.start));
    let (taken, sep) = if k + 1 < n && after > c.end {
        (c.start..after, c.end..after)
    } else if before < c.start {
        (before..c.end, before..c.start)
    } else {
        (c.start..after, c.end..after)
    };
    let lines = text.get(c.clone()).unwrap_or_default();
    let sep = text.get(sep).unwrap_or_default();
    // The last line of a text with no line end at its end gets one where it goes.
    let lines = if lines.ends_with('\n') { lines.to_owned() } else { format!("{lines}\n") };
    let put = if at_end { format!("{sep}{lines}") } else { format!("{lines}{sep}") };
    let lead = unit.range.start - c.start + if at_end { sep.len() } else { 0 };
    if at <= taken.start {
        Ok(Placed { changes: vec![Change { range: at..at, text: put }, Change { range: taken, text: String::new() }], start: at + lead })
    } else {
        let start = at - taken.len() + lead;
        Ok(Placed { changes: vec![Change { range: taken, text: String::new() }, Change { range: at..at, text: put }], start })
    }
}

/// Where a frame is moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Over the block before it (a frame; a heading: it goes to the end of the section before).
    Up,
    /// Under the block after it.
    Down,
    /// Just before the top-level block holding this byte.
    Before(usize),
    /// Just after the top-level block holding this byte.
    After(usize),
}

/// The top-level frame holding byte `at` moved to `to`: no changes when it is there already.
pub fn move_frame(text: &str, at: usize, to: Target) -> Result<Placed, Refusal> {
    move_in(text, &units(text), at, to)
}

/// [`move_frame`] with the units of `text` made already.
pub fn move_in(text: &str, units: &[Unit], at: usize, to: Target) -> Result<Placed, Refusal> {
    let k = frame_at(units, at).ok_or(Refusal::NoFrame)?;
    let g = match to {
        Target::Up => k.checked_sub(1).ok_or(Refusal::AtEdge)?,
        Target::Down if k + 1 >= units.len() => return Err(Refusal::AtEdge),
        Target::Down => k + 2,
        Target::Before(b) => unit_at(units, b).ok_or(Refusal::NoTarget)?,
        Target::After(b) => unit_at(units, b).ok_or(Refusal::NoTarget)? + 1,
    };
    moved(text, units, k, g)
}

/// A new frame titled `title` (LaTeX source) after the top-level block holding byte `at` (a
/// frame; a heading: the new frame is the first of its section), or before the first top-level
/// block after `at` when none holds it, or after the last. The frame's `\begin` is
/// [`Placed::start`]; its title's braces follow `\begin{frame}`.
pub fn new_frame(text: &str, at: usize, title: &str) -> Placed {
    new_in(text, &units(text), at, title)
}

/// [`new_frame`] with the units of `text` made already.
pub fn new_in(text: &str, units: &[Unit], at: usize, title: &str) -> Placed {
    let frame = format!("\\begin{{frame}}{{{title}}}\n\n\\end{{frame}}\n");
    let one = |range: Range<usize>, put: String, start: usize| Placed { changes: vec![Change { range, text: put }], start };
    // Apart from the block next to it by a blank line, as that block is from its neighbours (or
    // as is usual, when it has none).
    let sep = |u: &Unit| match &u.core {
        Some(c) if units.len() > 1 && blank_after(text, c.end) == c.end && blank_before(text, c.start) == c.start => "",
        _ => "\n",
    };
    let holding = unit_at(units, at);
    let next = units.iter().position(|u| u.range.start >= at);
    let (i, after) = match (holding, next) {
        (Some(i), _) => (i, true),
        (None, Some(i)) => (i, false),
        (None, None) if !units.is_empty() => (units.len() - 1, true),
        // An empty body: at its start.
        (None, None) => {
            let at = body_start(text);
            let lead = if at == 0 || text.get(..at).is_some_and(|b| b.ends_with('\n')) { "" } else { "\n" };
            return one(at..at, format!("{lead}{frame}"), at + lead.len());
        }
    };
    let Some(u) = units.get(i) else { return one(at..at, frame, at) };
    match (&u.core, after) {
        (Some(c), true) => {
            let s = sep(u);
            one(c.end..c.end, format!("{s}{frame}"), c.end + s.len())
        }
        (Some(c), false) => one(c.start..c.start, format!("{frame}{}", sep(u)), c.start),
        // Next to a block sharing its line: on lines of its own.
        (None, true) => one(u.range.end..u.range.end, format!("\n\n{}", frame.trim_end()), u.range.end + 2),
        (None, false) => one(u.range.start..u.range.start, format!("{frame}\n"), u.range.start),
    }
}

/// After `\begin{document}` and its line end, or the text's start without one.
fn body_start(text: &str) -> usize {
    match text.find("\\begin{document}") {
        Some(i) => {
            let after = i + "\\begin{document}".len();
            if text.get(after..).is_some_and(|s| s.starts_with('\n')) { after + 1 } else { after }
        }
        None => 0,
    }
}

/// Inside the braces of the title of the frame whose source starts at `start`
/// (`\begin{frame}<…>[…]{…}`), where its title is typed.
pub fn title_slot(text: &str, start: usize) -> Option<usize> {
    let head = "\\begin{frame}";
    let rest = text.get(start..)?.strip_prefix(head)?;
    let mut i = 0;
    loop {
        i += rest.get(i..)?.len() - rest.get(i..)?.trim_start_matches([' ', '\t']).len();
        let close = match rest.get(i..)?.chars().next() {
            Some('<') => '>',
            Some('[') => ']',
            Some('{') => return Some(start + head.len() + i + 1),
            _ => return None,
        };
        i += rest.get(i..)?.find(close)? + 1;
    }
}

/// The width over the height of the slides of a beamer document, from `aspectratio=` in its
/// `\documentclass[…]{beamer}` (beamer's 4:3 without one); `None` when the class is not beamer.
pub fn aspect_ratio(text: &str) -> Option<f32> {
    let tree = crate::tree::parse(text);
    let (options, class) = tree.iter().find_map(|n| match &n.kind {
        crate::tree::Kind::Command { name, args, .. } if name == "documentclass" => {
            let class = args.iter().find(|a| !a.optional)?;
            let options = args.iter().find(|a| a.optional).and_then(|a| text.get(a.inner.clone())).unwrap_or_default();
            Some((options, text.get(class.inner.clone())?.trim()))
        }
        _ => None,
    })?;
    if class != "beamer" {
        return None;
    }
    let ratio = options.split(',').find_map(|o| o.trim().strip_prefix("aspectratio")?.trim_start().strip_prefix('=').map(str::trim));
    Some(match ratio {
        Some("1610") => 16.0 / 10.0,
        Some("169") => 16.0 / 9.0,
        Some("149") => 14.0 / 9.0,
        Some("141") => 1.41,
        Some("54") => 5.0 / 4.0,
        Some("32") => 3.0 / 2.0,
        _ => 4.0 / 3.0,
    })
}
