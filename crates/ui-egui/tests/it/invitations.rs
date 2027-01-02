//! GitHub's invitations: on the start page, and when a link to the project is joined while its
//! invitation waits. None is accepted before the person says so.

use std::path::PathBuf;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::forge::Service;
use texcraft_engine::forge::fake::Fake;
use texcraft_ui_egui::App;

use crate::import::{published, settle, temp, window};

const TOKEN: &str = "ghp-ui-invitations";
const REPO: &str = "https://github.com/ada/thesis.git";

/// The start page of bob, connected to the fake GitHub, whom ada invites to ada/thesis.
fn start_page(name: &str) -> Result<(Harness<'static, App>, Fake, PathBuf), String> {
    let dir = temp(name);
    let server = published(&dir, REPO, Some(("x-access-token", TOKEN)))?;
    let fake = Fake::account(Service::GitHub, "", "bob", TOKEN);
    fake.invite_account(7, "ada/thesis", "ada", "write", false);
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_git_http(move || Box::new(server.clone()));
    let asked = fake.clone();
    s.set_forge_transport(move || asked.transport());
    let docs = dir.join("Documents");
    std::fs::create_dir_all(&docs).map_err(|e| e.to_string())?;
    let mut h = window(s, &docs, egui::vec2(1400.0, 900.0));
    let added = h.state_mut().control("engine.execute", &json!({"command": "accounts.add", "params": {"kind": "github", "token": TOKEN}}));
    if added["ok"] != true && added["result"].is_null() {
        return Err(added.to_string());
    }
    h.state_mut().show_start_page();
    answered(&mut h);
    Ok((h, fake, docs))
}

/// Frames until GitHub has answered, and what follows has ended.
fn answered(h: &mut Harness<'_, App>) {
    for _ in 0..500 {
        h.step();
        if !h.state().session().invitations_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(h);
}

#[test]
fn an_invitation_on_the_start_page_is_accepted_and_the_project_opens() {
    let (mut h, fake, docs) = start_page("invitation-start").unwrap();
    assert!(h.query_by_label_contains("@ada invites you to edit ada/thesis").is_some(), "the invitation is not shown");
    assert!(fake.answered().is_empty(), "answered before being asked");
    h.get_by_role_and_label(Role::Button, "Accept and Open: ada/thesis").click();
    h.step();
    answered(&mut h);
    assert_eq!(fake.answered(), [("ada/thesis".to_owned(), true)]);
    assert_eq!(h.state().session().dir(), Some(&docs.join("thesis")), "the project did not open");
}

#[test]
fn declining_asks_first_and_opens_nothing() {
    let (mut h, fake, _) = start_page("invitation-decline").unwrap();
    h.get_by_role_and_label(Role::Button, "Decline…: ada/thesis").click();
    h.run();
    assert!(fake.answered().is_empty(), "declined without asking");
    h.get_by_role_and_label(Role::Button, "Decline").click();
    h.step();
    answered(&mut h);
    assert_eq!(fake.answered(), [("ada/thesis".to_owned(), false)]);
    assert!(h.query_by_label_contains("invites you to edit").is_none(), "the invitation still shows");
    assert!(h.state().session().dir().is_none());
}

#[test]
fn a_link_joined_while_its_invitation_waits_offers_to_accept_it() {
    let (mut h, fake, docs) = start_page("invitation-link").unwrap();
    let link = format!("texcraft://join#repo={}&branch=main", texcraft_engine::forge::encode(REPO));
    h.event(egui::Event::Paste(link.clone()));
    h.step();
    answered(&mut h);
    assert!(h.query_by_role_and_label(Role::Button, "Accept and Open").is_some(), "not asked");
    assert!(fake.answered().is_empty() && h.state().session().dir().is_none(), "accepted or opened before the answer");
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run();
    assert!(fake.answered().is_empty(), "Cancel answered the invitation");
    h.event(egui::Event::Paste(link));
    h.step();
    answered(&mut h);
    h.get_by_role_and_label(Role::Button, "Accept and Open").click();
    h.step();
    answered(&mut h);
    assert_eq!(fake.answered(), [("ada/thesis".to_owned(), true)]);
    assert_eq!(h.state().session().dir(), Some(&docs.join("thesis")), "the project did not open");
}

/// A link to a project with no invitation is joined as before.
#[test]
fn a_link_with_no_invitation_is_joined_at_once() {
    let (mut h, fake, docs) = start_page("invitation-none").unwrap();
    h.state_mut().control("engine.execute", &json!({"command": "forge.answer_invitation", "params": {"id": 7, "accept": false}}));
    let link = format!("texcraft://join#repo={}&branch=main", texcraft_engine::forge::encode(REPO));
    h.event(egui::Event::Paste(link));
    h.step();
    answered(&mut h);
    assert_eq!(fake.answered().len(), 1);
    assert_eq!(h.state().session().dir(), Some(&docs.join("thesis")), "the project did not open");
}
