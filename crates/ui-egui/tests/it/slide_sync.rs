//! Issue #66: in a presentation shown formatted, a page of the PDF clicked once shows its slide in
//! the view, and the PDF follows the caret from slide to slide; a drag over a page still selects
//! its text, and an article's pages keep a single click to themselves.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

/// Five slides, each three lines from line 3: `\begin{frame}` on lines 3, 6, 9, 12 and 15.
const TALK: &str = "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{Alpha}\nOne.\n\\end{frame}\n\\begin{frame}{Beta}\nTwo.\n\\end{frame}\n\\begin{frame}{Gamma}\nThree.\n\\end{frame}\n\\begin{frame}{Delta}\nFour.\n\\end{frame}\n\\begin{frame}{Epsilon}\nFive.\n\\end{frame}\n\\end{document}\n";

/// An article of the same lines, its paragraphs on the same pages.
const ARTICLE: &str =
    "\\documentclass{article}\n\\begin{document}\nZero.\nOne.\n\nA.\nTwo.\n\nB.\nThree.\n\nC.\nFour.\n\nD.\nFive.\n\\end{document}\n";

/// The pages' size, in points: beamer's 4:3.
const WIDTH: f32 = 364.0;
const HEIGHT: f32 = 273.0;

/// A PDF of `pages` pages of `WIDTH` × `HEIGHT` points (written here, for these tests), each with
/// "Slide n" in Helvetica at (36, 200).
pub(crate) fn pdf(pages: usize) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} /MediaBox [0 0 {WIDTH} {HEIGHT}] >>",
            (0..pages).map(|i| format!("{} 0 R", 4 + 2 * i)).collect::<Vec<_>>().join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_owned(),
    ];
    for i in 0..pages {
        let content = format!("BT /F1 12 Tf 36 200 Td (Slide {}) Tj ET", i + 1);
        objects.push(format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + 2 * i));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len() + 1));
    }
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        out.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    out
}

/// SyncTeX data putting lines 3n+3 and 3n+4 (a frame's `\begin` and its text) on page n+1.
pub(crate) fn synctex(pages: usize) -> String {
    let mut s =
        "SyncTeX Version:1\nInput:1:/tmp/texcraft-build/src/./main.tex\nOutput:pdf\nMagnification:1000\nUnit:1\nX Offset:0\nY Offset:0\nContent:\n"
            .to_owned();
    for i in 0..pages {
        let (begin, line) = (3 * i + 3, 3 * i + 4);
        s.push_str(&format!(
            "{{{n}\n[1,{begin}:0,0:23855104,17891328,0\n(1,{begin}:2359296,3932160:9830400,462029,135004\nh1,{begin}:2359296,3932160:983040,0,0\n)\n(1,{line}:2359296,7864320:9830400,462029,135004\nh1,{line}:2359296,7864320:983040,0,0\n)\n]\n}}{n}\n",
            n = i + 1
        ));
    }
    s.push_str("Postamble:\nCount:6\nPost scriptum:\n");
    s
}

/// Builds the five-page PDF with its SyncTeX.
struct Deck;

impl Backend for Deck {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome {
            status: Status::Built,
            pdf: Some(std::sync::Arc::new(pdf(5))),
            synctex: Some(std::sync::Arc::new(synctex(5).into_bytes())),
            pages: 5,
            ..Outcome::unavailable(job.id, "")
        }
    }
}

/// `text` shown formatted beside its built PDF.
fn formatted(text: &str) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Deck));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": text})).is_ok());
    assert!(s.execute("file.set_main", &json!({"path": "main.tex"})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    assert!(s.execute("build.compile", &json!({"wait": true})).is_ok());
    let prefs = Prefs { auto_compile: false, layout: "split".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .with_max_steps(10)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    for _ in 0..40 {
        h.step();
        if h.query_by_label_contains("1 / 5").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.query_by_label_contains("1 / 5").is_some(), "the PDF is not shown");
    h.get_by_label("Formatted").click();
    settle(&mut h);
    h
}

/// Runs a few frames (the page thread asks for frames as it draws).
fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.step();
    }
}

fn inspect(h: &mut Harness<'_, App>) -> serde_json::Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"].clone()
}

/// The PDF's current page (from 1) and its scroll.
fn pdf_at(h: &mut Harness<'_, App>) -> (u64, f64) {
    let i = inspect(h);
    (i["preview"]["page"].as_u64().unwrap_or_default(), i["preview"]["scroll"][1].as_f64().unwrap_or_default())
}

/// The caret's line in the source, from 1: where a character typed in the view goes (taken back).
fn caret_line(h: &mut Harness<'_, App>) -> usize {
    h.get_by_label("main.tex formatted").focus();
    h.step();
    h.event(egui::Event::Text("\u{a7}".into()));
    settle(h);
    let typed = text(h);
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "edit.undo");
    settle(h);
    typed.lines().position(|l| l.contains('\u{a7}')).map_or(0, |i| i + 1)
}

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// A click at `pos`: a press and a release in place.
fn click_at(h: &mut Harness<'_, App>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    settle(h);
}

