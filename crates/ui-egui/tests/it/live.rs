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

/// A window that does not go online by itself: the project's relays are public ones.
fn window(session: Session) -> Window {
    window_with(session, Prefs { auto_compile: false, ..Prefs::default() }, false)
}

fn window_with(session: Session, prefs: Prefs, online: bool) -> Window {
    let mut app = App::with_prefs(session, prefs);
    app.set_live_auto_online(online);
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1300.0, 760.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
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

/// A live project with nobody else online: what was typed goes to the repository with Sync Now
/// (in the panel's ⋯ menu), which then says when it last saved.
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
    more(&mut w);
    w.get_by_label_contains("Sync Now").click();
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
    more(&mut w);
    assert!(w.query_by_label_contains("Sync Now, saved").is_some(), "the panel does not say when it saved");
}

/// Opens the Live panel's ⋯ menu.
fn more(w: &mut Window) {
    w.get_by_role_and_label(egui::accesskit::Role::Button, "More").click();
    w.run_steps(2);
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
    assert!(w.query_by_label("Share on GitLab").is_some(), "GitLab is not offered");
    w.get_by_label("Share on GitHub").click();
    w.run_steps(3);
    let note = w.query_by_label_contains("needs an account on GitHub");
    assert!(note.is_some(), "the dialog does not say that everyone needs a GitHub account");
}

