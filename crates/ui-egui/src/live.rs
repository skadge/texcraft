//! A live session in the window (docs/collaboration.md §3): the Live Session panel (whether this
//! copy is online, the link, the people, the chat; sharing before that; issue #116),
//! the badges in the top bar, the others' carets in the editor, and this copy's caret sent to
//! them each frame. The people and inviting are `live_people`'s, joining by a link `join`'s.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Align, Color32, Layout, RichText};
use serde_json::json;
use texcraft_engine::forge::Service;
use texcraft_engine::live::{Here, Peer, Role, State as LiveState};
use texcraft_engine::project::ProjectPath;

use crate::theme::Tokens;
use crate::{App, Side, icons, widgets};

/// The live session's part of the window.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// The window wakes up when something arrives.
    waker: bool,
    /// The peer followed: the editor shows their file and line.
    pub following: Option<u64>,
    /// Their user name on the forge, to go on with when they go to another of their devices.
    followed_user: Option<String>,
    /// Their file and line last gone to, and this copy's last edit when following started.
    followed: Option<(ProjectPath, usize)>,
    follow_edit: Option<f64>,
    /// The chat's message being written.
    draft: String,
    /// The forms of the panel when there is no session (the local network's). One's name is
    /// Settings › General's (#108): the panel asks for none.
    port: String,
    address: String,
    folder: String,
    /// Messages already said on the status line or read.
    said: usize,
    /// The state last said on the status line.
    last_state: Option<String>,
    /// The chat's field takes the keyboard next frame.
    focus_draft: bool,
    /// The files deleted while someone wrote in them, and those that got another name, said on the
    /// status line.
    files_said: (Vec<String>, Vec<(String, String)>),
    /// The repository's last error and conflicts said on the status line.
    repo_said: Option<(Option<String>, Vec<String>)>,
    /// The forge user name to invite.
    pub(crate) invite: String,
    /// The person invited may only view (read access on the forge).
    pub(crate) invite_view: bool,
    /// The project whose people were asked for (once per project shown).
    pub(crate) people_asked: Option<String>,
    /// Someone to remove, once confirmed.
    pub(crate) removing: Option<String>,
    /// The invite field takes the keyboard next frame (the card opened, a previous collaborator
    /// was chosen).
    pub(crate) focus_invite: bool,
    /// The invite card is open (+ Invite).
    pub(crate) inviting: bool,
    /// The invitation sent from the card, waiting for the forge: their user name, and whether
    /// they may only view.
    pub(crate) invite_sent: Option<(String, bool)>,
    /// The card's last invitation failed: its error shows in the card.
    pub(crate) invite_failed: bool,
    /// The card's last invitation went through: the next step (send the link) shows.
    pub(crate) invited: Option<crate::live_people::Invited>,
    /// Those invited from this window, "invited just now" until they come.
    pub(crate) invited_now: Vec<String>,
    /// The previous collaborator the arrows are on, under the invite field.
    pub(crate) suggestion: Option<usize>,
    /// Someone known on another forge is being invited: a user name of theirs there, and their
    /// name. Once added, the user name typed is theirs too (#272).
    pub(crate) invite_for: Option<((String, String), String)>,
    /// The keyboard goes to + Invite, to the invitation's Copy Link, or to Remove's confirmation,
    /// next frame.
    pub(crate) focus_invite_button: bool,
    pub(crate) focus_invited: bool,
    pub(crate) focus_remove: bool,
    /// A person's access was changed, or they were removed, from their row: how it went is said
    /// under the heading.
    pub(crate) row_change: bool,
    /// A live project goes online by itself (#109), unless the shell or a test says not to.
    no_auto_online: bool,
    /// This person went offline (Go Offline): the project stays so until Go Online.
    offline_by_choice: bool,
    /// The project a name was asked for (#256): once each, by itself.
    name_asked: Option<String>,
    /// The live project this copy last went online with by itself, so it tries once per project.
    online_tried: Option<String>,
    /// The people remembered, as last kept in the preferences.
    collaborators_kept: u64,
    /// A project's link to open, and the new folder for it once Change… was chosen.
    pub link: String,
    pub(crate) link_folder: String,
    pub(crate) link_folder_shown: bool,
    /// Share the Project waits for this sign-in, then goes on (#266).
    pub(crate) share_after: Option<ShareAfter>,
}

/// The sign-in Share the Project waits for, and the project to share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ShareAfter {
    service: Service,
    instance: String,
    project: Option<std::path::PathBuf>,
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
    crate::pictures::tick(app);
    keep_collaborators(app);
    remember_live(app);
    crate::sync::tick_live(app);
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
            say_files(app);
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
    say_files(app);
    say_messages(app);
    // Flags fade, and what was typed meanwhile goes out, without waiting for input.
    ctx.request_repaint_after(std::time::Duration::from_millis(250));
}

