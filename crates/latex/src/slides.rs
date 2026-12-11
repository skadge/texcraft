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
//! A top-level `figure` (or `figure*`) moves the same way ([`move_figure`], #149): the formatted
//! view's figure cards are dragged between the blocks of the body as its slides are.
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
    /// A frame left out of the presentation: `\begin{frame}<0>` ([`hidden`]).
    pub hidden: bool,
    /// A frame in a group with other frames and the settings they share: it does not move.
    pub shared: bool,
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
    /// The frame shares a group, and its settings, with other frames (`{\setbeamercolor{…}
    /// \begin{frame}…\end{frame} \begin{frame}…\end{frame}}`).
    Shared,
    /// The position is not in a top-level figure ([`move_figure`]).
    NoFigure,
}

impl Refusal {
    /// In English, for agents.
    pub fn describe(self) -> &'static str {
        match self {
            Refusal::NoFrame => "there is no slide (a beamer frame at the top level of the document) at that position",
            Refusal::SharesLine => "the slide, or the block it would go next to, shares a line with other text: put each on lines of its own first",
            Refusal::AtEdge => "the slide is at that end of the document already",
            Refusal::NoTarget => "there is no block of the document at the place to move the slide to",
            Refusal::Shared => "the slide is in a group with other slides and the settings they share: move it in the source",
            Refusal::NoFigure => "there is no figure (a figure environment at the top level of the document) at that position",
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
    // The view ends with what follows `\end{document}`, as source, when there is any; an
    // `\end{document}` in the body (a code sample in a fragile frame, a comment) does not end it
    // (issue #67).
    let after_end =
        |b: &Block| matches!(b.kind, BlockKind::Source) && text.get(..b.range.start).is_some_and(|s| s.trim_end().ends_with("\\end{document}"));
    let shown: Vec<&Block> = blocks.iter().filter(|b| !matches!(b.kind, BlockKind::Preamble) && !after_end(b)).collect();
    let groups = shared_groups(text);
    let mut out: Vec<Unit> = Vec::with_capacity(shown.len());
    for (i, b) in shown.iter().enumerate() {
        let floor = i.checked_sub(1).and_then(|p| shown.get(p)).map_or(0, |p| p.range.end);
        let ceiling = shown.get(i + 1).map_or(text.len(), |n| n.range.start);
        let core = core(text, &b.range, floor, ceiling);
        let frame = is_frame(text, b);
        let heading = matches!(b.kind, BlockKind::Heading { .. });
        let hidden = frame && hidden(text, b.range.start);
        // A frame sharing a group with others does not move: its settings and braces are theirs.
        let shared = groups.iter().any(|g| g.start <= b.range.start && b.range.end <= g.end);
        out.push(Unit { range: b.range.clone(), core, frame, heading, hidden, shared });
    }
    out
}

/// The groups of the body holding several frames with their settings ([`view::grouped_frames`]).
fn shared_groups(text: &str) -> Vec<Range<usize>> {
    if !text.contains("\\begin{frame}") {
        return Vec::new();
    }
    let tree = crate::tree::parse(text);
    let body = tree.iter().find_map(|n| match &n.kind {
        crate::tree::Kind::Environment { name, body, .. } if name == "document" => Some(body.as_slice()),
        _ => None,
    });
    body.unwrap_or_default().iter().filter(|n| view::grouped_frames(text, n).is_some_and(|f| f.len() > 1)).map(|n| n.range.clone()).collect()
}

/// Whether `b` is a closed `frame` environment, alone or in a group with its settings
/// ([`view::grouped_frame`]).
fn is_frame(text: &str, b: &Block) -> bool {
    let src = text.get(frame_begin(text, b.range.start)..b.range.end).unwrap_or_default().trim_end();
    // The last of the frames of a group ends with the group's `}`.
    let src = if src.ends_with("\\end{frame}") { src } else { src.strip_suffix('}').unwrap_or_default().trim_end() };
    matches!(b.kind, BlockKind::Container { .. }) && src.starts_with("\\begin{frame}") && src.ends_with("\\end{frame}")
}

/// The `\begin{frame}` of the frame whose source starts at `start`: there, or for a frame in a
/// group with its settings (which starts at the group's `{`), after the settings.
pub fn frame_begin(text: &str, start: usize) -> usize {
    if !text.get(start..).is_some_and(|s| s.starts_with('{')) {
        return start;
    }
    let tree = crate::tree::parse(text);
    fn find(nodes: &[crate::tree::Node], text: &str, start: usize) -> Option<usize> {
        for n in nodes {
            if n.range.start == start {
                return view::grouped_frames(text, n).and_then(|f| f.first().map(|f| f.range.start));
            }
            if n.range.start < start && start < n.range.end {
                let inner = match &n.kind {
                    crate::tree::Kind::Group { body, .. } | crate::tree::Kind::Environment { body, .. } => body.as_slice(),
                    _ => return None,
                };
                return find(inner, text, start);
            }
        }
        None
    }
    find(&tree, text, start).unwrap_or(start)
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
    if units.get(k).is_some_and(|u| u.shared) {
        return Err(Refusal::Shared);
    }
    moved(text, units, k, goal(units, k, to)?)
}

/// The unit unit `k` goes before for `to` (their number: after the last).
fn goal(units: &[Unit], k: usize, to: Target) -> Result<usize, Refusal> {
    Ok(match to {
        Target::Up => k.checked_sub(1).ok_or(Refusal::AtEdge)?,
        Target::Down if k + 1 >= units.len() => return Err(Refusal::AtEdge),
        Target::Down => k + 2,
        Target::Before(b) => unit_at(units, b).ok_or(Refusal::NoTarget)?,
        Target::After(b) => unit_at(units, b).ok_or(Refusal::NoTarget)? + 1,
    })
}

/// Whether `u` is a `figure` or `figure*` environment, whole.
pub fn is_figure(text: &str, u: &Unit) -> bool {
    let src = text.get(u.range.clone()).unwrap_or_default().trim_end();
    (src.starts_with("\\begin{figure}") && src.ends_with("\\end{figure}")) || (src.starts_with("\\begin{figure*}") && src.ends_with("\\end{figure*}"))
}

/// The top-level figure holding byte `at`.
pub fn figure_at(text: &str, units: &[Unit], at: usize) -> Option<usize> {
    unit_at(units, at).filter(|i| units.get(*i).is_some_and(|u| is_figure(text, u)))
}

/// The top-level figure holding byte `at` moved to `to`, as a frame moves ([`move_frame`]): its
/// lines and the comments right above them, with the blank lines on one side. No changes when it
/// is there already.
pub fn move_figure(text: &str, at: usize, to: Target) -> Result<Placed, Refusal> {
    move_figure_in(text, &units(text), at, to)
}

/// [`move_figure`] with the units of `text` made already.
pub fn move_figure_in(text: &str, units: &[Unit], at: usize, to: Target) -> Result<Placed, Refusal> {
    let k = figure_at(text, units, at).ok_or(Refusal::NoFigure)?;
    moved(text, units, k, goal(units, k, to)?)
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
    let start = frame_begin(text, start);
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

/// The overlay specification right after the `\begin{frame}` starting at `start` (`<2->`): its
/// range, `<` and `>` included, and what is between them.
fn overlay_spec(text: &str, start: usize) -> Option<(Range<usize>, &str)> {
    let start = frame_begin(text, start);
    let head = start + "\\begin{frame}".len();
    let rest = text.get(start..)?.strip_prefix("\\begin{frame}")?;
    let lead = rest.len() - rest.trim_start_matches([' ', '\t']).len();
    let open = head + lead;
    let inner = text.get(open..)?.strip_prefix('<')?;
    let close = inner.find(['>', '\n', '{', '['])?;
    if inner.get(close..)?.starts_with('>') { Some((open..open + close + 2, inner.get(..close)?)) } else { None }
}

/// Whether the frame whose source starts at `start` is left out of the presentation:
/// `\begin{frame}<0>`. Beamer then sets none of its slides, in any mode, and does not count it:
/// the frames after it keep their numbers.
pub fn hidden(text: &str, start: usize) -> bool {
    overlay_spec(text, start).is_some_and(|(_, spec)| spec.trim() == "0")
}

/// Why a frame cannot be hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HideRefusal {
    /// The position is not in a top-level frame.
    NoFrame,
    /// The frame has an overlay specification of its own (`<2->`), which `<0>` would replace.
    HasSpec(String),
}

impl HideRefusal {
    /// In English, for agents.
    pub fn describe(&self) -> String {
        match self {
            HideRefusal::NoFrame => Refusal::NoFrame.describe().to_owned(),
            HideRefusal::HasSpec(spec) => format!(
                "the slide has an overlay specification of its own (<{spec}>): hiding it would replace it with <0>; edit the source to hide it"
            ),
        }
    }
}

/// The top-level frame holding byte `at` hidden (`on`: `<0>` written right after its
/// `\begin{frame}`, before its options, as beamer reads it) or shown again (its `<0>` taken out).
/// No changes when it is so already. [`Placed::start`] is the frame's `\begin`.
pub fn hide_frame(text: &str, at: usize, on: bool) -> Result<Placed, HideRefusal> {
    let units = units(text);
    let unit = frame_at(&units, at).and_then(|k| units.get(k)).ok_or(HideRefusal::NoFrame)?;
    let start = unit.range.start;
    let spec = overlay_spec(text, start);
    let changes = match (on, spec) {
        (true, Some((_, s))) if s.trim() == "0" => Vec::new(),
        (true, Some((_, s))) => return Err(HideRefusal::HasSpec(s.to_owned())),
        (true, None) => {
            let head = frame_begin(text, start) + "\\begin{frame}".len();
            vec![Change { range: head..head, text: "<0>".to_owned() }]
        }
        (false, Some((r, s))) if s.trim() == "0" => vec![Change { range: r, text: String::new() }],
        (false, _) => Vec::new(),
    };
    Ok(Placed { changes, start })
}

/// The options of `\documentclass[…]{beamer}`; `None` when the class is not beamer.
fn beamer_options(text: &str) -> Option<String> {
    let tree = crate::tree::parse(text);
    let (options, class) = tree.iter().find_map(|n| match &n.kind {
        crate::tree::Kind::Command { name, args, .. } if name == "documentclass" => {
            let class = args.iter().find(|a| !a.optional)?;
            let options = args.iter().find(|a| a.optional).and_then(|a| text.get(a.inner.clone())).unwrap_or_default();
            Some((options, text.get(class.inner.clone())?.trim()))
        }
        _ => None,
    })?;
    (class == "beamer").then(|| options.to_owned())
}

/// The value of option `key=` among a class's options.
fn option<'a>(options: &'a str, key: &str) -> Option<&'a str> {
    options.split(',').find_map(|o| o.trim().strip_prefix(key)?.trim_start().strip_prefix('=').map(str::trim))
}

