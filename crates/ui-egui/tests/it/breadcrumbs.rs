//! Breadcrumbs (#142): above the source, the headings at the caret; a crumb lists the headings
//! beside it and goes to the one chosen; the setting hides them.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const TEXT: &str = "\\section{Methods}\nIntro.\n\\subsection{Data}\nSome data.\n\\subsection{Analysis}\nSome analysis.\n";

fn harness(breadcrumbs: bool) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": TEXT})).is_ok());
    let app = App::with_prefs(s, Prefs { auto_compile: false, breadcrumbs, ..Prefs::default() });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("main.tex source").focus();
    h.run();
    h
}

fn go_to_line(h: &mut Harness<'_, App>, line: u32) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Home);
    h.run();
    for _ in 1..line {
        h.key_press(egui::Key::ArrowDown);
        h.run();
    }
    h.run();
}

#[test]
fn the_crumbs_follow_the_caret_and_take_it_to_a_heading_beside() {
    let mut h = harness(true);
    go_to_line(&mut h, 4);
    assert!(h.query_by_label("Methods").is_some() && h.query_by_label("Data").is_some(), "no crumbs for Methods › Data");
    assert!(h.query_by_label("Analysis").is_none(), "a heading the caret is not under has a crumb");
    h.get_by_label("Data").click();
    h.run();
    h.run();
    h.get_by_label("Analysis").click();
    h.run_steps(12);
    assert!(h.query_by_label("Analysis").is_some() && h.query_by_label("Data").is_none(), "choosing Analysis did not take the caret there");
}

#[test]
fn the_setting_hides_the_crumbs() {
    let mut h = harness(false);
    go_to_line(&mut h, 4);
    assert!(h.query_by_label("Data").is_none(), "crumbs with the setting off");
}

#[test]
fn the_crumbs_sit_on_the_file_names_line() {
    let mut h = harness(true);
    go_to_line(&mut h, 4);
    let crumb = h.get_by_label("Methods").rect();
    let file = h
        .query_all_by_label("main.tex")
        .map(|n| n.rect())
        .find(|r| r.y_range().intersects(crumb.y_range()) && r.right() <= crumb.left())
        .expect("no file name beside the crumbs");
    assert!((file.center().y - crumb.center().y).abs() < 1.0, "the crumb {crumb:?} is off the file name's line {file:?}");
}
