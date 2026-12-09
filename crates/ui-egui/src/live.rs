//! A live session in the window (docs/collaboration.md §3): the Live Session panel (starting and
//! joining, who is here, following, the chat), the badges in the top bar, the others' carets in
//! the editor, and this copy's caret sent to them each frame.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align, Color32, Layout, RichText};
use serde_json::json;
use texcraft_engine::live::{Peer, Role, State as LiveState};
use texcraft_engine::project::ProjectPath;

use crate::theme::Tokens;
use crate::{App, Side, widgets};

/// The live session's part of the window.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// The window wakes up when something arrives.
    waker: bool,
    /// The peer followed: the editor shows their file and line.
    pub following: Option<u64>,
    /// Their file and line last gone to, and this copy's last edit when following started.
    followed: Option<(ProjectPath, usize)>,
    follow_edit: Option<f64>,
    /// The chat's message being written.
    draft: String,
    /// The forms of the panel when there is no session; `name` is typed only while this person
    /// has none yet (it is Settings › General's, #108).
    name: String,
    port: String,
    address: String,
    folder: String,
    /// Messages already said on the status line or read.
    said: usize,
    /// The state last said on the status line.
    last_state: Option<String>,
    /// The chat's field takes the keyboard next frame.
    focus_draft: bool,
    /// The repository's last error and conflicts said on the status line.
    repo_said: Option<(Option<String>, Vec<String>)>,
    /// The forge user name to invite.
    invite: String,
    /// The person invited may only view (read access on the forge).
    invite_view: bool,
    /// The project whose people were asked for (once per project shown).
    people_asked: Option<String>,
    /// Someone to remove, once confirmed.
    removing: Option<String>,
    /// The invite field takes the keyboard next frame (a previous collaborator was chosen).
    focus_invite: bool,
    /// A live project goes online by itself (#109), unless the shell or a test says not to.
    no_auto_online: bool,
    /// This person went offline (Go Offline): the project stays so until Go Online.
    offline_by_choice: bool,
    /// The live project this copy last went online with by itself, so it tries once per project.
    online_tried: Option<String>,
    /// The people remembered, as last kept in the preferences.
    collaborators_kept: u64,
    /// A project's link to open, and the new folder for it.
    pub link: String,
    link_folder: String,
}

/// A peer's caret and selection, for the editor to draw.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mark {
    pub name: String,
    pub color: Color32,
    pub anchor: usize,
    pub head: usize,
    /// How much of the name flag shows: 1 while they type, fading when idle.
    pub flag: f32,
}

/// How long a name flag stays after its peer's last move, in seconds, then how long it fades.
const FLAG_STAYS: f64 = 3.0;
const FLAG_FADES: f64 = 1.0;

