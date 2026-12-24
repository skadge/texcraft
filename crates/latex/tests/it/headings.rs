//! Headings with optional titles for the contents and the page header (issue #242): the outline,
//! the formatted view, the word count, the labels and the folds read the same ones.

use texcraft_latex::fold::{FoldKind, regions};
use texcraft_latex::view::{BlockKind, view};
use texcraft_latex::{edit, outline, refs, words};

/// One heading each, all titled "The real title".
const FORMS: &[&str] = &[
    "\\chapter{The real title}",
    "\\chapter[Contents]{The real title}",
    "\\chapter[Contents][Header]{The real title}",
    "\\chapter*[Contents][Header]{The real title}",
    "\\chapter *{The real title}",
    "\\chapter\n[Contents]\n{The real title}",
    "\\chapter % the long one\n  [Contents]% for the contents]\n  [Header]\n  % {not this}\n  {The real title}",
    "\\chapter[{Con]tents}][a {[} b]{The real title}",
    "\\chapter[See [1]][On $[0,1]$]{The real title}",
    "\\chapter[Over [0,1[][Header]{The real title}",
    "\\chapter[Où l’on apprend…][Où…]{The\\linebreak real \\emph{title}}",
    "\\chapter[Contents]{The\\\\real\\\\[2pt] \\textsc{title}}",
    "\\chapter[Contents][Header]{The real\n  title}",
];

#[test]
fn every_reader_of_headings_finds_the_title_in_braces() {
    for form in FORMS {
        let text = format!("Before.\n\n{form}\\label{{ch:x}}\n\nAfter.\n\n\\section{{Next}}\nLast.\n");
        let found: Vec<(u8, String, u32)> = outline(&text).into_iter().map(|h| (h.level, h.title, h.line)).collect();
        let next = text[..text.find("\\section").unwrap()].matches('\n').count() as u32;
        assert_eq!(found, [(1, "The real title".to_owned(), 2), (2, "Next".to_owned(), next)], "{text}");

        let labelled: Vec<bool> =
            view(&text).iter().filter_map(|b| if let BlockKind::Heading { label, .. } = &b.kind { Some(label.is_some()) } else { None }).collect();
        assert_eq!(labelled, [true, false], "the view's headings and their labels: {text}");

        let counts = words::count(&text, None);
        assert_eq!((counts.headings, counts.heading_words, counts.text_words), (2, 4, 3), "{text}");
        assert_eq!(refs::labels(&text).first().map(|l| l.what.as_str()), Some("The real title"), "{text}");
        let folds =
            regions(&text).into_iter().any(|r| r.start == 2 && matches!(&r.kind, FoldKind::Section { title, .. } if title == "The real title"));
        assert!(folds, "{text}");
    }
}

#[test]
fn a_heading_being_typed_does_not_take_the_next_ones() {
    for typed in [
        "\\section[Short",
        "\\section[Short][",
        "\\section[",
        "\\section",
        "\\section{",
        "\\section[a]",
        "\\section[{a]{b}",
        "costs $5",
        "\\begin{equation}",
    ] {
        for apart in ["\n", "\n\n"] {
            let text = format!("{typed}{apart}\\subsection[S][H]{{Next}}\nText with [1] and ]{{x}}.\n");
            let titles: Vec<String> = outline(&text).into_iter().map(|h| h.title).collect();
            assert_eq!(titles, ["Next"], "{text}");
        }
    }
    // The view, too, reads on after the bracket left open.
    let blocks = view("\\section[Short\n\nA paragraph.\n\n\\section[S][H]{Next}\n");
    assert_eq!(blocks.iter().filter(|b| matches!(b.kind, BlockKind::Heading { .. })).count(), 1);
    // Arguments end at a blank line, and what is commented out or verbatim is no heading.
    assert!(outline("\\section[a]\n\n{b}\n% \\section[a][b]{c}\n\\begin{verbatim}\n\\section[a]{b}\n\\end{verbatim}\n").is_empty());
}

#[test]
fn editing_a_title_keeps_the_optional_ones() {
    let text = "\\chapter\n[Contents]% x\n[Header]\n{Title}\n\nText.";
    let blocks = view(text);
    let Some(BlockKind::Heading { content, .. }) = blocks.first().map(|b| &b.kind) else { panic!("no heading: {blocks:?}") };
    let shown = content.first().map(|i| i.range.start..content.last().map_or(0, |l| l.range.end)).unwrap_or_default();
    assert_eq!(&text[shown.clone()], "Title", "only the title is there to edit");
    let level = edit::apply(text, &edit::set_heading(text, shown.start + 1, "section").unwrap_or_default());
    assert_eq!(level, text.replace("\\chapter", "\\section"));
    let after = edit::enter(text, shown.end).map(|e| edit::apply(text, &e.changes)).unwrap_or_default();
    assert!(after.starts_with("\\chapter\n[Contents]% x\n[Header]\n{Title}\n\n"), "{after}");
    let bold = edit::apply(text, &edit::toggle_style(text, std::slice::from_ref(&shown), "textbf"));
    assert_eq!(bold, text.replace("Title", "\\textbf{Title}"));
    // The title deleted: the heading stays, empty, for the next one typed.
    let gone = edit::deletion(text, vec![shown.clone()], shown);
    let changes: Vec<edit::Change> = gone.into_iter().map(|range| edit::Change { range, text: String::new() }).collect();
    assert_eq!(edit::apply(text, &changes), text.replace("Title", ""));
}
