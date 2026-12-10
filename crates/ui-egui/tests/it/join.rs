//! Joining a project from the link one was sent (issue #116): from the start page's Join a
//! project card, and by pasting the link anywhere on the start page. The project is cloned from
//! the git server in memory into a new folder where new projects go, and opens.

use std::path::Path;

use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::gitwire::fake::Server;

use crate::import::{published, settle, temp, window};

const NOTES: &str = "https://example.org/lab/notes.git";

fn link() -> String {
    format!("texcraft://join#repo={}&branch=main", texcraft_engine::forge::encode(NOTES))
}

fn over(server: &Server) -> Session {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let server = server.clone();
    s.set_git_http(move || Box::new(server.clone()));
    s
}

/// The start page, the server holding the project, and where new projects go.
fn start_page(name: &str) -> Result<(egui_kittest::Harness<'static, texcraft_ui_egui::App>, std::path::PathBuf), String> {
    let dir = temp(name);
    let server = published(&dir, NOTES, None)?;
    let docs = dir.join("Documents");
    let _ = std::fs::create_dir_all(&docs);
    let mut h = window(over(&server), &docs, egui::vec2(1400.0, 900.0));
    h.state_mut().show_start_page();
    h.run();
    Ok((h, docs))
}

fn joined(h: &egui_kittest::Harness<'_, texcraft_ui_egui::App>, docs: &Path) -> bool {
    h.state().session().dir() == Some(&docs.join("notes"))
}

#[test]
fn the_start_pages_card_joins_the_project_of_a_link() {
    let (mut h, docs) = start_page("join-card").unwrap();
    let field = h.get_by_role_and_label(Role::TextInput, "The link you were sent");
    field.click();
    h.run();
    h.get_by_role_and_label(Role::TextInput, "The link you were sent").type_text(&link());
    h.run();
    let into = h.query_by(|n| n.value().is_some_and(|v| v.starts_with("Into ") && v.ends_with("notes")));
    assert!(into.is_some(), "where it goes is not said");
    h.get_by_role_and_label(Role::Button, "Join the Project").click();
    settle(&mut h);
    assert!(joined(&h, &docs), "the project did not open from {docs:?}: {:?}", h.state().session().dir());
}

#[test]
fn a_link_pasted_on_the_start_page_joins_its_project() {
    let (mut h, docs) = start_page("join-paste").unwrap();
    // Pasted into a field, it is the field's: nothing is joined yet.
    h.get_by_role_and_label(Role::TextInput, "The link you were sent").click();
    h.run();
    h.event(egui::Event::Paste(link()));
    h.run();
    assert!(h.state().session().dir().is_none(), "a link pasted into a field joined its project");
    h.key_press(egui::Key::Escape);
    h.run();
    // Pasted on the page itself, it joins.
    h.event(egui::Event::Paste(format!("  {}\n", link())));
    settle(&mut h);
    assert!(joined(&h, &docs), "the pasted link did not open the project: {:?}", h.state().session().dir());
}