/// Each frame: this copy's caret to the others, a round of the session, following.
pub(crate) fn tick(app: &mut App, ctx: &egui::Context) {
    app.editor.source.read_only = app.session.live_watching();
    if !app.live.waker {
        let ctx = ctx.clone();
        app.session.set_live_waker(Arc::new(move || ctx.request_repaint()));
        app.live.waker = true;
    }
    keep_collaborators(app);
    if app.session.live_role().is_none() {
        app.live.following = None;
        app.live.last_state = None;
        if will_go_online(app) {
            go_online(app);
        }
        if app.session.live_project() {
            // Alone in a live project: typing goes into its document, and the repository's
            // answers come in.
            if app.session.live_step() {
                ctx.request_repaint();
            }
            say_repo(app);
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        return;
    }
    let shown = app.editor.path.clone().filter(|p| app.session.current() == Some(p));
    let sel = app.editor.source.doc.selection.primary();
    app.session.live_place(shown.as_ref(), sel.anchor, sel.head);
    app.session.live_follow(app.live.following);
    if app.session.live_step() {
        ctx.request_repaint();
    }
    follow(app);
    say_state(app);
    say_repo(app);
    say_messages(app);
    // Flags fade, and what was typed meanwhile goes out, without waiting for input.
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}

/// The people invited or met in live projects, kept in the preferences when they change.
fn keep_collaborators(app: &mut App) {
    let (list, revision) = app.session.collaborators_saved();
    if revision != app.live.collaborators_kept {
        app.prefs.collaborators = list.to_vec();
        app.live.collaborators_kept = revision;
        app.prefs_changed = true;
    }
}

/// Whether this copy is about to go online with its live project by itself: a live project is
/// online whenever it can be (#109), not after a button. Not while it is being shared, nor after
/// Go Offline, nor twice for one project (a failure is said, and Go Online tries again).
fn will_go_online(app: &App) -> bool {
    let sharing = app.session.live_repo_status().is_some_and(|s| s.running == Some("share"));
    !app.live.no_auto_online
        && !app.live.offline_by_choice
        && !sharing
        && app.session.live_role().is_none()
        && app.session.live_project_id().is_some_and(|id| app.live.online_tried.as_deref() != Some(id.as_str()))
        && crate::ui_cmd::command_enabled(app, "session.online").is_ok()
}

/// Goes online with the live project, through `session.online` as an agent would.
fn go_online(app: &mut App) {
    app.live.online_tried = app.session.live_project_id();
    app.run("session.online", json!({}));
}

/// While following: the followed peer's file shown, their line gone to when it changes. Typing
/// stops following.
fn follow(app: &mut App) {
    let Some(id) = app.live.following else { return };
    if app.view.last_edit != app.live.follow_edit {
        app.live.following = None;
        app.view.status = Some((tl!("Stopped following: you are typing.").to_owned(), false));
        return;
    }
    let Some(peer) = app.session.live_peers().into_iter().find(|p| p.id == id) else {
        app.live.following = None;
        app.view.status = Some((tl!("Stopped following: they left the session.").to_owned(), false));
        return;
    };
    let Some(file) = peer.file.clone() else { return };
    let line = peer.head.and_then(|h| app.session.project().text(&file).ok().map(|t| t.chars().take(h).filter(|c| *c == '\n').count()));
    let place = (file.clone(), line.unwrap_or(0));
    if app.live.followed.as_ref() == Some(&place) {
        return;
    }
    if app.session.current() != Some(&file) {
        app.run("file.open", json!({"path": file.as_str()}));
    }
    if let Some(line) = line {
        app.view.goto = Some((file, u32::try_from(line + 1).unwrap_or(1)));
    }
    app.live.followed = Some(place);
}

fn start_following(app: &mut App, id: u64, name: &str) {
    app.live.following = Some(id);
    app.live.followed = None;
    app.live.follow_edit = app.view.last_edit;
    app.view.status = Some((tl!("Following {name}: typing stops it.").replace("{name}", name), false));
}

/// Says on the status line when the session's state changes.
fn say_state(app: &mut App) {
    let now = match app.session.live_state() {
        Some(LiveState::Joining) => "joining".to_owned(),
        Some(LiveState::Connected) => "connected".to_owned(),
        Some(LiveState::Lost(why)) => format!("lost:{why}"),
        None => return,
    };
    if app.live.last_state.as_deref() == Some(now.as_str()) {
        return;
    }
    let said = match app.session.live_state() {
        Some(LiveState::Connected) if app.live.last_state.as_deref() == Some("joining") => {
            Some((tl!("Joined the live session: the project is here.").to_owned(), false))
        }
        Some(LiveState::Connected) if app.live.last_state.as_deref().is_some_and(|l| l.starts_with("lost:")) => {
            Some((tl!("Back online: what you wrote meanwhile goes to the others.").to_owned(), false))
        }
        Some(LiveState::Lost(why)) => {
            Some((tl!("The live session's connection is lost ({why}). Your changes are kept here.").replace("{why}", why), true))
        }
        _ => None,
    };
    if let Some(said) = said {
        app.view.status = Some(said);
    }
    app.live.last_state = Some(now);
}

/// Says a new message from someone else on the status line, unless the chat shows it.
fn say_messages(app: &mut App) {
    let all = app.session.live_messages();
    if all.len() <= app.live.said {
        return;
    }
    let me = app.session.live_me().map(|(id, _)| id);
    let newest = all.iter().skip(app.live.said).rfind(|m| Some(m.peer) != me).map(|m| (m.name.clone(), m.text.clone()));
    app.live.said = all.len();
    if app.view.side == Some(Side::Live) {
        app.session.live_read();
        return;
    }
    if let Some((name, text)) = newest {
        app.view.status = Some((tl!("{name} in the chat: {text}").replace("{name}", &name).replace("{text}", &text), false));
    }
}

/// Everyone's colour: the suite's presence colours, given over the whole room at once so that no
/// two people here share one.
pub(crate) fn colours(app: &App) -> HashMap<u64, Color32> {
    let mut ids: Vec<u64> = app.session.live_peers().iter().map(|p| p.id).collect();
    if let Some((me, _)) = app.session.live_me() {
        ids.push(me);
    }
    ids.sort_unstable();
    let keys: Vec<String> = ids.iter().map(u64::to_string).collect();
    ids.into_iter().zip(craft_ui::presence::colours_for(&keys)).collect()
}

/// The others' carets in `path`, for the editor.
pub(crate) fn marks(app: &App, path: Option<&ProjectPath>) -> Vec<Mark> {
    let Some(path) = path else { return Vec::new() };
    if app.session.live_role().is_none() {
        return Vec::new();
    }
    let colours = colours(app);
    app.session
        .live_peers()
        .into_iter()
        .filter(|p| p.file.as_ref() == Some(path))
        .filter_map(|p| {
            let head = p.head?;
            let flag = if p.idle < FLAG_STAYS { 1.0 } else { (1.0 - (p.idle - FLAG_STAYS) / FLAG_FADES).clamp(0.0, 1.0) as f32 };
            Some(Mark { color: colours.get(&p.id).copied().unwrap_or(Color32::GRAY), anchor: p.anchor.unwrap_or(head), head, flag, name: p.name })
        })
        .collect()
}

/// Where a peer is, in words: their file and line.
fn place(app: &App, p: &Peer) -> String {
    match (&p.file, p.head) {
        (Some(file), Some(head)) => {
            let line = app.session.project().text(file).map(|t| t.chars().take(head).filter(|c| *c == '\n').count() + 1).unwrap_or(1);
            tl!("{file}, line {line}").replace("{file}", file.as_str()).replace("{line}", &line.to_string())
        }
        (Some(file), None) => file.as_str().to_owned(),
        _ => tl!("No file open").to_owned(),
    }
}

/// The badges of who else is here, at the top bar's end; clicking one follows them.
pub(crate) fn badges(app: &mut App, ui: &mut egui::Ui) {
    if app.session.live_role().is_none() {
        return;
    }
    let peers = app.session.live_peers();
    let colours = colours(app);
    let t = app.tokens;
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = t.unit;
        for p in &peers {
            let color = colours.get(&p.id).copied().unwrap_or(Color32::GRAY);
            let initial: String = p.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".to_owned());
            let size = egui::vec2(24.0, 24.0);
            let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
            let following = app.live.following == Some(p.id);
            ui.painter().circle_filled(rect.center(), 12.0, color);
            if following {
                ui.painter().circle_stroke(rect.center(), 13.5, egui::Stroke::new(2.0, t.text));
            }
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                initial,
                egui::FontId::new(t.small().size, egui::FontFamily::Proportional),
                Color32::WHITE,
            );
            let name = if following {
                tl!("{name}, followed: click to stop following").replace("{name}", &p.name)
            } else {
                tl!("{name}: click to follow").replace("{name}", &p.name)
            };
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, following, name.as_str()));
            widgets::focus_ring(ui, &t, &r, rect, 12.0);
            let r = r.on_hover_text(format!("{}\n{}", p.name, place(app, p)));
            if r.clicked() {
                chosen = Some((p.id, p.name.clone(), following));
            }
        }
    });
    match chosen {
        Some((_, _, true)) => app.live.following = None,
        Some((id, name, false)) => start_following(app, id, &name),
        None => {}
    }
}

