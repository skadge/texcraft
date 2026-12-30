//! Signing in through the dialogs (docs/forges.md, step 4): the Sign In button first and the token
//! as the fallback, the button off with its reason in a build without an application, and a
//! GitLab sign-in on the desktop (the browser's visit to the loopback redirect made by the test)
//! that then imports a project with no token (a clone, over the git server in memory). No test reaches the network.

use std::io::{Read, Write};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::forge::fake::{FakeGitLab, Script};
use texcraft_engine::forge::oauth::{self, Clients};
use texcraft_engine::forge::{Request, Sending, Transport};
use texcraft_engine::{Session, SignInProgress};
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const ACCESS: &str = "gl-ui-oauth-access";

/// OAuth's endpoints and `/user` to the script, the project's API to the fake.
struct Router {
    script: Script,
    fake: FakeGitLab,
}

impl Transport for Router {
    fn send(&self, request: Request) -> Sending<'_> {
        if request.url.contains("/oauth/") || request.url.ends_with("/user") {
            self.script.send(request)
        } else {
            Box::pin(async move { self.fake.transport().send(request).await })
        }
    }
}

fn harness(clients: Clients, script: &Script, fake: &FakeGitLab) -> Harness<'static, App> {
    with_git(clients, script, fake, None)
}

/// The window, its git requests to `git` (a server in memory and the documents folder) if given.
fn with_git(
    clients: Clients,
    script: &Script,
    fake: &FakeGitLab,
    git: Option<(texcraft_engine::gitwire::fake::Server, std::path::PathBuf)>,
) -> Harness<'static, App> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let documents = git.as_ref().map(|(_, d)| d.clone());
    if let Some((server, _)) = git {
        s.set_git_http(move || Box::new(server.clone()));
    }
    let (script, fake) = (script.clone(), fake.clone());
    s.set_forge_transport(move || Box::new(Router { script: script.clone(), fake: fake.clone() }));
    s.set_forge_clients(clients);
    s.set_forge_loopback("127.0.0.1:0");
    window(s, documents)
}

fn window(s: Session, documents: Option<std::path::PathBuf>) -> Harness<'static, App> {
    let mut app = App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() });
    app.set_documents_dir(documents);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(60)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

fn clients() -> Clients {
    Clients { gitlab: "gl-client".into(), github: "gh-client".into() }
}

fn type_into(h: &mut Harness<'_, App>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.run();
    h.get_by_label(label).type_text(text);
    h.run();
}

#[test]
fn the_gitlab_page_offers_signing_in_first_and_the_token_second() {
    let (script, fake) = (Script::default(), FakeGitLab::new("https://gitlab.com", "group/paper", ACCESS, &[]));
    let mut h = harness(clients(), &script, &fake);
    ui_cmd::run(h.state_mut(), "forge.open");
    h.run();
    assert!(!h.get_by_role_and_label(Role::Button, "Sign In with GitLab").accesskit_node().is_disabled());
    assert!(h.query_by_label("Personal access token").is_none(), "the token is the fallback, not the first offer");
    h.get_by_label("Use a personal access token instead").click();
    h.run();
    assert!(h.query_by_label("Personal access token").is_some(), "the fallback shows the token field");
}

#[test]
fn without_an_application_the_button_is_off_and_says_why() {
    let (script, fake) = (Script::default(), FakeGitLab::new("https://gitlab.com", "group/paper", ACCESS, &[]));
    let placeholder = Clients { gitlab: "TEXCRAFT_GITLAB_CLIENT_ID_PENDING".into(), github: "TEXCRAFT_GITHUB_CLIENT_ID_PENDING".into() };
    let mut h = harness(placeholder, &script, &fake);
    ui_cmd::run(h.state_mut(), "forge.open");
    h.run();
    assert!(h.get_by_role_and_label(Role::Button, "Sign In with GitLab").accesskit_node().is_disabled());
    assert!(h.query_by_label_contains("This build has no GitLab application yet").is_some(), "the reason is not shown");
    assert!(h.query_by_label("Personal access token").is_some(), "the token is all that is left");
}

