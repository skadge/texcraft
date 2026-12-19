//! A presentation's slides in the formatted view: cards of one size, New Slide, and moving a
//! slide by its handle (dragged, or from the keyboard).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Unavailable};
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const TALK: &str = "\\documentclass[aspectratio=169]{beamer}\n\\begin{document}\n\n\\begin{frame}{Alpha}\nOne line.\n\\end{frame}\n\n\\begin{frame}{Beta}\n\\begin{itemize}\n\\item First.\n\\item Second.\n\\item Third.\n\\end{itemize}\n\\end{frame}\n\n\\section{Later}\n\n\\begin{frame}{Gamma}\nLast.\n\\end{frame}\n\n\\end{document}\n";

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The frames' titles in the order of the text.
fn order(text: &str) -> Vec<String> {
    text.lines().filter_map(|l| l.strip_prefix("\\begin{frame}{").map(|r| r.trim_end_matches('}').to_owned())).collect()
}

fn formatted(text: &str) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 1600.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h
}

fn handle(h: &Harness<'_, App>, name: &str) -> egui::Rect {
    h.get_by_role_and_label(egui::accesskit::Role::Button, name).rect()
}

fn undo_all(h: &mut Harness<'_, App>, original: &str) {
    for _ in 0..6 {
        if text(h) == original {
            break;
        }
        texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.undo");
        h.run();
    }
}

#[test]
fn every_card_is_as_tall_whatever_it_holds_and_a_long_one_says_so() {
    let long: String = (0..40).map(|i| format!("Line {i}.\n\n")).collect();
    let deck = format!(
        "\\documentclass[aspectratio=169]{{beamer}}\n\\begin{{document}}\n\\begin{{frame}}{{A}}\nOne line.\n\\end{{frame}}\n\\begin{{frame}}{{B}}\n\\begin{{itemize}}\n\\item First.\n\\item Second.\n\\item Third.\n\\end{{itemize}}\n\\end{{frame}}\n\\begin{{frame}}{{C}}\nShort.\n\\end{{frame}}\n\\begin{{frame}}{{D}}\n{long}\\end{{frame}}\n\\end{{document}}\n"
    );
    let h = formatted(&deck);
    let [a, b, c, d] = ["Slide 1: A", "Slide 2: B", "Slide 3: C", "Slide 4: D"].map(|n| handle(&h, n));
    // One line of text and a list of three take cards of the same height, about a 16:9 slide's.
    let (first, second) = (b.top() - a.top(), c.top() - b.top());
    assert!((first - second).abs() < 1.0, "the cards differ: {first} and {second}");
    let slide = a.width() * 9.0 / 16.0;
    assert!(first > slide && first < slide * 1.5, "a card is not as tall as a 16:9 slide: {first} for {slide}");
    // The long one grows rather than cut its text, and says it is longer than a slide.
    assert_eq!(h.query_all_by_label("Longer than the slide").count(), 1);
    let last = h.get_by_label("Line 39.").rect();
    assert!(last.bottom() - d.top() > first * 1.5, "the long card did not grow");
}

#[test]
fn the_built_in_decks_slides_are_not_said_to_be_too_long_even_in_a_narrow_column() {
    // Each fits on its slides in the PDF; in a narrow column the view's larger text makes their
    // cards grow, which says nothing of the slides.
    for deck in ["slides", "slides-dark", "slides-academic", "slides-bold", "slides-code"] {
        let path = format!("{}/../../templates/builtin/{deck}/main.tex", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
        assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
        let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
        let mut h = Harness::builder()
            .with_context_setup(texcraft_ui_egui::host::install_for_tests)
            .with_size(egui::vec2(900.0, 4000.0))
            .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
        h.run();
        h.get_by_label("Formatted").click();
        h.run();
        assert!(h.query_all_by_label_contains("Slide 2").count() > 0, "{deck}: no slide cards");
        assert_eq!(h.query_all_by_label("Longer than the slide").count(), 0, "{deck}: a slide that fits is said to be too long");
    }
}

#[test]
fn new_slide_adds_one_with_the_caret_in_its_title_and_undo_takes_it_away() {
    let mut h = formatted(TALK);
    // Under the last slide, it is always there.
    h.get_by_label("New Slide after slide 3").click();
    h.run();
    assert_eq!(order(&text(&mut h)), ["Alpha", "Beta", "Gamma", ""]);
    h.get_by_label("main.tex formatted").type_text("Fresh");
    h.run();
    assert_eq!(order(&text(&mut h)), ["Alpha", "Beta", "Gamma", "Fresh"]);
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, "Slide 4: Fresh").is_some());
    undo_all(&mut h, TALK);
    assert_eq!(text(&mut h), TALK);
}