/// The Live Session panel.
pub(crate) fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(t.unit * 2.0);
        widgets::section_title(ui, &t, tl!("Live Session"));
    });
    if app.session.live_role().is_none() {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 0)).show(ui, |ui| {
                if app.session.live_project() {
                    live_project(app, ui, &t);
                } else {
                    not_shared(app, ui, &t);
                }
            });
        });
        return;
    }
    app.session.live_read();
    app.live.said = app.session.live_messages().len();
    egui::Panel::bottom("live-composer")
        .frame(egui::Frame::new().fill(t.frame).inner_margin(egui::Margin::same(8)))
        .show(ui, |ui| composer(app, ui, &t));
    // The project's part can be long (its people): it scrolls, and leaves the chat room.
    let most = ui.available_height() * 0.6;
    egui::Panel::top("live-people").frame(egui::Frame::new().fill(t.frame).inner_margin(egui::Margin::symmetric(8, 0))).show(ui, |ui| {
        egui::ScrollArea::vertical().max_height(most).auto_shrink([false, true]).show(ui, |ui| {
            if app.session.live_project() {
                live_project(app, ui, &t);
            } else {
                network_session(app, ui, &t);
            }
            here_now(app, ui, &t);
        });
        widgets::hairline(ui, &t);
    });
    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(t.frame).inner_margin(egui::Margin::symmetric(8, 4)))
        .show(ui, |ui| chat(app, ui, &t));
}

/// A change in the live project's exchanges with its repository, on the status line (an error,
/// files merged in with conflicts), so it is announced away from the panel.
fn say_repo(app: &mut App) {
    let Some(status) = app.session.live_repo_status() else { return };
    let now = (status.error.clone(), status.conflicts.clone());
    if app.live.repo_said.as_ref() == Some(&now) {
        return;
    }
    let first = app.live.repo_said.is_none();
    app.live.repo_said = Some(now.clone());
    if first && now.0.is_none() && now.1.is_empty() {
        return;
    }
    if let Some(e) = &now.0 {
        app.view.status = Some((crate::i18n::msg(e), true));
    } else if !now.1.is_empty() {
        let files = now.1.join(", ");
        let said = tl!("Changed both here and in a commit made outside TeXCraft: {files}. The text here is kept until you settle each passage.")
            .replace("{files}", &files);
        app.view.status = Some((said, true));
    }
}

fn note(ui: &mut egui::Ui, t: &Tokens, text: &str, color: Color32) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).font(t.small()).color(color)).wrap())
}

fn heading(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    ui.add_space(t.unit * 3.0);
    let r = ui.label(RichText::new(text).strong().color(t.text));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(text);
    });
}

/// A button that cannot be used yet, with why beside it, in words (not by its look alone), and
/// on the button itself for screen readers (#107).
fn why_not(ui: &mut egui::Ui, t: &Tokens, button: &egui::Response, why: Option<&str>) {
    let Some(why) = why else { return };
    ui.ctx().accesskit_node_builder(button.id, |node| node.set_description(why));
    note(ui, t, why, t.text_muted);
}

/// Before sharing: one's name (asked for while there is none), the way to share, a link one was
/// sent, and sessions on the local network.
fn not_shared(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    your_name(app, ui, t);
    ui.add_space(t.unit * 2.0);
    share(app, ui, t);
    if !app.session.project().is_empty() || cfg!(target_arch = "wasm32") {
        heading(ui, t, tl!("Open a Link"));
        open_link(app, ui, t);
    }
    // A page opens no port and reaches no address on the network: sessions go through relays.
    if !cfg!(target_arch = "wasm32") {
        ui.add_space(t.unit * 3.0);
        egui::CollapsingHeader::new(RichText::new(tl!("On a Local Network")).strong().color(t.text))
            .id_salt("live-local-network")
            .default_open(false)
            .show(ui, |ui| local_network(app, ui, t));
    }
}

