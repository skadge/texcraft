//! Saving by itself and Sync (issues #34, #35): the changes are written once typing pauses or the
//! window loses the focus, versions are made at their moments only, a failed write is said and
//! asked about, and Sync makes a version, takes in the remote and sends the project, against the
//! git server in memory. The window's clock is the harness's: each step is a quarter second.

use std::path::{Path, PathBuf};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use serde_json::{Value, json};
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::gitwire::fake::Server;
use texcraft_ui_egui::App;

const TOKEN: &str = "ghp-ui-sync-test";

fn temp(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-autosave-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A project saved in `dir`, its main.tex "one".
fn saved(dir: &Path) -> Result<Session, String> {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "one\n"}))?;
    s.execute("project.save_as", &json!({"path": dir.display().to_string()}))?;
    Ok(s)
}

fn harness(s: Session) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.step();
    h
}

/// An edit, as the editor makes one, without letting the window's clock run.
fn edit(h: &mut Harness<'_, App>, text: &str) {
    let edit = json!({"command": "file.write", "params": {"path": "main.tex", "text": text}});
    assert_eq!(h.state_mut().control("engine.execute", &edit)["ok"], true);
}

fn steps(h: &mut Harness<'_, App>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

fn on_disk(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("main.tex")).unwrap_or_default()
}

fn versions(h: &mut Harness<'_, App>) -> usize {
    let list = h.state_mut().control("engine.execute", &json!({"command": "history.list", "params": {"limit": 1000}}));
    list["result"]["commits"].as_array().map_or(0, Vec::len)
}

/// Moves the window's clock `seconds` on, in one frame.
fn later(h: &mut Harness<'_, App>, seconds: f64) {
    let now = h.ctx.input(|i| i.time);
    h.input_mut().time = Some(now + seconds);
    h.step();
    h.input_mut().time = None;
}