/// The width over the height of the slides of a beamer document, from `aspectratio=` in its
/// `\documentclass[…]{beamer}` (beamer's 4:3 without one); `None` when the class is not beamer.
pub fn aspect_ratio(text: &str) -> Option<f32> {
    page(text).map(|p| p.width / p.height)
}

/// A beamer slide: its paper and the size of its text, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Page {
    pub width: f32,
    pub height: f32,
    /// The class's size option (`10pt`, `11pt`…), beamer's 11pt without one.
    pub body: f32,
}

impl Default for Page {
    /// Beamer's 16:9 page in 11pt.
    fn default() -> Self {
        Page { width: 160.0 * MM, height: 90.0 * MM, body: 11.0 }
    }
}

/// A millimetre in points.
const MM: f32 = 72.27 / 25.4;

/// The page of a beamer document's slides: the paper of its `aspectratio=` (beamer's 128 mm by
/// 96 mm without one) and its size option; `None` when the class is not beamer.
pub fn page(text: &str) -> Option<Page> {
    let options = beamer_options(text)?;
    let (w, h) = match option(&options, "aspectratio") {
        Some("1610") => (160.0, 100.0),
        Some("169") => (160.0, 90.0),
        Some("149") => (140.0, 90.0),
        Some("141") => (148.5, 105.0),
        Some("54") => (125.0, 100.0),
        Some("32") => (135.0, 90.0),
        _ => (128.0, 96.0),
    };
    let body = options.split(',').find_map(|o| o.trim().strip_suffix("pt")?.parse::<f32>().ok()).filter(|s| (5.0..=30.0).contains(s)).unwrap_or(11.0);
    Some(Page { width: w * MM, height: h * MM, body })
}

