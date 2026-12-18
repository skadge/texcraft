use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

/// Ctrl+double-click (Cmd on a Mac) at `at`: a plain double-click selects a word (#38).
fn double_click(harness: &mut Harness<'_, App>, at: egui::Pos2) {
    // Long enough after the last click not to make a triple-click of it.
    for _ in 0..30 {
        harness.step();
    }
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
    harness.event(egui::Event::PointerMoved(at));
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::COMMAND });
            harness.step();
        }
    }
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    // The line reached flashes for a moment: step rather than wait for it to settle.
    harness.run_steps(5);
}

#[test]
fn the_formatted_view_shows_headings_without_their_commands_and_goes_back_to_their_source() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "Some \\textbf{bold} text.\n\n\\section{Methods}\nMore.\n"})).unwrap();
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    // Steps short enough for two clicks to make a double-click.
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    // The heading shows its number, as the PDF does.
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Heading, "1\u{2002}Methods").is_none(), "shown formatted before asking");
    harness.get_by_label("Formatted").click();
    harness.run();
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Heading, "1\u{2002}Methods").is_some(), "no heading named 1 Methods");
    assert!(harness.query_by_label_contains("\\section").is_none(), "the command shows in the formatted view");
    assert!(harness.query_by_label("main.tex source").is_none(), "the source is still shown");

    let at = harness.get_by_role_and_label(egui::accesskit::Role::Heading, "1\u{2002}Methods").rect().center();
    double_click(&mut harness, at);
    assert!(harness.query_by_label("main.tex source").is_some(), "a Ctrl+double-click did not go back to the source");
    // The caret is at the heading's command, on the third line.
    assert!(harness.query_by_label_contains("Ln 3,").is_some(), "the caret is not at the heading");
}

#[test]
fn a_formula_is_drawn_typeset_once_retex_has_typeset_it() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let text = "\\documentclass{article}\n\\begin{document}\nInline $x^2$ here.\n\\[ \\frac{a}{b} \\]\nBad $\\nosuchmacro$.\n\\end{document}\n";
    s.execute("file.write", &json!({"path": "main.tex", "text": text})).unwrap();
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run_steps(3);
    harness.get_by_label("Formatted").click();
    harness.run_steps(3);
    // Until it is typeset, the formula shows as its source.
    let image = |h: &Harness<'_, App>| h.query_by_role_and_label(egui::accesskit::Role::Image, "\\frac{a}{b}").is_some();
    let started = std::time::Instant::now();
    while !image(&harness) && started.elapsed() < std::time::Duration::from_secs(120) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        harness.run_steps(2);
    }
    assert!(image(&harness), "the display formula was not drawn typeset");
    assert!(harness.query_by_role_and_label(egui::accesskit::Role::Paragraph, "Inline x^2 here.").is_some(), "the paragraph's name lost its formula");
}

fn formatted_of(main: &str) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": main})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut harness = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    harness.run();
    harness.get_by_label("Formatted").click();
    harness.run();
    harness
}

#[test]
fn what_the_pdf_names_shows_in_the_documents_class_and_language() {
    let report = "\\documentclass{report}\n\\usepackage[french]{babel}\n\\begin{document}\n\\tableofcontents\n\n\\begin{thebibliography}{9}\n\\bibitem{k} Knuth.\n\\end{thebibliography}\n\\end{document}\n";
    let h = formatted_of(report);
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Heading, "Bibliographie").is_some(),
        "a French report's bibliography is not headed Bibliographie"
    );
    assert!(h.query_by_label_contains("Table des matières").is_some(), "the table of contents is not named in French");
    let article = report.replace("{report}", "{article}").replace("\\usepackage[french]{babel}\n", "");
    let h = formatted_of(&article);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Heading, "References").is_some(), "an article's bibliography is not headed References");
    assert!(h.query_by_label("Bibliographie").is_none());
}

#[test]
fn a_slides_overlays_say_when_they_show() {
    let talk = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{Plan}\n\\begin{itemize}\n\\item<2-> Second.\n\\item<3-| alert@3> Third.\n\\end{itemize}\n\\end{frame}\n\\end{document}\n";
    let h = formatted_of(talk);
    assert!(h.query_by_label_contains("From slide 2").is_some(), "the overlay <2-> does not read as From slide 2");
    assert!(h.query_by_label_contains("Slide 3: alert").is_some(), "the alert on slide 3 does not say so");
}

#[test]
fn a_title_block_with_a_date_alone_shows_the_date_and_no_title_chip() {
    let h = formatted_of("\\documentclass{article}\n\\begin{document}\n\\date{Spring}\n\\maketitle\n\nText.\n\\end{document}\n");
    assert!(h.query_by_label_contains("Spring").is_some(), "the date does not show");
    assert!(h.query_by_label("Title").is_none(), "a title block with a date shows the chip of an empty one");
}

