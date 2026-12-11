//! Word count (#141): what counts as a word and where, and a document counted through its
//! includes.

use std::collections::HashMap;
use std::sync::Arc;

use texcraft_latex::words::{Counts, Document, count, document};

fn of(text: &str) -> Counts {
    count(text, None)
}

fn doc(body: &str) -> String {
    format!("\\documentclass{{article}}\n\\usepackage{{amsmath}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
}

#[test]
fn commands_their_keys_and_comments_add_no_words() {
    let plain = of(&doc("Cats sleep a lot."));
    assert!(plain.text_words > 0);
    let marked = of(&doc("Cats sleep\\label{sec:cats-sleep} a lot \\cite{knuth84}\\ref{fig:one}. % a remark that is not read\n\\vspace{2cm}"));
    assert_eq!(marked, plain, "labels, citations, lengths and comments are not words");
}

#[test]
fn formulas_are_counted_not_their_contents() {
    let plain = of(&doc("Let it be so."));
    let with = of(&doc("Let $alpha + beta$ it be \\(x\\) so.\n\\[ y = mx + b \\]\n\\begin{equation} E = mc^2 \\end{equation}"));
    assert_eq!(with.words(), plain.words(), "a formula's contents are not words");
    assert_eq!(with.inline_formulas, 2);
    assert_eq!(with.displayed_formulas, 2);
}

#[test]
fn a_heading_s_title_counts_as_heading_words_not_text() {
    let c = of(&doc("\\section{Related work}\nSome text.\n\\subsection*{Details}\nMore."));
    assert_eq!(c.headings, 2);
    assert!(c.heading_words >= c.headings, "each heading's words count as heading words");
    let without = of(&doc("Some text.\nMore."));
    assert_eq!(c.text_words, without.text_words, "a heading's words are not the text's");
}

#[test]
fn a_short_title_for_the_contents_is_not_counted_again() {
    let long = of(&doc("\\section{A rather long title}"));
    let both = of(&doc("\\section[Short]{A rather long title}"));
    assert_eq!(both, long);
}

#[test]
fn captions_and_footnotes_have_their_own_count() {
    let plain = of(&doc("Body text here."));
    let noted = of(&doc("Body text here.\\footnote{A note with words.}"));
    assert!(noted.words() > plain.words(), "a footnote's words count");
    assert_eq!(noted.text_words, plain.text_words, "but not as the text's");
    assert!(noted.caption_words > 0);
    let figure = of(&doc(
        "Body text here.\n\\begin{figure}[htbp]\n\\includegraphics{cat.png}\n\\caption[Cat]{A sleeping cat.}\\label{fig:cat}\n\\end{figure}",
    ));
    assert_eq!(figure.floats, 1);
    assert_eq!(figure.text_words, plain.text_words, "a float's options, image and label are not words");
    assert!(figure.caption_words > 0, "a caption's words count");
}

#[test]
fn the_preamble_s_definitions_are_not_counted() {
    let text = "\\documentclass{article}\n\\newcommand{\\R}{$\\mathbb{R}$}\n\\usepackage{graphicx}\n\\begin{document}\nWords.\n\\end{document}\n";
    let c = of(text);
    assert_eq!(c.inline_formulas, 0);
    assert_eq!(c.words(), 1);
}

#[test]
fn a_passage_counts_what_starts_in_it() {
    let text = doc("One two three.\n\\section{Middle}\nFour five $x$ six.");
    let whole = of(&text);
    let start = text.find("Four").unwrap_or(0);
    let tail = count(&text, Some(start..text.len()));
    assert!(tail.words() > 0 && tail.words() < whole.words(), "a passage has fewer words than its file");
    assert_eq!(tail.headings, 0, "the heading is before the passage");
    assert_eq!(tail.inline_formulas, 1);
}

fn project(files: &[(&str, &str)]) -> Document {
    let map: HashMap<String, Arc<str>> = files.iter().map(|(p, t)| ((*p).to_owned(), Arc::from(*t))).collect();
    let read = |p: &str| map.get(p).cloned();
    let exists = |p: &str| map.contains_key(p);
    document("main.tex", &read, &exists)
}

#[test]
fn an_included_file_s_words_count_and_a_missing_one_is_named() {
    let alone = project(&[("main.tex", &doc("Opening words.\n\\input{chapters/one}"))]);
    assert_eq!(alone.not_counted, ["chapters/one"]);
    let both =
        project(&[("main.tex", &doc("Opening words.\n\\input{chapters/one}")), ("chapters/one.tex", "\\section{One}\nIncluded words here, $x$.\n")]);
    assert!(both.not_counted.is_empty());
    assert_eq!(both.files, ["main.tex", "chapters/one.tex"]);
    assert!(both.counts.text_words > alone.counts.text_words);
    assert_eq!(both.counts.headings, 1);
    assert_eq!(both.counts.inline_formulas, 1);
}

#[test]
fn a_file_that_includes_itself_is_counted_once() {
    let looped = project(&[("main.tex", &doc("Words.\n\\include{main}"))]);
    let single = project(&[("main.tex", &doc("Words."))]);
    assert_eq!(looped.counts, single.counts);
    assert_eq!(looped.not_counted, ["main"]);
}

#[test]
fn characters_are_counted_with_and_without_spaces_as_the_text_reads() {
    let plain = of(&doc("Cats sleep, a lot."));
    assert_eq!(plain.characters, "Catssleep,alot.".chars().count());
    assert_eq!(plain.characters_with_spaces, "Cats sleep, a lot.".chars().count());
    let wrapped = of(&doc("Cats   sleep,\n    a \\emph{lot}."));
    assert_eq!(wrapped, plain, "line breaks, indentation and markup change the characters");
}