/// The start page marks the projects shared live (#257): the one open, once its repository has
/// taken it. One marked that is not live (its repository refused, #281) loses its mark.
fn remember_live(app: &mut App) {
    let Some(name) = app.session.dir().map(|d| d.display().to_string()) else { return };
    if !app.session.live_shared() {
        if app.prefs.live_projects.contains(&name) && app.session.live_not_shared() {
            app.prefs.live_projects.remove(&name);
            app.prefs_changed = true;
        }
        return;
    }
    if app.session.live_sharing() {
        return;
    }
    if app.prefs.live_projects.insert(name) {
        app.prefs_changed = true;
    }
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
    // The copy they used last: on another device, or once the one followed is closed.
    let here = app.session.live_here();
    let user = app.live.followed_user.as_deref();
    let found = here.iter().find(|h| h.copies.contains(&id)).or_else(|| here.iter().find(|h| user.is_some() && h.peer.user.as_deref() == user));
    let Some(peer) = found.map(|h| h.peer.clone()) else {
        app.live.following = None;
        app.view.status = Some((tl!("Stopped following: they left the session.").to_owned(), false));
        return;
    };
    app.live.following = Some(peer.id);
    app.live.followed_user = peer.user.clone();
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

/// Follows the peer `id`, `name`: the editor shows their file and line until one types.
pub(crate) fn follow_peer(app: &mut App, id: u64, name: &str) {
    start_following(app, id, name);
}

fn start_following(app: &mut App, id: u64, name: &str) {
    app.live.following = Some(id);
    app.live.followed_user = None;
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
/// two people here share one. A person's devices have the same.
pub(crate) fn colours(app: &App) -> HashMap<u64, Color32> {
    let mut mine: Vec<u64> = app.session.live_me().map(|(me, _)| me).into_iter().collect();
    let mut people = Vec::new();
    for here in app.session.live_here() {
        if here.me { mine.extend(here.copies) } else { people.push(here.copies) }
    }
    people.push(mine);
    people.retain(|copies| !copies.is_empty());
    // By the lowest of their ids, so that every copy gives them the same.
    people.iter_mut().for_each(|copies| copies.sort_unstable());
    people.sort_unstable();
    let keys: Vec<String> = people.iter().filter_map(|copies| copies.first()).map(u64::to_string).collect();
    let colours = craft_ui::presence::colours_for(&keys);
    people.into_iter().zip(colours).flat_map(|(copies, c)| copies.into_iter().map(move |id| (id, c))).collect()
}

/// The others' carets in `path`, for the editor.
pub(crate) fn marks(app: &App, path: Option<&ProjectPath>) -> Vec<Mark> {
    let Some(path) = path else { return Vec::new() };
    if app.session.live_role().is_none() {
        return Vec::new();
    }
    let colours = colours(app);
    let mine: Vec<u64> = app.session.live_here().into_iter().filter(|h| h.me).flat_map(|h| h.copies).collect();
    app.session
        .live_peers()
        .into_iter()
        .filter(|p| p.file.as_ref() == Some(path))
        .filter_map(|p| {
            let head = p.head?;
            let flag = if p.idle < FLAG_STAYS { 1.0 } else { (1.0 - (p.idle - FLAG_STAYS) / FLAG_FADES).clamp(0.0, 1.0) as f32 };
            Some(Mark {
                color: colours.get(&p.id).copied().unwrap_or(Color32::GRAY),
                anchor: p.anchor.unwrap_or(head),
                head,
                flag,
                name: if mine.contains(&p.id) { tl!("You").to_owned() } else { p.name },
            })
        })
        .collect()
}

/// Where a peer is, in words: their file and line.
pub(crate) fn place(app: &App, p: &Peer) -> String {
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
    let people = app.session.live_here();
    let colours = colours(app);
    let pictures = if people.is_empty() { HashMap::new() } else { crate::live_people::peer_pictures(app) };
    let t = app.tokens;
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = t.unit;
        for Here { peer: p, copies, me } in &people {
            let whom = if *me { crate::live_people::my_other_copies(copies.len()) } else { p.name.clone() };
            let color = colours.get(&p.id).copied().unwrap_or(Color32::GRAY);
            let initial: String = p.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".to_owned());
            let size = egui::vec2(24.0, 24.0);
            let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
            let following = app.live.following.is_some_and(|f| copies.contains(&f));
            if let Some(picture) = pictures.get(&p.id) {
                // In a ring of their colour, their caret's.
                crate::pictures::paint(ui, rect.center(), 10.0, picture);
                ui.painter().circle_stroke(rect.center(), 11.0, egui::Stroke::new(2.0, color));
            } else {
                ui.painter().circle_filled(rect.center(), 12.0, color);
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    initial,
                    egui::FontId::new(t.small().size, egui::FontFamily::Proportional),
                    Color32::WHITE,
                );
            }
            if following {
                ui.painter().circle_stroke(rect.center(), 13.5, egui::Stroke::new(2.0, t.text));
            }
            let name = if following {
                tl!("{name}, followed: click to stop following").replace("{name}", &whom)
            } else {
                tl!("{name}: click to follow").replace("{name}", &whom)
            };
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, following, name.as_str()));
            widgets::focus_ring(ui, &t, &r, rect, 12.0);
            let r = r.on_hover_text(format!("{whom}\n{}", place(app, p)));
            if r.clicked() {
                chosen = Some((p.id, whom, following));
            }
        }
    });
    match chosen {
        Some((_, _, true)) => app.live.following = None,
        Some((id, name, false)) => start_following(app, id, &name),
        None => {}
    }
}

/// The Live Session panel (issue #116): its title with the rare actions in a menu (⋯); then, for
/// a live project or a session, one card saying whether this copy is online, with the link to
/// hand out, the people (who takes part and who is here), and the messages, on a background of
/// their own (#269); for a project not shared yet, sharing it.
pub(crate) fn panel(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    header(app, ui, &t);
    experimental(ui, &t);
    let in_session = app.session.live_role().is_some();
    if !in_session && !app.session.live_project() {
        egui::ScrollArea::vertical().id_salt("live-not-shared").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 4, right: 4, top: 0, bottom: 16 }).show(ui, |ui| not_shared(app, ui, &t));
        });
        return;
    }
    if in_session {
        app.session.live_read();
        app.live.said = app.session.live_messages().len();
    }
    egui::Panel::bottom("live-composer")
        .frame(egui::Frame::new().fill(t.surface).inner_margin(egui::Margin { left: 8, right: 4, top: 8, bottom: 8 }))
        .show(ui, |ui| composer(app, ui, &t, in_session));
    // The card and the people can be long: they scroll, and leave the messages room.
    let most = ui.available_height() * 0.62;
    egui::ScrollArea::vertical().id_salt("live-people").max_height(most).auto_shrink([false, true]).show(ui, |ui| {
        egui::Frame::new().inner_margin(egui::Margin { left: 4, right: 4, top: 0, bottom: 8 }).show(ui, |ui| {
            status_card(app, ui, &t);
            crate::live_people::section(app, ui, &t);
        });
    });
    widgets::hairline(ui, &t);
    egui::Frame::new().fill(t.surface).inner_margin(egui::Margin { left: 8, right: 8, top: 10, bottom: 4 }).show(ui, |ui| {
        ui.set_min_size(ui.available_size());
        messages(app, ui, &t, in_session);
    });
}

