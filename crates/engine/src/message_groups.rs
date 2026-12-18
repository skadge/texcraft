//! Build messages grouped by category (#208): a large document's hundreds of messages are mostly
//! a few kinds (overfull and underfull boxes above all), so the Build Log lists them in groups,
//! each with its count, the groups with errors first.
//!
//! A message's category comes from its origin and its wording, as TeX, LaTeX, its packages, BibTeX
//! and retex word them (TeX's `Overfull \hbox`, LaTeX's `Reference `x' on page 1 undefined`,
//! retex's `undefined reference `x``): build messages carry no code to go by.

use texcraft_compile::{Diagnostic, Severity};

/// What a build message is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// Overfull and underfull boxes: lines and pages too wide, too loose.
    Boxes,
    /// Cross-references and labels: undefined, multiply defined, changed.
    References,
    /// Citations and the bibliography.
    Citations,
    /// Files and packages not found.
    Files,
    /// Fonts and font shapes.
    Fonts,
    /// Commands not defined.
    Commands,
    /// Braces, math and environments not closed or closed wrongly.
    Structure,
    /// The accessibility checks' findings.
    Accessibility,
    /// The print checks and the PDF/X's messages.
    Print,
    /// Everything else.
    Other,
}

impl Category {
    /// Every category, in the order of their ties.
    pub const ALL: [Category; 10] = [
        Category::Structure,
        Category::Commands,
        Category::Files,
        Category::References,
        Category::Citations,
        Category::Fonts,
        Category::Boxes,
        Category::Accessibility,
        Category::Print,
        Category::Other,
    ];

    /// Its id, for agents (`build.result`'s `category`).
    pub fn id(self) -> &'static str {
        match self {
            Category::Boxes => "boxes",
            Category::References => "references",
            Category::Citations => "citations",
            Category::Files => "files",
            Category::Fonts => "fonts",
            Category::Commands => "commands",
            Category::Structure => "structure",
            Category::Accessibility => "accessibility",
            Category::Print => "print",
            Category::Other => "other",
        }
    }

    /// The category of message `d`.
    pub fn of(d: &Diagnostic) -> Category {
        if d.is_accessibility() {
            return Category::Accessibility;
        }
        if d.is_print() {
            return Category::Print;
        }
        let m = d.message.to_lowercase();
        let origin = d.origin.as_deref().unwrap_or_default().to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
        if m.starts_with("overfull") || m.starts_with("underfull") {
            Category::Boxes
        } else if has(&["font", "shape"]) {
            Category::Fonts
        } else if has(&["citation", "bibliography", "@string", "bibtex", "biber", ".bbl"]) || origin == "bibtex" || origin.contains("biblatex") {
            Category::Citations
        } else if has(&["reference", "label"]) {
            Category::References
        } else if has(&["undefined control sequence", "undefined command", "undefined in luatex"])
            || (m.contains("environment") && m.contains("undefined"))
        {
            Category::Commands
        } else if has(&["not found", "is missing", "no file", "cannot be found", "can't find"]) {
            Category::Files
        } else if has(&[
            "never closed",
            "missing `}`",
            "missing } inserted",
            "missing $ inserted",
            "missing \\endgroup",
            "extra }",
            "extra alignment tab",
            "runaway argument",
            "ended by \\end",
            "\\begin{",
            "paragraph ended before",
            "display math should end",
        ]) {
            Category::Structure
        } else {
            Category::Other
        }
    }
}

/// The messages of one category, of those listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub category: Category,
    /// The most serious of its messages.
    pub severity: Severity,
    /// Its messages, by their index in the build's.
    pub messages: Vec<usize>,
}