/// The PDF scrolled to page `n` (from 1) with its Next Page button.
fn pdf_to(h: &mut Harness<'_, App>, n: u64) {
    for _ in 0..8 {
        if pdf_at(h).0 >= n {
            break;
        }
        h.get_by_label("Next Page").click();
        settle(h);
    }
    assert_eq!(pdf_at(h).0, n, "the PDF did not go to page {n}");
}

#[test]
fn a_click_on_a_page_shows_its_slide_in_the_view() {
    let mut h = formatted(TALK);
    pdf_to(&mut h, 4);
    let page = h.get_by_label("Page 4 of 5").rect();
    click_at(&mut h, page.center());
    let card = h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 4: Delta").rect();
    let editor = h.get_by_label("main.tex formatted").rect();
    assert!(editor.contains(card.center()), "the slide's card is not in view: {card:?} in {editor:?}");
    // The PDF stays on the page clicked, and nothing changed in the text.
    assert_eq!(pdf_at(&mut h).0, 4, "the PDF moved");
    assert_eq!(text(&mut h), TALK);
    assert_eq!(caret_line(&mut h), 12, "the caret is not in the title of the page's slide");
}

#[test]
fn a_page_chosen_with_the_keyboard_shows_its_slide_and_says_so() {
    let mut h = formatted(TALK);
    pdf_to(&mut h, 2);
    h.get_by_label("Page 2 of 5").focus();
    h.step();
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    assert_eq!(caret_line(&mut h), 6, "Enter on the page did not go to its slide");
    let said = inspect(&mut h)["status"]["text"].as_str().unwrap_or_default().to_owned();
    assert!(said.contains('2'), "the change in the editor is not said: {said:?}");
}

#[test]
fn the_pdf_follows_the_caret_to_another_slide_but_not_within_one() {
    let mut h = formatted(TALK);
    let (page, scroll) = pdf_at(&mut h);
    assert_eq!(page, 1);
    // The third slide's handle (below the window's edge: by the keyboard): the caret to its
    // title, the PDF to its page.
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 3: Gamma").focus();
    h.step();
    h.key_press(egui::Key::Enter);
    settle(&mut h);
    let (page, followed) = pdf_at(&mut h);
    assert_eq!(page, 3, "the PDF did not go to the caret's slide");
    assert!(followed > scroll, "the PDF did not scroll to the slide's page: {scroll} then {followed}");
    // The PDF taken back by hand stays there while the caret moves in the same slide.
    pdf_to_first(&mut h);
    h.get_by_label("main.tex formatted").focus();
    h.step();
    h.key_press(egui::Key::End);
    h.key_press(egui::Key::ArrowDown);
    settle(&mut h);
    assert_eq!(pdf_at(&mut h).0, 1, "the PDF moved as the caret moved in one slide");
    // Out of the slide, into the next one: the PDF follows again.
    for _ in 0..6 {
        if pdf_at(&mut h).0 != 1 {
            break;
        }
        h.key_press(egui::Key::ArrowDown);
        settle(&mut h);
    }
    assert_eq!(pdf_at(&mut h).0, 4, "the PDF did not follow the caret to the next slide");
}

fn pdf_to_first(h: &mut Harness<'_, App>) {
    for _ in 0..8 {
        if pdf_at(h).0 == 1 {
            break;
        }
        h.get_by_label("Previous Page").click();
        settle(h);
    }
    assert_eq!(pdf_at(h).0, 1);
}

#[test]
fn a_drag_over_a_page_selects_its_text_without_going_to_the_slide() {
    let mut h = formatted(TALK);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Slide 1: Alpha").click();
    settle(&mut h);
    pdf_to(&mut h, 2);
    let page = h.get_by_label("Page 2 of 5").rect();
    let zoom = page.width() / WIDTH;
    // Across "Slide 2", on its baseline 200 points from the bottom.
    let at = |x: f32| page.min + egui::vec2(x * zoom, (HEIGHT - 196.0) * zoom);
    h.hover_at(at(30.0));
    settle(&mut h);
    h.drag_at(at(30.0));
    settle(&mut h);
    for x in [50.0, 80.0, 120.0] {
        h.hover_at(at(x));
        settle(&mut h);
    }
    h.drop_at(at(120.0));
    settle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    settle(&mut h);
    let said = inspect(&mut h)["status"]["text"].as_str().unwrap_or_default().to_owned();
    assert!(said.starts_with("Copied"), "the drag selected no text: {said:?}");
    assert_eq!(caret_line(&mut h), 3, "a drag over the page went to its slide");
}

#[test]
fn an_articles_page_clicked_once_keeps_the_caret_where_it_is() {
    let mut h = formatted(ARTICLE);
    let before = caret_line(&mut h);
    pdf_to(&mut h, 3);
    let page = h.get_by_label("Page 3 of 5").rect();
    click_at(&mut h, page.center());
    assert_eq!(caret_line(&mut h), before, "a single click on an article's page moved the caret");
}