#[test]
fn signing_in_from_the_dialog_then_imports_with_no_token() {
    let (script, fake) =
        (Script::default(), FakeGitLab::new("https://gitlab.com", "group/paper", ACCESS, &[("main.tex", b"\\documentclass{article}\n")]));
    script.answer(200, json!({"access_token": ACCESS, "refresh_token": "r", "expires_in": 7200, "scope": "read_api read_user"}));
    script.answer(200, json!({"name": "Ada Lovelace", "username": "ada"}));
    let dir = crate::import::temp("sign-in");
    let server = crate::import::published(&dir, "https://gitlab.com/group/paper.git", Some(("oauth2", ACCESS))).unwrap();
    let mut h = with_git(clients(), &script, &fake, Some((server, dir.clone())));
    ui_cmd::run(h.state_mut(), "forge.open");
    h.run();
    h.get_by_role_and_label(Role::Button, "Sign In with GitLab").click();
    h.run();
    let Some((_, SignInProgress::Browser { url })) = h.state().session().forge_signing_in() else { panic!("not waiting for the browser") };
    assert!(h.query_by_role_and_label(Role::Button, "Cancel Signing In").is_some(), "the wait can be cancelled");

    // The browser comes back to the loopback redirect.
    let q = oauth::parse_query(url.split_once('?').map(|(_, q)| q).unwrap_or_default());
    let get = |k: &str| q.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
    let addr = get("redirect_uri").trim_start_matches("http://").trim_end_matches("/callback").to_owned();
    if let Ok(mut stream) = std::net::TcpStream::connect(addr) {
        let _ = write!(stream, "GET /callback?code=c&state={} HTTP/1.1\r\n\r\n", get("state"));
        let _ = stream.read_to_string(&mut String::new());
    }
    for _ in 0..500 {
        h.step();
        if !h.state().session().forge_auth_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    h.run();
    assert!(h.query_all_by_label_contains("Signed in to GitLab as Ada Lovelace (@ada)").count() >= 1, "who is signed in is not shown");

    type_into(&mut h, "Project", "https://gitlab.com/group/paper");
    h.get_by_role_and_label(Role::Button, "Import").click();
    crate::import::settle(&mut h);
    assert!(h.query_by_label_contains("Imported paper (main) into").is_some(), "the project was not imported with the sign-in");
    assert!(dir.join("paper/.git").is_dir(), "not cloned into the documents folder");

    // Settings › Accounts: the sign-in made in Import a Project is a connection there, with
    // who and Disconnect (one store, one list).
    ui_cmd::run(h.state_mut(), "app.settings");
    h.run();
    h.get_by_label("Accounts").click();
    h.run();
    assert!(h.query_by_label("Ada Lovelace (@ada)").is_some(), "who is signed in is not in the list");
    assert!(h.query_by_role_and_label(Role::Button, "Disconnect…: gitlab.com").is_some());
}

/// The browser's page over `s`: its sign-ins in `local` and the tab's storage `tab`, GitLab's
/// answers from `script`.
fn page(s: Session, local: &crate::connections::Memory, tab: &crate::connections::Memory, script: &Script) -> Harness<'static, App> {
    page_with(s, local, tab, script, &FakeGitLab::new("https://gitlab.com", "ada/other", ACCESS, &[]))
}

fn page_with(
    mut s: Session,
    local: &crate::connections::Memory,
    tab: &crate::connections::Memory,
    script: &Script,
    fake: &FakeGitLab,
) -> Harness<'static, App> {
    s.set_forge_redirect("https://texcraft.example/");
    s.set_forge_secrets(std::sync::Arc::new(texcraft_engine::browser_secrets::BrowserSecrets::new(local.clone(), tab.clone())));
    let (script, fake) = (script.clone(), fake.clone());
    s.set_forge_transport(move || Box::new(Router { script: script.clone(), fake: fake.clone() }));
    s.set_forge_clients(clients());
    let app = crate::support::app(s);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(60)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    h
}

/// A session of the browser's, its projects kept by name in `library`.
fn in_browser(library: texcraft_engine::library::Library) -> Session {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.use_library(library);
    s
}

