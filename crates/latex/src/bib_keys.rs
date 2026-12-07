//! Key patterns (docs/design/bibliography-view.md, #98, "Regenerate Keys"): text with parts in
//! braces, our own syntax, that makes a reference's key from its fields. `{author:lower}{year}`
//! gives `lamport1978`. A part takes `:lower`, `:upper` or `:title`; the text outside braces is
//! kept. Values are folded to letters and digits (`ö` gives `o`, `ß` gives `ss`).

use std::collections::{HashMap, HashSet};

use retex_bib::syntax::{self, Entry};
use retex_bib::{latex, names};

use crate::bib_edit::unique_key;

/// The pattern used until one is chosen: the first author's family name and the year, as New
/// Reference always suggested.
pub const DEFAULT: &str = "{author:lower}{year}";

/// The parts a pattern can hold, for its help.
pub const PARTS: [&str; 9] = ["author", "authors", "initials", "year", "yy", "word", "words2", "words3", "type"];

/// A parsed key pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern(Vec<Part>);

/// [`DEFAULT`].
impl Default for Pattern {
    fn default() -> Self {
        Self(vec![Part::Value(What::Author, Case::Lower), Part::Value(What::Year, Case::AsIs)])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    Value(What, Case),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum What {
    Author,
    Authors,
    Initials,
    Year,
    Yy,
    Words(usize),
    Type,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Case {
    AsIs,
    Lower,
    Upper,
    Title,
}

/// Characters a pattern's own text may hold: what a key can, less what BibTeX or LaTeX reads
/// specially.
fn literal(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.' | '/' | '+')
}

impl Pattern {
    pub fn parse(pattern: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut rest = pattern.trim();
        if rest.is_empty() {
            return Err("the pattern is empty".to_owned());
        }
        while let Some(c) = rest.chars().next() {
            if c == '{' {
                let end = rest.find('}').ok_or("a `{` of the pattern is not closed")?;
                let inner = &rest[1..end];
                let (name, case) = inner.split_once(':').unwrap_or((inner, ""));
                let what = match name.trim() {
                    "author" => What::Author,
                    "authors" => What::Authors,
                    "initials" => What::Initials,
                    "year" => What::Year,
                    "yy" => What::Yy,
                    "word" => What::Words(1),
                    "words2" => What::Words(2),
                    "words3" => What::Words(3),
                    "type" => What::Type,
                    other => {
                        return Err(format!("the pattern has no part `{{{other}}}`; the parts are {}", PARTS.map(|p| format!("{{{p}}}")).join(", ")));
                    }
                };
                let case = match case.trim() {
                    "" => Case::AsIs,
                    "lower" => Case::Lower,
                    "upper" => Case::Upper,
                    "title" => Case::Title,
                    other => return Err(format!("`:{other}` is not a case: use `:lower`, `:upper` or `:title`")),
                };
                parts.push(Part::Value(what, case));
                rest = &rest[end + 1..];
            } else if c == '}' {
                return Err("a `}` of the pattern has no `{`".to_owned());
            } else if literal(c) {
                match parts.last_mut() {
                    Some(Part::Text(t)) => t.push(c),
                    _ => parts.push(Part::Text(c.to_string())),
                }
                rest = &rest[c.len_utf8()..];
            } else {
                return Err(format!("a key cannot hold `{c}`"));
            }
        }
        if !parts.iter().any(|p| matches!(p, Part::Value(..))) {
            return Err("the pattern has no part in braces, so every reference would get the same key".to_owned());
        }
        Ok(Self(parts))
    }

    /// The key for a reference of type `ty` whose fields (as written, LaTeX and all) `field`
    /// gives by lower-case name; `ref` when the pattern gives nothing.
    pub fn key(&self, ty: &str, field: &dyn Fn(&str) -> Option<String>) -> String {
        let mut out = String::new();
        for part in &self.0 {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Value(what, case) => out.push_str(&cased(&value(*what, ty, field), *case)),
            }
        }
        if out.chars().any(|c| c.is_ascii_alphanumeric()) { out } else { "ref".to_owned() }
    }

    /// The key for `entry` of `.bib` text.
    pub fn key_of(&self, entry: &Entry) -> String {
        self.key(&entry.ty_lower, &|name| entry.field(name).map(|f| f.value.text.clone()))
    }
}

/// Letters and digits only.
fn fold(s: &str) -> String {
    latex::fold_key(s).chars().filter(char::is_ascii_alphanumeric).collect()
}

fn cased(s: &str, case: Case) -> String {
    match case {
        Case::AsIs => s.to_owned(),
        Case::Lower => s.to_lowercase(),
        Case::Upper => s.to_uppercase(),
        Case::Title => {
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().chain(c.as_str().to_lowercase().chars()).collect()).unwrap_or_default()
        }
    }
}

/// Words a title's key leaves out.
const SMALL_WORDS: [&str; 32] = [
    "a", "an", "the", "on", "of", "in", "and", "or", "for", "to", "with", "at", "by", "from", "into", "about", "as", "is", "are", "its", "over",
    "under", "via", "de", "la", "le", "les", "des", "der", "die", "das", "und",
];

fn value(what: What, ty: &str, field: &dyn Fn(&str) -> Option<String>) -> String {
    let families = || -> (Vec<String>, bool) {
        let Some(list) = field("author").or_else(|| field("editor")) else { return (Vec::new(), false) };
        match names::parse_list(&latex::decode(&list)) {
            Ok(l) => (l.names.iter().map(|n| fold(&n.family_name())).filter(|f| !f.is_empty()).collect(), l.others),
            Err(_) => (Vec::new(), false),
        }
    };
    let year = || -> String {
        let digits = |s: String| -> String {
            let start = s.find(|c: char| c.is_ascii_digit());
            start.map(|i| s[i..].chars().take_while(char::is_ascii_digit).take(4).collect()).unwrap_or_default()
        };
        field("year").map(digits).filter(|y| !y.is_empty()).or_else(|| field("date").map(digits)).unwrap_or_default()
    };
    match what {
        What::Author => families().0.into_iter().next().unwrap_or_default(),
        What::Authors => match families() {
            (f, false) if f.len() <= 2 => f.concat(),
            (f, _) => f.first().map(|a| format!("{a}EtAl")).unwrap_or_default(),
        },
        What::Initials => families().0.iter().take(4).filter_map(|f| f.chars().next()).collect(),
        What::Year => year(),
        What::Yy => {
            let y = year();
            y.get(y.len().saturating_sub(2)..).unwrap_or_default().to_owned()
        }
        What::Words(n) => {
            let title = latex::plain(&field("title").unwrap_or_default());
            title
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty() && !SMALL_WORDS.contains(&w.to_lowercase().as_str()))
                .take(n)
                .map(fold)
                .collect()
        }
        What::Type => fold(ty).to_lowercase(),
    }
}

