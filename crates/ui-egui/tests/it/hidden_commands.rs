//! Formatted mode's Hide Commands (#117): the commands the view does not know shown as the text
//! of their arguments, that text edited in place, the choice kept in the preferences.

use egui::accesskit::{Role, Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const DOC: &str = "\\documentclass{article}\n\\begin{document}\nA \\mycmd[x]{word} here.\\fontspec{Some Font}\n\\end{document}\n";

fn text(h: &mut Harness<'_, App>) -> String {
    let path = ProjectPath::new("main.tex").ok();
    path.and_then(|p| h.state_mut().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

/// The formatted view of `DOC`, its text holding the keyboard.
fn formatted(prefs: Prefs) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": DOC})).is_ok());
    assert!(s.execute("file.open", &json!({"path": "main.tex"})).is_ok());
    // The editor alone: the whole toolbar shows.
    let app = App::with_prefs(s, Prefs { auto_compile: false, layout: "editor".to_owned(), side: String::new(), ..prefs });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h.get_by_label("Formatted").click();
    h.run();
    h.get_by_label("main.tex formatted").focus();
    h.run();
    h
}

/// The lines of text the view shows.
fn lines(h: &Harness<'_, App>) -> Vec<String> {
    h.query_all(egui_kittest::kittest::by().role(Role::TextRun)).map(|n| n.accesskit_node().value().unwrap_or_default()).collect()
}

fn key(h: &mut Harness<'_, App>, key: egui::Key) {
    h.key_press_modifiers(egui::Modifiers::NONE, key);
    h.run();
}

fn pressed(h: &Harness<'_, App>) -> bool {
    h.get_by_role_and_label(Role::Button, "Hide Commands").accesskit_node().data().toggled() == Some(Toggled::True)
}

#[test]
fn hide_commands_shows_a_commands_text_editable_and_is_kept() {
    let mut h = formatted(Prefs::default());
    // By default, a command the view does not know shows as its source.
    assert!(!pressed(&h));
    assert!(lines(&h).iter().any(|l| l.contains("\\mycmd")), "{:?}", lines(&h));
    h.get_by_role_and_label(Role::Button, "Hide Commands").click();
    h.run();
    h.run();
    assert!(pressed(&h));
    let shown = lines(&h);
    assert!(shown.iter().any(|l| l.contains("A word here.")), "{shown:?}");
    assert!(!shown.iter().any(|l| l.contains("mycmd") || l.contains("[x]") || l.contains("Some Font")), "{shown:?}");
    // Its text is edited where it stands: typed at its end, inside the braces.
    h.get_by_label("main.tex formatted").focus();
    h.run();
    key(&mut h, egui::Key::ArrowDown);
    key(&mut h, egui::Key::End);
    for _ in 0.." here.".len() {
        key(&mut h, egui::Key::ArrowLeft);
    }
    h.event(egui::Event::Text("s".into()));
    h.run();
    assert!(text(&mut h).contains("\\mycmd[x]{words} here."), "{}", text(&mut h));
    // Kept in the preferences, as the shell saves and reads them at the next start.
    let saved = h.state_mut().take_changed_prefs();
    let again = saved.map(|p| serde_json::to_string(&p)).and_then(Result::ok).and_then(|t| serde_json::from_str::<Prefs>(&t).ok());
    assert!(again.as_ref().is_some_and(|p| p.hide_commands), "the setting was not kept");
    if let Some(prefs) = again {
        let h = formatted(prefs);
        assert!(pressed(&h) && lines(&h).iter().any(|l| l.contains("A word here.")), "{:?}", lines(&h));
    }
}
