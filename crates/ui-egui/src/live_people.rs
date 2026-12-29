//! The Live panel's people (issue #116): one list of those who take part (the project's people
//! on its forge, `live.people`) and those here now (the session's), each saying where they are or
//! that they are not here, with Follow, and a menu to change their access or remove them; and
//! inviting, folded away behind + Invite, with the next step (sending the link) offered once done.

use egui::{Color32, Rect, RichText, Sense, vec2};
use serde_json::{Value, json};
use texcraft_engine::live::{Here, Peer};

use crate::theme::{Tokens, contrast};
use crate::{App, icons, widgets};

/// An invitation from the card that went through: who, and what they may do now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Invited {
    login: String,
    view: bool,
    /// They accept an invitation on the forge first (GitHub).
    accept: bool,
}

/// One row of the list.
struct Person {
    name: String,
    /// Their user name on the forge, when known.
    login: Option<String>,
    /// May they only view (`Some(true)`), edit, or is it unknown.
    view: Option<bool>,
    /// Here now: where they are (the copy they used last).
    peer: Option<Peer>,
    /// Their copies here, by peer id: one for each device.
    copies: Vec<u64>,
    /// This person: this copy, or (with a `peer`) theirs on another device.
    me: bool,
    colour: Color32,
    picture: Option<egui::TextureHandle>,
}

/// What a row asked for.
enum RowAction {
    Follow(u64, String),
    Unfollow,
    Access(String, bool),
    Remove(String),
    ConfirmRemove(String),
    CancelRemove,
}

/// The section: its heading, the people, then Invite Someone, or its card (or what it did).
pub(crate) fn section(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let live = app.session.live_project();
    let status = if live { app.session.execute("live.status", &json!({})).unwrap_or_default() } else { Value::Null };
    if live {
        let project = status["project"].as_str().map(str::to_owned);
        if app.live.people_asked != project {
            app.live.people_asked = project;
            app.run("live.people", json!({}));
        }
    }
    let v = if live { app.session.execute("live.people", &json!({"refresh": false})).unwrap_or_default() } else { Value::Null };
    let forge = crate::live::forge_of(&status).map(|(name, _)| name);
    let manage = live && status["watching"] != json!(true);
    take_outcome(app, &v);
    let mut people = gather(app, &status, &v);
    add_pictures(app, &v, &mut people);
    ui.add_space(t.unit * 4.0);
    heading_row(ui, t, people.iter().filter(|p| !(p.me && p.peer.is_some())).count());
    if app.live.row_change {
        row_outcome(ui, t, &v["invited"]);
    }
    let online = app.session.live_role().is_some();
    let mut actions = Vec::new();
    let list = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::List).accessibility_label(tl!("People"));
    ui.scope_builder(list, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for p in &people {
            let detail = detail(app, p, online);
            row(app, ui, t, p, &detail, manage, &mut actions);
            if let Some(login) = &p.login
                && app.live.removing.as_deref() == Some(login.as_str())
            {
                confirm_remove(app, ui, t, p, &mut actions);
            }
        }
    });
    if live && v["people"].as_array().is_none_or(Vec::is_empty) {
        crate::live::note(ui, t, tl!("Asking the forge who takes part…"), t.text_muted);
    }
    for action in actions {
        act(app, action, &people);
    }
    // Inviting, under everyone who takes part already (#255).
    ui.add_space(t.unit * 2.0);
    if manage && app.live.inviting {
        invite_card(app, ui, t, &v, forge.as_deref());
    } else if let Some(done) = app.live.invited.clone() {
        invited_card(app, ui, t, &done, &people, forge.as_deref());
    } else if manage {
        invite_button(app, ui, t);
    }
}

/// The pictures of those whose user name on the project's forge is known.
fn add_pictures(app: &mut App, v: &Value, people: &mut [Person]) {
    let Some(host) = v["forge"].as_str() else { return };
    for p in people {
        p.picture = p.login.as_ref().and_then(|l| crate::pictures::of(app, [&(host.to_owned(), l.clone())]));
    }
}

/// The pictures of the others here now, by their session number, for the top bar.
pub(crate) fn peer_pictures(app: &mut App) -> std::collections::HashMap<u64, egui::TextureHandle> {
    if !app.session.live_project() {
        return Default::default();
    }
    let status = app.session.execute("live.status", &json!({})).unwrap_or_default();
    let v = app.session.execute("live.people", &json!({"refresh": false})).unwrap_or_default();
    let mut people = gather(app, &status, &v);
    people.retain(|p| p.peer.is_some());
    add_pictures(app, &v, &mut people);
    people.into_iter().filter_map(|p| Some((p.peer?.id, p.picture?))).collect()
}

/// "People", and how many.
fn heading_row(ui: &mut egui::Ui, t: &Tokens, count: usize) {
    ui.horizontal(|ui| {
        ui.add_space(t.unit);
        ui.spacing_mut().item_spacing.x = 1.5 * t.unit;
        crate::live::heading(ui, t, tl!("People"), t.font_size);
        ui.label(RichText::new(crate::i18n::number(count as f64, 0)).font(t.small()).color(t.text_muted));
    });
}