/// Share the Project: through its repository on a forge, or a new one on GitLab or GitHub. Not
/// until there is a name to share it under, which is said beside the button (#107).
fn share(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let mut why = if app.session.project().is_empty() {
        Some(tl!("Open a project first.").to_owned())
    } else if app.prefs.identity.is_none() && app.live.name.trim().is_empty() {
        Some(tl!("Enter your name first.").to_owned())
    } else {
        None
    };
    let s = app.session.execute("live.status", &json!({})).unwrap_or_default();
    let on_forge = app.session.has_repository_elsewhere();
    if on_forge {
        if why.is_none()
            && let Err(e) = crate::ui_cmd::command_enabled(app, "live.share")
            && app.prefs.identity.is_some()
        {
            why = Some(crate::i18n::msg(&e));
        }
        let r = ui.add_enabled(why.is_none(), primary_button(t, tl!("Share the Project")));
        if r.clicked() && commit_name(app) && app.run("live.share", json!({})).is_some() {
            app.view.status = Some((tl!("Sharing the project…").to_owned(), false));
        }
        why_not(ui, t, &r, why.as_deref());
    } else {
        use texcraft_engine::forge::Service;
        note(ui, t, tl!("Everyone who works on it needs an account on the forge you choose."), t.text_muted);
        ui.add_space(t.unit);
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            for (service, label, name) in [
                (Service::GitLab, tl!("Save to GitLab and Share"), tl!("Save to GitLab and Share the Project")),
                (Service::GitHub, tl!("Save to GitHub and Share"), tl!("Save to GitHub and Share the Project")),
            ] {
                let r = widgets::framed_button(ui, t, Some("people"), label, name, why.is_none());
                if let Some(why) = &why {
                    ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(why.as_str()));
                }
                if r.clicked() {
                    chosen = Some(service);
                }
            }
        });
        if let Some(service) = chosen
            && commit_name(app)
        {
            crate::forge_save::ask_to_share(app, service);
        }
        if let Some(why) = &why {
            note(ui, t, why, t.text_muted);
        }
    }
    if let Some(e) = s["error"].as_str() {
        note(ui, t, &tl!("Problem: {why}").replace("{why}", &crate::i18n::msg(e)), t.error);
    }
}

/// The accent-filled button of the panel's one main action.
fn primary_button<'a>(t: &Tokens, label: &'a str) -> egui::Button<'a> {
    egui::Button::new(RichText::new(label).color(t.on_accent).font(t.strong()))
        .fill(t.accent)
        .stroke(egui::Stroke::NONE)
        .min_size(egui::vec2(0.0, t.toolbar_height - 3.0 * t.unit))
}

/// A live project: its link first (copy it, or send it by email), whether this copy is online,
/// that its work is saved by itself, then its people and inviting more (#109).
fn live_project(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let s = app.session.execute("live.status", &json!({})).unwrap_or_default();
    ui.add_space(t.unit * 2.0);
    the_link(app, ui, t);
    ui.add_space(t.unit * 2.0);
    online_state(app, ui, t);
    saved_state(app, ui, t, &s);
    your_name(app, ui, t);
    if s["watching"] == json!(true) {
        let said = match s["login"].as_str() {
            Some(login) => {
                tl!("You can view this project, not edit it. Ask its owner for edit access (your user name: {login}).").replace("{login}", login)
            }
            None => tl!("You can view this project, not edit it. Ask its owner for edit access.").to_owned(),
        };
        note(ui, t, &said, t.text);
        return;
    }
    people_and_invite(app, ui, t, &s);
}

/// Copy Link, the panel's main button, and Send by Email (a message with the link, in the mail
/// app). The link holds no secret: only those the forge lets in open the project.
fn the_link(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let why = crate::ui_cmd::command_enabled(app, "live.link").err();
    let mut copy = false;
    let mut email = false;
    ui.horizontal_wrapped(|ui| {
        let r = ui.add_enabled(why.is_none(), primary_button(t, tl!("Copy Link")));
        copy = r.clicked();
        email = widgets::framed_button(ui, t, None, tl!("Send by Email"), tl!("Send the Link by Email"), why.is_none()).clicked();
    });
    if let Some(why) = &why {
        note(ui, t, &crate::i18n::msg(why), t.text_muted);
    }
    if !(copy || email) {
        return;
    }
    let Some(link) = app.run("live.link", json!({})).and_then(|r| r["link"].as_str().map(str::to_owned)) else { return };
    if copy {
        ui.ctx().copy_text(link);
        app.view.status = Some((tl!("Link copied. Send it to the people you added.").to_owned(), false));
    } else {
        let project = app.project_name();
        let subject = tl!("Working together on {project}").replace("{project}", &project);
        let body = format!("{}\n\n{link}\n", tl!("The link to {project}, to open it in TeXCraft:").replace("{project}", &project));
        let enc = texcraft_engine::forge::encode;
        app.ctx.open_url(egui::OpenUrl::new_tab(format!("mailto:?subject={}&body={}", enc(&subject), enc(&body))));
        app.view.status = Some((tl!("Opening an email with the link…").to_owned(), false));
    }
}

/// Whether this copy is online with the project, in words: a live project goes online by itself
/// (#109); Go Offline (below the people) stops it until Go Online.
fn online_state(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let here = app.session.live_peers().len() + 1;
    let (text, color, offline) = match (app.session.live_role().cloned(), app.session.live_state().cloned()) {
        (Some(Role::Online { .. }), Some(LiveState::Lost(why))) => (tl!("Offline: {why}. Trying again.").replace("{why}", &why), t.error, false),
        (Some(Role::Online { .. }), Some(LiveState::Joining)) => (tl!("Connecting…").to_owned(), t.text_muted, false),
        (Some(_), _) => (crate::i18n::trn(here, "Online · {n} here", "Online · {n} here"), t.text, false),
        (None, _) if will_go_online(app) => (tl!("Connecting…").to_owned(), t.text_muted, false),
        (None, _) => (tl!("Offline").to_owned(), t.text, true),
    };
    ui.horizontal_wrapped(|ui| {
        let said = note(ui, t, &text, color);
        crate::status::announce(ui, &said, &text);
        if offline && widgets::text_button(ui, t, tl!("Go Online"), true).clicked() {
            app.live.offline_by_choice = false;
            if app.run("session.online", json!({})).is_some() {
                app.live.online_tried = app.session.live_project_id();
            }
        }
    });
}

