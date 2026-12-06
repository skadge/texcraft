//! A `.bib` file's references and a project's citations of them, for the Tabular view of a `.bib`
//! file (docs/design/bibliography-view.md, #98).
//!
//! The references come from retex's reader: each entry's type, key, line, and its author, title
//! and year as read. Until retex-bib reads a file with byte ranges (retex #75), that is all the
//! view shows, and it edits nothing; the model stays the same shape when the ranges come.

use crate::refs;

/// A reference of a `.bib` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub key: String,
    /// The entry's type, in lower case (`article`).
    pub kind: String,
    /// The line of its key, from 1.
    pub line: u32,
    /// The author field (or the editor's), as read: names joined by "and".
    pub author: Option<String>,
    pub title: Option<String>,
    pub year: Option<String>,
}

/// The references of `.bib` text, in the file's order.
pub fn references(text: &str) -> Vec<Reference> {
    refs::entries(text)
        .into_iter()
        .map(|e| Reference { key: e.key, kind: e.kind, line: e.line, author: e.author, title: e.title, year: e.year })
        .collect()
}

/// The authors as a table shows them: their family names, "Holt, Quelch and Taylor", or the first
/// one and "et al." past three.
pub fn authors_short(author: &str) -> String {
    let names: Vec<String> = author.split(" and ").map(refs::family).filter(|n| !n.is_empty() && n != "others").collect();
    let others = author.split(" and ").any(|n| n.trim() == "others");
    match names.as_slice() {
        [] => String::new(),
        [one] if others => format!("{one} et al."),
        [one] => one.clone(),
        [a, b] if !others => format!("{a} and {b}"),
        [a, b, c] if !others => format!("{a}, {b} and {c}"),
        [a, ..] => format!("{a} et al."),
    }
}

/// A field's value as it reads, for the table: braces gone, dashes and ties as typeset, the
/// common escaped characters as themselves. (retex-bib's decoding replaces this once public.)
pub fn readable(value: &str) -> String {
    let mut out = value.replace("---", "—").replace("--", "–").replace('~', "\u{a0}");
    for (from, to) in [("\\LaTeX", "LaTeX"), ("\\TeX", "TeX")] {
        out = out.replace(from, to);
    }
    for (from, to) in [("\\&", "&"), ("\\%", "%"), ("\\$", "$"), ("\\_", "_"), ("\\#", "#")] {
        out = out.replace(from, to);
    }
    out.chars().filter(|c| !matches!(c, '{' | '}')).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A citation of a key in LaTeX text: `\cite{a,b}` is two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    pub key: String,
    /// The line, from 0.
    pub line: u32,
    /// The command (`cite`, `parencite`, `nocite`).
    pub command: String,
}

/// The citations of `text`, in order; `\nocite{*}` cites no key.
pub fn citations(text: &str) -> Vec<Citation> {
    retex_lsp::scan::places(text)
        .into_iter()
        .filter(|p| p.kind == retex_lsp::scan::Kind::Cite && p.name != "*")
        .map(|p| Citation { key: p.name, line: p.line, command: p.command })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_authors_read_by_their_family_names() {
        assert_eq!(authors_short("Lamport, Leslie"), "Lamport");
        assert_eq!(authors_short("Douglas B. Holt and John A. Quelch and Earl L. Taylor"), "Holt, Quelch and Taylor");
        assert_eq!(authors_short("A. One and B. Two and C. Three and D. Four"), "One et al.");
        assert_eq!(authors_short("A. One and others"), "One et al.");
        assert_eq!(authors_short("{World Health Organization}"), "World Health Organization");
    }

    #[test]
    fn each_key_of_a_citation_is_found_and_nocite_star_is_not_one() {
        let keys: Vec<String> = citations("See \\cite{a, b} and \\parencite[p.~2]{c}.\n\\nocite{*}\n").into_iter().map(|c| c.key).collect();
        assert_eq!(keys, ["a", "b", "c"]);
    }
}