/// Invite Someone…: opens the invite card in its place.
fn invite_button(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let text = tl!("Invite Someone…");
    let r = widgets::accent_button(ui, t, Some("plus"), (text, text), true, t.toolbar_height - 2.0 * t.unit)
        .on_hover_text(tl!("Invite someone by their user name on the forge"));
    if std::mem::take(&mut app.live.focus_invite_button) {
        r.request_focus();
        r.scroll_to_me(None);
    }
    if r.clicked() {
        app.live.inviting = true;
        app.live.invite_failed = false;
        app.live.row_change = false;
        app.live.focus_invite = true;
    }
}

/// How the card's invitation went, once the forge answered: done, the card gives way to the
/// next step; refused, it stays with why.
fn take_outcome(app: &mut App, v: &Value) {
    let Some((login, view)) = app.live.invite_sent.clone() else { return };
    let outcome = &v["invited"];
    if outcome["done"].is_string() {
        app.live.invited = Some(Invited { login: login.clone(), view, accept: outcome["accept"] == json!(true) });
        app.live.inviting = false;
        app.live.invite_sent = None;
        app.live.invite.clear();
        app.live.suggestion = None;
        if let (Some(((there, theirs), _)), Some(here)) = (app.live.invite_for.take(), v["forge"].as_str()) {
            app.run("collaborators.save", json!({"forge": here, "user": login, "same_as": {"forge": there, "user": theirs}}));
        }
        if !app.live.invited_now.contains(&login) {
            app.live.invited_now.push(login);
        }
        app.live.focus_invited = true;
    } else if outcome["error"].is_string() {
        app.live.invite_sent = None;
        app.live.invite_failed = true;
        app.live.focus_invite = true;
    }
}

/// What this person's copies on other devices go by.
pub(crate) fn my_other_copies(count: usize) -> String {
    match count {
        1 => tl!("You, on another device").to_owned(),
        n => tl!("You, on {n} other devices").replace("{n}", &n.to_string()),
    }
}

/// Everyone in one list: this person first (then their other devices), then those here now (each
/// with the forge user name their copy says, or matched to it through the project's members or
/// their name), then the others who take part.
fn gather(app: &App, status: &Value, v: &Value) -> Vec<Person> {
    let colours = crate::live::colours(app);
    let me_login = v["me"].as_str().or_else(|| status["login"].as_str()).filter(|l| !l.is_empty()).map(str::to_owned);
    let forge: Vec<(String, Option<String>, Option<bool>)> = v["people"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let access = p["access"].as_str().map(|a| a == "view");
            let login = p["login"].as_str().filter(|l| !l.trim().is_empty())?;
            Some((login.to_owned(), p["name"].as_str().filter(|n| !n.trim().is_empty()).map(str::to_owned), access))
        })
        .collect();
    let members: Vec<(String, String)> = status["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| Some((m["name"].as_str()?.to_owned(), m["user"].as_str()?.to_owned())))
        .collect();
    let access_of = |login: &str| forge.iter().find(|(l, ..)| l.eq_ignore_ascii_case(login)).and_then(|(.., a)| *a);
    let mut out = Vec::new();
    let me = app.session.live_me();
    let my_name = me
        .map(|(_, n)| n.to_owned())
        .filter(|n| !n.trim().is_empty())
        .or_else(|| app.session.author().map(|a| a.name.clone()).filter(|n| !n.trim().is_empty()))
        .or_else(|| app.prefs.identity.as_ref().map(|i| i.name.clone()).filter(|n| !n.trim().is_empty()))
        .or_else(|| me_login.clone())
        .unwrap_or_else(|| tl!("You").to_owned());
    let my_view = match me_login.as_deref().and_then(access_of) {
        Some(view) => Some(view),
        None if status["watching"] == json!(true) => Some(true),
        None => None,
    };
    let my_colour = me.and_then(|(id, _)| colours.get(&id).copied()).unwrap_or(app.tokens.accent);
    out.push(Person {
        name: my_name,
        login: me_login.clone(),
        view: my_view,
        peer: None,
        copies: Vec::new(),
        me: true,
        colour: my_colour,
        picture: None,
    });
    let mut taken: Vec<String> = me_login.iter().map(|l| l.to_lowercase()).collect();
    for here in app.session.live_here() {
        if here.me {
            let mine = Person {
                name: tl!("You").to_owned(),
                login: me_login.clone(),
                view: my_view,
                peer: Some(here.peer),
                copies: here.copies,
                me: true,
                colour: my_colour,
                picture: None,
            };
            out.insert(1, mine);
            continue;
        }
        let Here { peer, copies, .. } = here;
        let by_member = members.iter().find(|(name, _)| *name == peer.name).map(|(_, user)| user.clone());
        let by_name = || {
            forge
                .iter()
                .find(|(login, name, _)| {
                    login.eq_ignore_ascii_case(&peer.name) || name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case(&peer.name))
                })
                .map(|(login, ..)| login.clone())
        };
        let login = peer.user.clone().or(by_member).or_else(by_name).filter(|l| !taken.contains(&l.to_lowercase()));
        if let Some(l) = &login {
            taken.push(l.to_lowercase());
        }
        let view = login.as_deref().and_then(access_of);
        let colour = colours.get(&peer.id).copied().unwrap_or(Color32::GRAY);
        out.push(Person { name: peer.name.clone(), login, view, peer: Some(peer), copies, me: false, colour, picture: None });
    }
    let away: Vec<&(String, Option<String>, Option<bool>)> = forge.iter().filter(|(l, ..)| !taken.contains(&l.to_lowercase())).collect();
    let keys: Vec<String> = away.iter().map(|(l, ..)| l.clone()).collect();
    let away_colours = craft_ui::presence::colours_for(&keys);
    for ((login, name, view), colour) in away.into_iter().zip(away_colours) {
        out.push(Person {
            name: name.clone().unwrap_or_else(|| login.clone()),
            login: Some(login.clone()),
            view: *view,
            peer: None,
            copies: Vec::new(),
            me: false,
            colour,
            picture: None,
        });
    }
    out
}

