//! Save Project Online… through the window's dialog, against the fake forge and the git
//! server in memory (no network): the repository made, the history pushed, its page offered; a
//! name taken said in the dialog, which stays open.

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::forge::Service;
use texcraft_engine::forge::fake::Fake;
use texcraft_engine::gitwire::fake::Server;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const TOKEN: &str = "ghp-ui-save-test";

/// A scratch folder with a bare repository in it, `server.git`.
fn temp(name: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-save-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("server.git/objects/pack"))?;
    std::fs::create_dir_all(dir.join("server.git/refs/heads"))?;
    std::fs::write(dir.join("server.git/HEAD"), "ref: refs/heads/main\n")?;
    std::fs::write(dir.join("server.git/config"), "[core]\n\trepositoryformatversion = 0\n\tbare = true\n")?;
    Ok(dir)
}

/// A window with a project saved in `dir/My Paper`, the fake GitHub account and the git server.
fn harness(dir: &std::path::Path, fake: &Fake, server: &Server) -> Result<Harness<'static, App>, String> {
    harness_with(dir, fake, server, Prefs::default())
}

fn harness_with(dir: &std::path::Path, fake: &Fake, server: &Server, prefs: Prefs) -> Result<Harness<'static, App>, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let (fake, server) = (fake.clone(), server.clone());
    s.set_forge_transport(move || fake.transport());
    s.set_git_http(move || Box::new(server.clone()));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"}))?;
    s.execute("project.save_as", &json!({"path": dir.join("My Paper").display().to_string()}))?;
    let app = App::with_prefs(s, Prefs { auto_compile: false, ..prefs });
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .with_max_steps(60)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run();
    Ok(h)
}