/// Live collaboration is new: said at the top of the panel, shared or not, with the way to tell us
/// how it goes.
fn experimental(ui: &mut egui::Ui, t: &Tokens) {
    let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::Note).accessibility_label(tl!("Experimental feature"));
    ui.scope_builder(region, |ui| {
        egui::Frame::new()
            .fill(t.tint(t.warning))
            .corner_radius(t.corner())
            .outer_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 8 })
            .inner_margin(egui::Margin::same((2.0 * t.unit) as i8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = t.unit;
                note(ui, t, tl!("Live collaboration is experimental: keep a copy of important work. Your feedback is welcome."), t.text);
                let name = tl!("Give Feedback on GitHub");
                if widgets::link_button(ui, t, Some("external-link"), name, name).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(crate::ui_cmd::live_feedback()));
                }
            });
    });
}

/// The panel's title, and ⋯: Sync Now, Go Offline or Online, Your Name… and the project's page on
/// its forge, the actions one seldom needs.
fn header(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), t.toolbar_height), Layout::left_to_right(Align::Center), |ui| {
        ui.add_space(t.unit * 2.0);
        widgets::section_title(ui, t, tl!("Live Session"));
        widgets::right_aligned(ui, "live-more", |ui| {
            let more = widgets::icon_button(ui, t, "ellipsis", tl!("More"), true);
            widgets::keyboard_menu(ui, &more);
            egui::Popup::menu(&more).show(|ui| more_menu(app, ui, t));
        });
    });
}

/// What ⋯ offers, for what the panel shows.
fn more_menu(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    ui.set_min_width(56.0 * t.unit);
    let live = app.session.live_project();
    let online = app.session.live_role().is_some();
    if live {
        let s = app.session.execute("live.status", &json!({})).unwrap_or_default();
        let saved = saved_at(&s).map(|time| tl!("saved {time}").replace("{time}", &time));
        let idle = s["running"].is_null();
        if widgets::menu_row(ui, t, Some("refresh-cw"), tl!("Sync Now"), saved.as_deref(), idle) {
            crate::sync::start(app, json!({}));
        }
        if online {
            if widgets::menu_row(ui, t, Some("cloud-off"), tl!("Go Offline"), None, true) {
                go_offline(app);
            }
        } else if widgets::menu_row(ui, t, Some("online-project"), tl!("Go Online"), None, true) {
            go_online_now(app);
        }
    } else if online && widgets::menu_row(ui, t, Some("x"), tl!("Leave the Session"), None, true) {
        go_offline(app);
    }
    if live {
        let can = crate::ui_cmd::command_enabled(app, "live.link");
        if widgets::menu_row(ui, t, Some("link"), tl!("Copy Link"), None, can.is_ok()) {
            send_link(app, &ui.ctx().clone(), false);
        }
    }
    if live || online {
        ui.separator();
    }
    let name = app.prefs.identity.as_ref().map(|i| i.name.clone());
    if widgets::menu_row(ui, t, Some("user"), tl!("Your Name…"), name.as_deref(), true) {
        crate::ui_cmd::run(app, "app.name");
    }
    if live {
        let s = app.session.execute("live.status", &json!({})).unwrap_or_default();
        if let Some((forge, url)) = forge_of(&s) {
            let label = tl!("Open on {forge}").replace("{forge}", &forge);
            if widgets::menu_row(ui, t, Some("external-link"), &label, None, true) {
                app.ctx.open_url(egui::OpenUrl::new_tab(url));
            }
        }
    }
}

/// The forge a live project is kept on, by name ("GitLab"), and its page there; none when its
/// repository is not on one the panel can name.
pub(crate) fn forge_of(status: &serde_json::Value) -> Option<(String, String)> {
    let at = status["where"].as_str()?.trim_end_matches('/');
    let (host, path) = at.split_once('/')?;
    if path.is_empty() {
        return None;
    }
    let name = if host.eq_ignore_ascii_case("github.com") {
        "GitHub".to_owned()
    } else if host.to_ascii_lowercase().contains("gitlab") {
        "GitLab".to_owned()
    } else {
        host.to_owned()
    };
    Some((name, format!("https://{at}")))
}

/// When the live project's work last reached its repository, as the hour and minute here.
fn saved_at(s: &serde_json::Value) -> Option<String> {
    let at = chrono::DateTime::parse_from_rfc3339(s["publishedAt"].as_str()?).ok()?;
    Some(at.with_timezone(&chrono::Local).format("%H:%M").to_string())
}

/// Go Offline (a live project stays so until Go Online), or Leave the Session (one on the
/// local network).
fn go_offline(app: &mut App) {
    app.live.offline_by_choice = app.session.live_project();
    crate::ui_cmd::run(app, "session.leave");
}

/// Go Online, after Go Offline or a failure.
fn go_online_now(app: &mut App) {
    app.live.offline_by_choice = false;
    if app.run("session.online", json!({})).is_some() {
        app.live.online_tried = app.session.live_project_id();
    }
}

/// The frame of the panel's cards: the surface, a hairline border, rounded.
pub(crate) fn card_frame(t: &Tokens) -> egui::Frame {
    egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner_large()).inner_margin(egui::Margin::same((2.5 * t.unit) as i8))
}

/// Whether this copy is online, in a word.
#[derive(Debug, Clone, PartialEq)]
enum Connection {
    /// With this many here, this copy among them.
    Online(usize),
    Connecting,
    Lost(String),
    Offline,
}

/// How many people are here, this one included: a person on two devices is one.
fn people_here(app: &App) -> usize {
    app.session.live_here().iter().filter(|h| !h.me).count() + 1
}

fn connection(app: &App) -> Connection {
    match (app.session.live_role(), app.session.live_state()) {
        (Some(_), Some(LiveState::Lost(why))) => Connection::Lost(why.clone()),
        (Some(_), Some(LiveState::Joining)) => Connection::Connecting,
        (Some(_), _) => Connection::Online(people_here(app)),
        (None, _) if will_go_online(app) => Connection::Connecting,
        (None, _) => Connection::Offline,
    }
}

/// What the status card's row ends with.
enum CardAction {
    GoOnline,
    TryNow,
    CopyAddress(String),
    GiveName,
    /// Signing in to the project's forge again, whose sign-in is over; or, meanwhile, a step of it.
    SignIn(Service, String),
    SigningIn(crate::forge::SignInAction),
    /// A deleted file (its id) brought back, or let go.
    Restore(String),
    Discard(String),
}