/// A row's second line: where they are when here, else what they may do and that they are not
/// here (or that they were just invited).
fn detail(app: &App, p: &Person, online: bool) -> String {
    if p.me && p.peer.is_none() {
        return match app.session.current().filter(|_| online) {
            Some(file) => tl!("You, {file}").replace("{file}", file.as_str()),
            // A person with no name yet is "You" already.
            None if p.name == tl!("You") => String::new(),
            None => tl!("You").to_owned(),
        };
    }
    if let Some(peer) = &p.peer {
        let place = crate::live::place(app, peer);
        // The devices first: the panel is narrow, and the end is cut.
        let said = match (p.me, p.copies.len()) {
            (true, 1) => tl!("another device, {place}"),
            (true, _) => tl!("{n} other devices, {place}"),
            (false, 0 | 1) => return place,
            (false, _) => tl!("{n} devices, {place}"),
        };
        return said.replace("{n}", &p.copies.len().to_string()).replace("{place}", &place);
    }
    let just_invited = p.login.as_ref().is_some_and(|l| app.live.invited_now.iter().any(|i| i.eq_ignore_ascii_case(l)));
    match (just_invited, p.view, online) {
        (true, _, true) => tl!("Invited just now, not here yet").to_owned(),
        (true, _, false) => tl!("Invited just now").to_owned(),
        (false, Some(true), true) => tl!("Can view, not here").to_owned(),
        (false, Some(false), true) => tl!("Can edit, not here").to_owned(),
        (false, Some(true), false) => tl!("Can view").to_owned(),
        (false, Some(false), false) => tl!("Can edit").to_owned(),
        (false, None, true) => tl!("Not here").to_owned(),
        (false, None, false) => String::new(),
    }
}