#[test]
fn alt_down_moves_the_slide_at_the_caret_and_undo_puts_it_back() {
    let mut h = formatted(TALK);
    // The caret into the first slide's title, by its handle.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 1: Alpha").click();
    h.run();
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    h.run();
    assert_eq!(order(&text(&mut h)), ["Beta", "Alpha", "Gamma"]);
    // Down again, then over the section's heading: the slide changes section.
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowDown);
    h.run();
    let now = text(&mut h);
    assert!(now.find("\\section{Later}") < now.find("{Alpha}"), "{now}");
    assert!(h.query_by_label_contains("now slide").is_some(), "the move was not announced");
    undo_all(&mut h, TALK);
    assert_eq!(text(&mut h), TALK);
}

#[test]
fn the_keyboard_on_a_handle_moves_that_slide_and_stays_on_it() {
    let mut h = formatted(TALK);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 3: Gamma").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowUp);
    h.run();
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowUp);
    h.run();
    assert_eq!(order(&text(&mut h)), ["Alpha", "Gamma", "Beta"]);
    assert!(h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 2: Gamma").is_focused(), "the keyboard left the moved slide's handle");
}

#[test]
fn a_slide_dragged_by_its_handle_drops_where_the_line_shows() {
    let mut h = formatted(TALK);
    let from = handle(&h, "Slide 3: Gamma").center();
    let to = handle(&h, "Slide 1: Alpha").top() - 10.0;
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.step();
    for i in 1..=10 {
        let y = from.y + (to - from.y) * i as f32 / 10.0;
        h.event(egui::Event::PointerMoved(egui::pos2(from.x, y)));
        h.step();
    }
    let at = egui::pos2(from.x, to);
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.step();
    h.run();
    assert_eq!(order(&text(&mut h)), ["Gamma", "Alpha", "Beta"]);
    undo_all(&mut h, TALK);
    assert_eq!(text(&mut h), TALK);
}

/// A build that only counts the jobs it is given.
struct Counting(Arc<AtomicUsize>);

impl Backend for Counting {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        self.0.fetch_add(1, Ordering::SeqCst);
        Outcome::unavailable(job.id, "")
    }
}