/// The status card: online or offline in a word, with a dot that is not the only sign of it;
/// how many are here and when the work was last saved; what went wrong, in the error colour;
/// then the address to give (a session on the local network).
fn status_card(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let live = app.session.live_project();
    let s = if live { app.session.execute("live.status", &json!({})).unwrap_or_default() } else { serde_json::Value::Null };
    let state = connection(app);
    let mut action = None;
    let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::Group).accessibility_label(tl!("Session"));
    ui.scope_builder(region, |ui| {
        card_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 1.5 * t.unit;
            state_row(ui, t, &state, live, &s, &mut action);
            match &state {
                Connection::Offline if live => {
                    note(ui, t, tl!("Your changes are kept on this computer and sent when you go online."), t.text_muted);
                }
                Connection::Lost(why) => {
                    let said = tl!("The connection is lost ({why}). Your changes are kept here, and sent once it is back.").replace("{why}", why);
                    note(ui, t, &said, t.text_muted);
                }
                _ => {}
            }
            if !live {
                network_lines(app, ui, t, &mut action);
            }
            repo_lines(ui, t, &s, app.session.live_needs_name(), &mut action);
            sign_in_line(app, ui, t, &mut action);
            file_lines(app, ui, t, &mut action);
        });
    });
    match action {
        Some(CardAction::GoOnline) => go_online_now(app),
        Some(CardAction::TryNow) => {
            crate::ui_cmd::run(app, "session.leave");
            go_online_now(app);
        }
        Some(CardAction::CopyAddress(address)) => {
            ui.ctx().copy_text(address.clone());
            app.view.status = Some((tl!("Copied {address}.").replace("{address}", &address), false));
        }
        Some(CardAction::Restore(id)) => {
            app.run("live.restore_file", json!({"id": id}));
        }
        Some(CardAction::Discard(id)) => {
            app.run("live.discard_file", json!({"id": id}));
        }
        Some(CardAction::GiveName) => crate::git_identity::ask_name(app),
        Some(CardAction::SignIn(service, instance)) => crate::forge::sign_in(app, service, &instance),
        Some(CardAction::SigningIn(step)) => crate::forge::act(app, step),
        None => {}
    }
}

/// The card's first row: the dot and the word, how many are here, and at its end when the work
/// was saved, Go Online or Try Now. Said as it changes.
fn state_row(ui: &mut egui::Ui, t: &Tokens, state: &Connection, live: bool, s: &serde_json::Value, action: &mut Option<CardAction>) {
    let (word, color) = match state {
        Connection::Online(_) => (tl!("Online"), t.text),
        Connection::Connecting => (tl!("Connecting…"), t.text_muted),
        Connection::Lost(_) => (tl!("Reconnecting…"), t.warning),
        Connection::Offline => (tl!("Offline"), t.text),
    };
    let here = match state {
        Connection::Online(n) => Some(crate::i18n::trn(*n, "{n} here", "{n} here")),
        _ => None,
    };
    let saved = match s["running"].as_str() {
        Some("publish") => Some(tl!("Saving…").to_owned()),
        Some("fetch") => Some(tl!("Syncing…").to_owned()),
        Some("share") => Some(tl!("Sharing…").to_owned()),
        Some(_) => None,
        None => saved_at(s).map(|time| tl!("Saved {time}").replace("{time}", &time)),
    };
    let end = |ui: &mut egui::Ui, action: &mut Option<CardAction>| match state {
        Connection::Online(_) | Connection::Connecting => {
            if let Some(saved) = &saved {
                let tip = tl!("Saving is automatic: what you write reaches the repository by itself.");
                ui.label(RichText::new(saved).font(t.small()).color(t.text_muted)).on_hover_text(tip);
            }
        }
        Connection::Offline if live && outlined_button(ui, t, tl!("Go Online")).clicked() => *action = Some(CardAction::GoOnline),
        Connection::Lost(_) if live && outlined_button(ui, t, tl!("Try Now")).clicked() => *action = Some(CardAction::TryNow),
        _ => {}
    };
    let mut fits = true;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0 * t.unit;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        state_dot(ui, t, rect.center(), state);
        let said = match &here {
            Some(here) => format!("{word}, {here}"),
            None => word.to_owned(),
        };
        let label = ui.label(RichText::new(word).font(t.strong()).color(color));
        crate::status::announce(ui, &label, &said);
        if let Some(here) = &here {
            ui.label(RichText::new(here).color(t.text_muted));
        }
        fits = widgets::fits_before_right(ui, "live-card-end");
        if fits {
            widgets::right_aligned(ui, "live-card-end", |ui| end(ui, action));
        }
    });
    if !fits {
        ui.horizontal(|ui| end(ui, action));
    }
}

/// The dot before the state's word: filled in the success colour online, hollow offline, in the
/// warning colour while the connection is lost.
fn state_dot(ui: &egui::Ui, t: &Tokens, center: egui::Pos2, state: &Connection) {
    let p = ui.painter();
    match state {
        Connection::Online(_) => {
            p.circle_filled(center, 6.5, t.tint(t.success));
            p.circle_filled(center, 4.0, t.success);
        }
        Connection::Lost(_) => {
            p.circle_filled(center, 4.0, t.warning);
        }
        Connection::Connecting => {
            p.circle_stroke(center, 3.5, egui::Stroke::new(1.5, t.text_muted));
        }
        Connection::Offline => {
            p.circle_stroke(center, 3.5, egui::Stroke::new(1.5, t.control_border));
        }
    }
}

/// A small button outlined in the accent: the card's own action (Go Online, Try Now).
fn outlined_button(ui: &mut egui::Ui, t: &Tokens, text: &str) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), t.strong(), t.accent);
    let size = egui::vec2(galley.size().x + 5.0 * t.unit, t.toolbar_height - 3.0 * t.unit);
    let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text));
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, t.corner(), widgets::state_fill(t, &r, t.surface));
        ui.painter().rect_stroke(rect, t.corner(), egui::Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, t.accent);
        widgets::focus_ring(ui, t, &r, rect, t.corner());
    }
    r
}