/// One person: their initial in their colour (solid when here, a dashed ring when not), their
/// name and where they are, then Follow (those here) and ⋯ (shown on hover or with the
/// keyboard: Can edit, Can view, Remove).
fn row(app: &App, ui: &mut egui::Ui, t: &Tokens, p: &Person, detail: &str, manage: bool, actions: &mut Vec<RowAction>) {
    let height = 11.0 * t.unit;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    // The same row whichever of their devices they are on.
    let key = p.copies.iter().min().map_or_else(|| p.login.clone().unwrap_or_else(|| p.name.clone()), u64::to_string);
    let id = ui.scope_id().with(("live-person", key, p.me));
    let item = ui.interact(rect, id, Sense::hover());
    let label = if detail.is_empty() { p.name.clone() } else { format!("{}, {detail}", p.name) };
    item.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ListItem, true, &label));
    let cy = rect.center().y;
    let mut right = rect.right() - t.unit;
    // ⋯, for someone on the forge other than oneself.
    let more = match (&p.login, manage && !p.me) {
        (Some(login), true) => {
            let at = Rect::from_center_size(egui::pos2(right - 3.0 * t.unit, cy), vec2(6.0 * t.unit, 6.0 * t.unit));
            right = at.left() - t.unit;
            let r = ui.interact(at, id.with("more"), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("More for {name}").replace("{name}", &p.name)));
            Some((r, at, login.clone()))
        }
        _ => None,
    };
    // Follow, for those here.
    let whom = if p.me { my_other_copies(p.copies.len()) } else { p.name.clone() };
    let follow = p.peer.as_ref().map(|peer| {
        let following = app.live.following.is_some_and(|f| p.copies.contains(&f));
        let text = if following { tl!("Following") } else { tl!("Follow") };
        let galley = ui.painter().layout_no_wrap(text.to_owned(), t.small(), t.text);
        let width = galley.size().x + t.icon_size - 2.0 + 4.0 * t.unit;
        let at = Rect::from_min_max(egui::pos2(right - width, cy - 3.0 * t.unit), egui::pos2(right, cy + 3.0 * t.unit));
        right = at.left() - 2.0 * t.unit;
        let r = ui.interact(at, id.with("follow"), Sense::click());
        let name = if following { tl!("Following {name}") } else { tl!("Follow {name}") }.replace("{name}", &whom);
        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, following, &name));
        (r, at, galley, following, peer.id)
    });
    let menu_open = more.as_ref().is_some_and(|(r, ..)| egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(r)));
    let active = ui.rect_contains_pointer(rect)
        || more.as_ref().is_some_and(|(r, ..)| r.has_focus())
        || follow.as_ref().is_some_and(|(r, ..)| r.has_focus())
        || menu_open;
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if active {
            painter.rect_filled(rect, t.corner(), t.hover);
        }
        let center = egui::pos2(rect.left() + t.unit + 14.0, cy);
        avatar(ui, t, center, 14.0, p);
        let x = center.x + 14.0 + 2.5 * t.unit;
        let width = (right - x).max(24.0);
        let line = |text: &str, font: egui::FontId, color: Color32| {
            let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            ui.painter().layout_job(job)
        };
        let name = line(&p.name, t.body(), t.text);
        let below = (!detail.is_empty()).then(|| line(detail, t.small(), t.text_muted));
        let total = name.size().y + below.as_ref().map_or(0.0, |b| b.size().y + 1.0);
        let top = cy - total / 2.0;
        let name_h = name.size().y;
        ui.painter().galley(egui::pos2(x, top), name, t.text);
        if let Some(below) = below {
            ui.painter().galley(egui::pos2(x, top + name_h + 1.0), below, t.text_muted);
        }
    }
    if let Some((r, at, galley, following, peer)) = follow {
        let (fill, stroke, ink) = if following {
            (t.tint(t.accent), egui::Stroke::new(1.0, t.accent), t.accent)
        } else {
            (widgets::state_fill(t, &r, t.surface), egui::Stroke::new(1.0, t.control_border), t.text)
        };
        ui.painter().rect(at, t.corner(), fill, stroke, egui::StrokeKind::Inside);
        let icon = Rect::from_min_size(egui::pos2(at.left() + 2.0 * t.unit, at.top()), vec2(t.icon_size - 2.0, at.height()));
        icons::paint(ui, icon, "eye", t.icon_size - 3.0, if following { t.accent } else { t.text_muted });
        ui.painter().galley(egui::pos2(icon.right() + t.unit, at.center().y - galley.size().y / 2.0), galley, ink);
        widgets::focus_ring(ui, t, &r, at, t.corner());
        let tip = if following { tl!("Stop following") } else { tl!("Show their file and line as they move: typing stops it") };
        if r.on_hover_text(tip).clicked() {
            actions.push(if following { RowAction::Unfollow } else { RowAction::Follow(peer, whom.clone()) });
        }
    }
    if let Some((r, at, login)) = more {
        if active {
            let fill = widgets::state_fill(t, &r, Color32::TRANSPARENT);
            if menu_open || r.hovered() {
                ui.painter().rect_filled(at, t.corner(), if menu_open { t.pressed } else { fill });
            }
            icons::paint(ui, at, "ellipsis", t.icon_size - 2.0, if r.hovered() || menu_open { t.text } else { t.text_muted });
        }
        widgets::focus_ring(ui, t, &r, at, t.corner());
        widgets::keyboard_menu(ui, &r);
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(48.0 * t.unit);
            ui.add_space(t.unit);
            ui.horizontal(|ui| {
                ui.add_space(2.0 * t.unit);
                ui.label(RichText::new(tl!("Access")).font(t.small()).color(t.text_muted));
            });
            for (label, view) in [(tl!("Can edit"), false), (tl!("Can view"), true)] {
                if widgets::menu_choice(ui, t, label, p.view == Some(view)) && p.view != Some(view) {
                    actions.push(RowAction::Access(login.clone(), view));
                }
            }
            ui.separator();
            if widgets::menu_row(ui, t, Some("trash"), tl!("Remove…"), None, true) {
                actions.push(RowAction::Remove(login.clone()));
            }
        });
        let _ = r.on_hover_text(tl!("Change their access, or remove them"));
    }
    let tip = match (&p.login, p.view) {
        (Some(login), Some(true)) => format!("{} (@{login}) · {}", p.name, tl!("Can view")),
        (Some(login), Some(false)) => format!("{} (@{login}) · {}", p.name, tl!("Can edit")),
        (Some(login), None) => format!("{} (@{login})", p.name),
        (None, _) => p.name.clone(),
    };
    let tip = if p.copies.is_empty() { tip } else { format!("{tip}\n{detail}") };
    let _ = item.on_hover_text(tip);
}

