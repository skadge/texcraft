//! The view model: what each construct is shown as, and that everything keeps its source span.

use texcraft_latex::view::{Block, BlockKind, ChipKind, CommandKind, Inline, InlineKind, ListKind, NotePlace, Style, view};

const MAIN: &str = include_str!("../../../../examples/article/main.tex");

/// The paragraphs' inlines of `blocks`, flattened.
fn inlines(blocks: &[Block]) -> Vec<&Inline> {
    blocks.iter().filter_map(|b| if let BlockKind::Paragraph(p) = &b.kind { Some(p) } else { None }).flatten().collect()
}

/// The texts of the inlines with their styles.
fn texts(inlines: &[&Inline]) -> Vec<(String, Style)> {
    inlines.iter().filter_map(|i| if let InlineKind::Text { text, style } = &i.kind { Some((text.clone(), *style)) } else { None }).collect()
}

fn shown(text: &str) -> String {
    texts(&inlines(&view(text))).into_iter().map(|(t, _)| t).collect()
}

#[test]
fn a_document_maps_to_blocks_in_source_order() {
    let blocks = view(MAIN);
    let begin = MAIN.find("\\begin{document}").unwrap_or_default();
    assert!(matches!(blocks.first(), Some(Block { kind: BlockKind::Preamble, range }) if range.end == begin));
    let mut at = 0;
    for b in &blocks {
        assert!(b.range.start >= at && b.range.end <= MAIN.len(), "{b:?} out of order");
        at = b.range.end;
    }
    let Some(BlockKind::Title { title, author, .. }) = blocks.iter().map(|b| &b.kind).find(|k| matches!(k, BlockKind::Title { .. })) else {
        panic!("no title block")
    };
    assert!(!title.is_empty() && !author.is_empty());
    let headings: Vec<_> = blocks.iter().filter(|b| matches!(b.kind, BlockKind::Heading { .. })).collect();
    assert_eq!(headings.len(), 3);
    for h in headings {
        assert!(MAIN[h.range.clone()].starts_with("\\section"));
    }
    // Display formulas hold their math; the table is a grid with its caption and label.
    let formula = blocks.iter().find_map(|b| if let BlockKind::Formula { source, .. } = &b.kind { Some(&MAIN[source.clone()]) } else { None });
    assert!(formula.is_some_and(|f| f.contains("\\ddot\\theta") && !f.contains("\\begin")));
    let table = blocks.iter().find_map(|b| if let BlockKind::Table(t) = &b.kind { Some(t) } else { None });
    let Some(table) = table else { panic!("the table is not a grid") };
    assert_eq!((table.cells.len(), table.cells.iter().map(Vec::len).max()), (4, Some(3)));
    let float = table.float.as_ref();
    assert!(float.is_some_and(|f| !f.caption.is_empty() && !f.caption_above && f.label.is_some()));
}

