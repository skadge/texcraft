use texcraft_latex::edit::apply;
use texcraft_latex::slides::{self, Refusal, Target};

const TALK: &str = "\\documentclass[aspectratio=169]{beamer}\n\\begin{document}\n\n\\section{Start}\n\n% The first slide.\n\\begin{frame}{One}\nA.\n\\end{frame}\n\n\\begin{frame}{Two}\nB.\n\\end{frame} % kept\n\n\\section{End}\n\n\\begin{frame}{Three}\nC.\n\\end{frame}\n\n\\end{document}\n";

/// The frames' titles in order, and the sections' names, as the text reads.
fn order(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            l.strip_prefix("\\begin{frame}{").or_else(|| l.strip_prefix("\\section{")).map(|r| r.trim_end_matches('}').to_owned())
        })
        .collect()
}

fn moved(text: &str, title: &str, to: Target) -> String {
    let at = text.find(&format!("{{{title}}}")).unwrap_or(0);
    let placed = slides::move_frame(text, at, to);
    assert!(placed.is_ok(), "{title}: {placed:?}");
    let Ok(placed) = placed else { return String::new() };
    let after = apply(text, &placed.changes);
    assert!(after[placed.start..].starts_with(&format!("\\begin{{frame}}{{{title}}}")), "the start given is not the frame's: {after:?}");
    after
}

#[test]
fn a_frame_moves_over_the_next_with_the_comment_above_it_and_its_lines_kept() {
    let after = moved(TALK, "One", Target::Down);
    assert_eq!(order(&after), ["Start", "Two", "One", "End", "Three"]);
    // Its comment went with it, and the other frame's trailing one stayed on its line.
    assert!(after.contains("% The first slide.\n\\begin{frame}{One}"), "{after}");
    assert!(after.contains("\\end{frame} % kept\n"), "{after}");
    // Nothing was added or lost: the same lines, in another order.
    let mut a: Vec<&str> = TALK.lines().collect();
    let mut b: Vec<&str> = after.lines().collect();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
}

#[test]
fn moving_up_over_a_heading_puts_the_frame_at_the_end_of_the_section_before() {
    let after = moved(TALK, "Three", Target::Up);
    assert_eq!(order(&after), ["Start", "One", "Two", "Three", "End"]);
    // Frames stay a blank line apart, as they were.
    assert!(after.contains("\\end{frame} % kept\n\n\\begin{frame}{Three}"), "{after}");
}

#[test]
fn up_then_down_gives_the_text_back_byte_for_byte() {
    for title in ["One", "Two", "Three"] {
        for (first, back) in [(Target::Up, Target::Down), (Target::Down, Target::Up)] {
            let Ok(p) = slides::move_frame(TALK, TALK.find(&format!("{{{title}}}")).unwrap_or(0), first) else { continue };
            let there = apply(TALK, &p.changes);
            assert_eq!(moved(&there, title, back), TALK, "{title} {first:?}");
        }
    }
}

#[test]
fn a_frame_dropped_before_or_after_a_block_lands_there() {
    let end = TALK.find("\\section{End}").unwrap_or(0);
    assert_eq!(order(&moved(TALK, "One", Target::After(end))), ["Start", "Two", "End", "One", "Three"]);
    let three = TALK.find("\\begin{frame}{Three}").unwrap_or(0);
    assert_eq!(order(&moved(TALK, "One", Target::After(three))), ["Start", "Two", "End", "Three", "One"]);
    let start = TALK.find("\\section{Start}").unwrap_or(0);
    assert_eq!(order(&moved(TALK, "Three", Target::Before(start))), ["Three", "Start", "One", "Two", "End"]);
}

#[test]
fn a_frame_at_an_end_or_sharing_a_line_does_not_move() {
    let first = "\\begin{document}\n\\begin{frame}{A}\n\\end{frame}\n\\end{document}\n";
    assert_eq!(slides::move_frame(first, first.find("{A}").unwrap_or(0), Target::Up), Err(Refusal::AtEdge));
    let shared = "\\begin{document}\n\\begin{frame}{A}\n\\end{frame}\\begin{frame}{B}\n\\end{frame}\n\\end{document}\n";
    assert_eq!(slides::move_frame(shared, shared.find("{B}").unwrap_or(0), Target::Up), Err(Refusal::SharesLine));
    let text = "\\begin{document}\nWords {A}.\n\\end{document}\n";
    assert_eq!(slides::move_frame(text, text.find("{A}").unwrap_or(0), Target::Up), Err(Refusal::NoFrame));
}