/// That the work reaches the repository by itself, and when it last did; Sync Now, for when one
/// wants it at once (`live.publish`, `live.fetch`).
fn saved_state(app: &mut App, ui: &mut egui::Ui, t: &Tokens, s: &serde_json::Value) {
    let text = match s["running"].as_str() {
        Some("publish") => tl!("Saving…").to_owned(),
        Some("fetch") => tl!("Getting the others' work…").to_owned(),
        Some("share") => tl!("Sharing the project…").to_owned(),
        Some(_) => tl!("Talking to the repository…").to_owned(),
        None => match s["publishedAt"].as_str().and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok()) {
            Some(at) => tl!("Saved automatically, last at {time}").replace("{time}", &at.with_timezone(&chrono::Local).format("%H:%M").to_string()),
            None => tl!("Saved automatically").to_owned(),
        },
    };
    let idle = s["running"].is_null();
    ui.horizontal_wrapped(|ui| {
        note(ui, t, &text, t.text_muted);
        let tip = tl!("Saving is automatic: this saves and gets the others' work at once.");
        if widgets::text_button(ui, t, tl!("Sync Now"), idle).on_hover_text(tip).clicked() {
            if s["committer"] == json!(true) {
                app.run("live.publish", json!({}));
            }
            app.run("live.fetch", json!({}));
        }
    });
    if let Some(e) = s["error"].as_str() {
        note(ui, t, &tl!("Problem: {why}").replace("{why}", &crate::i18n::msg(e)), t.error);
    }
    if let Some(files) = s["conflicts"].as_array().filter(|f| !f.is_empty()) {
        let files: Vec<&str> = files.iter().filter_map(serde_json::Value::as_str).collect();
        note(
            ui,
            t,
            &tl!("In conflict with a commit made outside TeXCraft: {files}. Open a file to settle it.").replace("{files}", &files.join(", ")),
            t.error,
        );
    }
}

/// Who may work on the project, as its forge says, with Remove; and inviting: by user name on
/// the forge (the people remembered from other projects offered as one types), then the link.
fn people_and_invite(app: &mut App, ui: &mut egui::Ui, t: &Tokens, status: &serde_json::Value) {
    let project = status["project"].as_str().map(str::to_owned);
    if app.live.people_asked != project {
        app.live.people_asked = project;
        app.run("live.people", json!({}));
    }
    let forge = status["where"].as_str().and_then(|w| w.split('/').next()).unwrap_or_default().to_owned();
    heading(ui, t, tl!("People"));
    let v = app.session.execute("live.people", &json!({"refresh": false})).unwrap_or_default();
    let me = v["me"].as_str().map(str::to_owned);
    let people: Vec<(String, String)> = v["people"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let login = p["login"].as_str()?.to_owned();
            let shown = p["name"].as_str().map_or_else(|| login.clone(), |n| format!("{n} ({login})"));
            let shown = if p["access"] == "view" { tl!("{name}, can view").replace("{name}", &shown) } else { shown };
            Some((login, shown))
        })
        .collect();
    if people.is_empty() {
        note(ui, t, tl!("Asking the forge…"), t.text_muted);
    }
    for (login, shown) in &people {
        ui.horizontal(|ui| {
            let mine = me.as_deref() == Some(login.as_str());
            let label = if mine { tl!("{name} (you)").replace("{name}", shown) } else { shown.clone() };
            ui.label(RichText::new(label).font(t.small()).color(t.text));
            if !mine && app.live.removing.as_deref() != Some(login.as_str()) {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let tip = tl!("Remove {name} from the project").replace("{name}", login);
                    if widgets::text_button(ui, t, tl!("Remove"), true).on_hover_text(tip).clicked() {
                        app.live.removing = Some(login.clone());
                    }
                });
            }
        });
        if app.live.removing.as_deref() == Some(login.as_str()) {
            note(ui, t, &tl!("Remove {name}? They lose their access on the forge.").replace("{name}", login), t.text);
            ui.horizontal(|ui| {
                if widgets::framed_button(ui, t, None, tl!("Remove"), tl!("Remove from the Project"), true).clicked() {
                    app.run("live.remove", json!({"user": login}));
                    app.live.removing = None;
                }
                if widgets::text_button(ui, t, tl!("Cancel"), true).clicked() {
                    app.live.removing = None;
                }
            });
        }
    }
    heading(ui, t, tl!("Invite"));
    let how = if forge.is_empty() {
        tl!("Add them by their user name on the forge, then send them the link.").to_owned()
    } else {
        tl!("Add them by their user name on {forge}, then send them the link.").replace("{forge}", &forge)
    };
    note(ui, t, &how, t.text_muted);
    let field = crate::forge::field(ui, t, tl!("Their user name"), &mut app.live.invite, tl!("Search previous collaborators"), false);
    if std::mem::take(&mut app.live.focus_invite) {
        field.request_focus();
    }
    previous(app, ui, t, &v["previous"]);
    invited(ui, t, &v["invited"]);
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut app.live.invite_view, false, RichText::new(tl!("Can Edit")).font(t.small()).color(t.text));
        ui.radio_value(&mut app.live.invite_view, true, RichText::new(tl!("Can View")).font(t.small()).color(t.text));
    });
    let ready = !app.live.invite.trim().is_empty();
    let access = if app.live.invite_view { "view" } else { "edit" };
    let user = app.live.invite.trim().trim_start_matches('@').to_owned();
    if widgets::framed_button(ui, t, Some("people"), tl!("Invite"), tl!("Invite to the Project"), ready).clicked()
        && app.run("live.invite", json!({"user": user, "access": access})).is_some()
    {
        app.live.invite.clear();
    }
}