#[test]
fn headings_follow_the_sectioning_levels() {
    let names = ["part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"];
    let text: String = names.iter().map(|n| format!("\\{n}*{{{n}}}\n")).collect();
    let levels: Vec<u8> = view(&text).iter().filter_map(|b| if let BlockKind::Heading { level, .. } = b.kind { Some(level) } else { None }).collect();
    assert_eq!(levels.len(), names.len());
    assert!(levels.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn styles_nest_and_their_commands_are_hidden() {
    let blocks = view("\\textbf{bold \\emph{both}} plain {\\itshape slanted}");
    let all = texts(&inlines(&blocks));
    let style_of = |word: &str| all.iter().find(|(t, _)| t.contains(word)).map(|(_, s)| *s);
    assert!(style_of("bold").is_some_and(|s| s.bold && !s.italic));
    assert!(style_of("both").is_some_and(|s| s.bold && s.italic));
    assert!(style_of("plain").is_some_and(|s| s == Style::default()));
    assert!(style_of("slanted").is_some_and(|s| s.italic));
    assert!(all.iter().all(|(t, _)| !t.contains('\\')));
}

#[test]
fn text_reads_as_typeset() {
    let out = shown("``Quoted'' and `single' -- en --- em,\n   spaced~out 50\\% \\& co. % a comment\nend");
    assert_eq!(out, "“Quoted” and ‘single’ – en — em, spaced\u{a0}out 50% & co. end");
    let blocks = view("one\n\ntwo\\\\three");
    assert_eq!(blocks.len(), 2, "a blank line ends a paragraph");
    assert!(inlines(&blocks).iter().any(|i| i.kind == InlineKind::LineBreak));
}

#[test]
fn references_citations_footnotes_and_links() {
    let text = "See~\\ref{sec:a}, \\cite[p.~2]{knuth}\\footnote{A \\emph{note}.} and \\href{https://example.org}{a site}.";
    let blocks = view(text);
    let all = inlines(&blocks);
    let chips: Vec<_> =
        all.iter().filter_map(|i| if let InlineKind::Chip { kind, key, .. } = &i.kind { Some((*kind, key.as_str())) } else { None }).collect();
    assert_eq!(chips, [(ChipKind::Reference, "sec:a"), (ChipKind::Citation, "knuth")]);
    assert!(all.iter().any(|i| matches!(&i.kind, InlineKind::Note { body: n, .. } if !n.is_empty())));
    assert!(all.iter().any(|i| matches!(&i.kind, InlineKind::Link { url, .. } if url == "https://example.org")));
}

#[test]
fn lists_and_figures() {
    let text = "\\begin{enumerate}\n\\item one\n\\item two\n  \\begin{itemize}\\item inner\\end{itemize}\n\\end{enumerate}";
    let blocks = view(text);
    let Some(BlockKind::List { kind: ListKind::Numbers, items }) = blocks.first().map(|b| &b.kind) else { panic!("{blocks:?}") };
    assert_eq!(items.len(), 2);
    assert!(items.iter().all(|i| text[i.range.clone()].starts_with("\\item")));
    assert!(items[1].blocks.iter().any(|b| matches!(b.kind, BlockKind::List { kind: ListKind::Bullets, .. })));

    let figure = "\\begin{figure}\\centering\\includegraphics[width=2cm]{bob}\\caption{The bob.}\\label{fig:bob}\\end{figure}";
    let Some(BlockKind::Figure { image: Some(image), caption, label: Some(_) }) = view(figure).first().map(|b| b.kind.clone()) else {
        panic!("no figure card")
    };
    assert_eq!((image.path.as_str(), image.options.as_str()), ("bob", "width=2cm"));
    assert!(!caption.is_empty());
    // A figure holding what the card cannot show stays as its source.
    let busy = "\\begin{figure}\\includegraphics{a}\\hfill\\includegraphics{b}\\end{figure}";
    assert!(matches!(view(busy).first(), Some(Block { kind: BlockKind::Source, range }) if range.len() == busy.len()));
}

#[test]
fn what_the_view_does_not_know_keeps_its_source() {
    let text = "Before \\foo{bar} after.\n\n\\begin{tikzpicture}\\draw (0,0);\\end{tikzpicture}";
    let blocks = view(text);
    let sources: Vec<&str> = inlines(&blocks)
        .iter()
        .filter(|i| matches!(i.kind, InlineKind::Source | InlineKind::Command { kind: CommandKind::Unknown, .. }))
        .map(|i| &text[i.range.clone()])
        .collect();
    assert_eq!(sources, ["\\foo{bar}"]);
    assert!(matches!(blocks.last(), Some(Block { kind: BlockKind::Source, range }) if text[range.clone()].starts_with("\\begin{tikzpicture}")));
}

#[test]
fn an_input_alone_is_the_file_in_place_and_one_in_a_sentence_stays_a_chip() {
    let blocks = view("\\section{Intro}\n\\input{sections/intro}\n\\include{b}\n\nText \\input{c} here.\n");
    let included: Vec<&str> =
        blocks.iter().filter_map(|b| if let BlockKind::Include { name, .. } = &b.kind { Some(name.as_str()) } else { None }).collect();
    assert_eq!(included, ["sections/intro", "b"]);
    assert!(inlines(&blocks).iter().any(|i| matches!(&i.kind, InlineKind::Chip { kind: ChipKind::File, key, .. } if key == "c")));
}

#[test]
fn a_theorem_shows_its_name_title_and_label_and_its_body_as_text() {
    let text = "\\newtheorem{thm}{Theorem}[section]\n\\newtheorem{lem}[thm]{Lemma}\n\\begin{document}\n\\begin{thm}[Pythagoras]\\label{t:p}\nThe \\emph{square}.\n\\end{thm}\n\\begin{lem} [Small] Easy.\\end{lem}\n\\begin{proof}Clear.\\end{proof}\n\\end{document}\n";
    let blocks = view(text);
    let theorems: Vec<_> = blocks
        .iter()
        .filter_map(|b| if let BlockKind::Theorem { kind, title, label, blocks } = &b.kind { Some((kind, title, label, blocks)) } else { None })
        .collect();
    assert_eq!(theorems.len(), 3, "{blocks:#?}");
    let (kind, title, label, body) = theorems[0];
    assert_eq!((kind.name.as_str(), kind.within.as_deref(), label.as_deref()), ("Theorem", Some("section"), Some("t:p")));
    assert!(matches!(&title[..], [Inline { kind: InlineKind::Text { text, .. }, .. }] if text == "Pythagoras"));
    assert!(texts(&inlines(body)).iter().any(|(t, s)| t == "square" && s.italic), "the body is formatted text");
    let (lemma, small, ..) = theorems[1];
    assert_eq!((lemma.counter.as_str(), lemma.within.as_deref()), ("thm", Some("section")), "a shared counter is reset as its owner is");
    assert!(
        matches!(&small[..], [Inline { kind: InlineKind::Text { text, .. }, .. }] if text == "Small"),
        "an undeclared optional argument is read too"
    );
    assert!(!theorems[2].0.numbered, "a proof has no number");
}

#[test]
fn an_elsarticle_front_matter_is_a_title_block_with_its_abstract_and_keywords() {
    // #44: it was shown as its source.
    let text = include_str!("../fixtures/frontmatter.tex");
    let blocks = view(text);
    let Some(fm) = blocks.iter().find_map(|b| if let BlockKind::FrontMatter(fm) = &b.kind { Some(fm) } else { None }) else {
        panic!("no front matter in {blocks:?}")
    };
    let words = |inlines: &[Inline]| texts(&inlines.iter().collect::<Vec<_>>()).into_iter().map(|(t, _)| t).collect::<String>();
    assert_eq!(words(&fm.title), "Scheduling Lighthouse Shifts by the Tides", "the note's mark is not the title's text");
    assert_eq!(fm.title_notes, ["t1"]);
    let names: Vec<String> = fm.authors.iter().map(|a| words(&a.name)).collect();
    assert_eq!(names, ["Ada Quill", "Bram Ostrander", "Cleo Marsh"]);
    assert_eq!(
        fm.authors.get(1).map(|a| (a.affiliations.clone(), a.notes.clone())),
        Some((vec!["harbour".into(), "tide".into()], vec!["fn1".into()]))
    );
    assert!(fm.authors.iter().all(|a| a.emails.len() == 1), "each author's e-mail is theirs");
    let places: Vec<String> = fm.affiliations.iter().map(|a| words(&a.text)).collect();
    assert_eq!(places, ["Harbour Institute, Port Example, Nowhere", "Tide Research Group, Example University"]);
    assert_eq!(fm.notes.len(), 3);
    // The text stands for its source: the title's words are where they are written.
    for i in &fm.title {
        if let InlineKind::Text { text: shown, .. } = &i.kind {
            assert_eq!(&text[i.range.clone()], shown.as_str());
        }
    }
    let containers: Vec<&str> =
        fm.blocks.iter().filter_map(|b| if let BlockKind::Container { name, .. } = &b.kind { Some(name.as_str()) } else { None }).collect();
    assert_eq!(containers, ["abstract", "keyword"]);
    assert!(!fm.blocks.iter().any(|b| matches!(b.kind, BlockKind::Source)), "something in it is still shown as source");
    let keywords = fm.blocks.iter().find_map(|b| match &b.kind {
        BlockKind::Container { name, blocks, .. } if name == "keyword" => Some(shown_blocks(blocks)),
        _ => None,
    });
    assert_eq!(keywords.as_deref(), Some("lighthouses · tides · scheduling"));
}

fn shown_blocks(blocks: &[Block]) -> String {
    texts(&inlines(blocks)).into_iter().map(|(t, _)| t).collect()
}

#[test]
fn accent_commands_show_their_letters() {
    // Found fixing #44: `S\'everin` showed as its source.
    assert_eq!(
        shown("S\\'everin, G\\\"odel, Fran\\c{c}ois, Fran\\c cois, cr\\^epe, Espa\\~na, {\\'e}t\\'{e}, na\\\"{\\i}ve, \\v{S}koda."),
        "Séverin, Gödel, François, François, crêpe, España, été, naïve, Škoda."
    );
    // An accent the view does not know on a letter stays as its source, as do the text's other
    // commands.
    let kept = view("x\\'q y");
    assert!(inlines(&kept).iter().any(|i| matches!(i.kind, InlineKind::Source | InlineKind::Command { kind: CommandKind::Unknown, .. })), "{kept:?}");
}

#[test]
fn every_author_of_the_title_shows() {
    // Found fixing #44: several `\author` commands showed only the last.
    let text = "\\title{T}\n\\author{Ada}\n\\author{Grace}\n\\begin{document}\n\\maketitle\n\\end{document}\n";
    let blocks = view(text);
    let Some(BlockKind::Title { author, .. }) = blocks.iter().map(|b| &b.kind).find(|k| matches!(k, BlockKind::Title { .. })) else {
        panic!("no title block")
    };
    let names: Vec<&str> =
        author.iter().filter_map(|i| if let InlineKind::Text { text, .. } = &i.kind { Some(text.as_str()) } else { None }).collect();
    assert_eq!(names, ["Ada", "Grace"]);
    assert!(author.iter().any(|i| matches!(i.kind, InlineKind::LineBreak)), "the authors are not on lines of their own");
    // The last `\title` is the one LaTeX prints.
    let retitled = view("\\title{Old}\n\\title{New}\n\\begin{document}\n\\maketitle\n\\end{document}\n");
    assert!(
        retitled.iter().any(|b| matches!(&b.kind, BlockKind::Title { title, .. } if matches!(title.as_slice(), [Inline { kind: InlineKind::Text { text, .. }, .. }] if text == "New"))),
        "{retitled:?}"
    );
}

#[test]
fn overlay_specifications_are_read_part_by_part() {
    use texcraft_latex::view::{OverlayPart, Slides, overlay_parts};
    assert_eq!(overlay_parts("3-"), Some(vec![OverlayPart { action: None, slides: vec![Slides::From(3)] }]));
    let both = overlay_parts("3-| alert@3").unwrap_or_default();
    assert_eq!(both.len(), 2);
    assert_eq!(both.get(1).and_then(|p| p.action.as_deref()), Some("alert"));
    assert_eq!(overlay_parts("1,3-4,-2").map(|p| p.iter().map(|p| p.slides.len()).sum::<usize>()), Some(3));
    assert_eq!(overlay_parts("+-").map(|p| p[0].slides.clone()), Some(vec![Slides::FromNext]));
    assert_eq!(overlay_parts("beamer:2"), None, "a mode is not read");
}

#[test]
fn a_letters_enclosures_and_copies_show_the_name_the_page_prints_before_them() {
    let text = "\\documentclass{letter}\\begin{document}\\begin{letter}{X}\\opening{Dear X,}\n\nText.\n\n\\encl{A plan}\n\\cc{Sam}\\end{letter}\\end{document}";
    let shown = everything(text, &view(text));
    assert!(shown.contains("encl: A plan"), "{shown}");
    assert!(shown.contains("cc: Sam"), "{shown}");
}

#[test]
fn the_main_files_macros_show_as_text_in_a_file_it_includes() {
    use std::sync::Arc;
    use texcraft_latex::view::{Declared, within};
    let main = "\\documentclass{article}\\newcommand{\\term}[1]{\\textbf{#1}}\\begin{document}\\input{part}\\end{document}";
    let part = "A \\term{kiln} fires clay.";
    let alone = view(part);
    assert!(everything(part, &alone).contains("\\term{"), "without the main file the call is its source");
    let declared = Arc::new(Declared::of(main));
    let blocks = within(Arc::clone(&declared), || view(part));
    let words = everything(part, &blocks);
    assert!(words.contains("kiln") && !words.contains("\\term"), "{words}");
    // Typed right after the macro's chip, text goes in its argument, as in the main file.
    let after_name = part.find("{kiln").unwrap_or_default();
    let at = within(declared, || texcraft_latex::edit::typing_point(part, after_name));
    assert_eq!(at, after_name + 1);
}

/// What every block shows, nested ones too: its text, and the source of what is shown as source.
fn everything(text: &str, blocks: &[Block]) -> String {
    let mut out = String::new();
    texcraft_latex::view::walk(blocks, &mut |b| {
        for i in texcraft_latex::view::inlines_of(b) {
            match &i.kind {
                InlineKind::Text { text, .. } => out.push_str(text),
                InlineKind::Source | InlineKind::Command { kind: CommandKind::Unknown, .. } => {
                    out.push_str(text.get(i.range.clone()).unwrap_or_default())
                }
                _ => {}
            }
        }
        out.push('\n');
    });
    out
}

/// Margin notes and endnotes are notes, as footnotes are, each with its text's bytes whatever
/// arguments come around it (#79).
#[test]
fn margin_notes_and_endnotes_are_notes_with_their_text() {
    let text = "A\\footnote{one} B\\marginpar[left]{two} C\\marginnote{three}[2mm] D\\sidenote[][1cm]{four} E\\endnote{five} F\\pagenote{six}.";
    let blocks = view(text);
    let notes: Vec<(NotePlace, &str)> = inlines(&blocks)
        .iter()
        .filter_map(|i| if let InlineKind::Note { place, text: inner, .. } = &i.kind { Some((*place, &text[inner.clone()])) } else { None })
        .collect();
    use NotePlace::{End, Foot, Margin};
    assert_eq!(notes, [(Foot, "one"), (Margin, "two"), (Margin, "three"), (Margin, "four"), (End, "five"), (End, "six")]);
    assert!(!shown(text).contains("marginpar") && !shown(text).contains("2mm"), "a note's markup shows: {}", shown(text));
}

/// The commands of a paragraph of `text`: their source, their text as words, and whether they are
/// calls shown through their definition.
fn commands(text: &str) -> Vec<(String, String, bool)> {
    inlines(&view(text))
        .iter()
        .filter_map(|i| match &i.kind {
            InlineKind::Command { text: inner, kind, .. } => {
                let words: String =
                    inner.iter().filter_map(|t| if let InlineKind::Text { text, .. } = &t.kind { Some(text.as_str()) } else { None }).collect();
                Some((text[i.range.clone()].to_owned(), words, *kind == CommandKind::Defined))
            }
            _ => None,
        })
        .collect()
}

/// Package commands that typeset their text as it is show it, whatever the settings (#117).
#[test]
fn a_packages_text_commands_show_their_text_without_options() {
    for text in ["A \\bname{word} here.", "A \\textls[12]{word} here.", "A \\foreignlanguage{french}{word} here.", "A \\textcolor{red}{word} here."] {
        assert_eq!(shown(text), "A word here.", "{text}");
        assert!(commands(text).is_empty(), "{text}: {:?}", commands(text));
    }
    assert_eq!(shown("He said \\enquote{yes}."), "He said \u{201c}yes\u{201d}.");
    let underlined = texts(&inlines(&view("An \\uline{important} word.")));
    assert!(underlined.iter().any(|(t, s)| t == "important" && s.underline), "{underlined:?}");
}

/// A command the view does not know keeps its text arguments for when the view hides commands,
/// its options left out; one known to take no text has none (#117).
#[test]
fn an_unknown_command_holds_the_text_of_its_arguments() {
    let found = commands("Set \\mycommand[x=1]{in}{place} here.");
    assert_eq!(found, [("\\mycommand[x=1]{in}{place}".to_owned(), "in place".to_owned(), false)]);
    for text in ["A \\fontspec{Some Font} b.", "A \\setlength{\\parindent}{0pt} b.", "A \\selectlanguage{french} b."] {
        let found = commands(text);
        assert!(found.len() == 1 && found.iter().all(|(_, words, _)| words.is_empty()), "{text}: {found:?}");
    }
    // The text after options that end in the middle of a run of text stays text.
    assert!(shown("A \\foo[b] c.").contains(" c."), "{}", shown("A \\foo[b] c."));
}

/// A call of a command the document defines with a simple body reads as its definition sets it:
/// the space between the arguments and the small capitals (#117).
#[test]
fn a_macro_with_a_simple_body_is_shown_through_its_definition() {
    let text = "\\newcommand{\\Author}[2]{#1 \\textsc{#2}}\n\\begin{document}\nBy \\Author{Ada}{Lovelace}.\n\\end{document}";
    let found = commands(text);
    assert_eq!(found, [("\\Author{Ada}{Lovelace}".to_owned(), "Ada Lovelace".to_owned(), true)]);
    let blocks = view(text);
    let call = inlines(&blocks).into_iter().find_map(|i| if let InlineKind::Command { text, .. } = &i.kind { Some(text) } else { None });
    let parts: Vec<(&str, bool)> = call
        .into_iter()
        .flatten()
        .filter_map(|i| if let InlineKind::Text { text, style } = &i.kind { Some((text.as_str(), style.small_caps)) } else { None })
        .collect();
    let lovelace = parts.iter().position(|p| *p == ("Lovelace", true));
    let ada = parts.iter().position(|p| *p == ("Ada", false));
    assert!(matches!((ada, lovelace), (Some(a), Some(l)) if a < l), "{parts:?}");
    // The arguments' text is the source's: it can be edited.
    let Some(ada) = call.into_iter().flatten().find(|i| matches!(&i.kind, InlineKind::Text { text, .. } if text == "Ada")) else { panic!("no Ada") };
    assert_eq!(&text[ada.range.clone()], "Ada");
    // A body the view cannot follow (its arguments in another order) keeps the chip.
    let swapped = "\\newcommand{\\Name}[2]{#2, #1}\n\\begin{document}\nBy \\Name{Ada}{Lovelace}.\n\\end{document}";
    assert!(commands(swapped).is_empty());
    assert!(inlines(&view(swapped)).iter().any(|i| matches!(&i.kind, InlineKind::Chip { kind: ChipKind::Macro, .. })));
}

/// What a paragraph of `text` reads as, the text active characters stand for included.
fn read(text: &str) -> String {
    let mut out = String::new();
    for i in inlines(&view(text)) {
        match &i.kind {
            InlineKind::Text { text, .. } => out.push_str(text),
            InlineKind::Command { text: inner, kind: CommandKind::Active, .. } => {
                inner.iter().for_each(|t| {
                    if let InlineKind::Text { text, .. } = &t.kind {
                        out.push_str(text)
                    }
                });
            }
            _ => {}
        }
    }
    out
}

/// A character the document makes stand for a no-break space reads as one, however it is defined
/// (#118); one standing for text reads as that text.
#[test]
fn active_characters_read_as_what_they_typeset() {
    let body = "\\begin{document}\na∴b\n\\end{document}";
    for preamble in [
        "\\let∴~",
        "\\let∴=~",
        "\\newunicodechar{∴}{~}",
        "\\DeclareUnicodeCharacter{2234}{~}",
        "\\catcode`\\∴=\\active\n\\def∴{~}",
        "{\\catcode`\\∴=\\active\\gdef∴{~}}",
    ] {
        let text = format!("\\documentclass{{article}}\n{preamble}\n{body}");
        assert_eq!(read(&text), "a\u{a0}b", "{preamble}");
        // It stands for its character's bytes.
        let active = inlines(&view(&text)).into_iter().find(|i| matches!(i.kind, InlineKind::Command { kind: CommandKind::Active, .. })).cloned();
        assert!(active.is_some_and(|i| text[i.range] == *"∴"), "{preamble}");
    }
    assert_eq!(read("\\newunicodechar{→}{-}\n\\begin{document}\na→b\n\\end{document}"), "a-b");
    // Without a definition, or with one the view cannot show, the character is itself.
    assert_eq!(read("\\begin{document}\na∴b\n\\end{document}"), "a∴b");
    assert_eq!(read("\\newunicodechar{→}{\\ensuremath{\\rightarrow}}\n\\begin{document}\na→b\n\\end{document}"), "a→b");
    // The main file's definitions hold in a file it includes.
    let main = "\\documentclass{article}\\let∴~\\begin{document}\\input{part}\\end{document}";
    let declared = std::sync::Arc::new(texcraft_latex::view::Declared::of(main));
    let part = "Before a∴b.";
    let blocks = texcraft_latex::view::within(declared, || view(part));
    assert!(
        texcraft_latex::view::inlines_of(blocks.first().unwrap_or(&Block { kind: BlockKind::Source, range: 0..0 }))
            .iter()
            .any(|i| matches!(i.kind, InlineKind::Command { kind: CommandKind::Active, .. }))
    );
}