/// A reference's key as it is and as the pattern gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewKey {
    pub old: String,
    /// The line of its key (from 1).
    pub line: u32,
    pub new: String,
}

/// The keys `pattern` gives the references of `.bib` text (those whose key is in `only`, or all),
/// those that change, in the file's order. A key kept by another reference is never taken; two
/// references given the same key get `a`, `b`, … after it, a reference whose key the pattern gives
/// again keeping it. Entries that cannot be read, or share their key with another, keep theirs.
pub fn regenerate(text: &str, pattern: &Pattern, only: Option<&HashSet<String>>) -> Vec<NewKey> {
    let file = syntax::parse(text);
    let mut count: HashMap<&str, usize> = HashMap::new();
    for e in file.entries() {
        if let Some(k) = &e.key {
            *count.entry(k.text.as_str()).or_default() += 1;
        }
    }
    let mut taken = HashSet::new();
    let mut candidates = Vec::new();
    for e in file.entries() {
        let Some(k) = &e.key else { continue };
        let chosen = only.is_none_or(|o| o.contains(&k.text));
        if e.error.is_some() || count[k.text.as_str()] > 1 || !chosen {
            taken.insert(k.text.clone());
        } else {
            candidates.push((k.text.clone(), file.position(text, k.span.start).line, pattern.key_of(e)));
        }
    }
    // Those the pattern gives their own key keep it first.
    for (old, _, base) in &candidates {
        if old == base {
            taken.insert(old.clone());
        }
    }
    let mut out = Vec::new();
    for (old, line, base) in candidates {
        if old == base {
            continue;
        }
        let new = unique_key(&taken, &base);
        taken.insert(new.clone());
        if new != old {
            out.push(NewKey { old, line, new });
        }
    }
    out
}