#[test]
fn a_new_frame_goes_after_the_one_at_the_caret_with_the_caret_place_in_its_title() {
    let at = TALK.find("B.").unwrap_or(0);
    let placed = slides::new_frame(TALK, at, "");
    assert_eq!(placed.changes.len(), 1, "one insertion");
    let after = apply(TALK, &placed.changes);
    assert_eq!(order(&after), ["Start", "One", "Two", "", "End", "Three"]);
    let slot = slides::title_slot(&after, placed.start);
    assert!(slot.is_some_and(|s| after[..s].ends_with("\\begin{frame}{") && after[s..].starts_with('}')), "{after}");
    // A blank line on each side, as between the others; the rest as it was.
    assert!(after.contains("\\end{frame} % kept\n\n\\begin{frame}{}\n\n\\end{frame}\n\n\\section{End}"), "{after}");
    assert_eq!(slides::units(&after).iter().filter(|u| u.frame).count(), 4);
}

#[test]
fn a_new_frame_in_an_empty_body_or_after_a_heading() {
    let empty = "\\documentclass{beamer}\n\\begin{document}\n\\end{document}\n";
    let after = apply(empty, &slides::new_frame(empty, empty.find("\\end{document}").unwrap_or(0), "Hello").changes);
    assert!(after.contains("\\begin{document}\n\\begin{frame}{Hello}\n"), "{after}");
    let at = TALK.find("{End}").unwrap_or(0);
    let after = apply(TALK, &slides::new_frame(TALK, at, "X").changes);
    assert_eq!(order(&after), ["Start", "One", "Two", "End", "X", "Three"]);
}

#[test]
fn a_title_slot_is_found_after_overlays_and_options() {
    let text = "\\begin{frame}<2->[fragile]{T}\n\\end{frame}\n";
    assert!(slides::title_slot(text, 0).is_some_and(|s| &text[s..s + 1] == "T"));
    assert_eq!(slides::title_slot("\\begin{frame}\n\\frametitle{T}\n\\end{frame}", 0), None);
}

#[test]
fn the_aspect_ratio_is_the_class_options() {
    let wide = slides::aspect_ratio("\\documentclass[11pt,aspectratio=169]{beamer}\n").unwrap_or(0.0);
    let plain = slides::aspect_ratio("% \\documentclass[aspectratio=169]{beamer}\n\\documentclass{beamer}\n").unwrap_or(0.0);
    let tall = slides::aspect_ratio("\\documentclass[aspectratio=54]{beamer}\n").unwrap_or(0.0);
    assert!(wide > plain && plain > tall && tall > 1.0, "{wide} {plain} {tall}");
    assert_eq!(slides::aspect_ratio("\\documentclass{article}\n"), None);
}

/// Whether each top-level frame of `text` is said to be longer than its slide.
fn overfull_frames(text: &str) -> Vec<bool> {
    overfull_shaped(text, None)
}

