//! Settings › Collaborators (#272): the people worked with, each with their user names on the
//! forges; adding someone, naming them, saying which user names are one person's, and removing
//! them. Everything goes through the engine's `collaborators.*` commands.

use egui::{RichText, vec2};
use serde_json::{Value, json};

use crate::theme::Tokens;
use crate::{App, widgets};

use crate::pictures::Handle;

/// The forges offered whatever the accounts.
const FORGES: [&str; 3] = ["github.com", "gitlab.com", "codeberg.org"];

/// The page's state.
#[derive(Default)]
pub(crate) struct View {
    /// Someone added (`was` empty) or edited.
    draft: Option<Draft>,
    /// The one whose removal is being confirmed, by their first user name.
    removing: Option<Handle>,
    /// What has the keyboard next frame.
    focus: Option<Focus>,
}

#[derive(Clone, PartialEq, Eq)]
enum Focus {
    Add,
    Name,
    ConfirmRemove,
    /// The Edit button of the one with this user name.
    Edit(Handle),
}

#[derive(Default)]
struct Draft {
    /// Their user names in the list, before.
    was: Vec<Handle>,
    name: String,
    handles: Vec<Typed>,
    error: Option<String>,
}

/// A user name being typed, on one of the forges offered, or on another by its address.
#[derive(Default)]
struct Typed {
    forge: Option<String>,
    other: String,
    login: String,
}

impl Typed {
    fn forge(&self) -> &str {
        self.forge.as_deref().unwrap_or(&self.other)
    }

    fn is_empty(&self) -> bool {
        self.login.trim().is_empty()
    }
}

/// Someone in the list.
struct Person {
    name: Option<String>,
    handles: Vec<Handle>,
}

impl Person {
    /// Their name, or their user name.
    fn shown(&self) -> &str {
        self.name.as_deref().or(self.handles.first().map(|(_, l)| l.as_str())).unwrap_or_default()
    }
}

/// `{"forge", "login"}` objects.
pub(crate) fn handles_of(v: &Value) -> Vec<Handle> {
    let one = |h: &Value| Some((h["forge"].as_str()?.to_owned(), h["login"].as_str()?.to_owned()));
    v.as_array().into_iter().flatten().filter_map(one).collect()
}

/// "@bob on gitlab.com".
pub(crate) fn handle_words((forge, login): &Handle) -> String {
    tf!("@{login} on {forge}", login = login, forge = forge)
}

enum Act {
    Add,
    Edit(usize),
    Remove(Handle),
    ConfirmRemove(usize),
    KeepThem(Handle),
    Save,
    Cancel,
}

pub(crate) fn settings(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let people = people(app);
    let mut act = None;
    ui.add_space(t.unit * 2.0);
    let adding = app.collaborators.draft.as_ref().is_some_and(|d| d.was.is_empty());
    if adding {
        form(app, ui, t, &people, &mut act);
    } else {
        let label = tl!("Add a Collaborator…");
        let r = widgets::accent_button(ui, t, Some("plus"), (label, label), true, t.toolbar_height - 2.0 * t.unit);
        take_focus(app, &r, &Focus::Add);
        if r.clicked() {
            act = Some(Act::Add);
        }
    }
    ui.add_space(t.unit * 2.0);
    if people.is_empty() {
        let none = tl!("Nobody yet. The people you invite to, or meet in, shared projects are added by themselves.");
        ui.add(egui::Label::new(RichText::new(none).color(t.text_muted)).wrap());
    } else {
        let list = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::List).accessibility_label(tl!("Collaborators"));
        ui.scope_builder(list, |ui| {
            for (i, p) in people.iter().enumerate() {
                if app.collaborators.draft.as_ref().is_some_and(|d| !d.was.is_empty() && d.was == p.handles) {
                    form(app, ui, t, &people, &mut act);
                } else {
                    row(app, ui, t, i, p, &mut act);
                }
            }
        });
        let note = tl!("The people you invite to, or meet in, shared projects are added by themselves. The list stays on this computer.");
        ui.add(egui::Label::new(RichText::new(note).font(t.small()).color(t.text_muted)).wrap());
    }
    crate::invitations::setting(app, ui, t);
    if let Some(act) = act {
        perform(app, &people, act);
    }
}

