//! A `.bib` file's references and a project's citations of them, for the Tabular view of a `.bib`
//! file (docs/design/bibliography-view.md, #98).
//!
//! The references come from retex-bib's lossless reader (`retex_bib::syntax`, retex 2.10): each
//! entry's type, key, place and byte range, and its author, title and year as read (white space
//! collapsed, `@string` macros expanded). The byte ranges are what edits will change.

use std::ops::Range;

/// The fields of each entry type, BibTeX's and biblatex's (retex-bib's table).
pub use retex_bib::types;
use retex_bib::{latex, names, syntax};

/// A reference of a `.bib` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reference {
    pub key: String,
    /// The entry's type, in lower case (`article`).
    pub kind: String,
    /// The line of its key, from 1.
    pub line: u32,
    /// The bytes of the entry, from its `@` to its closing delimiter.
    pub span: Range<usize>,
    /// The author field (or the editor's), as read: names joined by "and".
    pub author: Option<String>,
    pub title: Option<String>,
    pub year: Option<String>,
    /// Why the entry could not be read to its end, as biber says it.
    pub error: Option<String>,
    /// Its fields, in the file's order.
    pub fields: Vec<FieldText>,
}

/// A field of a reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldText {
    /// As written (`Author`).
    pub name: String,
    /// The value as written: inside its braces or quotes, or the whole value for a number, a macro
    /// or a concatenation (`raw`).
    pub value: String,
    pub raw: bool,
    /// As read: white space collapsed, macros expanded.
    pub read: String,
}

/// The references of `.bib` text, in the file's order; an entry without a key is none.
pub fn references(text: &str) -> Vec<Reference> {
    let file = syntax::parse(text);
    file.entries()
        .filter_map(|e| {
            let key = e.key.as_ref()?;
            let value = |name: &str| e.field(name).map(|f| f.value.text.clone());
            Some(Reference {
                key: key.text.clone(),
                kind: e.ty_lower.clone(),
                line: file.position(text, key.span.start).line,
                span: e.span.range(),
                author: value("author").or_else(|| value("editor")),
                title: value("title"),
                year: value("year").or_else(|| value("date").map(|d| d.chars().take(4).collect())),
                error: e.error.as_ref().map(ToString::to_string),
                fields: e
                    .fields
                    .iter()
                    .map(|f| {
                        let (value, raw) = crate::bib_edit::written(text, f);
                        FieldText { name: f.name.text.clone(), value, raw, read: f.value.text.clone() }
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The authors as a table shows them: their family names, "Holt, Quelch and Taylor", or the first
/// one and "et al." past three or with "and others".
pub fn authors_short(author: &str) -> String {
    let Ok(list) = names::parse_list(&latex::decode(author)) else {
        return readable(author);
    };
    let names: Vec<String> = list.names.iter().map(|n| latex::plain(&n.family_name())).filter(|n| !n.is_empty()).collect();
    match names.as_slice() {
        [] => String::new(),
        [one] if list.others => format!("{one} et al."),
        [one] => one.clone(),
        [a, b] if !list.others => format!("{a} and {b}"),
        [a, b, c] if !list.others => format!("{a}, {b} and {c}"),
        [a, ..] => format!("{a} et al."),
    }
}

/// A field's value as it reads, for the table and the search: accents and symbols decoded, braces
/// and commands gone, ties as spaces (retex-bib's `latex::plain`). retex-bib 2.10 drops a command
/// without arguments, the logos with it ("The {\TeX}book" read "The book"; retex #78): these are
/// spelt first.
pub fn readable(value: &str) -> String {
    let mut spelt = value.to_owned();
    for (command, text) in
        [("\\LaTeXe", "LaTeX2e"), ("\\LaTeX", "LaTeX"), ("\\BibTeX", "BibTeX"), ("\\TeX", "TeX"), ("\\ldots", "…"), ("\\dots", "…"), ("\\ ", " ")]
    {
        spelt = spelt.replace(command, text);
    }
    latex::plain(&spelt).trim().to_owned()
}

/// The names of an author or editor list as written, one each: split at "and" outside braces, in
/// any case (`{Barnes and Noble}` is one name).
pub fn split_names(value: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let (mut word, mut depth) = (String::new(), 0i32);
    for c in value.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 && c.is_whitespace() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words.split(|w| w.eq_ignore_ascii_case("and")).map(|name| name.join(" ")).filter(|n| !n.is_empty()).collect()
}

/// Names, one per line, as an author or editor list: joined by " and ", blank lines left out.
pub fn join_names(lines: &str) -> String {
    lines.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" and ")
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
        assert_eq!(authors_short(r#"Kurt G{\"o}del and Ludwig van Beethoven"#), "Gödel and Beethoven");
    }

    #[test]
    fn a_value_reads_with_its_logos_and_accents() {
        assert_eq!(readable(r"The {\TeX}book"), "The TeXbook");
        assert_eq!(readable(r"\LaTeX\ Companion"), "LaTeX Companion");
        assert_eq!(readable(r#"G{\"o}del, Escher, Bach\ldots"#), "Gödel, Escher, Bach…");
    }

    #[test]
    fn a_name_list_splits_at_and_outside_braces() {
        assert_eq!(split_names("Holt, D. B. AND {Barnes and Noble}\nand  John Smith"), ["Holt, D. B.", "{Barnes and Noble}", "John Smith"]);
        assert_eq!(join_names("Holt, D. B.\n\n  John Smith \n"), "Holt, D. B. and John Smith");
    }

    #[test]
    fn each_key_of_a_citation_is_found_and_nocite_star_is_not_one() {
        let keys: Vec<String> = citations("See \\cite{a, b} and \\parencite[p.~2]{c}.\n\\nocite{*}\n").into_iter().map(|c| c.key).collect();
        assert_eq!(keys, ["a", "b", "c"]);
    }
}