/// A session on the local network: the address to give (with Copy), or the host's, and whether
/// it is sealed.
fn network_lines(app: &App, ui: &mut egui::Ui, t: &Tokens, action: &mut Option<CardAction>) {
    match (app.session.live_role().cloned(), app.session.live_state().cloned()) {
        (Some(Role::Host { port }), _) => {
            let address = local_address(port);
            ui.horizontal_wrapped(|ui| {
                note(ui, t, &tl!("Others join at {address}").replace("{address}", &address), t.text);
                if widgets::icon_button_tip(ui, t, "copy", (tl!("Copy the Address"), tl!("Copy the address to give the others")), true).clicked() {
                    *action = Some(CardAction::CopyAddress(address.clone()));
                }
            });
        }
        (Some(Role::Guest { address }), Some(state)) => {
            let what = match state {
                LiveState::Joining => tl!("Joining {address}…").replace("{address}", &address),
                LiveState::Connected | LiveState::Lost(_) => tl!("Joined {address}.").replace("{address}", &address),
            };
            note(ui, t, &what, t.text_muted);
        }
        _ => {}
    }
    if !app.session.live_sealed() {
        note(ui, t, tl!("Not encrypted: anyone on this network with the address can join. Share the project to encrypt its sessions."), t.text_muted);
    }
}

/// The live project's problems, in the error colour with what to do, and the access of one who
/// may only view.
fn repo_lines(ui: &mut egui::Ui, t: &Tokens, s: &serde_json::Value, nameless: bool, action: &mut Option<CardAction>) {
    if nameless {
        note(ui, t, tl!("The others don't know who you are yet: your work is sent once you give your name."), t.text);
        if outlined_button(ui, t, tl!("Give Your Name…")).clicked() {
            *action = Some(CardAction::GiveName);
        }
    } else if let Some(e) = s["error"].as_str() {
        note(ui, t, &tl!("Problem: {why}").replace("{why}", &crate::i18n::msg(e)), t.error);
    }
    if let Some(files) = s["conflicts"].as_array().filter(|f| !f.is_empty()) {
        let files: Vec<&str> = files.iter().filter_map(serde_json::Value::as_str).collect();
        let said = tl!("In conflict with a commit made outside TeXCraft: {files}. Open a file to settle it.").replace("{files}", &files.join(", "));
        note(ui, t, &said, t.error);
    }
    if s["watching"] == json!(true) {
        let said = match s["login"].as_str() {
            Some(login) => {
                tl!("You can view this project, not edit it. Ask its owner for edit access (your user name: {login}).").replace("{login}", login)
            }
            None => tl!("You can view this project, not edit it. Ask its owner for edit access.").to_owned(),
        };
        note(ui, t, &said, t.text);
    }
}

/// Under the problem of a project whose forge no longer takes the sign-in: signing in again (#275),
/// then the code to enter there or the page waited for. What failed is tried again once it is done.
fn sign_in_line(app: &App, ui: &mut egui::Ui, t: &Tokens, action: &mut Option<CardAction>) {
    let Some((service, instance)) = app.session.live_needs_sign_in() else { return };
    let view = crate::forge::sign_in_view(app, service, &instance);
    if view.progress.is_some() {
        if let Some(step) = crate::forge::sign_in_part(ui, t, &view, false) {
            *action = Some(CardAction::SigningIn(step));
        }
    } else if view.unavailable.is_none() && outlined_button(ui, t, tl!("Sign In Again")).clicked() {
        *action = Some(CardAction::SignIn(service, instance));
    }
}

/// Files that two people changed at once in ways that cannot both hold: deleted while someone
/// typed in them, with that text to have back, or given one name.
fn file_lines(app: &App, ui: &mut egui::Ui, t: &Tokens, action: &mut Option<CardAction>) {
    for lost in app.session.live_lost() {
        let said = tl!("{file} was deleted while someone was writing in it. Their text is kept: bring the file back, or let it go.");
        note(ui, t, &said.replace("{file}", &lost.path), t.text);
        if app.session.live_watching() {
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            let bring = outlined_button(ui, t, tl!("Bring It Back"));
            let go = outlined_button(ui, t, tl!("Delete It Anyway"));
            for (r, what) in [(&bring, tl!("Bring It Back: {file}")), (&go, tl!("Delete It Anyway: {file}"))] {
                ui.ctx().accesskit_node_builder(r.id, |node| node.set_label(what.replace("{file}", &lost.path)));
            }
            if bring.clicked() {
                *action = Some(CardAction::Restore(lost.id.clone()));
            } else if go.clicked() {
                *action = Some(CardAction::Discard(lost.id.clone()));
            }
        });
    }
    for (name, path) in app.session.live_doubled() {
        let said = tl!("Two files were named {name} at the same time: one of them is now {path}.");
        note(ui, t, &said.replace("{name}", name).replace("{path}", path), t.text);
    }
}

/// A file deleted while someone wrote in it, or two given one name, said on the status line once,
/// so that it is announced away from the panel.
fn say_files(app: &mut App) {
    let lost: Vec<String> = app.session.live_lost().iter().map(|l| l.path.clone()).collect();
    let now = (lost, app.session.live_doubled().to_vec());
    if app.live.files_said == now {
        return;
    }
    let before = std::mem::replace(&mut app.live.files_said, now.clone());
    if let Some(file) = now.0.iter().find(|f| !before.0.contains(f)) {
        let said = tl!("{file} was deleted while someone was writing in it: the Live panel can bring it back.").replace("{file}", file);
        app.view.status = Some((said, true));
    } else if let Some((name, path)) = now.1.iter().find(|d| !before.1.contains(d)) {
        let said = tl!("Two files were named {name} at the same time: one of them is now {path}.").replace("{name}", name).replace("{path}", path);
        app.view.status = Some((said, false));
    }
}