/// The people remembered from this forge's other projects whose name has what is typed (all of
/// them, a few, while nothing is): choosing one puts their user name in the field.
fn previous(app: &mut App, ui: &mut egui::Ui, t: &Tokens, previous: &serde_json::Value) {
    let typed = app.live.invite.trim().trim_start_matches('@').to_lowercase();
    let found: Vec<(String, String)> = previous
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let login = p["login"].as_str()?.to_owned();
            let name = p["name"].as_str();
            let matches = typed.is_empty() || login.to_lowercase().contains(&typed) || name.is_some_and(|n| n.to_lowercase().contains(&typed));
            (matches && !login.eq_ignore_ascii_case(&typed)).then(|| (login.clone(), name.map_or(login.clone(), |n| format!("{n} ({login})"))))
        })
        .take(5)
        .collect();
    if found.is_empty() {
        return;
    }
    note(ui, t, tl!("Previous collaborators"), t.text_muted);
    ui.horizontal_wrapped(|ui| {
        for (login, shown) in found {
            let tip = tl!("Invite {name}").replace("{name}", &shown);
            if widgets::text_button(ui, t, &shown, true).on_hover_text(tip).clicked() {
                app.live.invite = login;
                app.live.focus_invite = true;
            }
        }
    });
}

/// How the last invitation went, next to the field it was typed in, and said as it changes: a
/// name the forge does not know is said as such ("No user zed on GitLab."), not as a failure.
fn invited(ui: &mut egui::Ui, t: &Tokens, invited: &serde_json::Value) {
    let (text, color) = match (invited["done"].as_str(), invited["error"].as_str()) {
        (Some(done), _) => (crate::i18n::msg(done), t.text_muted),
        (None, Some(e)) if invited["noUser"].is_string() => (crate::i18n::msg(e), t.error),
        (None, Some(e)) => (tl!("Problem: {why}").replace("{why}", &crate::i18n::msg(e)), t.error),
        _ => return,
    };
    let said = note(ui, t, &text, color);
    crate::status::announce(ui, &said, &text);
}
/// Opens a project's link given to the page (the web build's address): from its forge when
/// signed in to it, else Import a Project at its forge's card, the address filled in, where one
/// signs in or gives a token (the project joins its live session once open). Whether it started.
pub(crate) fn open_given_link(app: &mut App, link: &str) -> bool {
    let name = texcraft_engine::live_link_name(link).unwrap_or_default();
    match app.session.execute("live.open_link", &json!({"link": link, "background": true})) {
        Ok(v) if v["started"] == true => {
            crate::import::begin(app, name, true);
            true
        }
        Ok(v) => {
            crate::forge::opened(app, &v);
            true
        }
        Err(e) => {
            match texcraft_engine::live_link_repo(link) {
                Some(repo) => crate::import::run_forge_open(app, &json!({"url": repo})),
                None => app.view.status = Some((crate::i18n::msg(&e), true)),
            }
            false
        }
    }
}

/// Opening a project's link: the project cloned into a new folder, then opened live; in the
/// browser, opened from its forge into the browser's projects.
fn open_link(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    crate::forge::field(ui, t, tl!("The link you were sent"), &mut app.live.link, "texcraft://join#repo=…", false);
    let named = texcraft_engine::live_link_name(&app.live.link);
    if app.documents.is_none() {
        ui.add_space(t.unit * 2.0);
        if widgets::framed_button(ui, t, Some("people"), tl!("Open"), tl!("Open the Project's Link"), named.is_some()).clicked() {
            let params = json!({"link": app.live.link.trim(), "background": true});
            match app.session.execute("live.open_link", &params) {
                Ok(v) if v["started"] == true => {
                    crate::import::begin(app, named.unwrap_or_default(), true);
                    app.live.link.clear();
                }
                Ok(v) => crate::forge::opened(app, &v),
                Err(e) => app.view.status = Some((crate::i18n::msg(&e), true)),
            }
        }
        return;
    }
    if app.live.link_folder.is_empty()
        && let (Some(docs), Some(name)) = (&app.documents, &named)
    {
        app.live.link_folder = docs.join(name).display().to_string();
    }
    crate::forge::field(ui, t, tl!("A new folder for the project"), &mut app.live.link_folder, "", false);
    ui.add_space(t.unit * 2.0);
    let ready = named.is_some() && !app.live.link_folder.trim().is_empty();
    if widgets::framed_button(ui, t, Some("people"), tl!("Open"), tl!("Open the Project's Link"), ready).clicked() {
        let folder = app.live.link_folder.trim().to_owned();
        let params = json!({"link": app.live.link.trim(), "folder": folder, "background": true, "open": false});
        match app.session.execute("live.open_link", &params) {
            Ok(v) if v["started"] == true => {
                let name = std::path::Path::new(&folder).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                crate::import::begin(app, name, false);
                app.live.link.clear();
                app.live.link_folder.clear();
            }
            Ok(v) => crate::import::cloned(app, &v),
            Err(e) => app.view.status = Some((crate::i18n::msg(&e), true)),
        }
    }
}