/// A key from `pattern` for a reference not in the file yet, of type `ty` with `fields` (as
/// written), not one the file has.
pub fn suggest(text: &str, pattern: &Pattern, ty: &str, fields: &[(String, String)]) -> String {
    let field = |name: &str| fields.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone());
    let taken: HashSet<String> = syntax::parse(text).entries().filter_map(|e| e.key.as_ref().map(|k| k.text.clone())).collect();
    unique_key(&taken, &pattern.key(ty, &field))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIB: &str = "@article{x1,\n  author = {Leslie Lamport},\n  title = {Time, Clocks, and the Ordering of Events},\n  year = 1978,\n}\n\n@book{knuth,\n  author = {Donald E. Knuth and Duane Bibby},\n  title = {The {\\TeX}book},\n  year = {1984},\n}\n\n@misc{g,\n  author = {Kurt G{\\\"o}del and A and B},\n  title = {{\\\"U}ber formal unentscheidbare S{\\\"a}tze},\n  date = {1931-03},\n}\n";

    fn keys(pattern: &str) -> Vec<(String, String)> {
        let p = Pattern::parse(pattern).unwrap_or_else(|e| panic!("{e}"));
        regenerate(BIB, &p, None).into_iter().map(|k| (k.old, k.new)).collect()
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.to_owned(), b.to_owned())
    }

    #[test]
    fn parts_read_names_years_and_titles_folded() {
        assert_eq!(
            keys("{author:lower}{year}{word:lower}"),
            [pair("x1", "lamport1978time"), pair("knuth", "knuth1984texbook"), pair("g", "godel1931uber")]
        );
        assert_eq!(keys("{authors}_{yy}"), [pair("x1", "Lamport_78"), pair("knuth", "KnuthBibby_84"), pair("g", "GodelEtAl_31")]);
        assert_eq!(keys("{initials}{words2:title}"), [pair("x1", "LTimeclocks"), pair("knuth", "KBTexbook"), pair("g", "GABUberformal")]);
        assert_eq!(keys("{type}-{author:upper}")[0], pair("x1", "article-LAMPORT"));
    }

    #[test]
    fn keys_given_twice_get_letters_and_a_kept_key_is_never_taken() {
        let bib = "@article{lamport1978, author = {Lamport}, year = 1978}\n@article{b, author = {Lamport}, year = 1978}\n@article{lamport, author = {L. Lamport}, year = 1978}\n";
        let p = Pattern::parse("{author:lower}{year}").unwrap_or_else(|e| panic!("{e}"));
        let all: Vec<(String, String)> = regenerate(bib, &p, None).into_iter().map(|k| (k.old, k.new)).collect();
        // The first keeps its key; the others get letters.
        assert_eq!(all, [pair("b", "lamport1978a"), pair("lamport", "lamport1978b")]);
        let only: HashSet<String> = ["b".to_owned()].into();
        let p = Pattern::parse("{author:lower}").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(regenerate(bib, &p, Some(&only))[0].new, "lamporta", "`lamport` is kept by a reference not regenerated");
    }

    #[test]
    fn a_pattern_that_cannot_make_keys_is_refused() {
        assert_eq!(Pattern::parse(DEFAULT), Ok(Pattern::default()));
        for bad in ["", "{author", "{nope}", "{year:loud}", "plain", "{year} x", "{year},"] {
            assert!(Pattern::parse(bad).is_err(), "{bad:?}");
        }
    }
}
