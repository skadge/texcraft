//! Highlighting a `.bib` file (#100): its structure, the LaTeX in its values, half-typed entries and
//! hostile input.

use texcraft_latex::{BibLexer, Kind, Token, lex_bib};

const BIB: &str = "Comments before.\n% and a percent line\n@Article{knuth84,\n  title = {The {\\TeX}book and {\\\"o}},\n  journal = acm # \" Journal\",\n  year = 1984,\n}\n\nbetween\n@string{acm = \"ACM\"}\n";

fn kind_at(tokens: &[Token], text: &str, needle: &str) -> Option<Kind> {
    let at = text.find(needle)?;
    tokens.iter().find(|t| t.range.contains(&at)).map(|t| t.kind)
}

/// The tokens tile `text`: in order, without gaps or overlaps, on character boundaries.
fn tiles(text: &str, tokens: &[Token]) -> Result<(), String> {
    let mut at = 0;
    for t in tokens {
        if t.range.start != at || t.range.is_empty() || !text.is_char_boundary(t.range.end) {
            return Err(format!("{t:?} after {at} in {text:?}"));
        }
        at = t.range.end;
    }
    if at == text.len() { Ok(()) } else { Err(format!("ends at {at} of {} in {text:?}", text.len())) }
}

#[test]
fn an_entrys_parts_differ_from_its_text_and_the_latex_in_values_stays_coloured() -> Result<(), String> {
    let tokens = lex_bib(BIB);
    tiles(BIB, &tokens)?;
    let ty = kind_at(&tokens, BIB, "@Article");
    let key = kind_at(&tokens, BIB, "knuth84");
    let field = kind_at(&tokens, BIB, "title");
    let plain = kind_at(&tokens, BIB, "book and");
    assert_eq!(plain, Some(Kind::Text));
    for (part, kind) in [("type", ty), ("key", key), ("field name", field)] {
        assert!(kind.is_some() && kind != plain, "the {part} is coloured as {kind:?}, like the value's text");
    }
    assert!(ty != key && key != field && ty != field, "the type, key and field name are not told apart: {ty:?} {key:?} {field:?}");
    assert_eq!(kind_at(&tokens, BIB, "\\TeX"), Some(Kind::Command), "a command in a value");
    assert_eq!(kind_at(&tokens, BIB, "\\\"o"), Some(Kind::Command), "an accent in a value");
    assert_eq!(kind_at(&tokens, BIB, "{\\TeX"), Some(Kind::Group), "a group in a value");
    assert!(kind_at(&tokens, BIB, "acm #") != plain, "a macro in a value is plain text");
    assert_eq!(kind_at(&tokens, BIB, "acm = "), kind_at(&tokens, BIB, "title"), "a @string's name is not coloured as a field's");
    Ok(())
}

#[test]
fn text_between_entries_is_a_comment() {
    let tokens = lex_bib(BIB);
    for outside in ["Comments before", "% and a percent", "between"] {
        assert_eq!(kind_at(&tokens, BIB, outside), Some(Kind::Comment), "{outside}");
    }
}

#[test]
fn a_half_typed_entry_keeps_its_colours_and_those_after_it() -> Result<(), String> {
    let entries = "@book{a,\n  title = {Done},\n}\n";
    for typed in [
        "@art",
        "@article{",
        "@article{smith",
        "@article{smith,\n  author = {Smith",
        "@article{smith,\n  author = {Smith},\n  jour\n}\n",
        "@article{smith,\n  author = {\\sc Smith},\n  title = \"Half\n",
    ] {
        let text = format!("{typed}\n{entries}");
        let tokens = lex_bib(&text);
        tiles(&text, &tokens)?;
        assert_eq!(kind_at(&tokens, &text, "@art"), Some(Kind::Command), "the type of {typed:?}");
        if typed.contains("smith") {
            assert_eq!(kind_at(&tokens, &text, "smith"), kind_at(&tokens, &text, "a,"), "the key of {typed:?}");
        }
        if typed.contains("author") {
            assert_eq!(kind_at(&tokens, &text, "author"), kind_at(&tokens, &text, "title = {Done"), "the field of {typed:?}");
        }
        if typed.contains("\\sc") {
            assert_eq!(kind_at(&tokens, &text, "\\sc"), Some(Kind::Command), "LaTeX in {typed:?}");
        }
        // The entry after it is read whole.
        assert_eq!(kind_at(&tokens, &text, "@book"), Some(Kind::Command), "after {typed:?}");
        assert!(kind_at(&tokens, &text, "a,") != Some(Kind::Text), "the next key after {typed:?}");
        assert_eq!(kind_at(&tokens, &text, "Done"), Some(Kind::Text), "the next value after {typed:?}");
    }
    Ok(())
}

#[test]
fn reading_again_after_edits_gives_what_reading_afresh_does() {
    let mut lexer = BibLexer::default();
    let mut text = BIB.to_owned();
    lexer.lex(&text);
    for (at, typed) in [(BIB.find("1984").unwrap_or(0), "{"), (0, "@misc{x,\n"), (BIB.len(), "@book{y, title = {\\sc A}}\n")] {
        text.insert_str(at, typed);
        assert_eq!(lexer.lex(&text), lex_bib(&text), "after typing {typed:?}");
    }
}

#[test]
fn hostile_input_is_tiled_without_panicking() -> Result<(), String> {
    let huge = "@article{k,\n  title = {{{{{{{{\\x é ".repeat(2000);
    let cases = [
        "",
        "@",
        "@@@",
        "@{",
        "@}",
        "@article{",
        "@article(k, t = {a}",
        "@article{k, t = {{{{",
        "@article{k, t = \"{\"}",
        "@article{k, t = }}}}",
        "@article{k, = , = # #}",
        "@string{",
        "@string{x = ",
        "@preamble{\"\\x",
        "@comment{ { }",
        "@article{é,ü={ñ\\",
        "\\\\\\{}%$$$",
        huge.as_str(),
    ];
    for text in cases {
        tiles(text, &lex_bib(text))?;
    }
    Ok(())
}