/// One name for reviews and live sessions (issue #108): typed in Settings › General, it is the
/// comments' author at once (no second step) and the Live panel's, which asks for none. While
/// there is none, the Live panel says so and Open Settings leads there (issue #116).
#[test]
fn one_name_typed_in_settings_is_everywhere_and_the_live_panel_leads_there() {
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
    assert!(w.query_by_label_contains("Set it once, in Settings").is_none(), "the Live panel still asks for the name set in Settings");
    assert!(
        !w.get_by_role_and_label(egui::accesskit::Role::Button, "Share on GitLab").accesskit_node().is_disabled(),
        "sharing still waits for a name"
    );
    assert!(w.query_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").is_none(), "the Live panel asks for a name again");

    let mut w = window(project());
    ui_cmd::run(w.state_mut(), "view.side.live");
    w.run_steps(2);
    assert!(w.query_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").is_none(), "the Live panel asks for a name itself");
    assert!(w.query_by_label_contains("The others see your name").is_some(), "the Live panel does not say a name is needed");
    w.get_by_role_and_label(egui::accesskit::Role::Button, "Open Settings").click();
    w.run_steps(2);
    let field = w.get_by_role_and_label(egui::accesskit::Role::TextInput, "Your name");
    field.focus();
    w.run();
    w.get_by_role_and_label(egui::accesskit::Role::TextInput, "Your name").type_text("Bob");
    w.run_steps(2);
    assert_eq!(w.state().session().author().map(|a| a.name.clone()).as_deref(), Some("Bob"), "the name typed in Settings is not the comments'");
    w.key_press(egui::Key::Escape);
    w.run_steps(2);
    assert!(w.query_by_label_contains("The others see your name").is_none(), "the Live panel still asks for a name");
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

/// Opens the invite card (Invite Someone…): its field has the keyboard.
fn open_invite(w: &mut Window) {
    w.get_by_role_and_label(egui::accesskit::Role::Button, "Invite Someone…").click();
    // The panel scrolls the card into view.
    w.run_steps(30);
}

/// Inviting a name the forge does not know (issue #110): the panel says so in a few words, in
/// the invite card by the field, which stays open, and nobody is added.
#[test]
fn inviting_a_name_the_forge_does_not_know_says_so_by_the_field() {
    let (s, fake) = shared_on_gitlab("no-user");
    let mut w = window(s);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    open_invite(&mut w);
    assert!(invite_field(&w).is_focused(), "the invite field does not take the keyboard when the card opens");
    invite_field(&w).type_text("zed");
    w.run();
    w.get_by_label("Add to the Project").click();
    idle(&mut w);
    let said = w.query_by_label_contains("No user zed on GitLab");
    assert!(said.is_some(), "the panel does not say that GitLab has no user zed");
    assert!(w.query_by_label_contains("could not be read").is_none(), "said as a failed request");
    let by_field = invite_field(&w).rect().bottom() < w.get_by_label_contains("No user zed on GitLab").rect().top();
    assert!(by_field, "the error is not under the field, in the card");
    assert!(fake.members().is_empty(), "someone was added: {:?}", fake.members());
}

/// Sharing waits for a name (issue #107): File › Share the Project on a project already on a
/// forge shares nothing without one; the panel's Share button is disabled, with why said beside
/// it and on the button for screen readers; once a name is set, it shares.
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

    ui_cmd::run_with(w.state_mut(), "app.name", &json!({"name": "Ada"}));
    w.run_steps(2);
    assert!(!w.get_by_role_and_label(Role::Button, "Share the Project").accesskit_node().is_disabled(), "a name was set and Share is still disabled");
    w.get_by_role_and_label(Role::Button, "Share the Project").click();
    idle(&mut w);
    assert!(w.state().session().live_project(), "not shared once a name was set");
    assert_eq!(w.state().session().author().map(|a| a.name.clone()).as_deref(), Some("Ada"));
}

/// A live project goes online by itself (issue #109): opened in a window, its copy meets the
/// others through the project's relays, with no button to press.
#[test]
fn a_live_project_goes_online_by_itself() {
    let relay = texcraft_collab::relay::LocalRelay::start("127.0.0.1:0").unwrap();
    let backend = texcraft_collab::Memory::new();
    let mut ada = Session::with_backend(Box::new(Unavailable("tests".into())));
    ada.set_author(Some(texcraft_engine::review::Author::new("Ada", "a1".repeat(32))));
    ada.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
    ada.live_share_with(Box::new(backend.clone())).unwrap();
    assert!(ada.live_repo_wait(10.0));
    if let Some(room) = backend.store.lock().unwrap().room.as_mut() {
        room.relays = vec![relay.url()];
    }
    let mut bob = Session::with_backend(Box::new(Unavailable("tests".into())));
    bob.set_author(Some(texcraft_engine::review::Author::new("Bob", "b2".repeat(32))));
    assert!(bob.live_open_with(Box::new(backend.clone())).unwrap());
    assert!(bob.live_repo_wait(10.0));
    let mut w = window_with(bob, Prefs { auto_compile: false, ..Prefs::default() }, true);
    ui_cmd::run(w.state_mut(), "view.side.live");
    w.run_steps(5);
    let role = w.state().session().live_role().cloned();
    assert!(matches!(role, Some(texcraft_engine::live::Role::Online { .. })), "the live project is not online: {role:?}");
    assert!(w.query_by_label("Go Online").is_none(), "a button to go online is still offered");
    w.state_mut().control("engine.execute", &json!({"command": "session.leave"}));
}

/// The link alone lets nobody in: the panel puts inviting forward, under the people, and offers
/// the link once someone is invited (#255), to copy or by email; ⋯ has it for later.
#[test]
fn inviting_comes_first_and_the_link_once_someone_is_invited() {
    use egui::accesskit::Role;
    let (mut s, fake) = shared_on_gitlab("link");
    fake.add_user("bob");
    let link = s.execute("live.link", &json!({})).unwrap()["link"].as_str().unwrap_or_default().to_owned();
    let mut w = window(s);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    for label in ["Copy Link", "Email Link"] {
        assert!(w.query_by_role_and_label(Role::Button, label).is_none(), "{label} is offered before anyone is invited");
    }
    let people = w.get_by(|n| n.role() == Role::ListItem).rect();
    let invite = w.get_by_role_and_label(Role::Button, "Invite Someone…").rect();
    assert!(invite.top() >= people.bottom(), "inviting is not under the people");
    more(&mut w);
    w.get_by_role_and_label(Role::MenuItem, "Copy Link").click();
    w.step();
    assert!(copied(&w).contains(&link), "⋯ Copy Link did not copy the link");
    w.run_steps(2);
    open_invite(&mut w);
    invite_field(&w).type_text("bob");
    w.run();
    w.get_by_label("Add to the Project").click();
    idle(&mut w);
    w.get_by_role_and_label(Role::Button, "Copy Link").click();
    w.step();
    assert!(copied(&w).contains(&link), "Copy Link did not copy the link");
    w.run_steps(2);
    w.get_by_role_and_label(Role::Button, "Email Link").click();
    w.step();
    let opened = w.output().platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::OpenUrl(u) => Some(u.url.clone()),
        _ => None,
    });
    let opened = opened.unwrap_or_default();
    assert!(opened.starts_with("mailto:"), "Email Link opened {opened:?}");
    assert!(opened.contains(&texcraft_engine::forge::encode(&link)), "the email does not carry the link: {opened}");
}

/// What the last frame copied.
fn copied(w: &Window) -> Vec<String> {
    let commands = w.output().platform_output.commands.iter();
    commands
        .filter_map(|c| match c {
            egui::OutputCommand::CopyText(t) => Some(t.clone()),
            _ => None,
        })
        .collect()
}

