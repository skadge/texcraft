//! #191: what the language server says about a command shows while the pointer rests on it, not
//! while it rests in the empty space after the end of its line or below the text.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_engine::Session;
use texcraft_ui_egui::App;
use texcraft_ui_egui::prefs::Prefs;

const TEXT: &str = "\\documentclass{article}\n\\begin{document}\n\\section{Intro}\\label{intro}\n\\end{document}\n\\ref{intro}";

fn described(h: &Harness<'static, App>) -> bool {
    h.query_all_by_role(Role::Label).any(|n| n.accesskit_node().value().is_some_and(|l| l.contains("not in the last build")))
}

#[test]
fn a_command_is_described_only_while_the_pointer_is_on_it() -> Result<(), String> {
    let mut s = Session::new();
    s.execute("file.write", &json!({"path": "main.tex", "text": TEXT}))?;
    let prefs = Prefs { auto_compile: false, layout: "editor".to_owned(), ..Prefs::default() };
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, prefs));
    h.run();
    let line = h
        .query_all_by_role(Role::TextRun)
        .find(|n| n.accesskit_node().value().is_some_and(|v| v.starts_with("\\ref")))
        .map(|n| n.rect())
        .ok_or("the \\ref line is not shown")?;
    let rest = |h: &mut Harness<'static, App>, at: egui::Pos2| {
        h.event(egui::Event::PointerMoved(at));
        for _ in 0..60 {
            h.step();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        h.run_steps(2);
    };
    let on_ref = line.left_center() + egui::vec2(line.width() * 7.5 / 11.0, 0.0);
    // Far right of the line's text, on the same row, and below the text's last line, under the
    // reference: nothing there to describe.
    rest(&mut h, egui::pos2(line.right() + 400.0, line.center().y));
    assert!(!described(&h), "the reference was described with the pointer past the end of its line");
    rest(&mut h, on_ref + egui::vec2(0.0, 3.0 * line.height()));
    assert!(!described(&h), "the reference was described with the pointer below the text");
    rest(&mut h, on_ref);
    assert!(described(&h), "resting on the command did not describe it");
    Ok(())
}
