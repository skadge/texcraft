//! Edits of `.bib` text for the Tabular view (docs/design/bibliography-view.md, #98, "How edits
//! stay small"): each change is the few byte ranges it needs, found by retex-bib's lossless reader,
//! so nothing else of the file moves. A value is written as typed, LaTeX and all; a new field or
//! entry follows the layout of the file's own (indentation, `=` spacing, trailing commas). An entry
//! that cannot be read to its end is never edited.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use retex_bib::syntax::{self, Entry, Field, File, PieceKind};

/// A change of the text: the bytes of `range` become `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
}

/// `text` with `edits` made (they do not overlap).
pub fn apply(text: &str, edits: &[Edit]) -> String {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|e| e.range.start);
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for e in sorted {
        out.push_str(&text[at..e.range.start]);
        out.push_str(&e.text);
        at = e.range.end;
    }
    out.push_str(&text[at..]);
    out
}

/// Which entry: its key, and the line of its key (from 1) when two entries share it.
#[derive(Debug, Clone, Copy)]
pub struct At<'a> {
    pub key: &'a str,
    pub line: Option<u32>,
}

/// The entry `at` names, readable to its end.
fn find<'f>(file: &'f File, text: &str, at: At<'_>) -> Result<&'f Entry, String> {
    let same: Vec<&Entry> = file.entries().filter(|e| e.key.as_ref().is_some_and(|k| k.text == at.key)).collect();
    let line_of = |e: &Entry| e.key.as_ref().map(|k| file.position(text, k.span.start).line);
    let entry = match at.line {
        Some(line) => same.into_iter().find(|e| line_of(e) == Some(line)),
        None if same.len() > 1 => {
            return Err(format!("{} entries have the key `{}`: give the line of the one meant", same.len(), at.key));
        }
        None => same.into_iter().next(),
    };
    let entry = entry.ok_or_else(|| format!("no entry has the key `{}`", at.key))?;
    if let Some(error) = &entry.error {
        return Err(format!("the entry `{}` cannot be read to its end ({error}): correct it in the source first", at.key));
    }
    Ok(entry)
}

/// The keys of the file's entries.
fn keys(file: &File) -> HashSet<String> {
    file.entries().filter_map(|e| e.key.as_ref().map(|k| k.text.clone())).collect()
}

/// A field's value as written, for its box: the text inside its braces or quotes, or, for a number,
/// a macro or a concatenation (`raw`), the whole value (`jan # " 1"`).
pub fn written(text: &str, field: &Field) -> (String, bool) {
    match field.value.pieces.as_slice() {
        [p] if matches!(p.kind, PieceKind::Braced | PieceKind::Quoted) => (p.content.text(text).to_owned(), false),
        _ => (field.value.span.text(text).to_owned(), true),
    }
}

/// Whether the braces of `value` balance, as BibTeX counts them (a backslash does not escape one).
fn balanced(value: &str) -> bool {
    let mut depth = 0i32;
    for c in value.chars() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

fn check_value(value: &str) -> Result<(), String> {
    if balanced(value) { Ok(()) } else { Err("the braces of the value do not balance".to_owned()) }
}

/// A field name, a key or a type: what BibTeX reads as one.
fn check_name(what: &str, name: &str) -> Result<(), String> {
    let bad = |c: char| c.is_whitespace() || matches!(c, ',' | '{' | '}' | '(' | ')' | '"' | '#' | '%' | '\'' | '=' | '\\' | '~' | '@');
    if name.is_empty() {
        return Err(format!("the {what} is empty"));
    }
    if let Some(c) = name.chars().find(|c| bad(*c)) {
        return Err(format!("a {what} cannot hold `{c}`"));
    }
    Ok(())
}

fn check_type(ty: &str) -> Result<(), String> {
    if ty.is_empty() || !ty.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(format!("`{ty}` is not an entry type (letters only)"));
    }
    Ok(())
}

/// Whether `value` is a value as BibTeX writes it outside delimiters (`jan # " 1"`).
fn is_expression(value: &str) -> bool {
    let probe = format!("@misc{{k, f = {value}}}");
    let file = syntax::parse(&probe);
    let mut entries = file.entries();
    match (entries.next(), entries.next()) {
        (Some(e), None) => e.error.is_none() && e.fields.len() == 1 && e.fields[0].value.span.text(&probe) == value,
        _ => false,
    }
}