/// This person's name, the one comments carry too (#108): typed here while there is none (set
/// when the field is left, or by the action that needs it), else shown with a way to Settings ›
/// General, where it changes.
fn your_name(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    match app.prefs.identity.as_ref().map(|i| i.name.clone()) {
        Some(name) => {
            ui.horizontal_wrapped(|ui| {
                note(ui, t, &tl!("You: {name}").replace("{name}", &name), t.text_muted);
                let tip = tl!("Change your name in Settings › General");
                if widgets::text_button(ui, t, tl!("Change…"), true).on_hover_text(tip).clicked() {
                    crate::ui_cmd::run(app, "app.name");
                }
            });
        }
        None => {
            let r = crate::forge::field(ui, t, tl!("Your name"), &mut app.live.name, tl!("Shown to the others"), false);
            if r.lost_focus() {
                commit_name(app);
            }
        }
    }
}

/// The name typed in the panel made this person's, if one was typed and there is none yet.
/// Whether there is a name now.
fn commit_name(app: &mut App) -> bool {
    if app.prefs.identity.is_none() && !app.live.name.trim().is_empty() {
        let name = std::mem::take(&mut app.live.name);
        if let Err(e) = crate::prefs::set_name(app, &name) {
            app.view.status = Some((e, true));
            app.live.name = name;
        }
    }
    app.prefs.identity.is_some()
}

/// A session on the local network, started here or joined by address: for projects that are not
/// live (a live project goes online by itself).
fn local_network(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    if app.live.port.is_empty() {
        app.live.port = "7860".to_owned();
    }
    note(ui, t, tl!("Others on this network join your session by its address."), t.text_muted);
    crate::forge::field(ui, t, tl!("Port"), &mut app.live.port, "7860", false);
    ui.add_space(t.unit * 2.0);
    let can_start = app.session.project().is_empty().then(|| tl!("Open a project first.").to_owned());
    let r = widgets::framed_button(ui, t, Some("people"), tl!("Start a Live Session"), tl!("Start a Live Session"), can_start.is_none());
    if r.clicked() {
        let port: Option<u16> = app.live.port.trim().parse().ok();
        commit_name(app);
        if let Some(r) = app.run("session.start", json!({"port": port.unwrap_or(7860)})) {
            let address = r["addresses"].get(0).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
            app.view.status = Some((tl!("Live session started: others join at {address}.").replace("{address}", &address), false));
        }
    }
    why_not(ui, t, &r, can_start.as_deref());
    ui.add_space(t.unit * 3.0);
    crate::forge::field(ui, t, tl!("The host's address"), &mut app.live.address, "192.168.1.20:7860", false);
    if app.live.folder.is_empty()
        && let Some(docs) = &app.documents
    {
        app.live.folder = docs.join(tl!("Live session")).display().to_string();
    }
    crate::forge::field(ui, t, tl!("A new folder for the shared project"), &mut app.live.folder, "", false);
    ui.add_space(t.unit * 2.0);
    let ready = !app.live.address.trim().is_empty() && !app.live.folder.trim().is_empty();
    if widgets::framed_button(ui, t, Some("people"), tl!("Join"), tl!("Join a Live Session"), ready).clicked() {
        commit_name(app);
        let params = json!({"address": app.live.address.trim(), "folder": app.live.folder.trim()});
        if app.run("session.join", params).is_some() {
            app.view.status = Some((tl!("Joining the live session…").to_owned(), false));
        }
    }
}

/// A session on the local network: the address to give, or the host's, and whether it is sealed.
fn network_session(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    match (app.session.live_role().cloned(), app.session.live_state().cloned()) {
        (Some(Role::Host { port }), _) => {
            let address = local_address(port);
            ui.horizontal_wrapped(|ui| {
                note(ui, t, &tl!("You host this session. Others join at {address}").replace("{address}", &address), t.text_muted);
                if widgets::icon_button_tip(ui, t, "copy", (tl!("Copy the Address"), tl!("Copy the address to give the others")), true).clicked() {
                    ui.ctx().copy_text(address.clone());
                    app.view.status = Some((tl!("Copied {address}.").replace("{address}", &address), false));
                }
            });
        }
        (Some(Role::Guest { address }), Some(state)) => {
            let (what, color) = match state {
                LiveState::Joining => (tl!("Joining {address}…").replace("{address}", &address), t.text_muted),
                LiveState::Connected => (tl!("Joined {address}.").replace("{address}", &address), t.text_muted),
                LiveState::Lost(why) => (tl!("Connection to {address} lost: {why}").replace("{address}", &address).replace("{why}", &why), t.error),
            };
            note(ui, t, &what, color);
        }
        _ => {}
    }
    if !app.session.live_sealed() {
        note(ui, t, tl!("Not encrypted: anyone on this network with the address can join. Share the project to encrypt its sessions."), t.text_muted);
    }
}