/// Whether a frame's content (`blocks`, under a title when `titled`) is clearly longer than its
/// slide holds: an estimate, in lines of the slide's text, of how beamer sets it (its margins and
/// title, the width of its text, paragraphs wrapped at that width, the spacing of lists and blocks,
/// columns side by side, code at its size, a picture at its height), against the lines the slide
/// has room for, with a margin: the estimate cannot know a theme's fonts and spacing, and a slide
/// that fits must not be said not to. `text` is the source the blocks are of; `shape` gives the
/// height over the width of an image by its name in `\includegraphics`, when it is known (a
/// picture of unknown shape counts as a few lines).
pub fn overfull(text: &str, blocks: &[Block], titled: bool, page: &Page, shape: &dyn Fn(&str) -> Option<f32>) -> bool {
    if blocks.iter().any(|b| matches!(b.kind, BlockKind::Title { .. })) {
        return false;
    }
    let line = page.body * 1.2;
    // Beamer's margins of 1 cm each side; a title band about three lines tall, a line at the top
    // without one; a footline.
    let width = (page.width - 2.0 * 10.0 * MM) / page.body;
    let top = if titled { 3.0 } else { 1.0 };
    let room = page.height / line - top - 1.5;
    let set = Set { text, page, shape, line, text_height: room * line };
    set.lines(blocks, width) > room * 1.25
}

