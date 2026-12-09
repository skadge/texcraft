//! Two windows in one live session (docs/collaboration.md §3), linked through an in-process hub:
//! what one types reaches the other, which shows the writer's caret and name, their badge, and
//! the chat.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_collab::Loopback;
use texcraft_compile::Unavailable;
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

type Window = Harness<'static, App>;

fn window(session: Session) -> Window {
    let app = App::with_prefs(session, Prefs { auto_compile: false, ..Prefs::default() });
    let mut h = Harness::builder().with_size(egui::vec2(1300.0, 760.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(3);
    h
}

/// Ada hosts a two-file project, Bob joins it; both windows show the session's panel.
#[cfg(test)]
fn pair() -> (Window, Window, Loopback) {
    let hub = Loopback::new();
    let mut ada = Session::with_backend(Box::new(Unavailable("tests".into())));
    ada.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\n\\input{intro}\n\\end{document}\n"}))
        .unwrap();
    ada.execute("file.new", &json!({"path": "intro.tex", "text": "Live editing, together.\nA second line.\n"})).unwrap();
    ada.live_host(Box::new(hub.connect()), "Ada").unwrap();
    let mut bob = Session::with_backend(Box::new(Unavailable("tests".into())));
    let folder = std::env::temp_dir().join(format!("texcraft-live-window-{}-{:?}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&folder);
    bob.live_join(Box::new(hub.connect()), "loopback", folder, "Bob").unwrap();
    let (mut a, mut b) = (window(ada), window(bob));
    for w in [&mut a, &mut b] {
        ui_cmd::run(w.state_mut(), "view.side.live");
        w.state_mut().control("engine.execute", &json!({"command": "file.open", "params": {"path": "intro.tex"}}));
    }
    settle(&mut a, &mut b);
    (a, b, hub)
}

/// Frames in both windows until what each sent has arrived.
fn settle(a: &mut Window, b: &mut Window) {
    for _ in 0..6 {
        a.run_steps(2);
        b.run_steps(2);
    }
}

fn text(w: &Window, path: &str) -> String {
    let p = ProjectPath::new(path).ok();
    p.and_then(|p| w.state().session().project().text(&p).ok().map(str::to_owned)).unwrap_or_default()
}

#[test]
fn typing_in_one_window_shows_in_the_other_with_the_writers_caret_and_badge() {
    let (mut ada, mut bob, _hub) = pair();
    assert_eq!(text(&bob, "intro.tex"), text(&ada, "intro.tex"), "Bob did not get the project");
    bob.get_by_label("intro.tex source").focus();
    bob.run();
    bob.get_by_label("intro.tex source").type_text("Bob says hi. ");
    settle(&mut ada, &mut bob);
    assert!(text(&ada, "intro.tex").contains("Bob says hi. "), "Bob's typing did not reach Ada: {:?}", text(&ada, "intro.tex"));
    assert!(ada.query_by_label_contains("Bob: click to follow").is_some(), "Ada's top bar has no badge for Bob");
}

#[test]
fn a_message_in_the_chat_reaches_the_other_window() {
    let (mut ada, mut bob, _hub) = pair();
    bob.get_by_label("Message everyone").focus();
    bob.run();
    bob.get_by_label("Message everyone").type_text("Shall I take the introduction?");
    bob.key_press(egui::Key::Enter);
    settle(&mut ada, &mut bob);
    assert!(ada.query_by_label_contains("Shall I take the introduction?").is_some(), "the message did not reach Ada's chat");
    assert!(bob.query_by_label_contains("Shall I take the introduction?").is_some(), "Bob's own message is not in his chat");
}

/// A live project with nobody else online: the panel says where it is shared, what was typed goes
/// to the repository with Save to the Repository Now, and the panel then says when it last saved.
#[test]
fn a_live_project_alone_saves_what_was_typed_to_its_repository() {
    let backend = texcraft_collab::Memory::new();
    let mut ada = Session::with_backend(Box::new(Unavailable("tests".into())));
    ada.set_author(Some(texcraft_engine::review::Author::new("Ada", "a1".repeat(32))));
    ada.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n"}))
        .unwrap();
    ada.live_share_with(Box::new(backend.clone())).unwrap();
    assert!(ada.live_repo_wait(10.0));
    let mut w = window(ada);
    ui_cmd::run(w.state_mut(), "view.side.live");
    w.state_mut().control("engine.execute", &json!({"command": "file.open", "params": {"path": "main.tex"}}));
    w.run_steps(3);
    assert!(w.query_by_label_contains("Live through").is_some(), "the panel does not say where the project is shared");
    let published = || backend.store.lock().map(|s| s.updates.len()).unwrap_or_default();
    let before = published();
    w.get_by_label("main.tex source").focus();
    w.run_steps(2);
    w.get_by_label("main.tex source").type_text("Typed alone. ");
    // The panel's questions to the backend (who takes part) end first: the button waits for them.
    for _ in 0..500 {
        w.run_steps(1);
        if !w.state().session().live_repo_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    w.run_steps(2);
    w.get_by_label("Save to the Repository Now").click();
    for _ in 0..500 {
        w.run_steps(1);
        if published() > before && w.state().session().live_repo_status().is_some_and(|s| s.published_at.is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    w.run_steps(2);
    assert!(
        published() > before,
        "nothing reached the repository: {:?} busy {}",
        w.state().session().live_repo_status(),
        w.state().session().live_repo_busy()
    );
    assert!(w.query_by_label_contains("Last saved to the repository").is_some(), "the panel does not say it saved");
}

/// Watching a live project (read access only): the editor says it is read-only, and what is
/// typed is taken back, with why said.
#[test]
fn a_watchers_editor_is_read_only_and_takes_typing_back() {
    let shared = texcraft_collab::Memory::new();
    let mut ada = Session::with_backend(Box::new(Unavailable("tests".into())));
    ada.set_author(Some(texcraft_engine::review::Author::new("Ada", "a1".repeat(32))));
    ada.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n\\begin{document}\nHello.\n\\end{document}\n"}))
        .unwrap();
    ada.live_share_with(Box::new(shared.clone())).unwrap();
    assert!(ada.live_repo_wait(10.0));
    let mut carol = Session::with_backend(Box::new(Unavailable("tests".into())));
    let mut watcher = shared.clone();
    watcher.access = Some(texcraft_collab::Access::Read);
    assert!(carol.live_open_with(Box::new(watcher)).unwrap());
    carol.live_repo_wait(10.0);
    assert!(carol.live_watching());
    let mut w = window(carol);
    w.state_mut().control("engine.execute", &json!({"command": "file.open", "params": {"path": "main.tex"}}));
    w.run_steps(3);
    let before = text(&w, "main.tex");
    assert!(w.get_by_label("main.tex source").accesskit_node().data().is_read_only(), "the editor does not say it is read-only");
    w.get_by_label("main.tex source").focus();
    w.run_steps(2);
    w.get_by_label("main.tex source").type_text("Carol was here. ");
    w.run_steps(3);
    assert_eq!(text(&w, "main.tex"), before, "a watcher's typing reached the project");
    assert!(w.query_by_label_contains("You may watch this project").is_some(), "why the typing was taken back is not said");
}

/// Share the Project for a project on no forge: the Live panel offers GitLab and GitHub, and the
/// one chosen opens Save Project to…, which says that everyone needs an account there.
#[test]
fn sharing_a_project_on_no_forge_offers_the_forges_and_says_everyone_needs_an_account() {
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
    let mut w = window(s);
    ui_cmd::run_with(w.state_mut(), "app.name", &json!({"name": "Ada"}));
    ui_cmd::run(w.state_mut(), "project.share");
    w.run_steps(3);
    assert!(w.query_by_label("Save to GitLab and Share the Project").is_some(), "GitLab is not offered");
    w.get_by_label("Save to GitHub and Share the Project").click();
    w.run_steps(3);
    let note = w.query_by_label_contains("needs an account on GitHub");
    assert!(note.is_some(), "the dialog does not say that everyone needs a GitHub account");
}

/// One name for reviews and live sessions (issue #108): typed in Settings › General, it is the
/// comments' author at once (no second step) and the Live panel's, which asks for none; typed in
/// the Live panel when there was none, it is Settings' and the comments'.
#[test]
fn one_name_typed_in_settings_or_the_live_panel_is_everywhere() {
    let project = || {
        let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
        s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
        s
    };
    let mut w = window(project());
    ui_cmd::run_with(w.state_mut(), "app.settings", &json!({"tab": "general"}));
    w.run_steps(2);
    w.get_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").focus();
    w.run();
    w.get_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").type_text("Ada");
    w.run_steps(2);
    let author = w.state().session().author().cloned();
    assert!(
        author.as_ref().is_some_and(|a| a.name == "Ada" && !a.key.is_empty()),
        "the name typed in Settings is not the comments' author: {author:?}"
    );
    w.key_press(egui::Key::Escape);
    w.run_steps(2);
    ui_cmd::run(w.state_mut(), "view.side.live");
    w.run_steps(3);
    assert!(w.query_by_label_contains("Ada").is_some(), "the Live panel does not show the name set in Settings");
    assert!(w.query_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").is_none(), "the Live panel asks for a name again");

    let mut w = window(project());
    ui_cmd::run(w.state_mut(), "view.side.live");
    w.run_steps(2);
    let field = w.get_by_role_and_label(egui::accesskit::Role::TextInput, "Your name");
    field.focus();
    w.run();
    w.get_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").type_text("Bob");
    w.key_press(egui::Key::Enter);
    w.run_steps(2);
    assert_eq!(w.state().session().author().map(|a| a.name.clone()).as_deref(), Some("Bob"), "the name typed in the Live panel is not the comments'");
    ui_cmd::run_with(w.state_mut(), "app.settings", &json!({"tab": "general"}));
    w.run_steps(2);
    assert_eq!(w.get_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").value().as_deref(), Some("Bob"), "Settings does not show it");
}

/// Ada's project, opened from a GitLab (the forge's test double) and shared live through its web
/// API, as the browser does: the Live panel then has its people, its link and the forge's users.
#[cfg(test)]
fn shared_on_gitlab(name: &str) -> (Session, texcraft_engine::forge::fake::Fake) {
    use texcraft_engine::forge::fake::Fake;
    let fake = Fake::new("https://gitlab.example", "ada/paper", "tok", &[("main.tex", b"\\documentclass{article}\n".as_slice())]);
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    s.set_author(Some(texcraft_engine::review::Author::new("Ada", "a1".repeat(32))));
    let store = std::env::temp_dir().join(format!("texcraft-live-panel-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&store);
    s.set_live_store(store);
    let served = fake.clone();
    s.set_forge_transport(move || served.transport());
    s.execute("forge.open", &json!({"url": fake.address().web_url(), "token": "tok"})).unwrap();
    // Opening asks the forge whether the project is live; sharing waits for the answer.
    s.live_repo_wait(10.0);
    s.execute("live.share", &json!({})).unwrap();
    assert!(s.live_repo_wait(10.0), "sharing did not settle");
    (s, fake)
}

/// Frames until the live project's backend has nothing left to do.
fn idle(w: &mut Window) {
    for _ in 0..500 {
        w.run_steps(1);
        if !w.state().session().live_repo_busy() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    w.run_steps(2);
}

/// The field people are invited by (by their user name on the forge).
fn invite_field(w: &Window) -> egui_kittest::Node<'_> {
    w.get_by(|n| n.role() == egui::accesskit::Role::TextInput && n.label().is_some_and(|l| l.contains("user name")))
}

/// Inviting a name the forge does not know (issue #110): the panel says so in a few words, next
/// to the field, and nobody is added.
#[test]
fn inviting_a_name_the_forge_does_not_know_says_so_by_the_field() {
    let (s, fake) = shared_on_gitlab("no-user");
    let mut w = window(s);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    invite_field(&w).focus();
    w.run();
    invite_field(&w).type_text("zed");
    w.run();
    w.get_by_label_contains("Invite to the Project").scroll_to_me();
    w.run();
    w.get_by_label_contains("Invite to the Project").click();
    idle(&mut w);
    let said = w.query_by_label_contains("No user zed on GitLab");
    assert!(said.is_some(), "the panel does not say that GitLab has no user zed");
    assert!(w.query_by_label_contains("could not be read").is_none(), "said as a failed request");
    assert!(fake.members().is_empty(), "someone was added: {:?}", fake.members());
}

/// Sharing waits for a name (issue #107): File › Share the Project on a project already on a
/// forge shares nothing without one; the panel's Share button is disabled, with why said beside
/// it and on the button for screen readers; once a name is typed, it shares.
#[test]
fn sharing_waits_for_a_name_and_says_why() {
    use egui::accesskit::Role;
    use texcraft_engine::forge::fake::Fake;
    let fake = Fake::new("https://gitlab.example", "ada/paper", "tok", &[("main.tex", b"\\documentclass{article}\n".as_slice())]);
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let served = fake.clone();
    s.set_forge_transport(move || served.transport());
    s.execute("forge.open", &json!({"url": fake.address().web_url(), "token": "tok"})).unwrap();
    s.live_repo_wait(10.0);
    let mut w = window(s);
    ui_cmd::run(w.state_mut(), "project.share");
    w.run_steps(3);
    assert!(!w.state().session().live_project(), "shared without a name");
    let share = w.get_by_role_and_label(Role::Button, "Share the Project");
    assert!(share.accesskit_node().is_disabled(), "Share is offered without a name");
    let why = share.accesskit_node().description().unwrap_or_default().to_owned();
    assert!(why.contains("name"), "the button does not say why it is disabled: {why:?}");
    assert!(w.query_by_label(&why).is_some(), "why is not written beside the button");

    w.get_by_role_and_label(Role::TextInput, "Your name").focus();
    w.run();
    w.get_by_role_and_label(Role::TextInput, "Your name").type_text("Ada");
    w.run_steps(2);
    assert!(
        !w.get_by_role_and_label(Role::Button, "Share the Project").accesskit_node().is_disabled(),
        "a name was typed and Share is still disabled"
    );
    w.get_by_role_and_label(Role::Button, "Share the Project").click();
    idle(&mut w);
    assert!(w.state().session().live_project(), "not shared once a name was typed");
    assert_eq!(w.state().session().author().map(|a| a.name.clone()).as_deref(), Some("Ada"));
}