/// Who is here now, where, and Follow; then leaving (Go Offline, for a live project).
fn here_now(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let colours = colours(app);
    heading(ui, t, tl!("Here Now"));
    if let Some((me, name)) = app.session.live_me() {
        let color = colours.get(&me).copied().unwrap_or(t.accent);
        ui.horizontal(|ui| {
            dot(ui, color);
            ui.label(RichText::new(tl!("{name} (you)").replace("{name}", name)).color(t.text));
        });
    }
    let peers = app.session.live_peers();
    if peers.is_empty() {
        note(ui, t, tl!("Nobody else yet."), t.text_muted);
    }
    let mut chosen = None;
    for p in &peers {
        let color = colours.get(&p.id).copied().unwrap_or(Color32::GRAY);
        ui.horizontal(|ui| {
            dot(ui, color);
            ui.label(RichText::new(&p.name).color(t.text));
            note(ui, t, &place(app, p), t.text_muted);
            widgets::right_aligned(ui, &format!("follow-{}", p.id), |ui| {
                let following = app.live.following == Some(p.id);
                let label = if following { tl!("Stop Following") } else { tl!("Follow") };
                if widgets::text_button(ui, t, label, true).clicked() {
                    chosen = Some((p.id, p.name.clone(), following));
                }
            });
        });
    }
    match chosen {
        Some((_, _, true)) => app.live.following = None,
        Some((id, name, false)) => start_following(app, id, &name),
        None => {}
    }
    ui.add_space(t.unit * 2.0);
    let live = app.session.live_project();
    let (label, name) = if live { (tl!("Go Offline"), tl!("Go Offline")) } else { (tl!("Leave the Session"), tl!("Leave the Live Session")) };
    if widgets::framed_button(ui, t, None, label, name, true).clicked() {
        app.live.offline_by_choice = live;
        crate::ui_cmd::run(app, "session.leave");
    }
    ui.add_space(t.unit * 2.0);
}
fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
}

/// The host's address as others on the network reach it.
fn local_address(port: u16) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(socket) = std::net::UdpSocket::bind(("0.0.0.0", 0))
        && socket.connect(("192.0.2.1", 9)).is_ok()
        && let Ok(local) = socket.local_addr()
        && !local.ip().is_unspecified()
    {
        return format!("{}:{port}", local.ip());
    }
    format!("127.0.0.1:{port}")
}

/// The chat's messages, newest at the bottom.
fn chat(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let colours = colours(app);
    let messages = app.session.live_messages().to_vec();
    if messages.is_empty() {
        ui.add(egui::Label::new(RichText::new(tl!("Messages to everyone in the session appear here.")).font(t.small()).color(t.text_muted)).wrap());
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        for m in &messages {
            let color = colours.get(&m.peer).copied().unwrap_or(t.text_muted);
            let time = chrono::DateTime::parse_from_rfc3339(&m.time)
                .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
                .unwrap_or_default();
            ui.horizontal(|ui| {
                dot(ui, color);
                ui.label(RichText::new(&m.name).strong().color(t.text));
                ui.label(RichText::new(time).font(t.small()).color(t.text_muted));
            });
            ui.add(egui::Label::new(RichText::new(&m.text).color(t.text)).wrap().selectable(true));
            ui.add_space(t.unit * 2.0);
        }
    });
}

/// The message being written: Enter sends, Shift+Enter starts a new line.
fn composer(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let id = egui::Id::unique("texcraft-live-chat-draft");
    let send = ui.input(|i| {
        i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift))
    }) && ui.memory(|m| m.has_focus(id));
    if send {
        // The Enter that sends is not a new line.
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter, .. } | egui::Event::Text(_))));
    }
    let label = ui.label(RichText::new(tl!("Message everyone")).font(t.small()).color(t.text_muted));
    let edit = egui::TextEdit::multiline(&mut app.live.draft).id(id).desired_rows(2).desired_width(f32::INFINITY).hint_text(tl!("Enter sends"));
    let r = ui.add(edit).labelled_by(label.id);
    if app.live.focus_draft {
        r.request_focus();
        app.live.focus_draft = false;
    }
    let clicked = ui
        .with_layout(Layout::right_to_left(Align::Center), |ui| widgets::text_button(ui, t, tl!("Send"), !app.live.draft.trim().is_empty()).clicked())
        .inner;
    if (send || clicked) && !app.live.draft.trim().is_empty() {
        let text = std::mem::take(&mut app.live.draft);
        if app.run("session.say", json!({"text": text.trim()})).is_none() {
            app.live.draft = text;
        }
        app.live.focus_draft = true;
    }
}

impl App {
    /// Whether a live project goes online by itself when it opens or is shared (on by default);
    /// tests that should not reach the public relays turn it off.
    pub fn set_live_auto_online(&mut self, on: bool) {
        self.live.no_auto_online = !on;
    }
}

/// `session.start` and `session.join` from a menu: the panel, with its forms.
pub(crate) fn open(app: &mut App) {
    app.view.side = Some(Side::Live);
}

/// Share the Project (one button): a live project shows its people and link; one with a
/// repository on a forge is shared live at once; one with none is offered GitLab or GitHub
/// first (the Live panel's first section).
/// Without a name yet, nothing is shared: the panel asks for it, beside its Share button (#107).
pub(crate) fn share_project(app: &mut App) {
    if !app.session.live_project()
        && app.session.has_repository_elsewhere()
        && app.prefs.identity.is_some()
        && app.run("live.share", json!({})).is_some()
    {
        app.view.status = Some((tl!("Sharing the project…").to_owned(), false));
    }
    open(app);
}

/// What the status bar shows during a session: the count of people, and messages not read.
pub(crate) fn status_text(app: &App) -> Option<String> {
    app.session.live_role()?;
    let n = app.session.live_peers().len() + 1;
    let unread = app.session.live_unread();
    let mut s = tl!("Live: {count} here").replace("{count}", &n.to_string());
    if unread > 0 {
        s.push_str(&tl!(", {unread} new messages").replace("{unread}", &unread.to_string()));
    }
    Some(s)
}