/// Issue #106: in the browser, Share the Project's dialog sends the page to GitLab's; the page
/// that comes back opens the project and the dialog again with what was typed, which waited in
/// this tab only and is gone once taken.
#[test]
fn in_the_browser_the_share_dialog_comes_back_from_gitlab_with_what_was_typed() {
    let (script, local, tab) = (Script::default(), crate::connections::Memory::default(), crate::connections::Memory::default());
    let mut s = in_browser(texcraft_engine::library::Library::default());
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
    s.execute("project.save_as", &json!({"path": "Paper"})).unwrap();
    let stored = s.take_library_changes().into_iter().find_map(|c| match c {
        texcraft_engine::library::Change::Saved(name, stored) if name == "Paper" => Some(stored),
        _ => None,
    });
    let mut h = page(s, &local, &tab, &script);
    // Sharing waits for a name (#107).
    ui_cmd::run_with(h.state_mut(), "app.name", &json!({"name": "Ada"}));
    ui_cmd::run(h.state_mut(), "project.share");
    h.run();
    h.get_by_label("Share on GitLab").click();
    h.run();
    type_into(&mut h, "Name", "-draft");
    type_into(&mut h, "Description (optional)", "Our paper");
    h.get_by_role_and_label(Role::Button, "Sign In with GitLab").click();
    h.run();
    let pending = tab.map().get("texcraft.forge.pending").cloned().unwrap_or_default();
    assert!(pending.contains("Paper-draft") && pending.contains("Our paper"), "what was typed does not wait in the tab: {pending}");
    assert!(!format!("{:?}", local.map()).contains("Our paper"), "what was typed went where every tab reads");
    let state = serde_json::from_str::<serde_json::Value>(&pending).unwrap_or_default()["state"].as_str().unwrap_or_default().to_owned();

    // A new page, the projects as the browser kept them.
    let mut library = texcraft_engine::library::Library::default();
    library.insert("Paper".to_owned(), *stored.expect("the project was not kept"));
    let mut h = page(in_browser(library), &local, &tab, &script);
    script.answer(200, json!({"access_token": ACCESS, "refresh_token": "r", "expires_in": 7200, "scope": "api read_user"}));
    script.answer(200, json!({"name": "Ada Lovelace", "username": "ada"}));
    h.state_mut().show_start_page();
    h.state_mut().forge_sign_in_returned(json!({"code": "c", "state": state}));
    h.run();
    assert_eq!(h.state().session().dir().and_then(|d| d.to_str()), Some("Paper"), "the project is not open again");
    assert_eq!(h.get_by_label("Name").accesskit_node().value().as_deref(), Some("Paper-draft"), "the name typed is lost");
    assert_eq!(h.get_by_label("Description (optional)").accesskit_node().value().as_deref(), Some("Our paper"), "the description is lost");
    assert!(h.query_by_label_contains("needs an account on GitLab").is_some(), "not the Share dialog");
    assert!(!tab.map().contains_key("texcraft.forge.pending"), "what waited in the tab is still there");
}

/// The browser: signing in to GitHub leaves for its page, and the return finds the dialog again.
#[test]
fn in_the_browser_signing_in_to_github_comes_back_to_the_dialog() {
    let (script, fake) = (Script::default(), FakeGitLab::new("https://gitlab.com", "group/paper", ACCESS, &[]));
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let answers = script.clone();
    s.set_forge_transport(move || Box::new(Router { script: answers.clone(), fake: fake.clone() }));
    s.set_forge_clients(clients());
    s.use_library(texcraft_engine::library::Library::default());
    s.set_forge_redirect("https://beta.texcraft.online/");
    let mut h = window(s, None);
    ui_cmd::run_with(h.state_mut(), "project.import_dialog", &json!({}));
    h.run();
    assert!(h.query_by_label_contains("Personal access token").is_none(), "GitHub's card offers a token only");
    ui_cmd::run_with(h.state_mut(), "project.import_dialog", &json!({"source": "github", "address": "https://github.com/octo/paper"}));
    h.run();
    h.get_by_role_and_label(Role::Button, "Sign In with GitHub").click();
    let mut left = None;
    for _ in 0..5 {
        h.step();
        left = left.or_else(|| {
            h.output().platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::OpenUrl(o) => Some((o.url.clone(), o.new_tab)),
                _ => None,
            })
        });
    }
    let (url, new_tab) = left.expect("the page did not leave");
    assert!(url.starts_with("https://github.com/login/oauth/authorize?") && !new_tab, "{url}");
    let state = oauth::parse_query(url.split_once('?').map(|(_, q)| q).unwrap_or_default()).into_iter().find(|(k, _)| k == "state").map(|(_, v)| v);

    // The new page: no dialog, and the answer GitHub sent it back with.
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_role_and_label(Role::Button, "Sign In with GitHub").is_none(), "the dialog is still there");
    script.answer(200, json!({"access_token": "gho_x", "scope": "repo"}));
    script.answer(200, json!({"name": "Octo Cat", "login": "octo"}));
    h.state_mut().forge_sign_in_returned(json!({"code": "c", "state": state}));
    for _ in 0..200 {
        h.step();
        if h.query_all_by_label_contains("Octo Cat (@octo)").count() > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // In the dialog too ("TeXCraft can open and commit."), not on the status line only.
    assert!(h.query_by_label_contains("Octo Cat (@octo). TeXCraft can").is_some(), "not signed in, or the dialog did not come back");
    assert!(h.query_all_by_value("https://github.com/octo/paper").count() > 0, "what was typed is gone");
}