/// A person's picture in a ring of their colour (dashed when not here); without one, their
/// initial on a disc of their colour when here; when not, in a dashed ring of it.
fn avatar(ui: &egui::Ui, t: &Tokens, center: egui::Pos2, radius: f32, p: &Person) {
    // One's own other device has one's own initial, not that of "You".
    let name = p.peer.as_ref().filter(|_| p.me).map_or(&p.name, |peer| &peer.name);
    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".to_owned());
    let here = p.me || p.peer.is_some();
    let font = egui::FontId::new(t.small_size, crate::fonts::semibold());
    let painter = ui.painter();
    if let Some(picture) = &p.picture {
        crate::pictures::paint(ui, center, radius - 2.5, picture);
        if here {
            painter.circle_stroke(center, radius - 0.75, egui::Stroke::new(1.5, p.colour));
        } else {
            dashed_ring(painter, center, radius, p.colour);
        }
        return;
    }
    if here {
        painter.circle_filled(center, radius, p.colour);
        // White or the text colour, whichever reads on the colour.
        let (light, dark) = (Tokens::light().surface, Tokens::light().text);
        let ink = if contrast(light, p.colour) >= contrast(dark, p.colour) { light } else { dark };
        painter.text(center, egui::Align2::CENTER_CENTER, initial, font, ink);
    } else {
        painter.circle_filled(center, radius, t.surface);
        dashed_ring(painter, center, radius, p.colour);
        painter.text(center, egui::Align2::CENTER_CENTER, initial, font, t.text);
    }
}

fn dashed_ring(painter: &egui::Painter, center: egui::Pos2, radius: f32, colour: Color32) {
    let points: Vec<egui::Pos2> = (0..=48)
        .map(|i| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            center + (radius - 0.75) * vec2(a.cos(), a.sin())
        })
        .collect();
    painter.extend(egui::Shape::dashed_line(&points, egui::Stroke::new(1.5, colour), 3.0, 2.5));
}

/// Remove's confirmation, under its row: the keyboard comes to it.
fn confirm_remove(app: &mut App, ui: &mut egui::Ui, t: &Tokens, p: &Person, actions: &mut Vec<RowAction>) {
    let Some(login) = &p.login else { return };
    egui::Frame::new().inner_margin(egui::Margin { left: (10.0 * t.unit) as i8, right: 0, top: 0, bottom: (2.0 * t.unit) as i8 }).show(ui, |ui| {
        let said = tl!("Remove {name}? They lose their access on the forge.").replace("{name}", &p.name);
        let label = crate::live::note(ui, t, &said, t.text);
        crate::status::announce(ui, &label, &said);
        ui.horizontal(|ui| {
            let remove = widgets::framed_button(ui, t, None, tl!("Remove"), tl!("Remove from the Project"), true);
            if std::mem::take(&mut app.live.focus_remove) {
                remove.request_focus();
            }
            if remove.clicked() {
                actions.push(RowAction::ConfirmRemove(login.clone()));
            }
            if widgets::text_button(ui, t, tl!("Cancel"), true).clicked() {
                actions.push(RowAction::CancelRemove);
            }
        });
    });
}

fn act(app: &mut App, action: RowAction, people: &[Person]) {
    let name_of = |login: &str| people.iter().find(|p| p.login.as_deref() == Some(login)).map_or_else(|| login.to_owned(), |p| p.name.clone());
    match action {
        RowAction::Follow(id, name) => crate::live::follow_peer(app, id, &name),
        RowAction::Unfollow => app.live.following = None,
        RowAction::Access(login, view) => {
            let access = if view { "view" } else { "edit" };
            if app.run("live.invite", json!({"user": login, "access": access})).is_some() {
                app.live.row_change = true;
                app.live.invited = None;
                let said = if view { tl!("{name} will only be able to view…") } else { tl!("{name} will be able to edit…") };
                app.view.status = Some((said.replace("{name}", &name_of(&login)), false));
            }
        }
        RowAction::Remove(login) => {
            app.live.removing = Some(login);
            app.live.focus_remove = true;
        }
        RowAction::ConfirmRemove(login) => {
            if app.run("live.remove", json!({"user": login})).is_some() {
                app.live.row_change = true;
                app.live.invited = None;
            }
            app.live.removing = None;
        }
        RowAction::CancelRemove => app.live.removing = None,
    }
}

/// How a change made from a row went (access changed, someone removed), under the heading, and
/// said as it changes.
fn row_outcome(ui: &mut egui::Ui, t: &Tokens, outcome: &Value) {
    let (text, color) = match (outcome["done"].as_str(), outcome["error"].as_str()) {
        (Some(done), _) => (crate::i18n::msg(done), t.text_muted),
        (None, Some(e)) if outcome["noUser"].is_string() => (crate::i18n::msg(e), t.error),
        (None, Some(e)) => (tl!("Problem: {why}").replace("{why}", &crate::i18n::msg(e)), t.error),
        _ => return,
    };
    egui::Frame::new().inner_margin(egui::Margin { left: t.unit as i8, right: 0, top: 0, bottom: 0 }).show(ui, |ui| {
        let said = crate::live::note(ui, t, &text, color);
        crate::status::announce(ui, &said, &text);
    });
}