/// Whether `value` can stand between quotes: no `"` outside braces.
fn quote_safe(value: &str) -> bool {
    let mut depth = 0i32;
    for c in value.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            '"' if depth == 0 => return false,
            _ => {}
        }
    }
    true
}

/// The edit that makes `field`'s value `value`, keeping its delimiters.
fn replace_value(field: &Field, value: &str) -> Edit {
    let v = &field.value;
    match v.pieces.as_slice() {
        [p] if p.kind == PieceKind::Braced => Edit { range: p.content.range(), text: value.to_owned() },
        [p] if p.kind == PieceKind::Quoted && quote_safe(value) => Edit { range: p.content.range(), text: value.to_owned() },
        [p] if p.kind == PieceKind::Quoted => Edit { range: v.span.range(), text: format!("{{{value}}}") },
        pieces => {
            let digits = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
            let was_expression = pieces.len() > 1 || pieces.iter().any(|p| p.kind == PieceKind::Macro);
            if digits || (was_expression && is_expression(value)) {
                Edit { range: v.span.range(), text: value.to_owned() }
            } else {
                Edit { range: v.span.range(), text: format!("{{{value}}}") }
            }
        }
    }
}

/// The white space before byte `at` back to the previous other character, and where it starts.
fn space_before(text: &str, at: usize) -> (usize, &str) {
    let head = text[..at].trim_end();
    (head.len(), &text[head.len()..at])
}

/// The number of white-space bytes at `at`, and whether a comma follows them.
fn comma_after(text: &str, at: usize) -> (usize, bool) {
    let rest = &text[at..];
    let ws = rest.len() - rest.trim_start().len();
    (ws, rest[ws..].starts_with(','))
}

/// What goes between two fields: a line end and the indentation when the fields are on lines of
/// their own, else a space.
fn separator(space: &str) -> String {
    match space.rfind('\n') {
        Some(i) => format!("\n{}", &space[i + 1..]),
        None => " ".to_owned(),
    }
}

/// The edit that adds `name = {value}` after the entry's last field, as its fields are laid out.
fn insert_field(text: &str, entry: &Entry, name: &str, value: &str) -> Result<Edit, String> {
    let Some(key) = &entry.key else { return Err("the entry has no key".to_owned()) };
    let (anchor, sep, eq) = match entry.fields.last() {
        Some(last) => {
            let (_, space) = space_before(text, last.span.start);
            (last.span.end, separator(space), text[last.name.span.end..last.value.span.start].to_owned())
        }
        None => (key.span.end, "\n  ".to_owned(), " = ".to_owned()),
    };
    let item = format!("{name}{eq}{{{value}}}");
    let (ws, comma) = comma_after(text, anchor);
    Ok(if comma {
        let at = anchor + ws + 1;
        // A trailing comma stays one: the new field takes it.
        let trailing = entry.fields.last().is_some();
        Edit { range: at..at, text: if trailing { format!("{sep}{item},") } else { format!("{sep}{item}") } }
    } else {
        Edit { range: anchor..anchor, text: format!(",{sep}{item}") }
    })
}

/// The edits that remove a field: it, the white space before it and one comma.
fn remove_field(text: &str, field: &Field) -> Range<usize> {
    let (start, _) = space_before(text, field.span.start);
    let (ws, comma) = comma_after(text, field.span.end);
    if comma {
        start..field.span.end + ws + 1
    } else {
        // The last field without a trailing comma: the comma before it goes.
        let start = if text[..start].ends_with(',') { start - 1 } else { start };
        start..field.span.end
    }
}