/// The names of the images `blocks` show (in figures, and `\includegraphics` on its own), for
/// [`overfull`]'s `shape`.
pub fn images(text: &str, blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        match &b.kind {
            BlockKind::Figure { image: Some(i), .. } => out.push(i.path.clone()),
            BlockKind::Source | BlockKind::Paragraph(_) => {
                out.extend(graphic(text.get(b.range.clone()).unwrap_or_default()).map(|(_, name)| name.to_owned()));
            }
            BlockKind::Container { blocks, .. } | BlockKind::Theorem { blocks, .. } => out.extend(images(text, blocks)),
            BlockKind::List { items, .. } => items.iter().for_each(|item| out.extend(images(text, &item.blocks))),
            _ => {}
        }
    }
    out
}

/// The options and the name of a lone `\includegraphics[…]{…}` (after `\centering`), a paragraph
/// or a block of its own.
fn graphic(source: &str) -> Option<(&str, &str)> {
    let s = source.trim_start();
    let s = s.strip_prefix("\\centering").map_or(s, str::trim_start);
    let rest = s.strip_prefix("\\includegraphics")?.trim_start();
    let (options, rest) = match rest.strip_prefix('[') {
        Some(r) => {
            let close = r.find(']')?;
            (r.get(..close)?, r.get(close + 1..)?.trim_start())
        }
        None => ("", rest),
    };
    let name = rest.strip_prefix('{')?;
    let close = name.find('}')?;
    name.get(close + 1..)?.trim().is_empty().then_some((options, name.get(..close)?.trim()))
}

/// The value of key `key=` in an options list (`width=0.3\textwidth, keepaspectratio`).
fn key<'a>(options: &'a str, key: &str) -> Option<&'a str> {
    options.split(',').find_map(|o| {
        let (k, v) = o.split_once('=')?;
        (k.trim() == key).then_some(v.trim())
    })
}

