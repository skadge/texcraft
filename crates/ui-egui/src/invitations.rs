//! GitHub's invitations: who invited the account signed in to github.com to which project, on the
//! start page with Accept and Open and Decline; and, when a project's link is joined while its
//! invitation waits, the question whether to accept it first. An invitation is only ever accepted
//! when the person says so. GitHub is asked when the start page opens (Settings › Collaborators
//! turns that off) and when a link to a project there is joined.

use egui::RichText;
use serde_json::{Value, json};
use texcraft_engine::forge::{Address, GITHUB_COM, Service};

use crate::dialogs::{Confirm, Dialog};
use crate::i18n::trn;
use crate::theme::Tokens;
use crate::{App, widgets};

pub(crate) const ANSWER: &str = "forge.answer_invitation";

/// Opening the start page again sooner than this, in seconds, does not ask GitHub again.
const AGAIN: f64 = 300.0;
/// How many are shown on the start page; the others are on GitHub.
const SHOWN: usize = 3;

#[derive(Clone)]
struct Invitation {
    id: u64,
    repo: String,
    by: Option<String>,
    edit: bool,
}

/// A link being joined: the link, and whether it was given to the window rather than joined on
/// the start page (`live::open_given_link`).
#[derive(Clone)]
struct Link {
    link: String,
    given: bool,
}

#[derive(Default)]
pub(crate) struct State {
    list: Vec<Invitation>,
    /// Whether the last frame was one GitHub may be asked on, and when it was last asked.
    was: bool,
    asked_at: Option<f64>,
    /// The link that waits for GitHub's answer.
    joining: Option<Link>,
    /// The link to open once its invitation (by id) is accepted.
    after: Option<(u64, Link)>,
    /// The invitation being answered: nothing else is, meanwhile.
    answering: Option<Invitation>,
}

/// The repository of a github.com address.
fn repo_of(url: &str) -> Option<String> {
    let a = Address::parse(url).ok()?;
    (a.service == Service::GitHub && a.instance == GITHUB_COM).then_some(a.path)
}

/// Asks GitHub for the invitations, unless it is being asked already; whether it is.
fn ask(app: &mut App) -> bool {
    app.session.invitations_busy() || app.session.execute("forge.invitations", &json!({"background": true})).is_ok()
}

/// A link is to be joined: when it is a project's on GitHub and the account reaches GitHub, its
/// invitation is looked for first. Whether the link waits for that.
pub(crate) fn first(app: &mut App, link: &str, given: bool) -> bool {
    let github = texcraft_engine::live_link_repo(link).and_then(|r| repo_of(&r)).is_some();
    if !github || app.invitations.answering.is_some() || !app.session.forge_reaches(GITHUB_COM, Service::GitHub) || !ask(app) {
        return false;
    }
    app.invitations.joining = Some(Link { link: link.to_owned(), given });
    true
}

/// Joins `link`, its invitation looked for already.
fn go(app: &mut App, link: &Link) {
    if link.given {
        crate::live::open_given_link_now(app, &link.link);
    } else {
        crate::join::join_link_now(app, &link.link);
    }
}

/// Each frame: asks when the start page opens, and takes GitHub's answers.
pub(crate) fn tick(app: &mut App, ctx: &egui::Context) {
    let reaches = app.session.forge_reaches(GITHUB_COM, Service::GitHub);
    if !reaches && !app.invitations.list.is_empty() {
        // Signed out: they were that account's.
        app.invitations.list.clear();
    }
    if !reaches {
        app.invitations.asked_at = None;
    }
    let may = app.start && app.prefs.check_invitations && reaches;
    let now = ctx.input(|i| i.time);
    if may && !app.invitations.was && app.invitations.asked_at.is_none_or(|at| now - at > AGAIN) && ask(app) {
        app.invitations.asked_at = Some(now);
    }
    app.invitations.was = may;
    if let Some(done) = app.session.poll_invitations() {
        if done["operation"] == "invitations" {
            listed(app, &done);
        } else {
            answered(app, &done);
        }
    }
    if app.session.invitations_busy() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}