/// The invite card: their user name on the forge (the people met in other projects offered
/// under it, the arrows and Enter choosing one), Can edit or Can view, and Add; what to tell
/// them; and why the last invitation failed, if it did (#110).
fn invite_card(app: &mut App, ui: &mut egui::Ui, t: &Tokens, v: &Value, forge: Option<&str>) {
    let label_text = match forge {
        Some(forge) => tl!("Their user name on {forge}").replace("{forge}", forge),
        None => tl!("Their user name on the forge").to_owned(),
    };
    let found = suggestions(app, v);
    let mut manage = false;
    let pending = app.live.invite_sent.is_some();
    let (mut add, mut appeared) = (false, false);
    let card = crate::live::card_frame(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = t.unit;
        let label = ui.label(RichText::new(&label_text).font(t.small()).color(t.text_muted));
        let field_id = ui.scope_id().with("live-invite-field");
        // The arrows and Enter, before the field takes them: the suggestions'.
        let (mut chosen, mut escape) = (None, false);
        if ui.memory(|m| m.has_focus(field_id)) {
            let keys = egui::EventFilter { vertical_arrows: true, escape: true, ..Default::default() };
            ui.memory_mut(|m| m.set_focus_lock_filter(field_id, keys));
            let last = found.len().checked_sub(1);
            ui.input_mut(|i| {
                if let Some(last) = last {
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                        app.live.suggestion = Some(app.live.suggestion.map_or(0, |s| (s + 1).min(last)));
                    }
                    if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                        app.live.suggestion = app.live.suggestion.and_then(|s| s.checked_sub(1));
                    }
                    if let Some(s) = app.live.suggestion.filter(|s| *s <= last)
                        && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    {
                        chosen = Some(s);
                    }
                }
                escape = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
            });
        }
        let edit = egui::TextEdit::singleline(&mut app.live.invite)
            .id(field_id)
            .hint_text(tl!("User name"))
            .desired_width(f32::INFINITY)
            .margin(vec2(2.0 * t.unit, 1.5 * t.unit));
        let field = ui.add(edit).labelled_by(label.id);
        if std::mem::take(&mut app.live.focus_invite) {
            field.request_focus();
            appeared = true;
        }
        if field.changed() {
            app.live.suggestion = None;
            app.live.invite_failed = false;
        }
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if !found.is_empty()
            && let Some(i) = suggestion_list(app, ui, t, v["forge"].as_str(), &found, &field)
        {
            chosen = Some(i);
        }
        if let Some((_, name)) = &app.live.invite_for {
            let said = match forge {
                Some(forge) => tf!("Type {name}'s user name on {forge}: TeXCraft does not know it yet.", name = name, forge = forge),
                None => tf!("Type {name}'s user name on the forge: TeXCraft does not know it yet.", name = name),
            };
            let label = crate::live::note(ui, t, &said, t.text);
            crate::status::announce(ui, &label, &said);
            if widgets::link_button(ui, t, None, tl!("Someone Else"), tl!("Invite someone else")).clicked() {
                app.live.invite_for = None;
                app.live.focus_invite = true;
            }
        } else {
            manage = widgets::link_button(ui, t, None, tl!("Your Collaborators…"), tl!("Your Collaborators…")).clicked();
        }
        if let Some(s) = chosen.and_then(|i| found.get(i)) {
            app.live.invite.clear();
            app.live.invite_for = None;
            match &s.login {
                Some(login) => app.live.invite.clone_from(login),
                None => app.live.invite_for = s.there.clone().map(|there| (there, s.shown())),
            }
            app.live.suggestion = None;
            app.live.focus_invite = true;
        }
        ui.add_space(t.unit);
        let mut close = false;
        let ready = !app.live.invite.trim().trim_start_matches('@').is_empty() && !pending;
        ui.horizontal(|ui| {
            let group = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::RadioGroup).accessibility_label(tl!("Access"));
            let options = [(tl!("Can edit"), None), (tl!("Can view"), None)];
            let icons = widgets::SegmentIcons::Beside(&["pencil", "eye"]);
            let picked = ui
                .scope_builder(group, |ui| widgets::segmented_with(ui, t, "live-invite-access", &options, usize::from(app.live.invite_view), icons))
                .inner;
            if let Some(i) = picked {
                app.live.invite_view = i == 1;
            }
        });
        ui.add_space(t.unit);
        // Both under what they are about, side by side (#270).
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0 * t.unit;
            let height = t.toolbar_height - 3.0 * t.unit;
            add = widgets::accent_button(ui, t, Some("plus"), (tl!("Add"), tl!("Add to the Project")), ready, height).clicked();
            close = widgets::framed_button(ui, t, Some("x"), tl!("Cancel"), tl!("Cancel"), true).on_hover_text(tl!("Close the invitation")).clicked();
        });
        add |= entered && ready && chosen.is_none();
        if escape || close {
            app.live.inviting = false;
            app.live.suggestion = None;
            app.live.invite_for = None;
            app.live.focus_invite_button = true;
        }
        if pending {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                widgets::spinner(ui, rect.center(), 5.0, t.accent);
                let who = app.live.invite_sent.as_ref().map(|(l, _)| l.clone()).unwrap_or_default();
                crate::live::note(ui, t, &tl!("Adding {name}…").replace("{name}", &who), t.text_muted);
            });
        } else if app.live.invite_failed {
            let outcome = &v["invited"];
            if let Some(e) = outcome["error"].as_str() {
                let text =
                    if outcome["noUser"].is_string() { crate::i18n::msg(e) } else { tl!("Problem: {why}").replace("{why}", &crate::i18n::msg(e)) };
                let said = crate::live::note(ui, t, &text, t.error);
                crate::status::announce(ui, &said, &text);
            }
        }
        ui.add_space(t.unit);
        let hint = match forge {
            Some(forge) => tl!("They need a {forge} account. Then send them the link.").replace("{forge}", forge),
            None => tl!("They need an account on the forge. Then send them the link.").to_owned(),
        };
        crate::live::note(ui, t, &hint, t.text_muted);
    });
    // The whole card in view, under the people.
    if appeared {
        card.response.scroll_to_me(None);
    }
    if manage {
        crate::ui_cmd::run_with(app, "app.settings", &json!({"tab": "collaborators"}));
    }
    if add {
        let user = app.live.invite.trim().trim_start_matches('@').to_owned();
        let view = app.live.invite_view;
        app.live.invite_failed = false;
        if app.run("live.invite", json!({"user": user, "access": if view { "view" } else { "edit" }})).is_some() {
            app.live.invite_sent = Some((user, view));
            app.live.row_change = false;
        }
    }
}