/// Sets field `name` of an entry to `value`, written as typed; `None` removes it (every copy of a
/// repeated field). A field the entry lacks is added after its last.
pub fn set_field(text: &str, at: At<'_>, name: &str, value: Option<&str>) -> Result<Vec<Edit>, String> {
    check_name("field name", name)?;
    let file = syntax::parse(text);
    let entry = find(&file, text, at)?;
    let same: Vec<&Field> = entry.fields.iter().filter(|f| f.name_lower.eq_ignore_ascii_case(name)).collect();
    let Some(value) = value else {
        let mut ranges: Vec<Range<usize>> = same.iter().map(|f| remove_field(text, f)).collect();
        ranges.sort_by_key(|r| r.start);
        let mut merged: Vec<Range<usize>> = Vec::new();
        for r in ranges {
            match merged.last_mut() {
                Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
                _ => merged.push(r),
            }
        }
        return Ok(merged.into_iter().map(|range| Edit { range, text: String::new() }).collect());
    };
    check_value(value)?;
    // biber reads the last of a repeated field.
    Ok(vec![match same.last() {
        Some(field) => replace_value(field, value),
        None => insert_field(text, entry, name, value)?,
    }])
}

/// Changes an entry's type, in the case its type was written in (`article`, `Article`, `ARTICLE`).
pub fn set_type(text: &str, at: At<'_>, ty: &str) -> Result<Vec<Edit>, String> {
    check_type(ty)?;
    let file = syntax::parse(text);
    let entry = find(&file, text, at)?;
    let old = &entry.ty.text;
    let lower = ty.to_ascii_lowercase();
    let new = if old.chars().all(|c| c.is_ascii_uppercase()) {
        lower.to_ascii_uppercase()
    } else if old.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        let mut c = lower.chars();
        c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
    } else {
        lower
    };
    Ok(vec![Edit { range: entry.ty.span.range(), text: new }])
}

/// Changes an entry's key in the `.bib` text (its citations are [`citation_edits`] and
/// [`cross_reference_edits`]). A key another entry has is refused.
pub fn set_key(text: &str, at: At<'_>, to: &str) -> Result<Vec<Edit>, String> {
    check_name("key", to)?;
    let file = syntax::parse(text);
    let entry = find(&file, text, at)?;
    if to == at.key {
        return Ok(Vec::new());
    }
    if keys(&file).contains(to) {
        return Err(format!("another entry has the key `{to}`"));
    }
    let key = entry.key.as_ref().ok_or("the entry has no key")?;
    Ok(vec![Edit { range: key.span.range(), text: to.to_owned() }])
}