fn people(app: &mut App) -> Vec<Person> {
    let listed = app.session.collaborators_info(None);
    let one = |p: &Value| Person { name: p["name"].as_str().map(str::to_owned), handles: handles_of(&p["handles"]) };
    listed["people"].as_array().into_iter().flatten().map(one).filter(|p| !p.handles.is_empty()).collect()
}

fn take_focus(app: &mut App, r: &egui::Response, what: &Focus) {
    if app.collaborators.focus.as_ref() == Some(what) {
        app.collaborators.focus = None;
        r.request_focus();
        r.scroll_to_me(None);
    }
}

fn card(t: &Tokens) -> egui::Frame {
    egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner()).inner_margin(egui::Margin::same((t.unit * 3.0) as i8))
}

/// Someone: their name, their user names, Edit and Remove.
fn row(app: &mut App, ui: &mut egui::Ui, t: &Tokens, i: usize, p: &Person, act: &mut Option<Act>) {
    let Some(first) = p.handles.first() else { return };
    let words = p.handles.iter().map(handle_words).collect::<Vec<_>>().join(" · ");
    let item = egui::UiBuilder::new()
        .id_salt(("collaborator", first))
        .accessibility_role(egui::accesskit::Role::ListItem)
        .accessibility_label(format!("{}, {words}", p.shown()));
    ui.scope_builder(item, |ui| {
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = t.unit * 2.0;
                let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), egui::Sense::hover());
                // Asked for only once their row is seen.
                if ui.is_rect_visible(rect) {
                    match crate::pictures::of(app, &p.handles) {
                        Some(picture) => crate::pictures::paint(ui, rect.center(), 14.0, &picture),
                        None => crate::accounts::paint_initial(ui, t, rect.center(), 14.0, p.shown()),
                    }
                }
                let buttons = 2.0 * t.toolbar_height;
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - buttons).max(80.0));
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.add(egui::Label::new(RichText::new(p.shown()).font(t.strong())).truncate());
                    ui.add(egui::Label::new(RichText::new(&words).font(t.small()).color(t.text_muted)).wrap());
                });
                let edit = widgets::icon_button(ui, t, "pencil", &tf!("Edit {name}", name = p.shown()), true);
                take_focus(app, &edit, &Focus::Edit(first.clone()));
                if edit.clicked() {
                    *act = Some(Act::Edit(i));
                }
                if widgets::icon_button(ui, t, "trash", &tf!("Remove {name}", name = p.shown()), true).clicked() {
                    *act = Some(Act::Remove(first.clone()));
                }
            });
            if app.collaborators.removing.as_ref() == Some(first) {
                let said = tf!("Remove {name} from your collaborators? They keep their access to your projects.", name = p.shown());
                let label = ui.add(egui::Label::new(RichText::new(&said).color(t.text)).wrap());
                crate::status::announce(ui, &label, &said);
                ui.horizontal(|ui| {
                    let remove = widgets::framed_button(ui, t, None, tl!("Remove"), tl!("Remove from the List"), true);
                    take_focus(app, &remove, &Focus::ConfirmRemove);
                    if remove.clicked() {
                        *act = Some(Act::ConfirmRemove(i));
                    }
                    if widgets::text_button(ui, t, tl!("Cancel"), true).clicked() {
                        *act = Some(Act::KeepThem(first.clone()));
                    }
                });
            }
        });
    });
}

/// The forges to choose from: the well-known ones, the accounts', and those of the list.
fn forges(app: &mut App, people: &[Person]) -> Vec<(Option<String>, String)> {
    let mut hosts: Vec<String> = FORGES.iter().map(|&f| f.to_owned()).collect();
    let listed = app.session.execute("accounts.list", &json!({})).unwrap_or_default();
    let accounts = listed["connections"].as_array().into_iter().flatten().filter(|c| c["kind"] == "forge");
    let accounts = accounts.filter_map(|c| c["host"].as_str().map(str::to_ascii_lowercase));
    let known = people.iter().flat_map(|p| p.handles.iter().map(|(f, _)| f.clone()));
    for host in accounts.chain(known) {
        if !hosts.contains(&host) {
            hosts.push(host);
        }
    }
    let other = (None, tl!("Another server…").to_owned());
    hosts.into_iter().map(|h| (Some(h.clone()), h)).chain([other]).collect()
}