/// Share the Project on a project whose forge there is no way in to signs in to it, and shares
/// once that is done (issue #266): it does not end with an error on the status line.
#[test]
fn sharing_without_a_sign_in_signs_in_then_shares() {
    let (script, local, tab) = (Script::default(), crate::connections::Memory::default(), crate::connections::Memory::default());
    let fake = FakeGitLab::new("https://gitlab.com", "ada/paper", ACCESS, &[("main.tex", b"\\documentclass{article}\n")]);
    let session = |library| {
        let mut s = in_browser(library);
        let (script, fake) = (script.clone(), fake.clone());
        s.set_forge_transport(move || Box::new(Router { script: script.clone(), fake: fake.clone() }));
        s
    };
    let mut s = session(texcraft_engine::library::Library::default());
    s.execute("forge.open", &json!({"url": "https://gitlab.com/ada/paper", "token": ACCESS})).unwrap();
    s.execute("project.save_as", &json!({"path": "Paper"})).unwrap();
    let stored = s.take_library_changes().into_iter().rev().find_map(|c| match c {
        texcraft_engine::library::Change::Saved(name, stored) if name == "Paper" => Some(stored),
        _ => None,
    });
    let stored = *stored.expect("the project was not kept");
    let library = || {
        let mut l = texcraft_engine::library::Library::default();
        l.insert("Paper".to_owned(), stored.clone());
        l
    };

    // Another day: the token is gone.
    let mut h = page_with(session(library()), &local, &tab, &script, &fake);
    h.state_mut().set_live_auto_online(false);
    h.state_mut().open_project("Paper");
    ui_cmd::run_with(h.state_mut(), "app.name", &json!({"name": "Ada"}));
    ui_cmd::run(h.state_mut(), "project.share");
    let mut left = None;
    for _ in 0..5 {
        h.step();
        left = left.or_else(|| {
            h.output().platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::OpenUrl(o) => Some(o.url.clone()),
                _ => None,
            })
        });
    }
    assert!(left.is_some_and(|u| u.starts_with("https://gitlab.com/oauth/authorize?")), "the page did not go to GitLab");
    let pending = tab.map().get("texcraft.forge.pending").cloned().unwrap_or_default();
    let state = serde_json::from_str::<serde_json::Value>(&pending).unwrap_or_default()["state"].as_str().unwrap_or_default().to_owned();

    // The page that comes back from GitLab.
    let mut h = page_with(session(library()), &local, &tab, &script, &fake);
    h.state_mut().set_live_auto_online(false);
    ui_cmd::run_with(h.state_mut(), "app.name", &json!({"name": "Ada"}));
    h.key_press(egui::Key::Escape);
    h.run();
    script.answer(200, json!({"access_token": ACCESS, "refresh_token": "r", "expires_in": 7200, "scope": "api read_user"}));
    script.answer(200, json!({"name": "Ada Lovelace", "username": "ada"}));
    h.state_mut().forge_sign_in_returned(json!({"code": "c", "state": state}));
    for _ in 0..1000 {
        h.step();
        if h.state().session().live_project() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(h.state().session().live_project(), "signed in, and the project is not shared");
}