/// Someone offered under the invite field.
struct Suggestion {
    /// Their user name on this forge, when known.
    login: Option<String>,
    name: Option<String>,
    /// Else one of theirs on another forge.
    there: Option<(String, String)>,
}

impl Suggestion {
    fn shown(&self) -> String {
        let login = self.login.as_ref().or(self.there.as_ref().map(|(_, l)| l));
        self.name.as_ref().or(login).cloned().unwrap_or_default()
    }

    /// Their user name, with its forge when it is another.
    fn handle(&self) -> String {
        match (&self.login, &self.there) {
            (Some(login), _) => format!("@{login}"),
            (None, Some(there)) => crate::collaborators::handle_words(there),
            (None, None) => String::new(),
        }
    }

    /// What stands beside their name in the row: their user name, or the forge they are known on.
    fn beside(&self) -> String {
        match (&self.login, &self.there) {
            (None, Some((forge, _))) => forge.clone(),
            _ => self.handle(),
        }
    }
}

/// The people remembered on this forge whose name or user name has what is typed (a few of them
/// while nothing is), then those it finds that are known on other forges only: at most five.
fn suggestions(app: &App, v: &Value) -> Vec<Suggestion> {
    let typed = app.live.invite.trim().trim_start_matches('@').to_lowercase();
    let has = |text: &str| text.to_lowercase().contains(&typed);
    let name_of = |p: &Value| p["name"].as_str().map(str::to_owned);
    let mut out: Vec<Suggestion> = Vec::new();
    if app.live.invite_for.is_none() || !typed.is_empty() {
        let here = v["previous"].as_array().into_iter().flatten().filter_map(|p| {
            let (login, name) = (p["login"].as_str()?.to_owned(), name_of(p));
            let matches = typed.is_empty() || has(&login) || name.as_deref().is_some_and(has);
            (matches && !login.eq_ignore_ascii_case(&typed)).then_some(Suggestion { login: Some(login), name, there: None })
        });
        out.extend(here.take(5));
    }
    if !typed.is_empty() && app.live.invite_for.is_none() {
        let elsewhere = v["elsewhere"].as_array().into_iter().flatten().filter_map(|p| {
            let (name, handles) = (name_of(p), crate::collaborators::handles_of(&p["handles"]));
            let by_login = handles.iter().find(|(_, l)| has(l));
            let matches = by_login.is_some() || name.as_deref().is_some_and(has);
            let there = by_login.or(handles.first())?.clone();
            matches.then_some(Suggestion { login: None, name, there: Some(there) })
        });
        out.extend(elsewhere.take(5_usize.saturating_sub(out.len())));
    }
    out
}