#[test]
fn changes_are_written_once_typing_pauses_or_the_window_loses_the_focus() {
    let dir = temp("timing").unwrap();
    let mut h = harness(saved(&dir).unwrap());
    edit(&mut h, "two\n");
    steps(&mut h, 4);
    assert_eq!(on_disk(&dir), "one\n", "written while typing");
    assert!(h.query_by_label("Saving…").is_some(), "the top bar does not say the changes wait");
    // Typing again starts the pause again.
    edit(&mut h, "three\n");
    steps(&mut h, 4);
    assert_eq!(on_disk(&dir), "one\n", "written before the pause");
    steps(&mut h, 3);
    assert_eq!(on_disk(&dir), "three\n", "not written after the pause");
    assert!(!h.state().session().is_dirty());
    assert!(h.query_by_label("All changes saved").is_some());

    // Leaving the window writes at once.
    edit(&mut h, "four\n");
    h.step();
    h.input_mut().focused = false;
    h.step();
    assert_eq!(on_disk(&dir), "four\n", "not written when the window lost the focus");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_version_is_made_after_the_long_pause_and_on_closing_not_on_each_write() {
    let dir = temp("versions").unwrap();
    let mut h = harness(saved(&dir).unwrap());
    let first = versions(&mut h);
    for text in ["two\n", "three\n", "four\n"] {
        edit(&mut h, text);
        steps(&mut h, 8);
        assert_eq!(on_disk(&dir), text);
    }
    assert_eq!(versions(&mut h), first, "a version for a write");
    later(&mut h, 301.0);
    assert_eq!(versions(&mut h), first + 1, "no version after the long pause");
    later(&mut h, 301.0);
    assert_eq!(versions(&mut h), first + 1, "a version with nothing changed");

    edit(&mut h, "five\n");
    h.step();
    let before_closing = latest(&mut h);
    assert!(!h.state_mut().close_requested(), "closing asks although the window saves by itself");
    assert_eq!(on_disk(&dir), "five\n", "closing did not write");
    // The version on closing amends the session's automatic one (not pushed): one version of both.
    assert_eq!(versions(&mut h), first + 1, "closing added a version beside the session's automatic one");
    assert_ne!(latest(&mut h), before_closing, "closing made no version");
    let commit = latest(&mut h);
    let text = h.state_mut().control("engine.execute", &json!({"command": "history.show", "params": {"commit": commit, "path": "main.tex"}}));
    assert_eq!(text["result"]["text"], "five\n", "the version on closing does not hold the last change");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The latest version's id.
fn latest(h: &mut Harness<'_, App>) -> Value {
    let list = h.state_mut().control("engine.execute", &json!({"command": "history.list", "params": {"limit": 1}}));
    list["result"]["commits"][0]["id"].clone()
}

#[test]
fn a_write_that_fails_is_said_and_closing_asks_again() {
    let dir = temp("fails").unwrap();
    let folder = dir.join("paper");
    let mut h = harness(saved(&folder).unwrap());
    // The folder is gone, and a file is where it was: nothing can be written there.
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, "in the way").unwrap();
    edit(&mut h, "two\n");
    steps(&mut h, 8);
    assert!(h.state().session().is_dirty(), "a failed write is said to have worked");
    assert!(h.query_by_label("Not saved").is_some(), "the top bar does not say it");
    // Not tried again every frame: once the project changes, or the user asks.
    assert!(h.state_mut().close_requested(), "closing does not ask");
    steps(&mut h, 2);
    assert!(h.query_all_by_label_contains("could not be saved").next().is_some(), "the question does not say why it is asked");
    assert!(h.query_by_label("Try Again").is_some() && h.query_by_label("Don't Save").is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A bare repository at `dir`, as `git init --bare` makes it.
fn bare(dir: &Path) -> std::io::Result<PathBuf> {
    for sub in ["objects/pack", "objects/info", "refs/heads", "refs/tags"] {
        std::fs::create_dir_all(dir.join(sub))?;
    }
    std::fs::write(dir.join("HEAD"), "ref: refs/heads/main\n")?;
    std::fs::write(dir.join("config"), "[core]\n\trepositoryformatversion = 0\n\tbare = true\n")?;
    Ok(dir.to_path_buf())
}

fn reaching(mut s: Session, server: &Server) -> Session {
    let server = server.clone();
    s.set_git_http(move || Box::new(server.clone()));
    s
}

/// Runs frames until the transfer under way ends (it runs on a thread of its own); whether it
/// ended.
fn until_done(h: &mut Harness<'_, App>) -> bool {
    for _ in 0..500 {
        h.step();
        if h.state().session().git_busy().is_none() {
            h.step();
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

fn head(h: &mut Harness<'_, App>) -> Value {
    h.state_mut().control("engine.execute", &json!({"command": "history.status", "params": {}}))["result"]["head"].clone()
}

fn dialog(h: &mut Harness<'_, App>) -> Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["dialog"].clone()
}

#[test]
fn sync_sends_a_version_of_the_changes_and_counts_what_waits() {
    let dir = temp("sync").unwrap();
    let server = Server::new(&bare(&dir.join("server.git")).unwrap()).with_auth("x-access-token", TOKEN);
    let mut s = reaching(saved(&dir.join("a")).unwrap(), &server);
    s.execute("git.set_remote", &json!({"name": "origin", "url": "https://github.com/ada/paper.git"})).unwrap();
    s.execute("git.push", &json!({"token": TOKEN})).unwrap();
    let mut h = harness(s);
    assert!(h.query_by_label_contains("Sync with GitHub: up to date").is_some(), "no Sync beside the name, or not up to date");
    assert!(h.query_by_label_contains("to send").is_none(), "nothing waits, yet something is said to");

    edit(&mut h, "two\n");
    steps(&mut h, 8);
    assert!(h.query_by_label_contains("Sync with GitHub: 1 version to send").is_some(), "the change waiting is not counted");
    assert!(h.query_by_label("1 change to send").is_some(), "what waits is not said beside the button");
    h.query_by_label_contains("Sync with GitHub: 1 version to send").unwrap().click();
    assert!(until_done(&mut h), "the transfer did not end");
    let sent = server.get("refs/heads/main").map(|id| id.to_string());
    assert_eq!(sent.as_deref(), head(&mut h).as_str(), "the version was not sent");
    assert!(h.query_by_label_contains("Synced with origin/main").is_some(), "the status line does not say it");
    assert!(h.query_by_label_contains("Sync with GitHub: up to date").is_some());
    assert!(h.query_by_label("1 change to send").is_none(), "what was sent is still said to wait");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_sync_in_conflict_opens_the_conflict_view_and_settling_syncs() {
    let dir = temp("conflict").unwrap();
    let server = Server::new(&bare(&dir.join("server.git")).unwrap()).with_auth("x-access-token", TOKEN);
    let mut a = reaching(saved(&dir.join("a")).unwrap(), &server);
    a.execute("git.set_remote", &json!({"name": "origin", "url": "https://github.com/ada/paper.git"})).unwrap();
    a.execute("project.sync", &json!({"token": TOKEN})).unwrap();
    // Another copy changes the same line and sends it first.
    let mut b = reaching(Session::with_backend(Box::new(Unavailable("tests".into()))), &server);
    copy(&dir.join("a"), &dir.join("b")).unwrap();
    b.execute("project.open", &json!({"path": dir.join("b").display().to_string()})).unwrap();
    b.execute("file.write", &json!({"path": "main.tex", "text": "theirs\n"})).unwrap();
    b.execute("project.sync", &json!({"token": TOKEN})).unwrap();

    let mut h = harness(a);
    edit(&mut h, "mine\n");
    steps(&mut h, 8);
    h.query_by_label_contains("Sync with").unwrap().click();
    assert!(until_done(&mut h), "the transfer did not end");
    // The file in conflict is shown passage by passage, in the editor's place.
    let shown = h.state_mut().control("ui.inspect", &json!({}))["result"]["conflict_view"]["open"].clone();
    assert_eq!(shown, "main.tex", "the files in conflict are not offered");
    h.get_by_label_contains("Keep All Mine").click();
    h.step();
    h.step();
    h.get_by_label("Sync Now").click();
    assert!(until_done(&mut h), "the transfer did not end");
    b.execute("project.sync", &json!({})).unwrap();
    let path = texcraft_engine::project::ProjectPath::new("main.tex").unwrap();
    assert_eq!(b.project().text(&path).ok(), Some("mine\n"), "mine did not reach the remote");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[test]
fn an_overleaf_remote_is_named_and_its_token_asked_for() {
    const OVERLEAF: &str = "olp_ui0test0token";
    let dir = temp("overleaf").unwrap();
    let server = Server::new(&bare(&dir.join("server.git")).unwrap()).with_auth("git", OVERLEAF);
    let mut s = reaching(saved(&dir.join("p")).unwrap(), &server);
    s.execute("git.set_remote", &json!({"name": "origin", "url": "https://git@git.overleaf.com/69cb8d545624606190d85c57"})).unwrap();
    let mut h = harness(s);
    let sync = h.query_by_label_contains("Sync with Overleaf:").map(|n| n.accesskit_node().role());
    assert_eq!(sync, Some(egui::accesskit::Role::Button), "the Sync button does not name the service");
    assert!(h.query_by_label("Overleaf").is_none(), "the service is still named beside Sync, outside it");
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.side.history");
    h.step();
    assert!(h.query_by_label("Overleaf").is_some(), "the History panel does not name the service");

    h.query_by_label_contains("Sync with").unwrap().click();
    steps(&mut h, 3);
    assert_eq!(dialog(&mut h), "git_token", "no token is asked for");
    let settings = "Open Overleaf settings in your browser";
    assert!(h.query_by_role_and_label(egui::accesskit::Role::Button, settings).is_some(), "no way to where Overleaf's token is made");
    h.get_by_label("Token").type_text(OVERLEAF);
    h.step();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Sync").click();
    assert!(until_done(&mut h), "the transfer did not end");
    let sent = server.get("refs/heads/main").map(|id| id.to_string());
    assert_eq!(sent.as_deref(), head(&mut h).as_str(), "nothing reached the server");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_history_panel_offers_push_and_pull_as_buttons_and_no_commit() {
    let dir = temp("panel").unwrap();
    let server = Server::new(&bare(&dir.join("server.git")).unwrap()).with_auth("x-access-token", TOKEN);
    let mut s = reaching(saved(&dir.join("p")).unwrap(), &server);
    s.execute("git.set_remote", &json!({"name": "origin", "url": "https://github.com/ada/paper.git"})).unwrap();
    let mut h = harness(s);
    texcraft_ui_egui::ui_cmd::run(h.state_mut(), "view.side.history");
    h.step();
    let button = egui::accesskit::Role::Button;
    assert!(h.query_by_role_and_label(button, "Push: nothing sent to the remote yet").is_some(), "Push does not say what it sends");
    assert!(h.query_by_role_and_label(button, "Pull").is_some());
    assert!(h.query_by_label("Commit…").is_none(), "the greyed Commit… is still there");
    assert!(h.query_by_label_contains("git repository of its own").is_none(), "the long explanation is still there");
    assert!(h.query_by_role_and_label(button, "Name This Version…").is_some());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The accessible description of the project's name in the top bar: how saving stands.
fn saving_said(h: &Harness<'_, App>) -> String {
    h.get_by_label_contains(": rename the project").accesskit_node().description().unwrap_or_default()
}

#[test]
fn all_changes_saved_fades_after_the_save_and_comes_back_with_a_change() {
    let dir = temp("fade").unwrap();
    let mut h = harness(saved(&dir).unwrap());
    edit(&mut h, "two\n");
    steps(&mut h, 8);
    assert!(!h.state().session().is_dirty(), "not written after the pause");
    assert!(h.query_by_label("All changes saved").is_some(), "not said right after the save");
    later(&mut h, 2.0);
    assert!(h.query_by_label("All changes saved").is_some(), "gone before a few seconds");
    later(&mut h, 2.0);
    assert!(h.query_by_label("All changes saved").is_none(), "still shown long after the save");
    assert_eq!(saving_said(&h), "All changes saved", "screen readers lose how saving stands once the words fade");

    edit(&mut h, "three\n");
    h.step();
    assert!(h.query_by_label("Saving…").is_some(), "a change does not bring the state back");
    steps(&mut h, 8);
    assert!(h.query_by_label("All changes saved").is_some(), "the next save is not said");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An edit, then frames until it is written: "All changes saved" begins in that frame.
fn until_saved(h: &mut Harness<'_, App>, text: &str) {
    edit(h, text);
    for _ in 0..40 {
        h.step();
        if !h.state().session().is_dirty() {
            break;
        }
    }
    assert!(h.query_by_label("All changes saved").is_some(), "the save is not said");
}

/// Seconds "All changes saved" stays whole (issue #61: about three).
fn autosave_shown() -> f64 {
    3.0
}

#[test]
fn with_reduced_motion_all_changes_saved_goes_without_fading() {
    let dir = temp("fade-reduced").unwrap();
    let mut h = harness(saved(&dir).unwrap());
    until_saved(&mut h, "two\n");
    // Just after its time, it is fading when motion is allowed...
    later(&mut h, autosave_shown() + 0.05);
    assert!(h.query_by_label("All changes saved").is_some(), "gone at once, without the fade");
    // ...and gone at once when it is not.
    h.ctx.all_styles_mut(|s| s.animation_time = 0.0);
    until_saved(&mut h, "three\n");
    later(&mut h, autosave_shown() + 0.05);
    assert!(h.query_by_label("All changes saved").is_none(), "faded although motion is reduced");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn not_saved_does_not_fade() {
    let dir = temp("fails-stay").unwrap();
    let folder = dir.join("paper");
    let mut h = harness(saved(&folder).unwrap());
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, "in the way").unwrap();
    edit(&mut h, "two\n");
    steps(&mut h, 8);
    later(&mut h, 30.0);
    assert!(h.query_by_label("Not saved").is_some(), "the failure faded");
    assert!(saving_said(&h).starts_with("Not saved: "), "the project's name does not say why it is not saved");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn on_a_phone_the_sync_button_stays_whole_beside_the_title() {
    let dir = temp("phone").unwrap();
    let mut s = saved(&dir).unwrap();
    s.execute("git.set_remote", &json!({"name": "origin", "url": "https://git@git.overleaf.com/69cb8d545624606190d85c57"})).unwrap();
    let width = 400.0;
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(width, 820.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    steps(&mut h, 4);
    let sync = h.get_by_label_contains("Sync with Overleaf:").rect();
    let title = h.get_by_label_contains(": rename the project").rect();
    assert!(sync.left() >= title.right(), "the button overlaps the project's name");
    assert!(sync.right() <= width, "the button is cut by the window's edge");
    // The mark and a word at least.
    assert!(sync.width() > sync.height(), "the button is squeezed to less than its icon and word");
    std::fs::remove_dir_all(&dir).unwrap();
}