/// Joining a live project without a name (#256): the window asks who one is, once, instead of
/// saying there is a problem; the name given, the person becomes a member and their work goes.
#[test]
fn joining_without_a_name_asks_for_it_and_goes_on() {
    use egui::accesskit::Role;
    let backend = texcraft_collab::Memory::new();
    let mut ada = Session::with_backend(Box::new(Unavailable("tests".into())));
    ada.set_author(Some(texcraft_engine::review::Author::new("Ada", "a1".repeat(32))));
    ada.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n"})).unwrap();
    ada.live_share_with(Box::new(backend.clone())).unwrap();
    assert!(ada.live_repo_wait(10.0));
    let mut bob = Session::with_backend(Box::new(Unavailable("tests".into())));
    bob.set_git_globals(Default::default());
    assert!(bob.live_open_with(Box::new(backend.clone())).unwrap());
    bob.live_repo_wait(10.0);
    let mut w = window(bob);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    assert!(!shows(&w, "Problem:"), "a missing name is said as a problem");
    w.run_steps(3);
    let name = w.get_by_role_and_label(Role::TextInput, "Your name");
    assert!(name.is_focused(), "the name's field does not have the keyboard");
    name.type_text("Bob");
    w.run_steps(2);
    w.get_by_role_and_label(Role::TextInput, "Your email").focus();
    w.run_steps(2);
    w.get_by_role_and_label(Role::TextInput, "Your email").type_text("bob@example.org");
    w.run_steps(2);
    w.get_by_role_and_label(Role::Button, "Continue").click();
    idle(&mut w);
    assert!(backend.store.lock().unwrap().members.iter().any(|m| m.name == "Bob"), "Bob is not a member once named");
    let identity = w.state_mut().control("engine.execute", &json!({"command": "git.identity"}));
    assert!(identity.to_string().contains("bob@example.org"), "the email is not kept: {identity}");
}

/// Sync in a live project (#259, #260): the one button that saves it, with what waits beside it.
#[test]
fn sync_saves_a_live_project_and_says_what_waits() {
    use egui::accesskit::Role;
    let (mut s, fake) = shared_on_gitlab("sync-both");
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}\n% synced\n"})).unwrap();
    let mut w = window(s);
    idle(&mut w);
    assert!(w.query_by_role_and_label(Role::Button, "Commit to GitLab…").is_none());
    assert!(shows(&w, "Changes to send"), "what waits is not said beside Sync");
    w.get_by(|n| n.role() == Role::Button && n.label().is_some_and(|l| l.starts_with("Sync with"))).click();
    // Until the app says the Sync ended: between two steps of a save nothing runs for a moment.
    for _ in 0..200 {
        w.run_steps(1);
        if shows(&w, "Synced with") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(shows(&w, "Synced with"), "the end of the Sync is not said");
    assert!(fake.files("main")["main.tex"].ends_with(b"% synced\n"), "Sync did not save the project");
    assert!(!shows(&w, "Changes to send"), "something still waits after Sync");
}

/// Previous collaborators (issue #109): someone invited is remembered in the preferences, and
/// offered as one types when inviting to a project on the same forge.
#[test]
fn previous_collaborators_are_remembered_and_offered_as_one_types() {
    let (s, fake) = shared_on_gitlab("previous");
    fake.add_user("bob");
    let carol = texcraft_engine::live::Collaborator::new("gitlab.example", "carol", Some("Carol Shaw".into()));
    let elsewhere = texcraft_engine::live::Collaborator::new("github.com", "cara", None);
    let prefs = Prefs { auto_compile: false, collaborators: vec![carol, elsewhere], ..Prefs::default() };
    let mut w = window_with(s, prefs, false);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    open_invite(&mut w);
    invite_field(&w).type_text("car");
    w.run_steps(2);
    assert!(w.query_by_label("cara, @cara").is_none(), "a user name on another forge is offered as one here");
    w.get_by_label_contains("Carol Shaw").click();
    w.run_steps(2);
    assert_eq!(invite_field(&w).value().as_deref(), Some("carol"), "choosing Carol did not give her user name");

    // By the keyboard: Down to the first one offered, Enter chooses it.
    invite_field(&w).focus();
    w.run();
    w.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    invite_field(&w).type_text("sha");
    w.run_steps(2);
    w.key_press(egui::Key::ArrowDown);
    w.run();
    w.key_press(egui::Key::Enter);
    w.run_steps(2);
    assert_eq!(invite_field(&w).value().as_deref(), Some("carol"), "Down and Enter did not choose Carol");
    assert!(invite_field(&w).is_focused(), "choosing moved the keyboard away from the field");

    w.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    invite_field(&w).type_text("bob");
    w.run();
    w.get_by_label("Add to the Project").click();
    idle(&mut w);
    let kept = w.state_mut().take_changed_prefs().map(|p| p.collaborators).unwrap_or_default();
    assert!(kept.iter().any(|c| c.login == "bob" && c.forge == "gitlab.example"), "Bob is not remembered: {kept:?}");
}