/// [`overfull_frames`] with every image of that height over its width.
fn overfull_shaped(text: &str, shape: Option<f32>) -> Vec<bool> {
    let page = texcraft_latex::slides::page(text).unwrap_or_default();
    texcraft_latex::view::view(text)
        .iter()
        .filter_map(|b| match &b.kind {
            texcraft_latex::view::BlockKind::Container { name, titles, blocks } if name == "frame" => {
                Some(texcraft_latex::slides::overfull(text, blocks, !titles.is_empty(), &page, &|_| shape))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn the_built_in_decks_slides_fit_on_their_slides() {
    // Each builds to slides that hold all their content (checked in their PDFs).
    for deck in ["slides", "slides-dark", "slides-academic", "slides-bold", "slides-code"] {
        let path = format!("{}/../../templates/builtin/{deck}/main.tex", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let frames = overfull_frames(&text);
        assert!(frames.len() > 4, "{deck}: its frames were not found");
        assert!(frames.iter().all(|o| !o), "{deck}: a slide is said to be too long: {frames:?}");
    }
}

#[test]
fn a_slide_is_too_long_only_well_past_what_its_page_holds() {
    // beamer sets 16 one-line items on a 16:9 slide in 11pt, not 18.
    let frame = |n: usize, options: &str| {
        let items: String = (1..=n).map(|k| format!("\\item Item number {k}.\n")).collect();
        format!(
            "\\documentclass[{options}]{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}{{A title}}\n\\begin{{itemize}}\n{items}\\end{{itemize}}\n\\end{{frame}}\n\\end{{document}}\n"
        )
    };
    assert_eq!(overfull_frames(&frame(16, "aspectratio=169")), [false], "16 items fit");
    assert_eq!(overfull_frames(&frame(24, "aspectratio=169")), [true], "24 items do not");
    // A taller page, or a smaller size, holds more.
    assert_eq!(overfull_frames(&frame(19, "aspectratio=169")), [true]);
    assert_eq!(overfull_frames(&frame(19, "aspectratio=169,8pt")), [false], "a smaller text holds more");
    // Long paragraphs wrap at the text's width: in two columns they take more lines.
    let words = "A sentence long enough to wrap more than once in a column of half the slide's width. ".repeat(3);
    let paragraphs = |columns: bool| {
        let body = if columns {
            format!(
                "\\begin{{columns}}\n\\begin{{column}}{{0.3\\textwidth}}\n{words}\n\n{words}\n\n{words}\n\\end{{column}}\n\\begin{{column}}{{0.6\\textwidth}}\nx\n\\end{{column}}\n\\end{{columns}}\n"
            )
        } else {
            format!("{words}\n\n{words}\n\n{words}\n")
        };
        format!("\\documentclass[aspectratio=169]{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}{{T}}\n{body}\\end{{frame}}\n\\end{{document}}\n")
    };
    assert_eq!(overfull_frames(&paragraphs(false)), [false], "three paragraphs across the slide fit");
    assert_eq!(overfull_frames(&paragraphs(true)), [true], "the same in a narrow column does not");
}

/// A slide of a line, a figure of a square image `width` wide with a caption, and a line.
fn figure_slide(width: &str) -> String {
    format!(
        "\\documentclass[aspectratio=169]{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}{{Bla bla}}\nLa la la\n\n\\begin{{figure}}\n\\includegraphics[width={width}]{{bird}}\n\\caption{{Bird}}\n\\end{{figure}}\n\nEeeeet voila\n\\end{{frame}}\n\\end{{document}}\n"
    )
}

#[test]
fn a_figure_counts_as_tall_as_its_image_is_set() {
    // Built, the square image at 0.3\textwidth leaves the last line on the slide; at
    // 0.6\textwidth or across the slide it pushes it off.
    assert_eq!(overfull_shaped(&figure_slide("0.3\\textwidth"), Some(1.0)), [false], "a small picture fits");
    assert_eq!(overfull_shaped(&figure_slide("0.6\\textwidth"), Some(1.0)), [true], "a square across most of the slide does not");
    assert_eq!(overfull_shaped(&figure_slide("\\linewidth"), Some(1.0)), [true]);
    // A wide picture is not as tall.
    assert_eq!(overfull_shaped(&figure_slide("\\linewidth"), Some(0.3)), [false], "a wide picture fits");
    // Its height given, the shape does not matter; unknown, the picture is not said to overflow.
    assert_eq!(overfull_shaped(&figure_slide("\\linewidth,height=3cm"), None), [false]);
    assert_eq!(overfull_shaped(&figure_slide("\\linewidth"), None), [false], "a picture of unknown shape is guessed too tall");
    // A lone \includegraphics, as slides often have one.
    let lone = figure_slide("x").replace(
        "\\begin{figure}\n\\includegraphics[width=x]{bird}\n\\caption{Bird}\n\\end{figure}",
        "\\centering\\includegraphics[width=0.8\\textwidth]{bird}",
    );
    assert_eq!(overfull_shaped(&lone, Some(1.0)), [true], "{lone}");
    assert_eq!(overfull_shaped(&lone, Some(0.4)), [false], "{lone}");
}

#[test]
fn the_images_of_a_slide_are_named_for_their_shapes() {
    let text = figure_slide("0.3\\textwidth");
    let names: Vec<String> = texcraft_latex::view::view(&text)
        .iter()
        .flat_map(|b| match &b.kind {
            texcraft_latex::view::BlockKind::Container { blocks, .. } => slides::images(&text, blocks),
            _ => Vec::new(),
        })
        .collect();
    assert_eq!(names, ["bird"]);
}

/// The frames' hidden states, in order.
fn hidden(text: &str) -> Vec<bool> {
    slides::units(text).iter().filter(|u| u.frame).map(|u| u.hidden).collect()
}

#[test]
fn a_frame_is_hidden_by_an_overlay_of_zero_before_its_options_and_shown_again() {
    let text = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}[fragile]{A}\nx\n\\end{frame}\n\n\\begin{frame}\n\\frametitle{B}\n\\begin{itemize}\n\\item<2-> y\n\\end{itemize}\n\\end{frame}\n\\end{document}\n";
    assert_eq!(hidden(text), [false, false]);
    let hide = |text: &str, title: &str, on: bool| {
        let at = text.find(title).unwrap_or(0);
        let placed = slides::hide_frame(text, at, on);
        assert!(placed.is_ok(), "{placed:?}");
        placed.map(|p| apply(text, &p.changes)).unwrap_or_default()
    };
    let one = hide(text, "{A}", true);
    // Where beamer reads it: right after \begin{frame}, before the options (after them, the
    // build fails).
    assert!(one.contains("\\begin{frame}<0>[fragile]{A}"), "{one}");
    assert_eq!(hidden(&one), [true, false]);
    // The title is still found, and hiding again changes nothing.
    assert!(slides::title_slot(&one, one.find("\\begin{frame}<0>").unwrap_or(0)).is_some());
    assert_eq!(hide(&one, "{A}", true), one);
    let both = hide(&one, "B}", true);
    assert_eq!(hidden(&both), [true, true]);
    // Shown again, the text is as it was.
    assert_eq!(hide(&hide(&both, "{A}", false), "B}", false), text);
}

#[test]
fn a_frame_with_an_overlay_of_its_own_is_not_hidden_over_it() {
    let text = "\\begin{document}\n\\begin{frame}<2->{A}\nx\n\\end{frame}\n\\end{document}\n";
    assert_eq!(hidden(text), [false]);
    let refused = slides::hide_frame(text, text.find("{A}").unwrap_or(0), true);
    assert!(matches!(refused, Err(slides::HideRefusal::HasSpec(ref s)) if s == "2-"), "{refused:?}");
    // Showing it changes nothing.
    assert!(slides::hide_frame(text, text.find("{A}").unwrap_or(0), false).is_ok_and(|p| p.changes.is_empty()));
}

/// Issue #65: what is inserted from a slide (a table, a figure) goes in it, never after its
/// `\end{frame}`: after the block holding the caret, or after the title from the title or on an
/// empty slide.
#[test]
fn a_block_inserted_from_a_slide_goes_in_the_slide() {
    let deck = "\\documentclass{beamer}\n\\begin{document}\n\n\\begin{frame}{Results}\n  First point.\n\n  Second point.\n\\end{frame}\n\n\\begin{frame}<0>\n  \\frametitle{Named}\n  Text.\n\\end{frame}\n\n\\begin{frame}{Empty}\n\n\\end{frame}\n\n\\end{document}\n";
    // The frame holding `title`: from its `\begin` to its `\end`.
    let frame_of = |title: &str| {
        let start = deck.get(..deck.find(title).unwrap_or(0)).and_then(|s| s.rfind("\\begin{frame}")).unwrap_or(0);
        let end = deck.get(start..).and_then(|s| s.find("\\end{frame}")).map_or(deck.len(), |i| start + i);
        (start, end)
    };
    let inside = |at: usize, (start, end): (usize, usize), what: &str| {
        let point = texcraft_latex::edit::block_point(deck, at);
        assert!(start < point && point <= end, "{what}: the block goes at {point}, outside {start}..{end}");
        point
    };
    // In the title: after it, before the slide's first text.
    let results = frame_of("{Results}");
    let in_title = deck.find("Results").unwrap_or(0) + 2;
    let p = inside(in_title, results, "caret in the title");
    assert!(p < deck.find("First point").unwrap_or(0), "from the title, the block goes before the slide's text");
    // In the body: after the paragraph holding the caret, before the next.
    let in_first = deck.find("First point").unwrap_or(0) + 3;
    let p = inside(in_first, results, "caret in the first paragraph");
    assert!(p > in_first && p < deck.find("Second point").unwrap_or(0), "after the paragraph holding the caret");
    // In the last paragraph: still before `\end{frame}`.
    inside(deck.find("Second point").unwrap_or(0) + 3, results, "caret in the last paragraph");
    // A hidden slide whose title is `\frametitle`: after the title.
    let named = frame_of("Named");
    let p = inside(deck.find("Named").unwrap_or(0) + 1, named, "caret in a \\frametitle");
    assert!(p > deck.find("Named}").unwrap_or(0), "the block goes after the \\frametitle");
    // An empty slide.
    let empty = frame_of("{Empty}");
    inside(deck.find("Empty").unwrap_or(0) + 1, empty, "an empty slide");
}

/// What a frame's title point makes of the text: the figure on lines of its own in the slide, the
/// slide's text after it, the frame closed after both.
#[test]
fn a_figure_inserted_from_a_slides_title_is_set_between_the_title_and_the_text() {
    let deck = "\\begin{document}\n\\begin{frame}{T}\nText.\n\\end{frame}\n\\end{document}\n";
    let at = texcraft_latex::edit::block_point(deck, deck.find("{T}").unwrap_or(0) + 1);
    let mut out = deck.to_owned();
    out.insert_str(at, "\n\\begin{figure}\\end{figure}\n");
    let fig = out.find("\\begin{figure}").unwrap_or(0);
    assert!(out.find("{T}").unwrap_or(0) < fig && fig < out.find("Text.").unwrap_or(0), "{out}");
    assert!(out.find("\\end{figure}").unwrap_or(0) < out.find("\\end{frame}").unwrap_or(0), "{out}");
}

#[test]
fn an_end_of_document_in_a_code_sample_does_not_end_the_slides() {
    let sample = "\\begin{frame}[fragile]{Code}\n\\begin{verbatim}\n\\begin{document}\nHi.\n\\end{document}\n\\end{verbatim}\n\\end{frame}\n\n";
    let text = TALK.replacen("\\section{End}", &format!("{sample}\\section{{End}}"), 1);
    let frames = |t: &str| slides::units(t).iter().filter(|u| u.frame).count();
    assert_eq!(frames(&text), frames(TALK) + 1);
    // What follows the document's end is not a slide.
    let after = format!("{text}\\begin{{frame}}{{Gone}}\nX.\n\\end{{frame}}\n");
    assert_eq!(frames(&after), frames(&text));
}

#[test]
fn a_frame_in_a_group_with_its_settings_is_a_slide_that_hides_and_moves_with_them() {
    let group = "{\n\\setbeamertemplate{background}{%\n  \\includegraphics{hero.png}%\n}\n\\begin{frame}{Hero}\nH.\n\\end{frame}\n}\n\n";
    let text = TALK.replacen("\\section{End}", &format!("{group}\\section{{End}}"), 1);
    let units = slides::units(&text);
    let frames = || units.iter().filter(|u| u.frame);
    assert_eq!(frames().count(), 4);
    let hero = frames().find(|u| text[u.range.clone()].contains("{Hero}")).map(|u| u.range.start).unwrap_or(0);
    assert!(text[hero..].starts_with("{\n\\setbeamertemplate"), "the slide is not the whole group");
    // Its title is typed in its title, and hiding it marks its frame.
    let slot = slides::title_slot(&text, hero).unwrap_or(0);
    assert!(text[slot..].starts_with("Hero}"));
    let hidden = apply(&text, &slides::hide_frame(&text, hero, true).map(|p| p.changes).unwrap_or_default());
    assert!(hidden.contains("\\begin{frame}<0>{Hero}"), "{hidden}");
    assert!(slides::units(&hidden).iter().any(|u| u.hidden));
    // Moved up, its settings and its group go with it.
    let placed = slides::move_frame(&text, hero, Target::Up);
    let up = apply(&text, &placed.as_ref().map(|p| p.changes.clone()).unwrap_or_default());
    assert!(placed.is_ok_and(|p| up[p.start..].starts_with("{\n\\setbeamertemplate")), "the start given is not the group's");
    assert_eq!(order(&up), ["Start", "One", "Hero", "Two", "End", "Three"]);
    assert!(up.contains(&group.trim_end().to_owned()), "{up}");
}

/// The titles of the slides of `text`, in order ("" for an untitled one).
fn slide_titles(text: &str) -> Vec<String> {
    slides::units(text)
        .iter()
        .filter(|u| u.frame)
        .map(|u| slides::title_slot(text, u.range.start).map_or(String::new(), |a| text[a..].split('}').next().unwrap_or_default().to_owned()))
        .collect()
}

#[test]
fn markup_around_frames_keeps_every_slide_and_adds_none() {
    // Between two slides (issue #67), or in the preamble ("PRE:"): the slides after it keep their
    // numbers; what it holds of frames is a slide only when beamer sets it.
    let cases: &[(&str, &[&str])] = &[
        ("\\setbeamertemplate{footline}[frame number]", &[]),
        ("\\setbeamercolor{background canvas}{bg=black}", &[]),
        ("\\usebackgroundtemplate{\\includegraphics[width=\\paperwidth]{bg.png}}", &[]),
        ("\\setbeamertemplate{background}{%\n  \\begin{tikzpicture}[overlay]\\node{x};\\end{tikzpicture}%\n}", &[]),
        ("{\n\\setbeamertemplate{background}{}\n\\begin{frame}{G}\ng\n\\end{frame}\n}", &["G"]),
        ("\\begingroup\n\\setbeamertemplate{background}{}\n\\begin{frame}{G}\ng\n\\end{frame}\n\\endgroup", &["G"]),
        ("{\n\\setbeamercolor{normal text}{fg=red}\n\\begin{frame}{G1}\ng\n\\end{frame}\n\\begin{frame}{G2}\ng\n\\end{frame}\n}", &["G1", "G2"]),
        ("\\againframe<2>{alpha}", &[]),
        ("\\note{Remember this.}", &[]),
        ("\\appendix", &[]),
        ("\\AtBeginSection[]{\\begin{frame}{Outline}\\tableofcontents[currentsection]\\end{frame}}", &[]),
        ("\\mode<presentation>{\\setbeamertemplate{navigation symbols}{}}", &[]),
        ("\\iffalse\n\\begin{frame}{Off}\nx\n\\end{frame}\n\\fi", &[]),
        ("% \\begin{frame}{Commented}\n% \\end{frame}", &[]),
        ("% a { brace in a comment", &[]),
        ("% \\end{document}", &[]),
        ("\\pause", &[]),
        ("\\vspace{1em}", &[]),
        ("\\input{slides/part2}", &[]),
        ("\\begin{frame}[fragile]{Verb}\n\\verb|{|\n\\end{frame}", &["Verb"]),
        ("\\begin{frame}[fragile]{Code}\n\\begin{lstlisting}\n\\begin{frame}\n{ \\end{frame}\n\\end{lstlisting}\n\\end{frame}", &["Code"]),
        ("\\setbeamertemplate{headline}{\\hfill\\insertframenumber}", &[]),
        ("\\only<presentation>{\\setbeamertemplate{background}{}}", &[]),
        ("\\begin{frame}[label=alpha]{Labelled}\nl\n\\end{frame}", &["Labelled"]),
        ("\\begin{frame}[plain,noframenumbering]\n\\titlepage\n\\end{frame}", &[""]),
        ("\\begin{frame}<1-2>[t]{Spec}\na\n\\end{frame}", &["Spec"]),
        ("\\def\\foo{\\begin{frame}}", &[]),
        ("\\newcommand{\\mytitle}[1]{\\frametitle{#1}}", &[]),
        ("PRE:\\def\\foo{\\begin{frame}}", &[]),
        ("PRE:\\newenvironment{myframe}{\\begin{frame}}{\\end{frame}}", &[]),
        ("PRE:\\newenvironment{sframe}[1]{\\begin{frame}{#1}}{\\end{frame}}", &[]),
        ("PRE:\\AtBeginSection[]{\\begin{frame}\\tableofcontents\\end{frame}}", &[]),
        ("PRE:\\def\\bf{\\end{frame}}", &[]),
        ("\\def\\endit{\\end{frame}}", &[]),
    ];
    for (markup, inner) in cases {
        let (pre, between) = markup.strip_prefix("PRE:").map_or(("", *markup), |p| (p, ""));
        let text = format!(
            "\\documentclass{{beamer}}\n{pre}\n\\begin{{document}}\n\n\\begin{{frame}}{{A}}\na\n\\end{{frame}}\n\n{between}\n\n\\begin{{frame}}{{B}}\nb\n\\end{{frame}}\n\n\\begin{{frame}}{{C}}\nc\n\\end{{frame}}\n\n\\end{{document}}\n"
        );
        let mut expected = vec!["A"];
        expected.extend(inner.iter());
        expected.extend(["B", "C"]);
        assert_eq!(slide_titles(&text), expected, "{markup}");
    }
}

#[test]
fn frames_sharing_a_group_do_not_move_out_of_it() {
    let group = "{\n\\setbeamercolor{normal text}{fg=red}\n\\begin{frame}{G1}\ng\n\\end{frame}\n\n\\begin{frame}{G2}\ng\n\\end{frame}\n}\n\n";
    let text = TALK.replacen("\\section{End}", &format!("{group}\\section{{End}}"), 1);
    let at = text.find("{G2}").unwrap_or(0);
    assert_eq!(slides::move_frame(&text, at, Target::Up).err(), Some(Refusal::Shared), "a frame left its group");
}

const PAPER: &str = "\\documentclass{article}\n\\begin{document}\n\nFirst words.\n\n% The kiln.\n\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{kiln.png}\n  \\caption{A kiln.}\n\\end{figure}\n\nSecond words.\n\n\\section{Glazes}\n\nThird words.\n\n\\end{document}\n";

/// The paragraphs, the heading and the figure (`F`), as the text reads.
fn blocks(text: &str) -> Vec<&str> {
    text.lines()
        .filter_map(|l| match l {
            "\\begin{figure}[htbp]" => Some("F"),
            "First words." | "Second words." | "Third words." | "\\section{Glazes}" => Some(l),
            _ => None,
        })
        .collect()
}

#[test]
fn a_figure_dropped_between_blocks_lands_there_with_its_comment_and_comes_back_byte_for_byte() {
    let at = PAPER.find("\\includegraphics").unwrap_or(0);
    let third = PAPER.find("Third").unwrap_or(0);
    let placed = slides::move_figure(PAPER, at, Target::After(third));
    assert!(placed.is_ok(), "{placed:?}");
    let Ok(placed) = placed else { return };
    let there = apply(PAPER, &placed.changes);
    assert_eq!(blocks(&there), ["First words.", "Second words.", "\\section{Glazes}", "Third words.", "F"]);
    assert!(there.contains("% The kiln.\n\\begin{figure}"), "its comment stayed behind: {there}");
    assert!(there[placed.start..].starts_with("\\begin{figure}"), "the start given is not the figure's");
    let first = there.find("First").unwrap_or(0);
    let back = slides::move_figure(&there, placed.start, Target::After(first)).map(|p| apply(&there, &p.changes));
    assert_eq!(back.as_deref(), Ok(PAPER));
}

#[test]
fn only_a_top_level_figure_moves() {
    let first = PAPER.find("First").unwrap_or(0);
    assert_eq!(slides::move_figure(PAPER, first, Target::Down), Err(Refusal::NoFigure));
    let up = slides::move_figure(PAPER, PAPER.find("\\caption").unwrap_or(0), Target::Up).map(|p| apply(PAPER, &p.changes));
    assert_eq!(up.as_deref().map(blocks), Ok(vec!["F", "First words.", "Second words.", "\\section{Glazes}", "Third words."]));
}