/// The messages `listed` (index in the build's messages, message), grouped by category: groups
/// with errors first, then with warnings, then notes; among those, the larger first, then in
/// [`Category::ALL`]'s order. Each group's messages keep their order in the build.
pub fn groups<'a>(listed: impl IntoIterator<Item = (usize, &'a Diagnostic)>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    for (i, d) in listed {
        let category = Category::of(d);
        match groups.iter_mut().find(|g| g.category == category) {
            Some(g) => {
                g.severity = g.severity.max(d.severity);
                g.messages.push(i);
            }
            None => groups.push(Group { category, severity: d.severity, messages: vec![i] }),
        }
    }
    let rank = |c: Category| Category::ALL.iter().position(|x| *x == c).unwrap_or(usize::MAX);
    groups.sort_by(|a, b| b.severity.cmp(&a.severity).then(b.messages.len().cmp(&a.messages.len())).then(rank(a.category).cmp(&rank(b.category))));
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(severity: Severity, origin: Option<&str>, text: &str) -> Diagnostic {
        Diagnostic {
            severity,
            message: text.to_owned(),
            origin: origin.map(str::to_owned),
            file: None,
            line: None,
            column: None,
            end_column: None,
            help: Vec::new(),
            fixes: Vec::new(),
            noticed: None,
        }
    }

    #[test]
    fn messages_of_each_wording_fall_in_their_category() {
        let cases = [
            (None, "Overfull \\hbox (12.0pt too wide) in paragraph at lines 3--5", Category::Boxes),
            (None, "Underfull \\vbox (badness 10000) has occurred while \\output is active", Category::Boxes),
            (Some("LaTeX"), "Reference `fig:a' on page 1 undefined on input line 2", Category::References),
            (None, "undefined reference `sec:x`", Category::References),
            (Some("LaTeX"), "Label `a' multiply defined", Category::References),
            (None, "label `a` is defined more than once", Category::References),
            (Some("LaTeX"), "Citation `knuth' on page 1 undefined on input line 4", Category::Citations),
            (None, "undefined citation `knuth`", Category::Citations),
            (None, "bibliography database `refs.bib` not found", Category::Citations),
            (Some("LaTeX"), "File `beamerthemex.sty' not found.", Category::Files),
            (None, "package `lab` not found", Category::Files),
            (None, "image `figs/car.jpg` not found", Category::Files),
            (Some("LaTeX Font"), "Font shape `OT1/cmr/bx/sc' undefined", Category::Fonts),
            (None, "font `foo` not found", Category::Fonts),
            (None, "Undefined control sequence", Category::Commands),
            (None, "undefined command \\foo", Category::Commands),
            (Some("LaTeX"), "Environment foo undefined.", Category::Commands),
            (None, "No file main.bbl.", Category::Citations),
            (None, "\\begin{itemize} is never closed", Category::Structure),
            (None, "Missing } inserted.", Category::Structure),
            (None, "Missing $ inserted.", Category::Structure),
            (Some("Package hyperref"), "Token not allowed in a PDF string", Category::Other),
        ];
        for (origin, text, want) in cases {
            assert_eq!(Category::of(&message(Severity::Warning, origin, text)), want, "{text}");
        }
    }

    #[test]
    fn groups_count_their_messages_and_put_errors_first_then_the_larger() {
        let ds = [
            message(Severity::Warning, None, "Overfull \\hbox (1.0pt too wide) in paragraph at lines 1--2"),
            message(Severity::Warning, Some("LaTeX"), "Reference `a' on page 1 undefined on input line 2"),
            message(Severity::Warning, None, "Underfull \\hbox (badness 10000) in paragraph at lines 3--5"),
            message(Severity::Note, None, "Something to note"),
            message(Severity::Error, None, "Undefined control sequence"),
            message(Severity::Warning, None, "Overfull \\hbox (2.0pt too wide) in paragraph at lines 7--9"),
        ];
        let got = groups(ds.iter().enumerate());
        let order: Vec<(Category, usize)> = got.iter().map(|g| (g.category, g.messages.len())).collect();
        assert_eq!(order, [(Category::Commands, 1), (Category::Boxes, 3), (Category::References, 1), (Category::Other, 1)]);
        assert_eq!(got[1].messages, [0, 2, 5], "a group's messages are not in the build's order");
        assert_eq!(got.iter().map(|g| g.messages.len()).sum::<usize>(), ds.len(), "a message in no group, or in two");
    }
}