/// The rect of the line of the formatted view that reads `words`.
fn line_of(h: &Harness<'_, App>, words: &str) -> Option<egui::Rect> {
    crate::support::view_lines(h, "main.tex formatted").into_iter().find(|(_, _, v)| v.contains(words)).map(|(_, r, _)| r)
}

#[test]
fn a_talks_title_page_shows_its_subtitle_and_institute_where_the_slide_does() {
    let talk = "\\documentclass{beamer}\n\\title{Kilns}\n\\subtitle{A survey}\n\\author{Ann}\n\\institute{Clay School}\n\\date{May}\n\\begin{document}\n\\begin{frame}\n\\titlepage\n\\end{frame}\n\\end{document}\n";
    let h = formatted_of(talk);
    let rows: Vec<Option<f32>> = ["Kilns", "A survey", "Ann", "Clay School", "May"].iter().map(|w| line_of(&h, w).map(|r| r.top())).collect();
    assert!(rows.iter().all(Option::is_some), "a part of the title page does not show: {rows:?}");
    assert!(rows.windows(2).all(|w| w[0] < w[1]), "the title page's parts are not in the slide's order: {rows:?}");
    assert!(h.query_by_label_contains("\\subtitle").is_none() && h.query_by_label_contains("\\institute").is_none(), "their commands show");
}

#[test]
fn a_letter_shows_the_senders_address_at_the_right_and_the_signature_under_the_closing() {
    let letter = "\\documentclass{letter}\n\\signature{Ann Potter}\n\\address{1 Kiln Lane}\n\\begin{document}\n\\begin{letter}{Sam Clay}\n\\opening{Dear Sam,}\n\nThe glaze is ready.\n\n\\closing{Yours,}\n\\end{letter}\n\\end{document}\n";
    let h = formatted_of(letter);
    let (Some(address), Some(recipient)) = (line_of(&h, "1 Kiln Lane"), line_of(&h, "Sam Clay")) else {
        panic!("the sender's or the recipient's address does not show")
    };
    assert!(
        address.top() < recipient.top() && address.left() > recipient.right(),
        "the sender's address is not above at the right: {address:?}, {recipient:?}"
    );
    // On the line after the closing's.
    assert!(line_of(&h, "Yours,\nAnn Potter").is_some(), "the signature does not show under the closing");
}

#[test]
fn a_numbered_list_in_a_bulleted_one_is_numbered_as_a_first_level_and_its_marks_are_read() {
    // LaTeX counts the levels of each kind of list apart: it was shown "(a)", one level down.
    let doc = "\\begin{itemize}\n\\item Tools:\n\\begin{enumerate}\n\\item Kiln.\n\\item Wheel.\n\\end{enumerate}\n\\end{itemize}\n";
    let h = formatted_of(doc);
    let marks: Vec<String> = h.query_all_by_role(egui::accesskit::Role::ListMarker).filter_map(|n| n.accesskit_node().label()).collect();
    assert!(marks.ends_with(&["1.".to_owned(), "2.".to_owned()]) && marks.len() == 3, "the marks read {marks:?}");
}

#[test]
fn a_typeset_formula_a_paragraph_starts_with_takes_its_width() {
    // The space held for a typeset formula was laid before its glyph, which a line's first glyph
    // does not get: a paragraph that starts with a formula drew it left of the text, over nothing,
    // and the words after it came under it.
    let text = "\\documentclass{article}\n\\begin{document}\n$a + b + c + d + e + f + g + h + i + j$ and more.\n\nSo $a + b + c + d + e + f + g + h + i + j$ and more.\n\n\\[ y \\]\n\\end{document}\n";
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": text})).unwrap();
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(3);
    h.get_by_label("Formatted").click();
    h.run_steps(3);
    // The display formula drawn typeset: the batch with the inline ones is done.
    let typeset = |h: &Harness<'_, App>| h.query_by_role_and_label(egui::accesskit::Role::Image, "y").is_some();
    let started = std::time::Instant::now();
    while !typeset(&h) && started.elapsed() < std::time::Duration::from_secs(120) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(2);
    }
    assert!(typeset(&h), "the formulas were not typeset");
    h.run_steps(2);
    let lines = crate::support::view_lines(&h, "main.tex formatted");
    let width = |starts: bool| lines.iter().find(|(_, _, v)| v.ends_with("and more.") && v.starts_with("So") != starts).map(|(_, r, _)| r.width());
    let (Some(first), Some(within)) = (width(true), width(false)) else { panic!("the paragraphs are not shown") };
    // The same formula and words, one word more: nearly as wide.
    assert!(first > within * 0.9 && first < within, "a formula first is {first} wide, after a word {within}");
}