/// Gives entries new keys at once (`a` to `b` and `b` to `a` swap them): each entry `at` gets its
/// key. A key kept by an entry not renamed is refused.
pub fn rename_keys(text: &str, renames: &[(At<'_>, String)]) -> Result<Vec<Edit>, String> {
    let file = syntax::parse(text);
    let mut spans = Vec::new();
    for (at, to) in renames {
        check_name("key", to)?;
        let entry = find(&file, text, *at)?;
        let key = entry.key.as_ref().ok_or("the entry has no key")?;
        spans.push((key.span, to.clone()));
    }
    let renamed: HashSet<usize> = spans.iter().map(|(s, _)| s.start).collect();
    let kept: HashSet<&str> =
        file.entries().filter_map(|e| e.key.as_ref()).filter(|k| !renamed.contains(&k.span.start)).map(|k| k.text.as_str()).collect();
    let mut given = HashSet::new();
    for (_, to) in &spans {
        if kept.contains(to.as_str()) || !given.insert(to.as_str()) {
            return Err(format!("another entry has the key `{to}`"));
        }
    }
    Ok(spans.into_iter().map(|(span, text)| Edit { range: span.range(), text }).collect())
}

/// The edits that make the citations of `from` in LaTeX text cite `to`.
pub fn citation_edits(tex: &str, from: &str, to: &str) -> Vec<Edit> {
    citation_edits_many(tex, &HashMap::from([(from.to_owned(), to.to_owned())]))
}

/// The edits that make the citations of each key of `renames` in LaTeX text cite its new key, all
/// found in the text as it is (so `a` to `b` and `b` to `a` swap them).
pub fn citation_edits_many(tex: &str, renames: &HashMap<String, String>) -> Vec<Edit> {
    let starts: Vec<usize> = std::iter::once(0).chain(tex.match_indices('\n').map(|(i, _)| i + 1)).collect();
    let byte = |line: u32, column: usize| -> Option<usize> {
        let start = *starts.get(line as usize)?;
        let rest = &tex[start..];
        let end = rest.find('\n').unwrap_or(rest.len());
        Some(start + rest[..end].char_indices().nth(column).map_or(end, |(i, _)| i))
    };
    retex_lsp::scan::places(tex)
        .into_iter()
        .filter(|p| p.kind == retex_lsp::scan::Kind::Cite)
        .filter_map(|p| {
            let to = renames.get(&p.name)?;
            let range = byte(p.line, p.start)?..byte(p.line, p.end)?;
            (tex.get(range.clone()) == Some(p.name.as_str())).then(|| Edit { range, text: to.clone() })
        })
        .collect()
}

/// The fields that name other entries by key.
const CROSS_FIELDS: [&str; 4] = ["crossref", "xref", "xdata", "related"];

/// The edits that make the cross-references to `from` in `.bib` text (`crossref`, `xref`, `xdata`,
/// `related`, a list of keys for the last two) name `to`.
pub fn cross_reference_edits(text: &str, from: &str, to: &str) -> Vec<Edit> {
    cross_reference_edits_many(text, &HashMap::from([(from.to_owned(), to.to_owned())]))
}

/// [`cross_reference_edits`] for each key of `renames`, found in the text as it is.
pub fn cross_reference_edits_many(text: &str, renames: &HashMap<String, String>) -> Vec<Edit> {
    let file = syntax::parse(text);
    let mut out = Vec::new();
    for entry in file.entries().filter(|e| e.error.is_none()) {
        for field in entry.fields.iter().filter(|f| CROSS_FIELDS.contains(&f.name_lower.as_str())) {
            let [p] = field.value.pieces.as_slice() else { continue };
            if !matches!(p.kind, PieceKind::Braced | PieceKind::Quoted) {
                continue;
            }
            let content = p.content.text(text);
            let mut at = p.content.start;
            for item in content.split(',') {
                let lead = item.len() - item.trim_start().len();
                if let Some(to) = renames.get(item.trim()) {
                    let start = at + lead;
                    out.push(Edit { range: start..start + item.trim().len(), text: to.clone() });
                }
                at += item.len() + 1;
            }
        }
    }
    out
}

/// A key the file does not have: `base`, else `base` with a letter (`holt2004a`), else a number.
pub fn unique_key(taken: &HashSet<String>, base: &str) -> String {
    if !taken.contains(base) {
        return base.to_owned();
    }
    ('a'..='z').map(|c| format!("{base}{c}")).chain((2..).map(|n| format!("{base}{n}"))).find(|k| !taken.contains(k)).unwrap_or_default()
}

/// A key for a new reference: the first author's family name and the year (`holt2004`), folded to
/// ASCII, not one the file has.
pub fn suggest_key(text: &str, author: Option<&str>, year: Option<&str>) -> String {
    let family = author
        .and_then(|a| retex_bib::names::parse_list(&retex_bib::latex::decode(a)).ok())
        .and_then(|l| l.names.first().map(retex_bib::names::Name::family_name))
        .map(|f| retex_bib::latex::fold_key(&f).to_lowercase())
        .unwrap_or_default();
    let year: String = year.unwrap_or_default().chars().filter(char::is_ascii_digit).take(4).collect();
    let base = format!("{family}{year}");
    let base = if base.is_empty() { "ref".to_owned() } else { base };
    unique_key(&keys(&syntax::parse(text)), &base)
}

/// How the file lays out its entries: the indentation of fields, the `=` with its spaces, and
/// whether the last field has a comma after it; from its first entry with fields.
struct Style {
    indent: String,
    eq: String,
    trailing_comma: bool,
}

fn style(text: &str, file: &File) -> Style {
    let first = file.entries().find(|e| e.error.is_none() && !e.fields.is_empty());
    match first {
        Some(e) => {
            let f = &e.fields[0];
            let (_, space) = space_before(text, f.span.start);
            let indent = space.rfind('\n').map_or("  ", |i| &space[i + 1..]).to_owned();
            let last = &e.fields[e.fields.len() - 1];
            Style { indent, eq: text[f.name.span.end..f.value.span.start].to_owned(), trailing_comma: comma_after(text, last.span.end).1 }
        }
        None => Style { indent: "  ".to_owned(), eq: " = ".to_owned(), trailing_comma: true },
    }
}

/// The edit that puts `entries` (their text) after the entry `after`, or at the end of the file,
/// separated by blank lines.
fn insert_entries(text: &str, file: &File, after: Option<At<'_>>, entries: &str) -> Result<Edit, String> {
    if let Some(at) = after {
        let e = find(file, text, at)?;
        return Ok(Edit { range: e.span.end..e.span.end, text: format!("\n\n{entries}") });
    }
    let lead = if text.is_empty() || text.ends_with("\n\n") {
        ""
    } else if text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    Ok(Edit { range: text.len()..text.len(), text: format!("{lead}{entries}\n") })
}

/// Adds an entry of type `ty` with `key` and `fields` (values as written), laid out as the file's
/// entries are, after the entry `after` or at the end.
pub fn add(text: &str, after: Option<At<'_>>, ty: &str, key: &str, fields: &[(String, String)]) -> Result<Vec<Edit>, String> {
    add_many(text, after, &[NewEntry { ty: ty.to_owned(), key: key.to_owned(), fields: fields.to_vec() }])
}

/// An entry to add: its type, key and fields (values as written).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    pub ty: String,
    pub key: String,
    pub fields: Vec<(String, String)>,
}

/// Adds entries, in their order, laid out as the file's entries are, after the entry `after` or at
/// the end. A key the file or an earlier one has is refused.
pub fn add_many(text: &str, after: Option<At<'_>>, entries: &[NewEntry]) -> Result<Vec<Edit>, String> {
    let file = syntax::parse(text);
    let mut taken = keys(&file);
    let s = style(text, &file);
    let mut out = Vec::new();
    for e in entries {
        check_type(&e.ty)?;
        check_name("key", &e.key)?;
        if !taken.insert(e.key.clone()) {
            return Err(format!("another entry has the key `{}`", e.key));
        }
        for (name, value) in &e.fields {
            check_name("field name", name)?;
            check_value(value)?;
        }
        let mut entry = format!("@{}{{{},", e.ty.to_ascii_lowercase(), e.key);
        for (i, (name, value)) in e.fields.iter().enumerate() {
            let comma = if i + 1 < e.fields.len() || s.trailing_comma { "," } else { "" };
            entry.push_str(&format!("\n{}{name}{}{{{value}}}{comma}", s.indent, s.eq));
        }
        entry.push_str("\n}");
        out.push(entry);
    }
    if out.is_empty() {
        return Ok(Vec::new());
    }
    Ok(vec![insert_entries(text, &file, after, &out.join("\n\n"))?])
}

/// A copy of an entry, under a new key (its key with a letter), after it. The new key with the edit.
pub fn duplicate(text: &str, at: At<'_>) -> Result<(String, Vec<Edit>), String> {
    let file = syntax::parse(text);
    let entry = find(&file, text, at)?;
    let key = entry.key.as_ref().ok_or("the entry has no key")?;
    let new = unique_key(&keys(&file), &key.text);
    let copy = format!("{}{new}{}", &text[entry.span.start..key.span.start], &text[key.span.end..entry.span.end]);
    Ok((new, vec![Edit { range: entry.span.end..entry.span.end, text: format!("\n\n{copy}") }]))
}

/// Removes an entry with the white space after it (before it, for the file's last).
pub fn remove(text: &str, at: At<'_>) -> Result<Vec<Edit>, String> {
    let file = syntax::parse(text);
    let entry = find(&file, text, at)?;
    let (ws, _) = comma_after(text, entry.span.end);
    let end = entry.span.end + ws;
    Ok(vec![if end == text.len() {
        let (start, _) = space_before(text, entry.span.start);
        Edit { range: start..text.len(), text: if start == 0 { String::new() } else { "\n".to_owned() } }
    } else {
        Edit { range: entry.span.start..end, text: String::new() }
    }])
}

/// The keys of pasted entries: each as pasted, and as added.
pub type Renamed = Vec<(String, String)>;

/// Adds the entries of BibTeX text (`@article{…}`), after `after` or at the end; a key the file
/// has (or an earlier pasted entry) gets a letter. The keys as added, each with its pasted one.
pub fn paste(text: &str, after: Option<At<'_>>, pasted: &str) -> Result<(Renamed, Vec<Edit>), String> {
    let file = syntax::parse(text);
    let mut taken = keys(&file);
    let mut added = Vec::new();
    let mut entries = Vec::new();
    let read = syntax::parse(pasted);
    for e in read.entries().filter(|e| e.error.is_none()) {
        let Some(key) = &e.key else { continue };
        let new = unique_key(&taken, &key.text);
        taken.insert(new.clone());
        entries.push(format!("{}{new}{}", &pasted[e.span.start..key.span.start], &pasted[key.span.end..e.span.end]));
        added.push((key.text.clone(), new));
    }
    if entries.is_empty() {
        return Err("the text has no BibTeX entry that can be read".to_owned());
    }
    Ok((added, vec![insert_entries(text, &file, after, &entries.join("\n\n"))?]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIB: &str = "@article{lamport1978,\n  author = {Leslie Lamport},\n  title  = \"Time, Clocks\",\n  year   = 1978,\n  month  = jul,\n}\n\n@book{knuth1984,\n  title = {The {\\TeX}book}\n}\n";

    fn at(key: &str) -> At<'_> {
        At { key, line: None }
    }

    fn edited(text: &str, edits: Result<Vec<Edit>, String>) -> String {
        apply(text, &edits.unwrap_or_else(|e| panic!("{e}")))
    }

    #[test]
    fn a_value_changes_inside_its_delimiters_and_nothing_else_moves() {
        let out = edited(BIB, set_field(BIB, at("lamport1978"), "title", Some("Time, Clocks, and Order")));
        assert_eq!(out, BIB.replace("\"Time, Clocks\"", "\"Time, Clocks, and Order\""));
        let out = edited(BIB, set_field(BIB, at("lamport1978"), "AUTHOR", Some("L. Lamport")));
        assert_eq!(out, BIB.replace("{Leslie Lamport}", "{L. Lamport}"));
    }

    #[test]
    fn a_bare_value_stays_bare_while_it_can() {
        assert!(edited(BIB, set_field(BIB, at("lamport1978"), "year", Some("1979"))).contains("year   = 1979,"));
        assert!(edited(BIB, set_field(BIB, at("lamport1978"), "year", Some("in press"))).contains("year   = {in press},"));
        assert!(edited(BIB, set_field(BIB, at("lamport1978"), "month", Some("aug"))).contains("month  = aug,"));
        let quoted = edited(BIB, set_field(BIB, at("lamport1978"), "title", Some("A \"quoted\" word")));
        assert!(quoted.contains("title  = {A \"quoted\" word},"), "{quoted}");
    }

    #[test]
    fn a_new_field_follows_the_entrys_layout() {
        let out = edited(BIB, set_field(BIB, at("lamport1978"), "journal", Some("CACM")));
        assert!(out.contains("  month  = jul,\n  journal  = {CACM},\n}"), "the trailing comma and the `=` spacing: {out}");
        let out = edited(BIB, set_field(BIB, at("knuth1984"), "year", Some("1984")));
        assert!(out.contains("  title = {The {\\TeX}book},\n  year = {1984}\n}"), "no trailing comma: {out}");
        let bare = "@misc{x}\n";
        assert_eq!(edited(bare, set_field(bare, at("x"), "note", Some("n"))), "@misc{x,\n  note = {n}}\n");
    }

    #[test]
    fn a_removed_field_takes_its_comma_and_line() {
        let out = edited(BIB, set_field(BIB, at("lamport1978"), "title", None));
        assert!(out.starts_with("@article{lamport1978,\n  author = {Leslie Lamport},\n  year   = 1978,"), "{out}");
        let out = edited(BIB, set_field(BIB, at("knuth1984"), "title", None));
        assert!(out.ends_with("@book{knuth1984\n}\n"), "{out}");
        assert!(syntax::parse(&out).entries().all(|e| e.error.is_none()));
    }

    #[test]
    fn unbalanced_braces_and_bad_names_are_refused() {
        assert!(set_field(BIB, at("lamport1978"), "title", Some("A {b")).is_err());
        assert!(set_field(BIB, at("lamport1978"), "bad name", Some("x")).is_err());
        assert!(set_key(BIB, at("lamport1978"), "knuth1984").is_err(), "a key another entry has");
        assert!(set_key(BIB, at("lamport1978"), "with space").is_err());
        assert!(set_field(BIB, at("nobody"), "title", Some("x")).is_err());
    }

    #[test]
    fn an_entry_read_in_part_is_not_edited() {
        let broken = "@article{a, title = {T} year = 1}\n";
        assert!(set_field(broken, at("a"), "title", Some("U")).is_err());
    }

    #[test]
    fn the_type_keeps_its_case() {
        assert_eq!(edited(BIB, set_type(BIB, at("knuth1984"), "Misc")), BIB.replace("@book", "@misc"));
        let upper = "@BOOK{k, title = {T}}";
        assert_eq!(edited(upper, set_type(upper, at("k"), "article")), "@ARTICLE{k, title = {T}}");
    }

    #[test]
    fn a_renamed_key_changes_its_citations_and_cross_references() {
        let tex = "As \\cite{knuth1984, lamport1978} and \\citep[p.~2]{knuth1984}.\n";
        let out = apply(tex, &citation_edits(tex, "knuth1984", "knuth84"));
        assert_eq!(out, "As \\cite{knuth84, lamport1978} and \\citep[p.~2]{knuth84}.\n");
        let bib = "@inbook{part, crossref = {knuth1984}, related = {a, knuth1984}}\n";
        let out = apply(bib, &cross_reference_edits(bib, "knuth1984", "knuth84"));
        assert_eq!(out, "@inbook{part, crossref = {knuth84}, related = {a, knuth84}}\n");
    }

    #[test]
    fn a_new_entry_is_laid_out_as_the_files() {
        let fields = [("author".to_owned(), "Donald E. Knuth".to_owned()), ("year".to_owned(), "1986".to_owned())];
        let out = edited(BIB, add(BIB, Some(at("lamport1978")), "book", "knuth1986", &fields));
        assert!(out.contains("}\n\n@book{knuth1986,\n  author = {Donald E. Knuth},\n  year = {1986},\n}\n\n@book{knuth1984"), "{out}");
        let out = edited("", add("", None, "misc", "x", &[]));
        assert_eq!(out, "@misc{x,\n}\n");
        assert!(add(BIB, None, "misc", "knuth1984", &[]).is_err(), "a key the file has");
    }

    #[test]
    fn a_duplicate_and_a_pasted_entry_take_new_keys() {
        let (key, edits) = duplicate(BIB, at("knuth1984")).unwrap_or_default();
        assert_eq!(key, "knuth1984a");
        assert!(apply(BIB, &edits).ends_with("@book{knuth1984a,\n  title = {The {\\TeX}book}\n}\n"));
        let (keys, edits) = paste(BIB, None, "junk @misc{knuth1984, title = {Again}} @misc{new, note = {n}}").unwrap_or_default();
        assert_eq!(keys, [("knuth1984".to_owned(), "knuth1984a".to_owned()), ("new".to_owned(), "new".to_owned())]);
        let out = apply(BIB, &edits);
        assert!(out.ends_with("}\n\n@misc{knuth1984a, title = {Again}}\n\n@misc{new, note = {n}}\n"), "{out}");
        assert!(paste(BIB, None, "no entry here").is_err());
    }

    #[test]
    fn a_removed_entry_takes_the_space_after_it() {
        assert_eq!(edited(BIB, remove(BIB, at("lamport1978"))), BIB[BIB.find("@book").unwrap_or(0)..]);
        let out = edited(BIB, remove(BIB, at("knuth1984")));
        assert_eq!(out, &BIB[..BIB.find("\n\n@book").unwrap_or(0) + 1]);
    }

    #[test]
    fn two_entries_with_one_key_are_told_apart_by_line() {
        let twice = "@misc{k, note = {one}}\n@misc{k, note = {two}}\n";
        assert!(set_field(twice, at("k"), "note", Some("x")).is_err(), "which one is not said");
        let out = edited(twice, set_field(twice, At { key: "k", line: Some(2) }, "note", Some("x")));
        assert_eq!(out, "@misc{k, note = {one}}\n@misc{k, note = {x}}\n");
    }

    #[test]
    fn a_key_is_suggested_from_the_first_author_and_the_year() {
        assert_eq!(suggest_key(BIB, Some("Kurt G{\\\"o}del and A. N. Other"), Some("1931")), "godel1931");
        assert_eq!(suggest_key(BIB, Some("Donald E. Knuth"), Some("1984")), "knuth1984a");
        assert_eq!(suggest_key(BIB, None, None), "ref");
    }
}