/// Runs frames until the operation has ended.
fn settle(h: &mut Harness<'_, App>) -> bool {
    for _ in 0..500 {
        h.step();
        if h.state().session().git_busy().is_none() {
            h.run();
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

/// Opens the dialog and gives it the token (signing in is the dialog's first offer when this
/// build can).
fn open_with_token(h: &mut Harness<'_, App>) {
    ui_cmd::run(h.state_mut(), "forge.save_to_github");
    h.run();
    if h.query_by_label("Personal access token").is_none() {
        h.get_by_label("Use a personal access token instead").click();
        h.run();
    }
    h.get_by_label("Personal access token").click();
    h.run();
    h.get_by_label("Personal access token").type_text(TOKEN);
    h.run();
    settle(h);
}

#[test]
fn saving_to_github_through_the_dialog_pushes_the_history_and_offers_the_page() {
    let dir = temp("main").unwrap();
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = Server::new(&dir.join("server.git")).with_auth("x-access-token", TOKEN);
    let mut h = harness(&dir, &fake, &server).unwrap();
    open_with_token(&mut h);
    // The name comes from the folder's, made one a repository can have; private by default.
    let name = h.get_by_label("Name");
    assert_eq!(name.value().as_deref(), Some("My-Paper"));
    assert_eq!(
        h.get_by_label("Private: Who can see it").accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True),
        "private is not the default"
    );
    h.get_by_role_and_label(Role::Button, "Save to GitHub").click();
    // One frame: the save runs in the background, and its spinner repaints until `settle` sees it end.
    h.step();
    assert!(settle(&mut h), "the save did not end");
    assert!(h.query_by_label_contains("The project is in ada/My-Paper").is_some(), "the dialog does not say where the project is");
    assert!(h.query_by_role_and_label(Role::Button, "Open in Browser").is_some());
    assert!(server.get("refs/heads/main").is_some(), "the history was not pushed");
    assert_eq!(fake.created()[0]["private"], true);
    // The footer's Close (the title's row has one too).
    if let Some(close) = h.query_all_by_role_and_label(Role::Button, "Close").last() {
        close.click();
    }
    h.run();
    // The History panel's remote, with Push and Pull.
    let remotes = h.state_mut().control("engine.execute", &json!({"command": "git.remotes", "params": {}}));
    assert_eq!(remotes["result"]["url"], "https://github.com/ada/My-Paper.git", "{remotes}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_name_taken_is_said_in_the_dialog_which_stays_open() {
    let dir = temp("taken").unwrap();
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    fake.take("ada/My-Paper");
    let server = Server::new(&dir.join("server.git"));
    let mut h = harness(&dir, &fake, &server).unwrap();
    open_with_token(&mut h);
    h.get_by_role_and_label(Role::Button, "Save to GitHub").click();
    // One frame: the save runs in the background, and its spinner repaints until `settle` sees it end.
    h.step();
    assert!(settle(&mut h), "the save did not end");
    assert!(h.query_by_label_contains("choose another name").is_some(), "the dialog does not say the name is taken");
    assert!(h.query_by_label("Name").is_some(), "the dialog closed");
    // Another name goes.
    h.get_by_label("Name").click();
    h.run();
    h.get_by_label("Name").type_text("-2");
    h.run();
    h.get_by_role_and_label(Role::Button, "Save to GitHub").click();
    // One frame: the save runs in the background, and its spinner repaints until `settle` sees it end.
    h.step();
    assert!(settle(&mut h), "the save did not end");
    assert!(h.query_by_label_contains("The project is in ada/My-Paper-2").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A project on Overleaf (#279, #280, #281): Share the Project says why it cannot be live there and
/// offers a copy on GitLab or GitHub, Sync goes on naming Overleaf, and a mark the start page had
/// wrongly given the project goes.
#[test]
fn a_project_on_overleaf_is_not_taken_for_a_live_one_and_is_offered_a_copy() {
    let dir = temp("overleaf").unwrap();
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = Server::new(&dir.join("server.git"));
    let folder = dir.join("My Paper").display().to_string();
    let prefs = Prefs { live_projects: [folder.clone()].into(), recent: vec![folder.clone()], ..Prefs::default() };
    let mut h = harness_with(&dir, &fake, &server, prefs).unwrap();
    let remote = json!({"name": "origin", "url": "https://git.overleaf.com/69cb8d545624606190d85c57"});
    h.state_mut().control("engine.execute", &json!({"command": "git.set_remote", "params": remote}));
    ui_cmd::run_with(h.state_mut(), "app.name", &json!({"name": "Ada"}));
    ui_cmd::run(h.state_mut(), "project.share");
    // The remote is looked at every other second.
    h.run_steps(150);
    assert!(!h.state().session().live_shared(), "shared through Overleaf");
    assert!(h.query_by_label_contains("Overleaf cannot hold a live session").is_some(), "the panel does not say why");
    assert!(h.query_by_label_contains("Sync with Overleaf").is_some(), "Sync does not name Overleaf");
    let kept = h.state_mut().take_changed_prefs().expect("the mark did not change");
    assert!(!kept.live_projects.contains(&folder), "still marked as shared");
    h.get_by_label("Share on GitHub").click();
    h.run();
    assert!(h.query_by_label_contains("keeps its remote on Overleaf").is_some(), "the dialog does not say what becomes of Overleaf's");
    let _ = std::fs::remove_dir_all(&dir);
}

fn card_chosen(h: &Harness<'_, App>, name: &str) -> bool {
    h.get_by_role_and_label(Role::RadioButton, name).accesskit_node().toggled() == Some(egui::accesskit::Toggled::True)
}

/// History's Add Remote Server opens the dialog with a card per connection; what was typed stays
/// from one card to another, except the token, which would else go to another server.
#[test]
fn add_remote_server_offers_the_connections_and_keeps_a_token_to_its_server() {
    let dir = temp("cards").unwrap();
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = Server::new(&dir.join("server.git"));
    let mut h = harness(&dir, &fake, &server).unwrap();
    ui_cmd::run(h.state_mut(), "view.side.history");
    h.run();
    h.get_by_role_and_label(Role::Button, "Add Remote Server").click();
    h.run();
    assert!(h.query_by_label("Save Project Online").is_some(), "the button does not open the dialog");
    h.get_by_role_and_label(Role::RadioButton, "GitHub, Not signed in").click();
    h.run();
    assert!(card_chosen(&h, "GitHub, Not signed in") && !card_chosen(&h, "GitLab, Not signed in"));
    h.get_by_label("Name").click();
    h.run();
    h.get_by_label("Name").type_text("-draft");
    h.run();
    if h.query_by_label("Personal access token").is_none() {
        h.get_by_label("Use a personal access token instead").click();
        h.run();
    }
    h.get_by_label("Personal access token").click();
    h.run();
    h.get_by_label("Personal access token").type_text(TOKEN);
    h.run();
    settle(&mut h);
    h.get_by_role_and_label(Role::RadioButton, "GitLab, Not signed in").click();
    h.run();
    assert_eq!(h.get_by_label("Name").value().as_deref(), Some("My-Paper-draft"), "the name typed is lost");
    if h.query_by_label("Personal access token").is_none() {
        h.get_by_label("Use a personal access token instead").click();
        h.run();
    }
    assert!(h.get_by_label("Personal access token").value().unwrap_or_default().is_empty(), "GitHub's token is offered to GitLab");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Add a Connection… goes back to the dialog as it was, also when it is closed with nothing added;
/// opened from elsewhere later, it does not.
#[test]
fn add_a_connection_comes_back_to_the_dialog() {
    let dir = temp("add").unwrap();
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = Server::new(&dir.join("server.git"));
    let mut h = harness(&dir, &fake, &server).unwrap();
    ui_cmd::run(h.state_mut(), "forge.create_repository");
    h.run();
    h.get_by_label("Name").click();
    h.run();
    h.get_by_label("Name").type_text("-draft");
    h.run();
    h.get_by_role_and_label(Role::Button, "Add a Connection…, GitLab, GitHub or your server").click();
    h.run();
    assert!(h.query_by_label("Add a Connection").is_some(), "Add a Connection did not open");
    h.key_press(egui::Key::Escape);
    h.run();
    assert_eq!(h.get_by_label("Name").value().as_deref(), Some("My-Paper-draft"), "the dialog did not come back as it was");
    h.key_press(egui::Key::Escape);
    h.run();
    ui_cmd::run(h.state_mut(), "app.add_connection");
    h.run();
    h.key_press(egui::Key::Escape);
    h.run();
    assert!(h.query_by_label("Save Project Online").is_none(), "the dialog came back from a connection added elsewhere");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder that has a remote keeps it: the new one goes beside it, and the dialog says so first.
#[test]
fn a_folder_with_a_remote_gets_the_new_one_beside_it() {
    let dir = temp("beside").unwrap();
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = Server::new(&dir.join("server.git")).with_auth("x-access-token", TOKEN);
    let mut h = harness(&dir, &fake, &server).unwrap();
    let old = "https://git.example.org/ada/paper.git";
    h.state_mut().control("engine.execute", &json!({"command": "git.set_remote", "params": {"name": "origin", "url": old}}));
    open_with_token(&mut h);
    assert!(h.query_by_label_contains("keeps its remote on git.example.org").is_some(), "what becomes of the first remote is not said");
    h.get_by_role_and_label(Role::Button, "Save to GitHub").click();
    h.step();
    assert!(settle(&mut h), "the save did not end");
    assert!(h.query_by_label_contains("its remote, github,").is_some(), "the dialog does not name the new remote");
    let remotes = h.state_mut().control("engine.execute", &json!({"command": "git.remotes", "params": {}}));
    assert_eq!(remotes["result"]["url"], "https://github.com/ada/My-Paper.git", "Sync does not go to the new remote: {remotes}");
    assert!(remotes["result"]["remotes"].as_array().is_some_and(|r| r.iter().any(|r| r["url"] == old)), "the first remote is gone: {remotes}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Project Settings › Remote Servers: where the project is, Unlink, which asks first, and Add
/// Remote Server, which opens the same dialog as the History panel's.
#[test]
fn project_settings_lists_the_remotes_and_adds_one() {
    let dir = temp("project-settings").unwrap();
    let fake = Fake::account(Service::GitHub, "", "ada", TOKEN);
    let server = Server::new(&dir.join("server.git"));
    let mut h = harness(&dir, &fake, &server).unwrap();
    let open = |h: &mut Harness<'_, App>| {
        ui_cmd::run(h.state_mut(), "view.project_settings");
        h.run();
        h.get_by_role_and_label(Role::Tab, "Remote Servers").click();
        h.run();
    };
    open(&mut h);
    assert!(h.query_by_label_contains("None yet").is_some(), "a project with no remote does not say so");
    // The History panel is closed: the only Add Remote Server is the dialog's.
    h.get_by_role_and_label(Role::Button, "Add Remote Server").click();
    h.run();
    assert_eq!(h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"], "forge_save");
    h.key_press(egui::Key::Escape);
    h.run();

    for (name, url) in [("origin", "https://ada:hunter2@git.example.org/ada/paper.git"), ("copy", "https://github.com/ada/paper.git")] {
        let set = h.state_mut().control("engine.execute", &json!({"command": "git.set_remote", "params": {"name": name, "url": url}}));
        assert_eq!(set["ok"], true, "{set}");
    }
    h.run();
    open(&mut h);
    assert!(h.query_by_label_contains("git.example.org/ada/paper").is_some(), "origin's address is not shown");
    assert!(h.query_by_label_contains("github.com/ada/paper").is_some(), "the second remote is not listed");
    assert!(h.query_by_label_contains("hunter2").is_none(), "a password in the address is shown");
    let synced = |h: &mut Harness<'_, App>| {
        h.state_mut().control("engine.execute", &json!({"command": "git.remotes", "params": {}}))["result"]["remote"].clone()
    };
    assert_eq!(synced(&mut h), "origin");
    h.get_by_role_and_label(Role::Button, "Sync with This Remote: GitHub (copy)").click();
    h.run();
    assert_eq!(synced(&mut h), "copy", "Sync goes where it went");
    assert!(h.query_by_role_and_label(Role::Button, "Sync with This Remote: GitHub (copy)").is_none(), "offered for the remote Sync goes to");
    assert!(h.query_by_role_and_label(Role::Button, "Sync with This Remote: git.example.org (origin)").is_some(), "no way back");
    h.get_by_role_and_label(Role::Button, "Unlink…: GitHub (copy)").click();
    h.run();
    assert!(h.query_by_label_contains("git remote “copy”").is_some(), "Unlink did not ask about the remote of its row");
    let _ = std::fs::remove_dir_all(&dir);
}