/// The suggestions under the field, a list box: the one the arrows are on is highlighted, and is
/// the field's active option for screen readers. Returns the one clicked.
fn suggestion_list(app: &mut App, ui: &mut egui::Ui, t: &Tokens, forge: Option<&str>, found: &[Suggestion], field: &egui::Response) -> Option<usize> {
    let mut clicked = None;
    let keys: Vec<String> = found.iter().map(Suggestion::handle).collect();
    let colours = craft_ui::presence::colours_for(&keys);
    let list = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::ListBox).accessibility_label(tl!("Previous collaborators"));
    ui.scope_builder(list, |ui| {
        egui::Frame::new().stroke(t.hairline()).corner_radius(t.corner()).inner_margin(egui::Margin::same(t.unit as i8)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (i, (s, colour)) in found.iter().zip(colours).enumerate() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.5 * t.unit), Sense::hover());
                let r = ui.interact(rect, ui.scope_id().with(("live-suggestion", i)), Sense::CLICK);
                let (shown, handle_text) = (s.shown(), s.handle());
                let selected = app.live.suggestion == Some(i);
                widgets::item_info(&r, egui::Role::ListBoxOption, true, selected, &format!("{shown}, {handle_text}"));
                if selected {
                    ui.ctx().accesskit_node_builder(field.id, |node| node.set_active_descendant(r.id.accesskit_id()));
                }
                if ui.is_rect_visible(rect) {
                    let fill = if selected { t.tint(t.accent) } else { widgets::state_fill(t, &r, t.surface) };
                    if fill != t.surface {
                        ui.painter().rect_filled(rect, t.corner(), fill);
                    }
                    let center = egui::pos2(rect.left() + 1.5 * t.unit + 11.0, rect.center().y);
                    let here = s.login.as_ref().zip(forge).map(|(l, f)| (f.to_owned(), l.clone()));
                    let picture = here.or_else(|| s.there.clone()).and_then(|h| crate::pictures::of(app, [&h]));
                    if let Some(picture) = &picture {
                        crate::pictures::paint(ui, center, 11.0, picture);
                    } else {
                        ui.painter().circle_filled(center, 11.0, colour);
                        let (light, dark) = (Tokens::light().surface, Tokens::light().text);
                        let ink = if contrast(light, colour) >= contrast(dark, colour) { light } else { dark };
                        let initial: String = shown.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        ui.painter().text(
                            center,
                            egui::Align2::CENTER_CENTER,
                            initial,
                            egui::FontId::new(t.small_size - 1.0, crate::fonts::semibold()),
                            ink,
                        );
                    }
                    let handle = ui.painter().layout_no_wrap(s.beside(), t.small(), t.text_muted);
                    let x = center.x + 11.0 + 2.0 * t.unit;
                    let room = (rect.right() - 2.0 * t.unit - handle.size().x - 2.0 * t.unit - x).max(24.0);
                    let mut job = egui::text::LayoutJob::simple_singleline(shown.clone(), t.body(), t.text);
                    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                    let galley = ui.painter().layout_job(job);
                    ui.painter().galley(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley, t.text);
                    if x + room + 2.0 * t.unit + handle.size().x <= rect.right() {
                        let at = egui::pos2(rect.right() - 2.0 * t.unit - handle.size().x, rect.center().y - handle.size().y / 2.0);
                        ui.painter().galley(at, handle, t.text_muted);
                    }
                }
                if r.on_hover_text(tl!("Invite {name}").replace("{name}", &shown)).clicked() {
                    clicked = Some(i);
                }
            }
        });
    });
    clicked
}

/// What the card's invitation did, and the next step: the link, to copy or send by email;
/// Invite Someone Else. A status, said when it appears; the keyboard goes to Copy Link.
fn invited_card(app: &mut App, ui: &mut egui::Ui, t: &Tokens, done: &Invited, people: &[Person], forge: Option<&str>) {
    let name = people
        .iter()
        .find(|p| p.login.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&done.login)))
        .map_or_else(|| done.login.clone(), |p| p.name.clone());
    let said = match (done.accept, done.view) {
        (true, _) => match forge {
            Some(forge) => tl!("{name} is invited. Once they accept on {forge}, send them the link to open it.").replace("{forge}", forge),
            None => tl!("{name} is invited. Once they accept on the forge, send them the link to open it.").to_owned(),
        },
        (false, true) => tl!("{name} can now view the project. Send them the link to open it.").to_owned(),
        (false, false) => tl!("{name} can now edit the project. Send them the link to open it.").to_owned(),
    }
    .replace("{name}", &name);
    let (mut action, mut appeared) = (None, false);
    let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::Status).accessibility_label(&said);
    let card = ui.scope_builder(region, |ui| {
        crate::live::card_frame(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0 * t.unit;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0 * t.unit;
                icons::decorative(ui, "check", t.icon_size, t.success);
                let close = 6.0 * t.unit;
                ui.allocate_ui(vec2(ui.available_width() - close - 2.0 * t.unit, 0.0), |ui| {
                    let label = ui.add(egui::Label::new(RichText::new(&said).color(t.text)).wrap());
                    crate::status::announce(ui, &label, &said);
                });
                if widgets::icon_button(ui, t, "x", tl!("Close"), true).clicked() {
                    action = Some(0);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.add_space(t.icon_size + 2.0 * t.unit - ui.spacing().item_spacing.x);
                ui.spacing_mut().item_spacing = vec2(1.5 * t.unit, 1.5 * t.unit);
                let copy = widgets::accent_button(ui, t, Some("link"), (tl!("Copy Link"), tl!("Copy Link")), true, t.toolbar_height - 3.0 * t.unit);
                if std::mem::take(&mut app.live.focus_invited) {
                    copy.request_focus();
                    appeared = true;
                }
                if copy.clicked() {
                    action = Some(1);
                }
                if widgets::framed_button(ui, t, Some("mail"), tl!("Email Link"), tl!("Email Link"), true).clicked() {
                    action = Some(2);
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(t.icon_size + t.unit);
                if widgets::link_button(ui, t, None, tl!("Invite Someone Else"), tl!("Invite Someone Else")).clicked() {
                    action = Some(3);
                }
            });
        });
    });
    if appeared {
        card.response.scroll_to_me(None);
    }
    match action {
        Some(0) => {
            app.live.invited = None;
            app.live.focus_invite_button = true;
        }
        Some(1) => crate::live::send_link(app, ui.ctx(), false),
        Some(2) => crate::live::send_link(app, ui.ctx(), true),
        Some(3) => {
            app.live.invited = None;
            app.live.inviting = true;
            app.live.focus_invite = true;
        }
        _ => {}
    }
}