/// The project's link copied, or put in a new email in the mail app. The link holds no secret:
/// only those the forge lets in open the project.
pub(crate) fn send_link(app: &mut App, ctx: &egui::Context, email: bool) {
    let Some(link) = app.run("live.link", json!({})).and_then(|r| r["link"].as_str().map(str::to_owned)) else { return };
    if email {
        let project = app.project_name();
        let subject = tl!("Working together on {project}").replace("{project}", &project);
        let body = format!("{}\n\n{link}\n", tl!("The link to {project}, to open it in TeXCraft:").replace("{project}", &project));
        let enc = texcraft_engine::forge::encode;
        app.ctx.open_url(egui::OpenUrl::new_tab(format!("mailto:?subject={}&body={}", enc(&subject), enc(&body))));
        app.view.status = Some((tl!("Opening an email with the link…").to_owned(), false));
    } else {
        ctx.copy_text(link);
        app.view.status = Some((tl!("Link copied. Send it to the people you added.").to_owned(), false));
    }
}

/// A change in the live project's exchanges with its repository, on the status line (an error,
/// files merged in with conflicts), so it is announced away from the panel.
fn say_repo(app: &mut App) {
    let Some(status) = app.session.live_repo_status() else { return };
    let error = status.error.clone();
    if app.session.live_needs_name() {
        // Asked for once by itself; then the panel's card offers it.
        let project = Some(app.session.live_project_id().unwrap_or_else(|| app.project_name()));
        if app.live.name_asked != project && app.view.dialog.is_none() && !app.start {
            app.live.name_asked = project;
            crate::git_identity::ask_name(app);
        }
        return;
    }
    let now = (error, app.session.live_conflicts());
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

/// Small text that wraps, in `color`.
pub(crate) fn note(ui: &mut egui::Ui, t: &Tokens, text: &str, color: Color32) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).font(t.small()).color(color)).wrap())
}

/// A heading of the panel, `size` points, said as a heading.
pub(crate) fn heading(ui: &mut egui::Ui, t: &Tokens, text: &str, size: f32) -> egui::Response {
    let r = ui.label(RichText::new(text).font(egui::FontId::new(size, crate::fonts::semibold())).color(t.text));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(text);
    });
    r
}

/// Before sharing: the button that shares the project, and nothing that says it again (#267); for
/// a project on no forge, what the choice of one means; then sessions on the local network.
/// Joining someone's project is on the start page. One's name is Settings' (#108): while there is
/// none, a note says so with Open Settings, and sharing waits for it.
fn not_shared(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    ui.add_space(t.unit);
    egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 0)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 1.5 * t.unit;
        if let Some(host) = app.session.live_unsupported() {
            let what = tl!(
                "{service} cannot hold a live session: it keeps a single branch of a project, and live collaboration needs a second one. Share a copy on GitLab or GitHub instead: this folder then syncs with the copy, and the project on {service} stays as it is now."
            );
            ui.add(egui::Label::new(RichText::new(what.replace("{service}", host.name())).color(t.text)).wrap());
        } else if !app.session.has_repository_elsewhere() {
            let what = tl!("Everyone edits the same files at the same time. The project is kept on a forge, so each person needs an account there.");
            ui.add(egui::Label::new(RichText::new(what).color(t.text_muted)).wrap());
        }
        if app.prefs.identity.is_none() {
            name_note(app, ui, t);
        }
        ui.add_space(t.unit);
        share(app, ui, t);
        // A page opens no port and reaches no address on the network: sessions go through relays.
        if !cfg!(target_arch = "wasm32") {
            ui.add_space(t.unit * 3.0);
            egui::CollapsingHeader::new(RichText::new(tl!("On a local network")).font(t.strong()).color(t.text))
                .id_salt("live-local-network")
                .default_open(false)
                .show(ui, |ui| local_network(app, ui, t));
        }
    });
}

/// Why sharing waits: there is no name yet for the others to see. The name is set once, in
/// Settings › General (`app.name`).
fn name_note(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let mut open = false;
    let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::Note).accessibility_label(tl!("Your name"));
    ui.scope_builder(region, |ui| {
        egui::Frame::new().fill(t.tint(t.warning)).corner_radius(t.corner()).inner_margin(egui::Margin::same((2.5 * t.unit) as i8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0 * t.unit;
                icons::decorative(ui, "user", t.icon_size, t.warning);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = t.unit;
                    ui.add(egui::Label::new(RichText::new(tl!("The others see your name. Set it once, in Settings.")).color(t.text)).wrap());
                    open = widgets::link_button(ui, t, None, tl!("Open Settings"), tl!("Open Settings")).clicked();
                });
            });
        });
    });
    if open {
        crate::ui_cmd::run(app, "app.name");
    }
}

/// Why sharing (or starting a session) cannot happen yet, in words: no project, or no name.
fn share_blocked(app: &App) -> Option<String> {
    if app.session.project().is_empty() {
        Some(tl!("Open a project first.").to_owned())
    } else if app.prefs.identity.is_none() {
        Some(tl!("Available once your name is set.").to_owned())
    } else {
        None
    }
}

/// Share the project: through its repository on a forge, or a new one on GitLab or GitHub. Not
/// until there is a name to share it under, which is said beside the buttons (#107).
fn share(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    // Signing in to its forge first: the code to enter there, or the page waited for.
    if let Some(after) = app.live.share_after.clone() {
        let view = crate::forge::sign_in_view(app, after.service, &after.instance);
        if view.progress.is_some() {
            if let Some(action) = crate::forge::sign_in_part(ui, t, &view, false) {
                crate::forge::act(app, action);
            }
            return;
        }
    }
    let mut why = share_blocked(app);
    let s = app.session.execute("live.status", &json!({})).unwrap_or_default();
    if app.session.has_repository_elsewhere() && app.session.live_unsupported().is_none() {
        if why.is_none()
            && let Err(e) = crate::ui_cmd::command_enabled(app, "live.share")
        {
            why = Some(crate::i18n::msg(&e));
        }
        let r = wide_button(ui, t, Some("people"), (tl!("Share the Project"), tl!("Share the Project")), why.as_deref(), true);
        if r.clicked() {
            share_now(app, json!({}));
        }
    } else {
        let mut chosen = None;
        for (service, icon, label, tip) in [
            (Service::GitLab, "brand-gitlab", tl!("Share on GitLab"), tl!("Save the project to GitLab and share it")),
            (Service::GitHub, "brand-github", tl!("Share on GitHub"), tl!("Save the project to GitHub and share it")),
        ] {
            let r = wide_button(ui, t, Some(icon), (label, label), why.as_deref(), false);
            if r.on_hover_text(tip).clicked() {
                chosen = Some(service);
            }
        }
        if let Some(service) = chosen {
            crate::forge_save::ask_to_share(app, service);
        }
    }
    if let Some(why) = &why {
        note(ui, t, why, t.text_muted);
    }
    if let Some(e) = s["error"].as_str() {
        note(ui, t, &tl!("Problem: {why}").replace("{why}", &crate::i18n::msg(e)), t.error);
    }
}