/// Someone known on another forge only (#272): choosing them asks for their user name on this one,
/// and once invited, both user names are theirs.
#[test]
fn inviting_someone_known_on_another_forge_learns_their_user_name_here() {
    let (s, fake) = shared_on_gitlab("elsewhere");
    fake.add_user("bob");
    let bee = texcraft_engine::live::Collaborator::new("github.com", "bee", Some("Bob Lee".into()));
    let mut w = window_with(s, Prefs { auto_compile: false, collaborators: vec![bee], ..Prefs::default() }, false);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    open_invite(&mut w);
    invite_field(&w).type_text("lee");
    w.run_steps(2);
    w.get_by_label("Bob Lee, @bee on github.com").click();
    w.run_steps(3);
    assert_eq!(invite_field(&w).value().unwrap_or_default(), "", "their user name elsewhere is taken for one here");
    assert!(shows(&w, "Type Bob Lee's user name"), "their user name here is not asked for");
    invite_field(&w).type_text("bob");
    w.run_steps(2);
    w.get_by_label("Add to the Project").click();
    idle(&mut w);
    let list = w.state_mut().control("engine.execute", &json!({"command": "collaborators.list", "params": {"search": "bee"}})).to_string();
    assert!(list.contains("Bob Lee") && list.contains("gitlab.example"), "the two user names are not one person's: {list}");
}

/// Settings › Collaborators (#272): someone added by hand with two user names, renamed, and
/// removed, all kept in the preferences.
#[test]
fn collaborators_are_added_edited_and_removed_in_the_settings() {
    use egui::accesskit::Role;
    let mut w = window(Session::with_backend(Box::new(Unavailable("tests".into()))));
    ui_cmd::run_with(w.state_mut(), "app.settings", &json!({"tab": "collaborators"}));
    w.run_steps(3);
    let fill = |w: &mut Window, field: &str, text: &str| {
        w.get_all_by_role_and_label(Role::TextInput, field).last().expect("no such field").focus();
        w.run_steps(2);
        w.get_all_by_role_and_label(Role::TextInput, field).last().expect("no such field").type_text(text);
        w.run_steps(2);
    };
    let kept = |w: &mut Window| w.state_mut().take_changed_prefs().map(|p| p.collaborators).unwrap_or_default();
    w.get_by_label("Add a Collaborator…").click();
    w.run_steps(3);
    fill(&mut w, "Name", "Bob Lee");
    fill(&mut w, "User name", "@bee");
    w.get_by_label("Add Another User Name").click();
    w.run_steps(2);
    fill(&mut w, "User name", "bob");
    w.get_by_label("Save the Collaborator").click();
    w.run_steps(3);
    let list = kept(&mut w);
    assert_eq!(list.len(), 2, "{list:?}");
    assert!(list.iter().all(|c| c.name.as_deref() == Some("Bob Lee") && c.person.is_some() && c.person == list[0].person), "{list:?}");
    assert!(list.iter().any(|c| c.login == "bee"), "the @ is kept, or Bob is not: {list:?}");

    w.get_by_label("Edit Bob Lee").click();
    w.run_steps(3);
    w.get_by_label("Remove the user name bee").click();
    w.run_steps(2);
    fill(&mut w, "Name", " Jr");
    w.get_by_label("Save the Collaborator").click();
    w.run_steps(3);
    let list = kept(&mut w);
    assert_eq!(list.iter().map(|c| (c.login.as_str(), c.name.as_deref())).collect::<Vec<_>>(), [("bob", Some("Bob Lee Jr"))]);

    w.get_by_label("Remove Bob Lee Jr").click();
    w.run_steps(3);
    w.get_by_label("Remove from the List").click();
    w.run_steps(3);
    assert!(w.state_mut().take_changed_prefs().is_some_and(|p| p.collaborators.is_empty()), "Bob is still kept");
}