fn listed(app: &mut App, done: &Value) {
    if let Some(e) = done["error"].as_str() {
        // Nobody asked for the list itself: a link that waits for it goes on, and says what fails.
        log::debug!("GitHub's invitations could not be read: {e}");
    } else {
        let one = |i: &Value| {
            let repo = i["repo"].as_str()?.to_owned();
            Some(Invitation { id: i["id"].as_u64()?, repo, by: i["by"].as_str().map(str::to_owned), edit: i["access"] == "edit" })
        };
        app.invitations.list = done["invitations"].as_array().into_iter().flatten().filter_map(one).collect();
    }
    let Some(link) = app.invitations.joining.take() else { return };
    let repo = texcraft_engine::live_link_repo(&link.link).and_then(|r| repo_of(&r)).unwrap_or_default();
    match app.invitations.list.iter().find(|i| i.repo.eq_ignore_ascii_case(&repo)).cloned() {
        // Not over a dialog opened meanwhile: the link stays in its field.
        Some(_) if app.view.dialog.is_some() => {}
        Some(i) => {
            app.invitations.after = Some((i.id, link));
            app.view.status = None;
            app.view.dialog = Some(Dialog::Confirm(Confirm {
                title: tl!("Accept the invitation to {project}?").replace("{project}", &i.repo),
                message: format!("{} {}", words(&i), tl!("GitHub gives you access once you accept; the project then opens.")),
                action: tl!("Accept and Open"),
                command: ANSWER,
                params: json!({"id": i.id, "accept": true, "background": true}),
            }));
        }
        None => go(app, &link),
    }
}

/// Who invites to what, in a sentence.
fn words(i: &Invitation) -> String {
    let said = match (&i.by, i.edit) {
        (Some(_), true) => tl!("@{who} invites you to edit {project}."),
        (Some(_), false) => tl!("@{who} invites you to view {project}."),
        (None, true) => tl!("You are invited to edit {project}."),
        (None, false) => tl!("You are invited to view {project}."),
    };
    said.replace("{who}", i.by.as_deref().unwrap_or_default()).replace("{project}", &i.repo)
}

/// Whether `c` asks to accept an invitation: nothing is lost by it, unlike what other questions
/// ask about.
pub(crate) fn accepts(c: &Confirm) -> bool {
    c.command == ANSWER && c.params["accept"] == true
}

/// An answer was sent to GitHub (its question confirmed, or Accept and Open pressed).
pub(crate) fn sent(app: &mut App, id: u64) {
    app.invitations.answering = app.invitations.list.iter().find(|i| i.id == id).cloned();
}

fn answered(app: &mut App, done: &Value) {
    let after = app.invitations.after.take();
    let Some(i) = app.invitations.answering.take() else { return };
    if let Some(e) = done["error"].as_str() {
        let said = tl!("The invitation to {project} could not be answered:").replace("{project}", &i.repo);
        app.view.status = Some((format!("{said} {}", crate::i18n::msg(e)), true));
        // It may have been withdrawn, or answered elsewhere.
        ask(app);
        return;
    }
    app.invitations.list.retain(|other| other.id != i.id);
    if done["accept"] != true {
        app.view.status = Some((tl!("Declined the invitation to {project}.").replace("{project}", &i.repo), false));
        return;
    }
    app.view.status = Some((tl!("Accepted the invitation to {project}: opening it…").replace("{project}", &i.repo), false));
    let link = match after {
        Some((id, link)) if id == i.id => link,
        _ => Link { link: format!("texcraft://join#repo={}", texcraft_engine::forge::encode(&format!("{GITHUB_COM}/{}", i.repo))), given: false },
    };
    go(app, &link);
}

