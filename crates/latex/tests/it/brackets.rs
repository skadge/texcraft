//! Brackets and their matches: `at` reads the bracket that the first `needle` of the text ends with.

use texcraft_latex::brackets::{Bracket, brackets};

/// What the source editor would show at that bracket: the text from it to its match (either way),
/// "unmatched", or nothing.
fn at(text: &str, needle: &str) -> Option<String> {
    shown(text, needle, &brackets(text, true))
}

fn shown(text: &str, needle: &str, all: &[Bracket]) -> Option<String> {
    let pos = text.find(needle).map(|p| p + needle.len() - 1)?;
    let b = all.iter().find(|b| b.at == pos)?;
    Some(b.mate.map_or("unmatched".to_owned(), |m| text[pos.min(m)..=pos.max(m)].to_owned()))
}

fn pair(s: &str) -> Option<String> {
    Some(s.to_owned())
}

fn unmatched() -> Option<String> {
    pair("unmatched")
}

#[test]
fn brackets_pair_both_ways_over_lines_and_nesting() {
    let text = "\\a{one [x] (y\n\n{z}) }\\b[2]";
    assert_eq!(at(text, "\\a{"), pair("{one [x] (y\n\n{z}) }"));
    assert_eq!(at(text, "{z}) }"), pair("{one [x] (y\n\n{z}) }"));
    assert_eq!(at(text, "{z})"), pair("(y\n\n{z})"));
    assert_eq!(at(text, "\\b["), pair("[2]"));
}

#[test]
fn a_missing_brace_or_bracket_is_told() {
    assert_eq!(at("\\emph{a \\textbf{b}", "\\emph{"), unmatched());
    assert_eq!(at("a} b", "a}"), unmatched());
    assert_eq!(at("$f((a+b)$ and (c)", "f("), unmatched());
    assert_eq!(at("$f((a+b)$ and (c)", "(("), pair("(a+b)"));
    assert_eq!(at("\\cite[p. 3{x}", "["), unmatched());
    assert_eq!(at("\\emph{(a} b)", "{("), unmatched());
}

#[test]
fn escaped_brackets_are_none_and_a_line_break_does_not_escape_one() {
    assert_eq!(at("\\{a} {b\\}}", "\\{"), None);
    assert_eq!(at("{b\\}}", "{"), pair("{b\\}}"));
    assert_eq!(at("a \\\\[2pt] b", "\\\\["), pair("[2pt]"));
    assert_eq!(at("\\[ [x] \\]", "\\["), None);
}

#[test]
fn intervals_pair_in_a_formula_and_are_never_called_unmatched() {
    assert_eq!(at("$x\\in[0,1)$, \\cite[a]{b}", "in["), pair("[0,1)"));
    assert_eq!(at("$f([0,1))$", "f("), pair("([0,1))"));
    assert_eq!(at("$x\\in[0,1)$ or $(0,1]$", "$("), pair("(0,1]"));
    for text in ["$]0,1[$", "$[0,1[$", "$]0,1]$", "the interval [0,1) is"] {
        for (i, _) in text.char_indices().filter(|(_, c)| "[]()".contains(*c)) {
            assert_eq!(at(text, &text[..=i]), None, "{text} at {i}");
        }
    }
}

#[test]
fn left_and_right_pair_whatever_the_delimiters() {
    assert_eq!(at("$\\left( [a \\right]$", "left("), pair("( [a \\right]"));
    assert_eq!(at("$f(\\left\\{ a \\right.)$", "f("), pair("(\\left\\{ a \\right.)"));
    assert_eq!(at("$\\left[ a \\right.$", "left["), None);
}

#[test]
fn brackets_that_stand_alone_are_not_called_unmatched() {
    for (text, needle) in [
        ("a) one\nb) two", "b)"),
        ("(see x) :)", ":)"),
        ("\\bigl{(} x", "{("),
        ("\\newcommand{\\op}{\\left(}", "left("),
        ("\\@ifnextchar[{\\a}{\\b}", "["),
        ("\\@ifnextchar ({\\a}{\\b}", "("),
        ("the `[' sign", "["),
    ] {
        assert_eq!(at(text, needle), None, "{text}");
    }
    assert_eq!(at("so $(a$ to $b)$", "$("), pair("(a$ to $b)"));
}

#[test]
fn comments_verbatim_text_and_addresses_do_not_disturb_the_brackets_around_them() {
    let text = "{a % }\n b} \\verb|{| \\begin{verbatim}\n({\n\\end{verbatim} {\\url{x%20y}}";
    assert_eq!(at(text, "{"), pair("{a % }\n b}"));
    assert_eq!(at(text, "% }"), None);
    assert_eq!(at(text, "|{"), None);
    assert_eq!(at(text, "({"), None);
    assert_eq!(at(text, " {"), pair("{\\url{x%20y}}"));
    // Commented-out code still shows its pairs, over its lines.
    assert_eq!(at("% \\a{b\n% c} d\nx", "a{"), pair("{b\n% c}"));
}

#[test]
fn a_formula_that_is_not_ended_does_not_change_the_text_after_it() {
    assert_eq!(at("costs $5 (now\n\n(see [a) b]", "(see ["), pair("[a) b]"));
    assert_eq!(at("\\a{$x} (b)", "a{"), pair("{$x}"));
}

#[test]
fn a_percent_sign_in_a_bib_file_is_text() {
    let text = "@a{k, title = {50% of (x)}}";
    assert_eq!(shown(text, "= {", &brackets(text, false)), pair("{50% of (x)}"));
}

/// No input panics or takes long, and each match is mutual.
#[test]
fn hostile_brackets_are_read() {
    let n = 50_000;
    for text in [
        "(".repeat(n) + &"]".repeat(n),
        "${".repeat(n),
        "[(".repeat(n) + &")".repeat(n),
        "$\\left".repeat(n),
        format!("${}{}", "\\left(".repeat(n), "\\right".repeat(n)),
        "}{$$\\(\\[\\begin{align}é\\verb".repeat(n / 10),
        "\\".to_owned(),
        "\\begin{verbatim}{".to_owned(),
        "\\verb|{".to_owned(),
        "\\url{%\\".to_owned(),
        "\\left".to_owned(),
    ] {
        let all = brackets(&text, true);
        for b in &all {
            if let Some(m) = b.mate {
                let back = all.binary_search_by_key(&m, |x| x.at).ok().and_then(|i| all[i].mate);
                assert_eq!(back, Some(b.at));
            }
        }
    }
}