/// Adding someone, or editing them: their name, and their user name on each forge.
fn form(app: &mut App, ui: &mut egui::Ui, t: &Tokens, people: &[Person], act: &mut Option<Act>) {
    let forges = forges(app, people);
    let Some(mut draft) = app.collaborators.draft.take() else { return };
    let title = if draft.was.is_empty() { tl!("Add a collaborator") } else { tl!("Edit a collaborator") };
    let group = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::Group).accessibility_label(title);
    ui.scope_builder(group, |ui| {
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).font(t.strong()));
            let label = ui.label(RichText::new(tl!("Name")).font(t.small()).color(t.text_muted));
            let margin = vec2(2.0 * t.unit, 1.5 * t.unit);
            let edit = egui::TextEdit::singleline(&mut draft.name).desired_width(t.settings_field_width).margin(margin);
            let name = ui.add(edit).labelled_by(label.id);
            take_focus(app, &name, &Focus::Name);
            let mut enter = name.lost_focus();
            ui.label(RichText::new(tl!("User names")).font(t.small()).color(t.text_muted));
            let several = draft.handles.len() > 1;
            let mut gone = None;
            for (i, h) in draft.handles.iter_mut().enumerate() {
                ui.push_id(("collaborator-handle", i), |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = t.unit * 2.0;
                        let width = t.settings_field_width * 0.75;
                        let picked = widgets::select(ui, "forge", tl!("Forge"), width, &h.forge, None, &forges).1;
                        if let Some(forge) = picked {
                            h.forge = forge;
                        }
                        if h.forge.is_none() {
                            let edit = egui::TextEdit::singleline(&mut h.other).hint_text("git.example.org").desired_width(width).margin(margin);
                            let r = ui.add(edit).accessible_name(tl!("The forge's address"));
                            enter |= r.lost_focus();
                        }
                        let edit = egui::TextEdit::singleline(&mut h.login).hint_text(tl!("User name")).desired_width(width).margin(margin);
                        let r = ui.add(edit).accessible_name(tl!("User name"));
                        enter |= r.lost_focus();
                        let words = tf!("Remove the user name {login}", login = h.login.trim());
                        if several && widgets::icon_button(ui, t, "x", &words, true).clicked() {
                            gone = Some(i);
                        }
                    });
                });
            }
            if let Some(i) = gone {
                draft.handles.remove(i);
            }
            let more = tl!("Add Another User Name");
            if widgets::link_button(ui, t, Some("plus"), more, more).clicked() {
                draft.handles.push(Typed { forge: Some(next_forge(&draft)), ..Typed::default() });
            }
            if let Some(e) = &draft.error {
                let said = crate::i18n::msg(e);
                let label = ui.add(egui::Label::new(RichText::new(&said).color(t.error)).wrap());
                crate::status::announce(ui, &label, &said);
            }
            ui.add_space(t.unit);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = t.unit * 2.0;
                let ready = draft.handles.iter().any(|h| !h.is_empty());
                let height = t.toolbar_height - 3.0 * t.unit;
                let save = widgets::accent_button(ui, t, None, (tl!("Save"), tl!("Save the Collaborator")), ready, height).clicked();
                if save || (ready && enter && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    *act = Some(Act::Save);
                }
                if widgets::framed_button(ui, t, None, tl!("Cancel"), tl!("Cancel"), true).clicked() {
                    *act = Some(Act::Cancel);
                }
            });
        });
    });
    app.collaborators.draft = Some(draft);
}

/// The first well-known forge they have no user name on yet.
fn next_forge(draft: &Draft) -> String {
    FORGES.iter().find(|f| !draft.handles.iter().any(|h| h.forge() == **f)).unwrap_or(&FORGES[0]).to_string()
}