/// Issues #275 and #276: GitLab no longer takes the sign-in of a live project's owner. The Live
/// panel offers to sign in again, where it says so; Settings › Accounts agrees; and once signed
/// in, the project reaches its repository by itself.
#[test]
fn a_live_project_whose_sign_in_is_over_offers_to_sign_in_again() {
    let (script, local, tab) = (Script::default(), crate::connections::Memory::default(), crate::connections::Memory::default());
    let fake = FakeGitLab::new("https://gitlab.com", "ada/paper", ACCESS, &[("main.tex", b"\\documentclass{article}\n")]);
    let mut h = page_with(in_browser(texcraft_engine::library::Library::default()), &local, &tab, &script, &fake);
    h.state_mut().set_live_auto_online(false);
    ui_cmd::run_with(h.state_mut(), "app.name", &json!({"name": "Ada"}));
    let run = |h: &mut Harness<'_, App>, command: &str, params: serde_json::Value| {
        h.state_mut().control("engine.execute", &json!({"command": command, "params": params}))
    };
    let sign_in = |h: &mut Harness<'_, App>| {
        let pending = tab.map().get("texcraft.forge.pending").cloned().unwrap_or_default();
        let state = serde_json::from_str::<serde_json::Value>(&pending).unwrap_or_default()["state"].as_str().unwrap_or_default().to_owned();
        script.answer(200, json!({"access_token": ACCESS, "refresh_token": "r", "expires_in": 7200, "scope": "api read_user"}));
        script.answer(200, json!({"name": "Ada Lovelace", "username": "ada"}));
        h.state_mut().forge_sign_in_returned(json!({"code": "c", "state": state}));
    };
    let until = |h: &mut Harness<'_, App>, what: &str, done: &dyn Fn(&App) -> bool| {
        for _ in 0..1000 {
            h.step();
            if done(h.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{what}");
    };
    let account = |h: &mut Harness<'_, App>| run(h, "accounts.list", json!({})).to_string();

    run(&mut h, "forge.sign_in", json!({"service": "gitlab"}));
    sign_in(&mut h);
    until(&mut h, "not signed in", &|a| a.session().forge_signed_in_at("https://gitlab.com").is_some());
    run(&mut h, "forge.open", json!({"url": "https://gitlab.com/ada/paper"}));
    until(&mut h, "the project did not open", &|a| a.session().forge().is_some() && !a.session().live_repo_busy());
    run(&mut h, "live.share", json!({}));
    until(&mut h, "not shared", &|a| a.session().live_project() && !a.session().live_repo_busy());
    ui_cmd::run(h.state_mut(), "view.side.live");
    h.step();
    assert!(h.query_by_role_and_label(Role::Button, "Sign In Again").is_none(), "nothing is wrong yet");
    assert!(!account(&mut h).contains("\"expired\""));

    fake.fail_with(401, &[], "{\"message\":\"401 Unauthorized\"}");
    run(&mut h, "live.fetch", json!({}));
    until(&mut h, "the refusal is not noted", &|a| a.session().live_needs_sign_in().is_some());
    h.step();
    assert!(account(&mut h).contains("expired"), "the account still shows as signed in");
    h.get_by_role_and_label(Role::Button, "Sign In Again").click();
    let mut left = None;
    for _ in 0..5 {
        h.step();
        left = left.or_else(|| {
            h.output().platform_output.commands.iter().find_map(|c| match c {
                egui::OutputCommand::OpenUrl(o) => Some(o.url.clone()),
                _ => None,
            })
        });
    }
    assert!(left.is_some_and(|u| u.starts_with("https://gitlab.com/oauth/authorize?")), "the page did not go to GitLab");

    fake.heal();
    sign_in(&mut h);
    until(&mut h, "the project did not reach its repository", &|a| a.session().live_needs_sign_in().is_none() && !a.session().live_repo_busy());
    h.step();
    assert!(h.query_by_role_and_label(Role::Button, "Sign In Again").is_none());
    assert!(!account(&mut h).contains("\"expired\""));
}