/// A length in points: `0.3\textwidth` (of `line`: the width of the text, or `tall`: of its
/// height), `5cm`, `40mm`, `2in`, `100pt`.
fn length(value: &str, line: f32, tall: f32) -> Option<f32> {
    let value = value.trim();
    for (unit, size) in [
        ("\\linewidth", line),
        ("\\textwidth", line),
        ("\\columnwidth", line),
        ("\\textheight", tall),
        ("cm", 10.0 * MM),
        ("mm", MM),
        ("in", 72.27),
        ("pt", 1.0),
    ] {
        if let Some(factor) = value.strip_suffix(unit) {
            let factor = factor.trim();
            let factor = if factor.is_empty() { 1.0 } else { factor.parse::<f32>().ok()? };
            return Some(factor * size).filter(|l| *l > 0.0);
        }
    }
    None
}

/// What the estimate of [`overfull`] knows of the slide.
struct Set<'a> {
    text: &'a str,
    page: &'a Page,
    shape: &'a dyn Fn(&str) -> Option<f32>,
    /// A line of the slide's text, and the height of its text, in points.
    line: f32,
    text_height: f32,
}

impl Set<'_> {
    /// About how many lines of body text `blocks` take at `width` ems.
    fn lines(&self, blocks: &[Block], width: f32) -> f32 {
        let gap = 0.1;
        let mut total = 0.0;
        for (i, b) in blocks.iter().enumerate() {
            if i > 0 {
                total += gap;
            }
            total += self.block_lines(b, width);
        }
        total
    }

    fn block_lines(&self, b: &Block, width: f32) -> f32 {
        let text = self.text;
        let source = text.get(b.range.clone()).unwrap_or_default();
        match &b.kind {
            BlockKind::Paragraph(inlines) => match graphic(source) {
                Some((options, name)) => self.picture(options, name, width),
                None => inline_lines(text, inlines, width),
            },
            BlockKind::Heading { .. } => 1.5,
            BlockKind::List { items, .. } => {
                let inner = (width - 2.0).max(4.0);
                0.3 + items.iter().map(|item| self.lines(&item.blocks, inner).max(1.0) + 0.1).sum::<f32>()
            }
            BlockKind::Container { name, titles, blocks } => match name.as_str() {
                "columns" => {
                    let n = blocks.len().max(1) as f32;
                    blocks
                        .iter()
                        .map(|c| {
                            let share = text.get(c.range.clone()).and_then(column_share).unwrap_or(1.0 / n);
                            match &c.kind {
                                BlockKind::Container { blocks, .. } => self.lines(blocks, width * share),
                                _ => self.block_lines(c, width * share),
                            }
                        })
                        .fold(0.0, f32::max)
                }
                "block" | "alertblock" | "exampleblock" => {
                    let title = if titles.is_empty() { 0.0 } else { 1.3 };
                    title + self.lines(blocks, width - 1.0) + 0.6
                }
                _ => self.lines(blocks, width),
            },
            BlockKind::Theorem { blocks, .. } => 1.3 + self.lines(blocks, width - 1.0) + 0.6,
            BlockKind::Formula { source: math, .. } => {
                let math = text.get(math.clone()).unwrap_or_default();
                let rows = 1 + math.matches("\\\\").count();
                let tall = ["\\frac", "\\sum", "\\int", "\\prod", "matrix", "\\over"].iter().any(|c| math.contains(c));
                1.0 + rows as f32 * if tall { 2.0 } else { 1.3 }
            }
            BlockKind::Table(table) => 1.0 + table.cells.len() as f32 * 1.1,
            BlockKind::UnsupportedTable(_) => 1.0 + (1 + source.matches("\\\\").count()) as f32 * 1.1,
            // A picture at its height, and its caption under it.
            BlockKind::Figure { image, caption, .. } => {
                let picture = image.as_ref().map_or(1.0, |i| self.picture(&i.options, &i.path, width));
                let caption = if caption.is_empty() { 0.0 } else { 0.5 + inline_lines(text, caption, width) };
                0.5 + picture + caption
            }
            BlockKind::Source => {
                let rows = source.lines().count().saturating_sub(2) as f32;
                if ["verbatim", "lstlisting", "minted", "semiverbatim"].iter().any(|e| source.trim_start().starts_with(&format!("\\begin{{{e}}}"))) {
                    // Code, smaller than the text.
                    1.0 + rows * 0.8
                } else if let Some((options, name)) = graphic(source) {
                    self.picture(options, name, width)
                } else if source.trim_start().starts_with("\\begin{tikzpicture}") {
                    5.0
                } else {
                    1.0
                }
            }
            BlockKind::Preamble | BlockKind::Title { .. } | BlockKind::Include { .. } | BlockKind::FrontMatter(_) => 0.0,
        }
    }

    /// The lines an image takes at `width` ems of text: its height from its `height=`, or from its
    /// `width=` and its shape; a few lines when neither is known.
    fn picture(&self, options: &str, name: &str, width: f32) -> f32 {
        let line_pt = width * self.page.body;
        let high = key(options, "height").or_else(|| key(options, "totalheight")).and_then(|v| length(v, line_pt, self.text_height));
        let wide = key(options, "width").and_then(|v| length(v, line_pt, self.text_height));
        let shape = (self.shape)(name).filter(|s| s.is_finite() && *s > 0.0);
        let tall = match (high, wide, shape) {
            (Some(h), Some(w), Some(s)) if options.contains("keepaspectratio") => h.min(w * s),
            (Some(h), _, _) => h,
            (None, Some(w), Some(s)) => w * s,
            _ => return 5.0,
        };
        tall / self.line
    }
}