/// Lets the automatic build's delay pass and any build end: the builds started so far.
fn settle(h: &mut Harness<'_, App>, builds: &AtomicUsize) -> usize {
    for _ in 0..12 {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    for _ in 0..100 {
        if !h.state().session().is_building() {
            break;
        }
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    builds.load(Ordering::SeqCst)
}

#[test]
fn a_new_or_moved_slide_starts_the_automatic_build_as_typing_does() {
    let builds = Arc::new(AtomicUsize::new(0));
    let mut s = Session::with_backend(Box::new(Counting(builds.clone())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TALK})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: true, auto_compile_delay_ms: 200, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 1600.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    let first = settle(&mut h, &builds);
    // Nothing changed: no build.
    assert_eq!(settle(&mut h, &builds), first, "a build started with nothing changed");
    h.get_by_label("New Slide after slide 3").click();
    let added = settle(&mut h, &builds);
    assert!(added > first, "New Slide did not start the automatic build");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 2: Beta").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowUp);
    let moved = settle(&mut h, &builds);
    assert_eq!(order(&text(&mut h)), ["Beta", "Alpha", "Gamma", ""]);
    assert!(moved > added, "moving a slide did not start the automatic build");
}

/// A click of the pointer at `at`.
fn click(h: &mut Harness<'_, App>, at: egui::Pos2) {
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.step();
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.step();
    h.run();
}

/// The new slide's lines, from its `\begin` to its `\end`.
fn new_frame(text: &str) -> String {
    let start = text.rfind("\\begin{frame}").unwrap_or(0);
    let end = text[start..].find("\\end{frame}").map_or(text.len(), |e| start + e + "\\end{frame}".len());
    text[start..end].to_owned()
}

#[test]
fn a_new_slides_body_is_reached_by_down_enter_or_a_click_with_its_title_still_empty() {
    for how in ["Down", "Enter", "a click"] {
        let mut h = formatted(TALK);
        h.get_by_label("New Slide after slide 3").click();
        h.run();
        match how {
            "Down" => h.key_press(egui::Key::ArrowDown),
            "Enter" => h.key_press(egui::Key::Enter),
            _ => {
                // In the card, under its handle and its empty title.
                let head = handle(&h, "Slide 4");
                click(&mut h, egui::pos2(head.center().x, head.bottom() + head.width() * 0.25));
            }
        }
        h.run();
        h.get_by_label("main.tex formatted").type_text("Body");
        h.run();
        // On a line of its own in the frame, the title still empty.
        assert_eq!(new_frame(&text(&mut h)), "\\begin{frame}{}\nBody\n\\end{frame}", "{how}");
        // Typing on: a second paragraph.
        h.key_press(egui::Key::Enter);
        h.run();
        h.get_by_label("main.tex formatted").type_text("More");
        h.run();
        let frame = new_frame(&text(&mut h));
        assert!(frame.starts_with("\\begin{frame}{}\nBody\n\n") && frame.contains("More"), "{how}: {frame:?}");
    }
}

/// A square picture.
const SQUARE: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"400\" height=\"400\" viewBox=\"0 0 400 400\"><rect width=\"400\" height=\"400\" fill=\"#d4b820\"/><circle cx=\"200\" cy=\"200\" r=\"120\"/></svg>";

/// A presentation with `slide` as its one slide, and a square picture `bird.svg`.
fn with_picture(slide: &str) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let text = format!("\\documentclass[aspectratio=169]{{beamer}}\n\\begin{{document}}\n\n{slide}\n\n\\end{{document}}\n");
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    let written = s.execute("file.new", &json!({"path": "bird.svg", "text": SQUARE}));
    assert!(written.is_ok(), "{written:?}");
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 1600.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h
}

#[test]
fn a_figure_on_a_slide_is_drawn_at_its_share_of_the_slide_and_compact() {
    // The slide of issue #57: built, it fits on its page (the last line well above the page's
    // bottom), so it must not be said to be longer.
    let slide = "\\begin{frame}{Bla bla}\nLa la la\n\n\\begin{figure}\n\\includegraphics[width=0.3\\textwidth]{bird.svg}\n\\caption{Bird}\n\\end{figure}\n\nEeeeet voila\n\\end{frame}";
    let h = with_picture(slide);
    assert_eq!(h.query_all_by_label("Longer than the slide").count(), 0, "a slide that fits is said to be too long");
    let head = handle(&h, "Slide 1: Bla bla");
    let image = h.get_by_label_contains("Image bird.svg").rect();
    let caption = h.get_by_label_contains("Bird").rect();
    let after = h.get_by_label("Eeeeet voila").rect();
    // The picture at about 30 % of the card's width, as on the slide.
    let share = image.width() / head.width();
    assert!(share > 0.2 && share < 0.4, "the picture takes {share} of the slide's width");
    // The caption right under it, and the line after the figure close under the caption: Edit
    // Figure takes no row of its own.
    assert!(caption.top() - image.bottom() < 20.0, "the caption is far from the picture: {image:?} {caption:?}");
    assert!(after.top() - caption.bottom() < 40.0, "the figure takes room under its caption: {caption:?} {after:?}");
    // Edit Figure is over the picture, at its top right corner.
    let edit = h.get_by_role_and_label(egui::accesskit::Role::Button, "Edit Figure…").rect();
    assert!(image.contains(edit.center()), "Edit Figure is not over the picture: {edit:?} {image:?}");
}

#[test]
fn a_tall_picture_makes_the_slide_longer_than_its_page() {
    let slide = "\\begin{frame}{Bla bla}\nLa la la\n\n\\begin{figure}\n\\includegraphics[width=0.6\\textwidth]{bird.svg}\n\\caption{Bird}\n\\end{figure}\n\nEeeeet voila\n\\end{frame}";
    let h = with_picture(slide);
    assert_eq!(h.query_all_by_label("Longer than the slide").count(), 1, "a square across most of the slide fits on it");
}

#[test]
fn edit_figure_on_a_slide_is_reached_by_the_keyboard_and_opens_the_dialog() {
    let slide =
        "\\begin{frame}{Bla bla}\n\\begin{figure}\n\\includegraphics[width=0.3\\textwidth]{bird.svg}\n\\caption{Bird}\n\\end{figure}\n\\end{frame}";
    let mut h = with_picture(slide);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Edit Figure…").focus();
    h.run();
    h.key_press(egui::Key::Enter);
    h.run();
    let dialog = h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"].as_str().unwrap_or_default().to_owned();
    assert_eq!(dialog, "figure", "Edit Figure did not open the figure dialog");
}

/// The handles' names, in order.
fn handles(h: &Harness<'_, App>) -> Vec<String> {
    h.query_all(egui_kittest::kittest::by().role(egui::accesskit::Role::Button))
        .filter_map(|n| n.accesskit_node().label())
        .filter(|l| l.starts_with("Slide ") || l.starts_with("Hidden slide"))
        .filter(|l| l.contains(": "))
        .collect()
}

#[test]
fn a_hidden_slide_stays_editable_says_so_and_the_others_are_numbered_as_the_pdf() {
    let mut h = formatted(TALK);
    let beta = h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 2: Beta");
    beta.focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run();
    h.get_by_label("Hide Slide").click();
    h.run();
    let now = text(&mut h);
    assert!(now.contains("\\begin{frame}<0>{Beta}"), "{now}");
    // Said in words; Gamma is the PDF's second slide now.
    assert_eq!(handles(&h), ["Slide 1: Alpha", "Hidden slide: Beta", "Slide 2: Gamma"]);
    // Its text can still be edited.
    let first = h.get_by_label("First.").rect();
    click(&mut h, egui::pos2(first.right() - 2.0, first.center().y));
    h.get_by_label("main.tex formatted").type_text(" Edited");
    h.run();
    assert!(text(&mut h).contains("\\item First. Edited"), "the hidden slide's text cannot be edited");
    // Shown again by the command, as agents do it; undo takes each change back.
    texcraft_ui_egui::ui_cmd::run_with(h.state_mut(), "edit.hide_slide", &json!({"hidden": false}));
    h.run();
    assert_eq!(handles(&h), ["Slide 1: Alpha", "Slide 2: Beta", "Slide 3: Gamma"]);
    undo_all(&mut h, TALK);
    assert_eq!(text(&mut h), TALK);
}

#[test]
fn hide_slide_reads_show_slide_on_a_hidden_one_and_a_slide_with_its_own_overlay_is_not_hidden() {
    let talk = TALK.replace("\\begin{frame}{Beta}", "\\begin{frame}<0>{Beta}").replace("\\begin{frame}{Gamma}", "\\begin{frame}<2->{Gamma}");
    let mut h = formatted(&talk);
    assert_eq!(handles(&h), ["Slide 1: Alpha", "Hidden slide: Beta", "Slide 2: Gamma"]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Hidden slide: Beta").focus();
    h.run();
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F10);
    h.run();
    assert!(h.query_by_label("Show Slide").is_some(), "a hidden slide's menu does not offer to show it");
    h.key_press(egui::Key::Escape);
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 2: Gamma").focus();
    h.run();
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.hide_slide");
    h.run();
    assert_eq!(text(&mut h), talk, "a slide with its own overlay specification was changed");
    assert!(h.query_by_label_contains("overlay specification").is_some(), "the refusal is not said");
}

/// Issue #61: an eye at the top right of each card hides its slide, and shows it again.
#[test]
fn the_eye_on_a_card_hides_its_slide_and_shows_it_again() {
    let mut h = formatted(TALK);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Hide Slide 2").click();
    h.run();
    assert!(text(&mut h).contains("\\begin{frame}<0>{Beta}"), "the eye did not hide the slide");
    assert_eq!(handles(&h), ["Slide 1: Alpha", "Hidden slide: Beta", "Slide 2: Gamma"]);
    // On the hidden slide the eye is crossed out and shows it again.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Show Hidden Slide").click();
    h.run();
    assert_eq!(text(&mut h), TALK, "the eye did not show the slide again");
    // At the card's top right, inside the card, right of its handle.
    let eye = h.get_by_label("Hide Slide 1").rect();
    let handle = h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 1: Alpha").rect();
    assert!(
        eye.center().x > handle.center().x && (eye.center().y - handle.center().y).abs() < handle.height(),
        "the eye is not on the handle's row, at its right"
    );
}

#[test]
fn a_slide_in_a_group_with_its_settings_is_a_card_with_the_settings_folded() {
    // `{\setbeamertemplate…\begin{frame}…\end{frame}}` (issue #72).
    let group = "{\n\\setbeamertemplate{background}{%\n  \\includegraphics{hero.png}%\n}\n\\begin{frame}{Hero}\nH.\n\\end{frame}\n}\n\n";
    let mut h = formatted(&TALK.replacen("\\section{Later}", &format!("{group}\\section{{Later}}"), 1));
    assert!(h.query_by_label("Slide 3: Hero").is_some(), "the slide in a group is not a numbered card");
    assert!(h.query_by_label("Slide 4: Gamma").is_some(), "the slides after it lost their numbers");
    let source = |h: &Harness<'_, App>| h.query_all_by(|n| n.value().is_some_and(|v| v.contains("includegraphics"))).count();
    assert_eq!(source(&h), 0, "the settings are shown, not folded");
    let settings = h.get_by_label("Slide settings");
    assert_eq!(settings.accesskit_node().data().is_expanded(), Some(false));
    settings.click();
    h.run();
    assert_eq!(h.get_by_label("Slide settings").accesskit_node().data().is_expanded(), Some(true));
}