/// A button as wide as the panel: `accent`-filled (the one main action) or framed, an icon before
/// its text. Disabled while `why` says why, which screen readers hear on it too (#107).
fn wide_button(ui: &mut egui::Ui, t: &Tokens, icon: Option<&str>, (text, name): (&str, &str), why: Option<&str>, accent: bool) -> egui::Response {
    let enabled = why.is_none();
    let height = t.toolbar_height - 2.0 * t.unit;
    let (rect, r) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if let Some(why) = why {
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(why));
    }
    if ui.is_rect_visible(rect) {
        let (fill, ink, stroke) = match (accent, enabled) {
            (true, true) => (widgets::state_fill(t, &r, t.accent), t.on_accent, egui::Stroke::NONE),
            (true, false) => (t.accent.gamma_multiply(0.45), t.on_accent, egui::Stroke::NONE),
            (false, true) => (widgets::state_fill(t, &r, t.surface), t.text, egui::Stroke::new(1.0, t.control_border)),
            (false, false) => (t.frame, t.text_muted, egui::Stroke::new(1.0, t.control_border.gamma_multiply(0.55))),
        };
        ui.painter().rect(rect, t.corner(), fill, stroke, egui::StrokeKind::Inside);
        let galley = ui.painter().layout_no_wrap(text.to_owned(), t.strong(), ink);
        let icon_room = if icon.is_some() { t.icon_size + 2.0 * t.unit } else { 0.0 };
        let x = rect.center().x - (galley.size().x + icon_room) / 2.0;
        if let Some(icon) = icon {
            let at = egui::Rect::from_min_size(egui::pos2(x, rect.top()), egui::vec2(t.icon_size, rect.height()));
            icons::paint(ui, at, icon, t.icon_size, ink);
        }
        ui.painter().galley(egui::pos2(x + icon_room, rect.center().y - galley.size().y / 2.0), galley, ink);
        widgets::focus_ring(ui, t, &r, rect, t.corner());
    }
    r
}

/// A session on the local network, started here or joined by address: for projects that are not
/// live (a live project goes online by itself). Starting one waits for a name, as sharing does.
fn local_network(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    if app.live.port.is_empty() {
        app.live.port = "7860".to_owned();
    }
    note(ui, t, tl!("Others on this network join your session by its address."), t.text_muted);
    crate::forge::field(ui, t, tl!("Port"), &mut app.live.port, "7860", false);
    ui.add_space(t.unit * 2.0);
    let why = share_blocked(app);
    let r = widgets::framed_button(ui, t, Some("people"), tl!("Start a Live Session"), tl!("Start a Live Session"), why.is_none());
    if r.clicked() {
        let port: Option<u16> = app.live.port.trim().parse().ok();
        if let Some(r) = app.run("session.start", json!({"port": port.unwrap_or(7860)})) {
            let address = r["addresses"].get(0).and_then(serde_json::Value::as_str).unwrap_or_default().to_owned();
            app.view.status = Some((tl!("Live session started: others join at {address}.").replace("{address}", &address), false));
        }
    }
    if let Some(why) = &why {
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(why.as_str()));
        note(ui, t, why, t.text_muted);
    }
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
        let params = json!({"address": app.live.address.trim(), "folder": app.live.folder.trim()});
        if app.run("session.join", params).is_some() {
            app.view.status = Some((tl!("Joining the live session…").to_owned(), false));
        }
    }
}

/// The messages: their heading, then the chat, newest at the bottom; offline, what going online
/// brings.
fn messages(app: &mut App, ui: &mut egui::Ui, t: &Tokens, in_session: bool) {
    heading(ui, t, tl!("Messages"), t.font_size);
    ui.add_space(t.unit * 2.0);
    if !in_session {
        ui.add(egui::Label::new(RichText::new(tl!("Go online to see who is here and to send messages.")).font(t.small()).color(t.text_muted)).wrap());
        return;
    }
    let colours = colours(app);
    let all = app.session.live_messages().to_vec();
    if all.is_empty() {
        ui.add(egui::Label::new(RichText::new(tl!("Messages to everyone in the session appear here.")).font(t.small()).color(t.text_muted)).wrap());
        return;
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        for m in &all {
            let color = colours.get(&m.peer).copied().unwrap_or(t.text_muted);
            let time = chrono::DateTime::parse_from_rfc3339(&m.time)
                .map(|d| d.with_timezone(&chrono::Local).format("%H:%M").to_string())
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.5 * t.unit;
                let (rect, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 3.0, color);
                ui.label(RichText::new(&m.name).font(egui::FontId::new(t.small_size, crate::fonts::semibold())).color(t.text));
                ui.label(RichText::new(time).font(egui::FontId::proportional(t.small_size - 1.0)).color(t.text_muted));
            });
            egui::Frame::new().inner_margin(egui::Margin { left: (3.0 * t.unit) as i8, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(&m.text).color(t.text)).wrap().selectable(true));
            });
            ui.add_space(t.unit * 2.0);
        }
    });
}