/// The share of the text's width a `column` takes, from its `{0.4\textwidth}`.
fn column_share(source: &str) -> Option<f32> {
    let rest = source.strip_prefix("\\begin{column}")?.trim_start();
    let arg = rest.strip_prefix('{')?;
    let arg = &arg[..arg.find('}')?];
    let number = arg.trim_end_matches(|c: char| c.is_alphabetic() || c == '\\').trim();
    let share = number.parse::<f32>().ok()?;
    (arg.contains("\\textwidth") || arg.contains("\\linewidth") || arg.contains("\\columnwidth"))
        .then_some(share)
        .filter(|s| (0.05..=1.0).contains(s))
}

/// About how many lines a paragraph of `inlines` takes at `width` ems: at half an em a letter,
/// what is shown as its source at half of it.
fn inline_lines(text: &str, inlines: &[view::Inline], width: f32) -> f32 {
    use view::{ChipKind, InlineKind};
    let mut chars = 0.0;
    let mut breaks = 0.0;
    for i in inlines {
        chars += match &i.kind {
            InlineKind::Text { text, .. } => text.trim().chars().count() as f32,
            InlineKind::LineBreak => {
                breaks += 1.0;
                0.0
            }
            InlineKind::Formula { source, .. } => text.get(source.clone()).map_or(0.0, |m| m.chars().count() as f32 * 0.5),
            InlineKind::Chip { kind: ChipKind::Overlay, .. } => {
                // `\only<2>{…}` holds what it shows.
                text.get(i.range.clone()).map_or(0.0, |s| s.chars().count() as f32 * 0.5)
            }
            InlineKind::Chip { kind: ChipKind::Placeholder, command, .. } if command == "tableofcontents" => {
                // A line and a half a section.
                return text.matches("\\section").count() as f32 * 1.5;
            }
            InlineKind::Chip { .. } => 4.0,
            InlineKind::Note { .. } => 1.0,
            InlineKind::Link { text: shown, .. } => shown.len() as f32,
            InlineKind::Command { text: shown, kind: view::CommandKind::Defined | view::CommandKind::Active, .. } => {
                shown.iter().map(|s| if let InlineKind::Text { text, .. } = &s.kind { text.chars().count() as f32 } else { 1.0 }).sum()
            }
            InlineKind::Source | InlineKind::Command { .. } => text.get(i.range.clone()).map_or(0.0, |s| s.chars().count() as f32 * 0.5),
        };
    }
    let per_line = (width * 2.0).max(8.0);
    (chars / per_line).ceil().max(1.0) + breaks
}
