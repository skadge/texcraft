//! Reflowing lines of source to a width (#123): what is joined and broken, and what is kept.

use texcraft_latex::reflow::reflow;

/// All of `text`'s lines reflowed to `width`, or the text when nothing changes.
fn all(text: &str, width: usize) -> String {
    let last = text.lines().count().saturating_sub(1);
    let tail = if text.ends_with('\n') { "\n" } else { "" };
    reflow(text, 0, last, width).map_or_else(|| text.to_owned(), |t| format!("{t}{tail}"))
}

fn longest(text: &str) -> usize {
    text.lines().map(|l| l.chars().count()).max().unwrap_or(0)
}

/// The words of `text`, whatever its line breaks.
fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

#[test]
fn a_paragraph_is_joined_and_broken_at_the_width_with_its_words_in_order() {
    let text = "The quick brown fox\njumps over\nthe lazy dog, and then it runs far away into the woods where nobody can find it.\n";
    let out = all(text, 30);
    assert!(longest(&out) <= 30, "{out}");
    assert_eq!(words(&out), words(text));
    assert!(out.lines().count() < text.lines().count() + 3, "{out}");
    assert_eq!(all(&out, 30), out, "reflowing twice changed it again");
}

#[test]
fn blank_lines_stay_and_none_are_made() {
    let text = "One two three four five six.\n\nSeven eight nine ten eleven twelve.\n";
    let out = all(text, 12);
    let blanks = |t: &str| t.lines().filter(|l| l.trim().is_empty()).count();
    assert_eq!(blanks(&out), blanks(text), "{out}");
    assert_eq!(out.split("\n\n").count(), 2, "{out}");
}

#[test]
fn continuation_lines_keep_the_first_lines_indentation() {
    let text = "    \\item One two three four five six seven eight nine ten\n";
    let out = all(text, 24);
    assert!(out.lines().count() > 1);
    assert!(out.lines().all(|l| l.starts_with("    ") && !l.starts_with("     ")), "{out}");
}

#[test]
fn nothing_is_joined_after_a_comment_nor_a_forced_break_and_comments_are_not_broken() {
    let text = "Some words here % a remark that is long enough to pass the width\nmore words\nA line\\\\\nnext line\n";
    let out = all(text, 20);
    assert!(out.contains("% a remark that is long enough to pass the width"), "the comment was broken: {out}");
    let after_comment = out.lines().skip_while(|l| !l.contains('%')).nth(1);
    assert_eq!(after_comment, Some("more words A line\\\\"), "{out}");
    assert!(out.lines().any(|l| l == "next line"), "a line was joined after a forced break: {out}");
}

#[test]
fn a_comment_right_after_a_word_stays_with_it() {
    let text = "alpha beta gamma%\ndelta\n";
    let out = all(text, 10);
    assert!(out.contains("gamma%"), "{out}");
    assert!(out.lines().any(|l| l == "delta"), "{out}");
}

#[test]
fn verbatim_math_and_tables_are_left_as_they_are() {
    let kept = "\\begin{verbatim}\nshort\nlines here\n\\end{verbatim}\n\\begin{equation}\na = b\n+ c\n\\end{equation}\n\\[\nx\n\\]\n\\begin{tabular}{ll}\na & b \\\\\n\\end{tabular}\n";
    assert_eq!(all(kept, 80), kept);
}

#[test]
fn verb_and_headings_and_lone_commands_keep_their_place() {
    let text = "\\section{Introduction}\nSee \\verb|a b c| here\nand there.\n\\label{sec:intro}\nMore.\n";
    let out = all(text, 80);
    assert!(out.starts_with("\\section{Introduction}\n"), "{out}");
    assert!(out.contains("See \\verb|a b c| here and there.\n"), "{out}");
    assert!(out.contains("\n\\label{sec:intro}\n"), "{out}");
    let narrow = all("See \\verb|a b c| here\n", 8);
    assert!(narrow.lines().any(|l| l == "\\verb|a b c|"), "\\verb was broken: {narrow}");
}

#[test]
fn items_start_runs_of_their_own() {
    let text = "\\begin{itemize}\n\\item One\ntwo\n\\item Three\n\\end{itemize}\n";
    assert_eq!(all(text, 80), "\\begin{itemize}\n\\item One two\n\\item Three\n\\end{itemize}\n");
}

#[test]
fn the_preamble_is_left_as_it_is() {
    let text = "\\documentclass{article}\n\\usepackage{a,\nb}\n\\begin{document}\nOne\ntwo\n\\end{document}\n";
    assert_eq!(all(text, 80), "\\documentclass{article}\n\\usepackage{a,\nb}\n\\begin{document}\nOne two\n\\end{document}\n");
}

#[test]
fn only_the_lines_asked_for_change() {
    let text = "a b\nc d\ne f\ng h\n";
    assert_eq!(reflow(text, 1, 2, 80), Some("c d e f".to_owned()));
    assert_eq!(reflow("a b\n", 0, 0, 80), None, "an unchanged line is reported as a change");
}

#[test]
fn awkward_lines_reflow_without_harm() {
    for text in
        ["\\", "\\verb", "\\verb|abc def", "\\verb*", "é% ü", "\\\\[", "\t\t x y z", "\\begin{", "\\end{x", "%", "a\r\nb\r\n", "\\[ \\]", "\\item"]
    {
        let out = all(text, 3);
        assert_eq!(words(&out).concat().replace(['\r'], ""), words(text).concat().replace(['\r'], ""), "{text:?} became {out:?}");
    }
}

#[test]
fn comment_lines_are_reflowed_each_new_line_a_comment() {
    // #190: a long comment line is broken, every piece a comment with the same lead; a comment's
    // blank line, a separator and a directive stay; the text after is not joined to it.
    let text = "% !TeX program = latex\n%%%%\n  %% one two three four five six seven eight nine ten\n  %% eleven\n  %\n% short\nText after.\n";
    let out = all(text, 24);
    assert!(longest(&out) <= 24, "{out}");
    let prose = |t: &str| words(t).into_iter().filter(|w| !w.starts_with('%')).map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(prose(&out), prose(text), "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[..2], ["% !TeX program = latex", "%%%%"]);
    assert!(lines[2..].iter().take_while(|l| l.starts_with("  %% ")).count() > 2, "the comment was not broken with its lead: {out}");
    assert!(lines.contains(&"  %") && lines.contains(&"% short") && lines.contains(&"Text after."), "{out}");
    assert_eq!(all(&out, 24), out, "reflowing twice changed it again");
}