/// The invitations on the start page, above Join a project.
pub(crate) fn section(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    if app.invitations.list.is_empty() {
        return;
    }
    let list = app.invitations.list.clone();
    let free = app.invitations.answering.is_none() && !app.session.invitations_busy();
    let (mut accept, mut decline) = (None, None);
    let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::List).accessibility_label(tl!("Invitations"));
    ui.scope_builder(region, |ui| {
        ui.spacing_mut().item_spacing.y = t.unit * 2.0;
        for i in list.iter().take(SHOWN) {
            let frame = egui::Frame::new()
                .fill(t.surface)
                .stroke(egui::Stroke::new(1.0, t.separator))
                .corner_radius(t.corner_large())
                .inner_margin(egui::Margin::same((3.0 * t.unit) as i8));
            frame.show(ui, |ui| {
                ui.set_width(ui.available_width());
                let buttons = |ui: &mut egui::Ui| {
                    let label = tl!("Accept and Open");
                    let name = format!("{label}: {}", i.repo);
                    let height = t.toolbar_height - 2.0 * t.unit;
                    let accept = widgets::accent_button(ui, t, None, (label, &name), free, height).clicked();
                    let name = format!("{}: {}", tl!("Decline…"), i.repo);
                    (accept, ui.add_enabled(free, egui::Button::new(tl!("Decline…"))).accessible_name(name).clicked())
                };
                // The buttons beside the words where both fit on a line, else together under them.
                let width = |text: &str, font| ui.painter().layout_no_wrap(text.to_owned(), font, t.text).size().x;
                let needed =
                    width(&words(i), t.body()) + width(tl!("Accept and Open"), t.strong()) + width(tl!("Decline…"), t.body()) + 20.0 * t.unit;
                let words = egui::Label::new(RichText::new(words(i)).color(t.text)).wrap();
                let (yes, no) = if needed < ui.available_width() {
                    ui.horizontal(|ui| {
                        ui.add(words);
                        buttons(ui)
                    })
                    .inner
                } else {
                    ui.add(words);
                    ui.horizontal(buttons).inner
                };
                if yes {
                    accept = Some(i.id);
                }
                if no {
                    decline = Some(i.clone());
                }
            });
        }
        if let Some(more) = list.len().checked_sub(SHOWN).filter(|n| *n > 0) {
            ui.hyperlink_to(trn(more, "{n} more on GitHub", "{n} more on GitHub"), format!("{GITHUB_COM}/notifications"));
        }
    });
    let said = trn(list.len(), "{n} invitation to a project", "{n} invitations to projects");
    let heard = ui.allocate_response(egui::Vec2::ZERO, egui::Sense::hover());
    crate::status::announce(ui, &heard, &said);
    ui.add_space(t.unit * 3.0);
    if let Some(id) = accept {
        app.invitations.after = None;
        if app.run(ANSWER, json!({"id": id, "accept": true, "background": true})).is_some() {
            sent(app, id);
        }
    } else if let Some(i) = decline {
        app.view.dialog = Some(Dialog::Confirm(Confirm {
            title: tl!("Decline the invitation to {project}?").replace("{project}", &i.repo),
            message: tl!("To work on it later, you need a new invitation.").to_owned(),
            action: tl!("Decline"),
            command: ANSWER,
            params: json!({"id": i.id, "accept": false, "background": true}),
        }));
    }
}

/// Settings › Collaborators: whether the start page looks for invitations.
pub(crate) fn setting(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let help = tl!(
        "When the start page opens, TeXCraft asks GitHub, if you are signed in to it, who invited you to a project. Accepting is always up to you."
    );
    if let Some(on) = crate::settings::toggle(ui, t, tl!("Look for GitHub invitations"), help, app.prefs.check_invitations, true) {
        app.prefs.check_invitations = on;
        app.prefs_changed = true;
        if !on {
            app.invitations.list.clear();
        }
    }
}
