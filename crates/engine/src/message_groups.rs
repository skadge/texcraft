//! Build messages grouped by category (#208): a large document's hundreds of messages are mostly
//! a few kinds (overfull and underfull boxes above all), so the Build Log lists them in groups,
//! each with its count, the groups with errors first.
//!
//! A message's category is retex's ([`Diagnostic::category`]), whatever its wording; a message retex
//! gives none is in [`Category::Other`].

use texcraft_compile::{Diagnostic, Severity};

/// What a build message is about: retex's categories, and the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// Overfull and underfull boxes: lines, tables, images and pages that do not fit, or are
    /// stretched.
    Layout,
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
        Category::Layout,
        Category::Accessibility,
        Category::Print,
        Category::Other,
    ];

    /// Its id, for agents (`build.result`'s `category`).
    pub fn id(self) -> &'static str {
        match self {
            Category::Layout => "layout",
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

    /// The category of message `d`: the one retex gives it, [`Category::Other`] when it gives none, or
    /// one this version does not know.
    pub fn of(d: &Diagnostic) -> Category {
        let id = d.category.as_deref();
        Category::ALL.into_iter().find(|c| Some(c.id()) == id).unwrap_or(Category::Other)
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

    fn message(severity: Severity, category: Option<&str>) -> Diagnostic {
        Diagnostic {
            severity,
            message: "What is wrong".to_owned(),
            origin: None,
            file: None,
            line: None,
            column: None,
            end_column: None,
            help: Vec::new(),
            fixes: Vec::new(),
            noticed: None,
            category: category.map(str::to_owned),
        }
    }

    #[test]
    fn a_message_without_a_known_category_is_among_the_others() {
        for category in [None, Some("one of a later retex")] {
            assert_eq!(Category::of(&message(Severity::Warning, category)), Category::Other);
        }
    }

    #[test]
    fn groups_count_their_messages_and_put_errors_first_then_the_larger() {
        let ds = [
            message(Severity::Warning, Some("layout")),
            message(Severity::Warning, Some("references")),
            message(Severity::Warning, Some("layout")),
            message(Severity::Note, None),
            message(Severity::Error, Some("commands")),
            message(Severity::Warning, Some("layout")),
        ];
        let got = groups(ds.iter().enumerate());
        let order: Vec<(Category, usize)> = got.iter().map(|g| (g.category, g.messages.len())).collect();
        assert_eq!(order, [(Category::Commands, 1), (Category::Layout, 3), (Category::References, 1), (Category::Other, 1)]);
        assert_eq!(got[1].messages, [0, 2, 5], "a group's messages are not in the build's order");
        assert_eq!(got.iter().map(|g| g.messages.len()).sum::<usize>(), ds.len(), "a message in no group, or in two");
    }
}