fn perform(app: &mut App, people: &[Person], act: Act) {
    match act {
        Act::Add => {
            let first = Typed { forge: Some(FORGES[0].to_owned()), ..Typed::default() };
            app.collaborators.draft = Some(Draft { handles: vec![first], ..Draft::default() });
            app.collaborators.removing = None;
            app.collaborators.focus = Some(Focus::Name);
        }
        Act::Edit(i) => {
            let Some(p) = people.get(i) else { return };
            let handles = p.handles.iter().map(|(f, l)| Typed { forge: Some(f.clone()), other: String::new(), login: l.clone() }).collect();
            app.collaborators.draft = Some(Draft { was: p.handles.clone(), name: p.name.clone().unwrap_or_default(), handles, error: None });
            app.collaborators.removing = None;
            app.collaborators.focus = Some(Focus::Name);
        }
        Act::Remove(who) => {
            app.collaborators.removing = Some(who);
            app.collaborators.focus = Some(Focus::ConfirmRemove);
        }
        Act::KeepThem(who) => {
            app.collaborators.removing = None;
            app.collaborators.focus = Some(Focus::Edit(who));
        }
        Act::ConfirmRemove(i) => {
            app.collaborators.removing = None;
            app.collaborators.focus = Some(Focus::Add);
            let Some(p) = people.get(i) else { return };
            forget(app, &p.handles);
            app.view.status = Some((tf!("{name} is no longer in your collaborators.", name = p.shown()), false));
        }
        Act::Cancel => {
            let was = app.collaborators.draft.take().and_then(|d| d.was.into_iter().next());
            app.collaborators.focus = Some(was.map_or(Focus::Add, Focus::Edit));
        }
        Act::Save => {
            let Some(mut draft) = app.collaborators.draft.take() else { return };
            match save(app, &draft) {
                Ok(first) => app.collaborators.focus = Some(if draft.was.is_empty() { Focus::Add } else { Focus::Edit(first) }),
                Err(e) => {
                    draft.error = Some(e);
                    app.collaborators.draft = Some(draft);
                }
            }
        }
    }
}

fn forget(app: &mut App, handles: &[Handle]) {
    for (forge, login) in handles {
        app.run("collaborators.remove", json!({"forge": forge, "user": login}));
    }
}

/// Saves the draft: every user name checked first, so that a mistake in one changes nothing.
/// Returns the first user name as the list has it.
fn save(app: &mut App, draft: &Draft) -> Result<Handle, String> {
    let typed: Vec<&Typed> = draft.handles.iter().filter(|h| !h.is_empty()).collect();
    for h in &typed {
        texcraft_engine::live::check_handle(h.forge(), &h.login)?;
    }
    let name = draft.name.trim();
    // Each is the same person's as the one before; the first, as one they had already.
    let mut same = draft.was.first().cloned();
    for h in &typed {
        let mut params = json!({"forge": h.forge(), "user": h.login});
        if !name.is_empty() {
            params["name"] = json!(name);
        }
        if let Some((forge, login)) = &same {
            params["same_as"] = json!({"forge": forge, "user": login});
        }
        app.session.execute("collaborators.save", &params)?;
        same = Some((h.forge().to_owned(), h.login.clone()));
    }
    // The user names taken out of the form.
    let host = |forge: &str| forge.trim().split_once("://").map_or(forge.trim(), |(_, rest)| rest).trim_end_matches('/').to_ascii_lowercase();
    let login = |l: &str| l.trim().trim_start_matches('@').to_lowercase();
    let left = |(f, l): &&Handle| !typed.iter().any(|h| host(h.forge()) == host(f) && login(&h.login) == login(l));
    let gone: Vec<Handle> = draft.was.iter().filter(left).cloned().collect();
    forget(app, &gone);
    let first = |h: &&Typed| (host(h.forge()), h.login.trim().trim_start_matches('@').to_owned());
    Ok(typed.first().map(first).unwrap_or_default())
}
