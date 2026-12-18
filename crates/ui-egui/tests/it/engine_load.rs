//! Loading the browser's typesetting engine (#192): the status bar says how much of it arrived,
//! and when loading stalls or fails it offers to reload the page, by keyboard too; the project's
//! changes are written before the page reloads.

use std::path::PathBuf;

use egui::accesskit::{Live, Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::engine_load::{Load, Shown};
use texcraft_ui_egui::App;

fn harness(s: Session) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    steps(&mut h);
    h
}

/// A few frames: while the engine loads, the status bar asks for one after another.
fn steps(h: &mut Harness<'_, App>) {
    for _ in 0..3 {
        h.step();
    }
}

fn downloading(offer_reload: bool) -> Shown {
    Shown { load: Load::Downloading { received: 3_000_000, total: Some(12_000_000) }, share: Some(0.25), offer_reload }
}

fn session() -> Session {
    Session::with_backend(Box::new(Unavailable("tests".into())))
}

#[test]
fn the_download_is_shown_with_its_share_and_no_reload_while_it_moves() {
    let mut s = session();
    s.report_engine_load(Some(downloading(false)));
    let h = harness(s);
    assert!(h.query_by_label_contains("Downloading the typesetting engine… 3.0 of 12.0 MB").is_some());
    let bar = h.get_by_role(Role::ProgressIndicator);
    assert!(bar.accesskit_node().numeric_value().is_some_and(|v| v > 0.0 && v < 100.0), "a share between none and all");
    assert!(h.query_by_label("Reload Page").is_none());
}

#[test]
fn a_stalled_engine_offers_a_reload_that_the_keyboard_reaches() {
    let mut s = session();
    s.report_engine_load(Some(downloading(true)));
    let mut h = harness(s);
    let said = "The typesetting engine is taking longer than usual to load.";
    assert!(h.query_all_by_label(said).any(|n| n.accesskit_node().live() != Live::Off), "announced");
    h.get_by_role_and_label(Role::Button, "Reload Page").focus();
    steps(&mut h);
    h.key_press(egui::Key::Enter);
    steps(&mut h);
    assert!(h.state_mut().take_reload(), "the page reloads");
}

#[test]
fn a_failed_engine_says_so_and_the_project_is_saved_before_the_reload() {
    let dir: PathBuf = std::env::temp_dir().join(format!("texcraft-ui-{}-engine-load", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = session();
    s.execute("file.write", &json!({"path": "main.tex", "text": "one\n"})).unwrap();
    s.execute("project.save_as", &json!({"path": dir.display().to_string()})).unwrap();
    s.execute("file.write", &json!({"path": "main.tex", "text": "two\n"})).unwrap();
    assert!(s.is_dirty());
    s.report_engine_load(Some(Shown { load: Load::Failed("nothing arrived for 20 s".into()), share: None, offer_reload: true }));
    let mut h = harness(s);
    assert!(h.query_by_label("The typesetting engine did not load.").is_some());
    h.get_by_role_and_label(Role::Button, "Reload Page").click();
    steps(&mut h);
    assert!(h.state_mut().take_reload());
    assert_eq!(std::fs::read_to_string(dir.join("main.tex")).unwrap_or_default(), "two\n", "the change was written first");
    let _ = std::fs::remove_dir_all(&dir);
}
