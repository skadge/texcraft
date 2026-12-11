//! One level of indentation (#122): a tab or a number of spaces, as the user sets it or as a file
//! already indents.

/// One level of indentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Tab,
    /// This many spaces, at least one.
    Spaces(usize),
}

impl Unit {
    /// The text of one level.
    pub fn text(self) -> String {
        match self {
            Unit::Tab => "\t".to_owned(),
            Unit::Spaces(n) => " ".repeat(n.max(1)),
        }
    }
}

/// The deepest level of spaces [`detect`] gives.
const WIDEST: usize = 8;

/// How `text` indents its lines, when it does: with tabs when more of its indented lines start
/// with a tab than with a space; otherwise the number of spaces one line most often goes in or
/// out from the line before it. `None` for a text with no indented line.
///
/// Blank lines are skipped, so a paragraph break does not count as going back to the margin. A
/// step wider than [`WIDEST`], as a continuation lined up under an argument, is not a level.
pub fn detect(text: &str) -> Option<Unit> {
    let (mut tabs, mut spaced) = (0usize, 0usize);
    let mut steps = [0usize; WIDEST + 1];
    let mut before: Option<usize> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let lead = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
        if lead.starts_with('\t') {
            tabs += 1;
            before = None;
            continue;
        }
        let width = lead.len();
        if width > 0 && !lead.contains('\t') {
            spaced += 1;
        }
        if let Some(b) = before {
            let step = width.abs_diff(b);
            if (1..=WIDEST).contains(&step) {
                steps[step] += 1;
            }
        }
        before = (!lead.contains('\t')).then_some(width);
    }
    if tabs > spaced {
        return Some(Unit::Tab);
    }
    // The most frequent step; between equally frequent ones, the narrower.
    let (step, count) = steps.iter().enumerate().skip(1).fold((0, 0), |best, (s, &c)| if c > best.1 { (s, c) } else { best });
    (count > 0).then_some(Unit::Spaces(step))
}