/// The message being written, and Send: Enter sends, Shift+Enter starts a new line. Offline,
/// both wait.
fn composer(app: &mut App, ui: &mut egui::Ui, t: &Tokens, enabled: bool) {
    let top = ui.max_rect().top() - 2.0 * t.unit;
    ui.painter().hline(ui.max_rect().x_range().expand(t.unit), top, t.hairline());
    let id = egui::Id::unique("texcraft-live-chat-draft");
    let send = enabled
        && ui.input(|i| {
            i.events.iter().any(|e| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift))
        })
        && ui.memory(|m| m.has_focus(id));
    if send {
        // The Enter that sends is not a new line.
        ui.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Enter, .. } | egui::Event::Text(_))));
    }
    let side = t.toolbar_height - 2.0 * t.unit;
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 1.5 * t.unit;
        let edit = egui::TextEdit::multiline(&mut app.live.draft)
            .id(id)
            .desired_rows(1)
            .interactive(enabled)
            .desired_width(ui.available_width() - side - 1.5 * t.unit)
            .margin(egui::vec2(2.5 * t.unit, 1.5 * t.unit))
            .hint_text(tl!("Message everyone"));
        let r = ui.add(edit).accessible_name(tl!("Message everyone"));
        if app.live.focus_draft {
            r.request_focus();
            app.live.focus_draft = false;
        }
        clicked = send_button(ui, t, enabled && !app.live.draft.trim().is_empty()).clicked();
    });
    if (send || clicked) && !app.live.draft.trim().is_empty() {
        let text = std::mem::take(&mut app.live.draft);
        if app.run("session.say", json!({"text": text.trim()})).is_none() {
            app.live.draft = text;
        }
        app.live.focus_draft = true;
    }
}

/// Send, an icon button in the accent colour while there is something to send.
fn send_button(ui: &mut egui::Ui, t: &Tokens, enabled: bool) -> egui::Response {
    let side = t.toolbar_height - 2.0 * t.unit;
    let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(side), if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tl!("Send")));
    if ui.is_rect_visible(rect) {
        let fill = if enabled { widgets::state_fill(t, &r, t.surface) } else { t.surface };
        if fill != t.surface {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        icons::paint(ui, rect, "send", t.icon_size, if enabled { t.accent } else { t.text_muted.gamma_multiply(0.55) });
        widgets::focus_ring(ui, t, &r, rect, t.corner());
    }
    r.on_hover_text(tl!("Send (Enter)"))
}

/// Opens a project's link given to the page (the web build's address): from its forge when
/// signed in to it, else Import a Project at its forge's card, the address filled in, where one
/// signs in or gives a token (the project joins its live session once open). Whether it started.
pub(crate) fn open_given_link(app: &mut App, link: &str) -> bool {
    crate::invitations::first(app, link, true) || open_given_link_now(app, link)
}

/// [`open_given_link`], without looking for an invitation to the project first.
pub(crate) fn open_given_link_now(app: &mut App, link: &str) -> bool {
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
/// repository on a forge is shared live at once; one with none, or on Overleaf, which cannot hold a
/// live project (#280), is offered GitLab or GitHub first (the Live panel's first section).
/// Without a name yet, nothing is shared: the panel asks for it, beside its Share button (#107).
pub(crate) fn share_project(app: &mut App) {
    // Open first: a page that leaves to sign in comes back to the panel.
    open(app);
    let through = app.session.has_repository_elsewhere() && app.session.live_unsupported().is_none();
    if !app.session.live_project() && through && app.prefs.identity.is_some() {
        share_now(app, json!({}));
    }
}

/// Shares the project through its repository, with `params` (a token given). With no way in to its
/// forge yet, signs in to it and then shares (#266); where signing in is not offered, asks for a
/// token.
pub(crate) fn share_now(app: &mut App, params: serde_json::Value) {
    app.live.share_after = None;
    if app.run("live.share", params).is_some() {
        app.view.status = Some((tl!("Sharing the project…").to_owned(), false));
        return;
    }
    if app.view.dialog.is_some() {
        return;
    }
    let Some((service, instance, hosting)) = sign_in_needed(app) else { return };
    app.view.status = None;
    match service.filter(|s| app.session.forge_sign_in_unavailable_at(*s, &instance).is_none()) {
        Some(service) => {
            app.live.share_after = Some(ShareAfter { service, instance: instance.clone(), project: app.session.dir().map(Into::into) });
            crate::forge::sign_in(app, service, &instance);
        }
        None => crate::sync::ask_token(app, "live.share", instance, hosting),
    }
}

/// The server sharing has no way in to, once it was refused: its service when known, its address,
/// and the hosting service it is when not a forge's (Overleaf).
fn sign_in_needed(app: &App) -> Option<(Option<Service>, String, Option<texcraft_engine::GitHosting>)> {
    if let Some(link) = app.session.forge() {
        let (service, instance) = (link.address.service, link.address.instance.clone());
        return (!app.session.forge_reaches(&instance, service)).then_some((Some(service), instance, None));
    }
    let Some(texcraft_engine::ForgeProblem::NeedsToken { instance, hosting }) = app.session.forge_problem() else { return None };
    let public = [Service::GitLab, Service::GitHub].into_iter().find(|s| texcraft_engine::forge::oauth::instance(*s) == Some(instance.as_str()));
    let service = public.or_else(|| app.session.forge_servers().into_iter().find(|s| s.instance == *instance).map(|s| s.service));
    Some((service.filter(|_| hosting.is_none()), instance.clone(), *hosting))
}

/// A sign-in went through: the project that waited for it is shared, if it is still the one open.
pub(crate) fn signed_in(app: &mut App, done: &serde_json::Value) {
    let Some(after) = app.live.share_after.take() else { return };
    let same = done["service"] == after.service.id() && done["instance"].as_str().is_none_or(|i| i == after.instance);
    if same && app.session.dir().map(Into::into) == after.project && !app.session.live_project() {
        share_now(app, json!({}));
    }
}

/// The browser's page came back from the sign-in Share the Project left it for: it goes on once
/// that sign-in is done.
pub(crate) fn share_when_signed_in(app: &mut App) {
    if let Some((Some(service), instance, _)) = sign_in_needed(app) {
        app.live.share_after = Some(ShareAfter { service, instance, project: app.session.dir().map(Into::into) });
    }
}

/// What the status bar shows during a session: the count of people, and messages not read.
pub(crate) fn status_text(app: &App) -> Option<String> {
    app.session.live_role()?;
    let n = people_here(app);
    let unread = app.session.live_unread();
    let mut s = tl!("Live: {count} here").replace("{count}", &n.to_string());
    if unread > 0 {
        s.push_str(&tl!(", {unread} new messages").replace("{unread}", &unread.to_string()));
    }
    Some(s)
}