#[test]
fn a_right_aligned_cell_ending_in_a_typeset_formula_stays_in_its_column() {
    // A row is aligned without the spaces at its ends, and a formula's place was held by spaces:
    // it stood out of its cell, over the next column.
    let text = "\\documentclass{article}\n\\begin{document}\n\\begin{tabular}{rl}\nLayers $2^n + 1$ & Thickness \\\\\n\\end{tabular}\n\n\\[ y \\]\n\\end{document}\n";
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": text})).unwrap();
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(3);
    h.get_by_label("Formatted").click();
    h.run_steps(3);
    let typeset = |h: &Harness<'_, App>| h.query_by_role_and_label(egui::accesskit::Role::Image, "y").is_some();
    let started = std::time::Instant::now();
    while !typeset(&h) && started.elapsed() < std::time::Duration::from_secs(120) {
        std::thread::sleep(std::time::Duration::from_millis(50));
        h.run_steps(2);
    }
    assert!(typeset(&h), "the formulas were not typeset");
    h.run_steps(2);
    let (Some(left), Some(right)) = (line_of(&h, "Layers"), line_of(&h, "Thickness")) else { panic!("the cells are not shown") };
    assert!(left.right() <= right.left(), "the first cell's text, to {}, runs into the next from {}", left.right(), right.left());
}

/// #91: a right-click on a word opens the text's context menu, and it stays open.
#[test]
fn a_right_click_opens_the_context_menu_and_it_stays_open() {
    let mut h = formatted_of("\\documentclass{article}\n\\begin{document}\nSome plain words here.\n\\end{document}\n");
    let at = line_of(&h, "plain words").expect("the line is not shown").left_center() + egui::vec2(20.0, 0.0);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.run_steps(5);
    // The menu's entries read with their shortcuts; the toolbar's Bold has none.
    let entries: Vec<String> = h.query_all_by_label_contains("").filter_map(|n| n.accesskit_node().label()).collect();
    assert!(entries.iter().any(|l| l.starts_with("Paste ")), "the context menu did not open, or closed again");
    assert!(entries.iter().any(|l| l.starts_with("Bold ")), "the context menu offers no formatting");
}

/// A one-pixel PNG.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

#[test]
fn an_image_is_found_in_the_folders_of_the_graphics_path_an_input_file_sets() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let main = "\\documentclass{article}\n\\input{setup}\n\\begin{document}\n\n\\begin{figure}\n  \\includegraphics{kiln}\n  \\caption{A kiln.}\n\\end{figure}\n\n\\end{document}\n";
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": main})).is_ok());
    assert!(s.execute("file.new", &json!({"path": "setup.tex", "text": "\\usepackage{graphicx}\n\\graphicspath{{figures/}}\n"})).is_ok());
    assert!(s.execute("file.import", &json!({"path": "figures/kiln.png", "data": PNG})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 1000.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run_steps(3);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Image, "Image kiln").is_some(), "the image in figures/ was not shown");
    assert!(h.query_by_label_contains("is not among the project's files").is_none(), "the image was not found");
}

/// The width of a long paragraph's lines in the formatted view of a window `width` wide, with
/// View › Text Width set by `command` (#188).
fn column(width: f32, command: Option<&str>) -> Result<f32, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let words = "The kiln was fired slowly through the night. ".repeat(40);
    s.execute("file.write", &json!({"path": "main.tex", "text": format!("{words}\n")}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(width, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    // The editor alone, so the pane is the window less the side panel.
    h.state_mut().control("engine.execute", &json!({"command": "view.layout.editor"}));
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    if let Some(id) = command {
        let reply = h.state_mut().control("engine.execute", &json!({"command": id}));
        if reply.get("error").is_some() {
            return Err(format!("{id}: {reply}"));
        }
        h.run();
        let inspected = h.state_mut().control("ui.inspect", &json!({}));
        let chosen = id.strip_prefix("view.text_width.").unwrap_or_default();
        assert_eq!(inspected["result"]["text_width"], chosen, "the width chosen is not the one inspected");
    }
    // Its lines, each a node of its own: the widest is the column's width.
    let lines = h.query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::Paragraph));
    let widest = lines.filter(|n| n.accesskit_node().label().is_some_and(|l| l.contains("kiln"))).map(|n| n.rect().width()).fold(0.0, f32::max);
    if widest > 0.0 { Ok(widest) } else { Err("no line of the paragraph is shown".into()) }
}

#[test]
fn the_formatted_text_grows_with_the_pane_and_its_width_is_a_setting() -> Result<(), String> {
    let (narrow_pane, wide_pane) = (column(1000.0, None)?, column(2600.0, None)?);
    assert!(wide_pane > narrow_pane + 50.0, "the text did not grow with the pane: {narrow_pane} then {wide_pane}");
    let narrow = column(2600.0, Some("view.text_width.narrow"))?;
    let wide = column(2600.0, Some("view.text_width.wide"))?;
    let full = column(2600.0, Some("view.text_width.full"))?;
    assert!(narrow < wide_pane && wide_pane < wide && wide < full, "narrow {narrow}, automatic {wide_pane}, wide {wide}, full {full}");
    // Full width stays inside the window.
    assert!(full < 2600.0, "the text is wider than the window: {full}");
    Ok(())
}