/// The forge's name and picture of someone in the list (#272), asked for once they are shown.
#[test]
fn a_collaborators_name_and_picture_come_from_their_forge_once_shown() {
    let (mut s, fake) = shared_on_gitlab("picture");
    let png = include_bytes!("../../../../assets/app-icon/hicolor/128x128/apps/io.gitlab.severin_lemaignan.TeXCraft.png");
    fake.set_profile("bob", "Bob Lee", "https://gitlab.example/uploads/bob.png", png);
    s.set_forge_transport({
        let fake = fake.clone();
        move || fake.transport()
    });
    s.look_up_collaborators(true);
    let bob = texcraft_engine::live::Collaborator::new("gitlab.example", "bob", None);
    let mut w = window_with(s, Prefs { auto_compile: false, collaborators: vec![bob], ..Prefs::default() }, false);
    idle(&mut w);
    ui_cmd::run_with(w.state_mut(), "app.settings", &json!({"tab": "collaborators"}));
    for _ in 0..200 {
        w.run_steps(1);
        if shows(&w, "Bob Lee") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(shows(&w, "Bob Lee"), "their name did not come from the forge");
    assert!(fake.requests().iter().any(|r| r.contains("bob.png")), "their picture was not asked for");
}

/// One list of people (issue #116): those who take part on the forge and those here now merged,
/// each row saying where they are when here (with Follow), or what they may do and that they are
/// not here.
#[test]
fn the_people_list_shows_who_is_here_and_who_may_take_part() {
    use egui::accesskit::Role;
    use texcraft_engine::forge::fake::Fake;
    let relay = texcraft_collab::relay::LocalRelay::start("127.0.0.1:0").unwrap();
    let (mut ada, fake) = shared_on_gitlab("merged");
    fake.add_user("carol");
    ada.execute("live.invite", &json!({"user": "carol", "access": "view", "wait": 10})).unwrap();
    let link = ada.execute("live.link", &json!({})).unwrap()["link"].as_str().unwrap_or_default().to_owned();
    let mut bob = Session::with_backend(Box::new(Unavailable("tests".into())));
    bob.set_author(Some(texcraft_engine::review::Author::new("Bob", "b2".repeat(32))));
    let store = std::env::temp_dir().join(format!("texcraft-live-panel-merged-bob-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&store);
    bob.set_live_store(store);
    let served: Fake = fake.clone();
    bob.set_forge_transport(move || Box::new(AsBob(served.transport())));
    bob.execute("live.open_link", &json!({"link": link, "token": "tok"})).unwrap();
    assert!(bob.live_repo_wait(10.0) && bob.live_project(), "Bob's copy is not live");
    let relays = json!({"relays": [relay.url()]});
    ada.execute("session.online", &relays).unwrap();
    bob.execute("session.online", &relays).unwrap();
    let (mut a, mut b) = (window(ada), window(bob));
    ui_cmd::run(a.state_mut(), "view.side.live");
    b.state_mut().control("engine.execute", &json!({"command": "file.open", "params": {"path": "main.tex"}}));
    let bob_here = |a: &Window| a.query_by(|n| n.role() == Role::ListItem && n.label().is_some_and(|l| l.starts_with("Bob, main.tex"))).is_some();
    for _ in 0..200 {
        settle(&mut a, &mut b);
        let here = shows(&a, "Online, 2 here");
        if here
            && bob_here(&a)
            && a.query_by_label_contains("Follow Bob").is_some()
            && a.query_by_label_contains("carol, Can view, not here").is_some()
        {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(shows(&a, "Online, 2 here"), "the status card does not say who is here");
    assert!(bob_here(&a), "Bob's row does not say where he is");
    assert!(a.query_by_label_contains("carol, Can view, not here").is_some(), "Carol's row does not say she may view and is not here");
    let rows = a
        .query_all_by_role(Role::ListItem)
        .filter(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Bob, ") || l.starts_with("carol, ")))
        .count();
    assert_eq!(rows, 2, "a person shows twice, or not at all");
    a.get_by_role_and_label(Role::Button, "Follow Bob").click();
    a.run_steps(2);
    let on = a.query_by_role_and_label(Role::Button, "Following Bob").map(|n| n.accesskit_node().data().toggled());
    assert_eq!(on, Some(Some(egui::accesskit::Toggled::True)), "Follow does not say it is on");
    for w in [&mut a, &mut b] {
        w.state_mut().control("engine.execute", &json!({"command": "session.leave"}));
    }
}

/// The fake forge as Bob's account sees it.
struct AsBob(Box<dyn texcraft_engine::forge::Transport>);

impl texcraft_engine::forge::Transport for AsBob {
    fn send(&self, request: texcraft_engine::forge::Request) -> texcraft_engine::forge::Sending<'_> {
        if request.url.ends_with("/user") {
            let body = json!({"id": 100, "username": "bob", "name": "bob"}).to_string().into_bytes();
            return Box::pin(std::future::ready(Ok(texcraft_engine::forge::Response { status: 200, body, ..Default::default() })));
        }
        self.0.send(request)
    }
}

/// Those in a live session have their forge's picture in the top bar (#272), the Live panel open
/// or not.
#[test]
fn those_here_have_their_picture_in_the_top_bar() {
    let relay = texcraft_collab::relay::LocalRelay::start("127.0.0.1:0").unwrap();
    let (mut ada, fake) = shared_on_gitlab("top-bar");
    let png = include_bytes!("../../../../assets/app-icon/hicolor/128x128/apps/io.gitlab.severin_lemaignan.TeXCraft.png");
    fake.add_user("bob");
    fake.set_profile("bob", "Bob Lee", "https://gitlab.example/uploads/bob.png", png);
    ada.look_up_collaborators(true);
    ada.execute("live.invite", &json!({"user": "bob", "wait": 10})).unwrap();
    let link = ada.execute("live.link", &json!({})).unwrap()["link"].as_str().unwrap_or_default().to_owned();
    let mut bob = Session::with_backend(Box::new(Unavailable("tests".into())));
    bob.set_author(Some(texcraft_engine::review::Author::new("Robert", "b2".repeat(32))));
    let store = std::env::temp_dir().join(format!("texcraft-live-panel-top-bar-bob-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&store);
    bob.set_live_store(store);
    let served = fake.clone();
    bob.set_forge_transport(move || Box::new(AsBob(served.transport())));
    bob.execute("live.open_link", &json!({"link": link, "token": "tok"})).unwrap();
    assert!(bob.live_repo_wait(10.0) && bob.live_project(), "Bob's copy is not live");
    let relays = json!({"relays": [relay.url()]});
    ada.execute("session.online", &relays).unwrap();
    bob.execute("session.online", &relays).unwrap();
    let (mut a, mut b) = (window(ada), window(bob));
    let asked = || fake.requests().iter().any(|r| r.contains("bob.png"));
    for _ in 0..200 {
        settle(&mut a, &mut b);
        if a.query_by_label("Robert: click to follow").is_some() && asked() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(a.query_by_label("Robert: click to follow").is_some(), "Bob is not in the top bar");
    assert!(asked(), "Bob's picture is not asked for while the Live panel is closed");
    for w in [&mut a, &mut b] {
        w.state_mut().control("engine.execute", &json!({"command": "session.leave"}));
    }
}

/// One person with the project open on two devices, on one account of the forge: one person to
/// the others, and "You, on another device" to themselves. Following them goes to the device
/// they use, and on when they close it.
#[test]
fn a_person_on_two_devices_is_one_person() {
    use egui::accesskit::Role;
    let relay = texcraft_collab::relay::LocalRelay::start("127.0.0.1:0").unwrap();
    let (mut ada, fake) = shared_on_gitlab("devices");
    fake.add_user("bob");
    ada.execute("live.invite", &json!({"user": "bob", "wait": 10})).unwrap();
    let link = ada.execute("live.link", &json!({})).unwrap()["link"].as_str().unwrap_or_default().to_owned();
    let relays = json!({"relays": [relay.url()]});
    let open = |name: &str, key: &str, bob: bool| {
        let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
        s.set_author(Some(texcraft_engine::review::Author::new(name, key.repeat(32))));
        let store = std::env::temp_dir().join(format!("texcraft-live-panel-devices-{key}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&store);
        s.set_live_store(store);
        let served = fake.clone();
        s.set_forge_transport(move || if bob { Box::new(AsBob(served.transport())) } else { served.transport() });
        s.execute("live.open_link", &json!({"link": link, "token": "tok"})).unwrap();
        assert!(s.live_repo_wait(10.0) && s.live_project(), "{name}'s copy is not live");
        s.execute("session.online", &relays).unwrap();
        s
    };
    ada.execute("session.online", &relays).unwrap();
    let (laptop, bob) = (open("Ada", "c3", false), open("Bob", "b2", true));
    let (mut a, mut l, mut b) = (window(ada), window(laptop), window(bob));
    for w in [&mut a, &mut b] {
        ui_cmd::run(w.state_mut(), "view.side.live");
    }
    let row = |w: &Window, start: &str| {
        w.query_all_by_role(Role::ListItem).filter(|n| n.accesskit_node().label().is_some_and(|s| s.starts_with(start))).count()
    };
    let settled = |a: &Window, b: &Window| {
        shows(a, "Online, 2 here")
            && shows(b, "Online, 2 here")
            && row(a, "You, another device, main.tex") == 1
            && row(b, "Ada, 2 devices, main.tex, line 1") == 1
    };
    for _ in 0..200 {
        settle(&mut a, &mut b);
        settle(&mut l, &mut b);
        if settled(&a, &b) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(shows(&a, "Online, 2 here") && shows(&b, "Online, 2 here"), "a device is counted as a person");
    assert_eq!(row(&a, "You, another device, main.tex"), 1, "Ada's own other device is not said to be hers");
    assert_eq!((row(&b, "Ada, 2 devices, main.tex, line 1"), row(&b, "Ada")), (1, 1), "Ada's two devices are not one row to Bob");
    b.get_by_role_and_label(Role::Button, "Follow Ada").click();
    settle(&mut a, &mut b);
    let bob_follows = |w: &Window| w.state().session().live_peers().iter().find(|p| p.name == "Bob").and_then(|p| p.following);
    for _ in 0..200 {
        settle(&mut a, &mut b);
        settle(&mut l, &mut b);
        if bob_follows(&a).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let followed = bob_follows(&a);
    assert!(followed.is_some(), "Ada is not told that Bob follows her");
    let first = followed == a.state().session().live_me().map(|(id, _)| id);
    let used = if first { &mut a } else { &mut l };
    used.state_mut().control("engine.execute", &json!({"command": "session.leave"}));
    for _ in 0..200 {
        settle(&mut a, &mut b);
        settle(&mut l, &mut b);
        let left = if first { &l } else { &a };
        if row(&b, "Ada, 2 devices, main.tex, line 1") == 0 && bob_follows(left) != followed {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(row(&b, "Ada"), 1, "Ada left with one of her two devices");
    assert!(b.query_by_role_and_label(Role::Button, "Following Ada").is_some(), "following Ada stopped though she is still here");
    let left = if first { &l } else { &a };
    assert_ne!(bob_follows(left), followed, "a device that left is still followed");
    for w in [&mut a, &mut l, &mut b] {
        w.state_mut().control("engine.execute", &json!({"command": "session.leave"}));
    }
}

/// Inviting from the card (issue #116): + Invite opens it, Add with Can view gives read access
/// on the forge, and the card then offers the next step, the link; the new person's row says
/// they were just invited. Their access then changes from their row's ⋯ menu.
#[test]
fn an_invitation_offers_the_link_next_and_access_changes_from_the_row() {
    use egui::accesskit::Role;
    let (s, fake) = shared_on_gitlab("invite-card");
    fake.add_user("bob");
    let mut w = window(s);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    assert!(invite_field_absent(&w), "the invite card is open before + Invite");
    open_invite(&mut w);
    invite_field(&w).type_text("bob");
    w.get_by_role_and_label(Role::RadioButton, "Can view").click();
    w.run();
    w.get_by_label("Add to the Project").click();
    idle(&mut w);
    assert!(fake.members().get("bob").is_some_and(|level| *level < 30), "bob may not view only: {:?}", fake.members());
    let said = w.query_all_by_label_contains("bob can now view the project. Send them the link to open it.").count();
    assert!(said > 0, "the next step is not offered");
    assert!(invite_field_absent(&w), "the card still asks for a name");
    let copy = w.query_all_by_role(Role::Button).filter(|n| n.accesskit_node().label().as_deref() == Some("Copy Link")).find(|n| n.is_focused());
    assert!(copy.is_some(), "the keyboard is not on the invitation's Copy Link");
    assert!(w.query_by_label_contains("bob, Invited just now").is_some(), "bob's row does not say he was just invited");

    w.get_by_role_and_label(Role::Button, "Close").click();
    w.run_steps(30);
    w.get_by_label("More for bob").click();
    w.run_steps(2);
    w.get_by_role_and_label(Role::MenuItemRadio, "Can edit").click();
    idle(&mut w);
    assert!(fake.members().get("bob").is_some_and(|level| *level >= 30), "bob may still only view: {:?}", fake.members());
    assert!(w.query_by_label_contains("bob can now edit the project.").is_some(), "the change is not said");

    w.get_by_role_and_label(Role::Button, "Invite Someone…").click();
    w.run_steps(2);
    assert!(invite_field(&w).is_focused(), "+ Invite does not open the card again");
}

/// Whether a text is shown (a label's text is its node's value).
fn shows(w: &Window, text: &str) -> bool {
    w.query_all_by(|n| n.value().is_some_and(|v| v.contains(text)) || n.label().is_some_and(|l| l.contains(text))).next().is_some()
}

/// Whether the invite card's field is not shown.
fn invite_field_absent(w: &Window) -> bool {
    w.query_by(|n| n.role() == egui::accesskit::Role::TextInput && n.label().is_some_and(|l| l.contains("user name"))).is_none()
}

/// Ada renames the file Bob is typing in: he goes on where he was, in the file under its new name.
#[test]
fn someone_renaming_the_file_does_not_interrupt_who_types_in_it() {
    let (mut ada, mut bob, _hub) = pair();
    bob.get_by_label("intro.tex source").focus();
    bob.run();
    bob.get_by_label("intro.tex source").type_text("Bob says ");
    settle(&mut ada, &mut bob);
    ada.state_mut().control("engine.execute", &json!({"command": "file.rename", "params": {"from": "intro.tex", "to": "start.tex"}}));
    settle(&mut ada, &mut bob);
    let editor = bob.get_by_label("start.tex source");
    assert!(editor.accesskit_node().is_focused(), "Bob's editor lost the keyboard");
    editor.type_text("hello. ");
    settle(&mut ada, &mut bob);
    for w in [&ada, &bob] {
        assert!(text(w, "start.tex").contains("Bob says hello. "), "Bob's caret moved: {:?}", text(w, "start.tex"));
    }
}

/// Ada deletes the file Bob is typing in: both are told, and the Live panel brings it back with
/// what Bob typed.
#[test]
fn a_file_deleted_under_someones_typing_is_brought_back_from_the_panel() {
    let (mut ada, mut bob, _hub) = pair();
    ada.state_mut().control("engine.execute", &json!({"command": "file.delete", "params": {"path": "intro.tex"}}));
    let edit = json!({"path": "intro.tex", "edits": [{"start": 0, "end": 0, "text": "Bob was here. "}]});
    bob.state_mut().control("engine.execute", &json!({"command": "file.edit", "params": edit}));
    settle(&mut ada, &mut bob);
    assert_eq!(text(&bob, "intro.tex"), "", "the deletion did not reach Bob");
    assert!(ada.query_by_label_contains("intro.tex was deleted while someone was writing in it: the Live panel").is_some(), "Ada is not told");
    bob.get_by_role_and_label(egui::accesskit::Role::Button, "Bring It Back: intro.tex").click();
    settle(&mut ada, &mut bob);
    for w in [&ada, &bob] {
        assert!(text(w, "intro.tex").starts_with("Bob was here. Live editing"), "it is not back: {:?}", text(w, "intro.tex"));
        assert!(w.query_by_label_contains("Bring It Back").is_none(), "it is still offered");
    }
}

/// A project on a forge and not shared yet has one way to share it, and no form to join another
/// project: that is on the start page (issue #267).
#[test]
fn before_sharing_the_panel_is_for_sharing_this_project_only() {
    use egui::accesskit::Role;
    use texcraft_engine::forge::fake::Fake;
    let fake = Fake::new("https://gitlab.example", "ada/paper", "tok", &[("main.tex", b"\\documentclass{article}\n".as_slice())]);
    let mut s = Session::with_backend(Box::new(Unavailable("tests".into())));
    let served = fake.clone();
    s.set_forge_transport(move || served.transport());
    s.execute("forge.open", &json!({"url": fake.address().web_url(), "token": "tok"})).unwrap();
    s.live_repo_wait(10.0);
    let mut w = window_with(s, Prefs { auto_compile: false, ..Prefs::default() }, false);
    ui_cmd::run_with(w.state_mut(), "app.name", &json!({"name": "Ada"}));
    ui_cmd::run(w.state_mut(), "view.side.live");
    w.key_press(egui::Key::Escape);
    w.run_steps(3);
    assert!(w.query_by_role_and_label(Role::Button, "Share the Project").is_some(), "the project cannot be shared");
    assert!(w.query_by_role_and_label(Role::Button, "Join the Project").is_none(), "the panel offers to join another project");
}

/// Add and Cancel are side by side under the access, inside the card (issue #270).
#[test]
fn the_invite_cards_buttons_are_side_by_side_under_the_access() {
    use egui::accesskit::Role;
    let (s, _fake) = shared_on_gitlab("card");
    let mut w = window(s);
    ui_cmd::run(w.state_mut(), "view.side.live");
    idle(&mut w);
    open_invite(&mut w);
    let [edit, view] = ["Can edit", "Can view"].map(|l| w.get_by_role_and_label(Role::RadioButton, l).rect());
    let [add, cancel] = ["Add to the Project", "Cancel"].map(|l| w.get_by_role_and_label(Role::Button, l).rect());
    assert!(add.top() >= edit.bottom() && cancel.top() >= view.bottom(), "the buttons are not under the access: {add:?} {cancel:?} {edit:?}");
    assert!((add.center().y - cancel.center().y).abs() < 2.0 && cancel.left() >= add.right(), "not side by side: {add:?} {cancel:?}");
    let field = invite_field(&w).rect();
    assert!(cancel.right() <= field.right() && view.right() <= field.right(), "out of the card: {cancel:?} {view:?} {field:?}");
}
