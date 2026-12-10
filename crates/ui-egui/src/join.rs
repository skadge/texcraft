//! Joining a project someone shared (issue #116): the card with the link one was sent, on the
//! start page (Work with others) and in the Live panel of a project not shared yet, and a link
//! pasted anywhere on the start page. Joining clones the project into a new folder where new
//! projects go (desktop), or opens it from its forge (the browser), through `live.open_link`.

use std::path::PathBuf;

use egui::{Align, Layout, RichText, Sense, vec2};
use serde_json::json;

use crate::theme::{Tokens, blend};
use crate::{App, icons, widgets};

/// Where the card is: the start page's (larger, with the word on pasting) or the Live panel's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Start,
    Panel,
}

/// The card: the people-and-link mark, what it is for, the link's field and Join; on the
/// desktop, once a link is given, the folder it goes into, with Change… to type another.
pub(crate) fn card(app: &mut App, ui: &mut egui::Ui, t: &Tokens, place: Place) {
    let start = place == Place::Start;
    let pad = if start { 4.0 * t.unit } else { 3.0 * t.unit };
    let border = if start { blend(t.surface, t.accent.gamma_multiply(0.35)) } else { t.separator };
    let frame = egui::Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(t.corner_large())
        .inner_margin(egui::Margin::same(pad as i8));
    let mut join = false;
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = t.unit;
        let mark_size = if start { 46.0 } else { 36.0 };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0 * t.unit;
            let (rect, _) = ui.allocate_exact_size(vec2(mark_size, mark_size), Sense::hover());
            mark(ui, t, rect);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let title_font = if start { t.title() } else { egui::FontId::new(t.font_size + 1.0, crate::fonts::semibold()) };
                let title = ui.label(RichText::new(tl!("Join a project")).font(title_font).color(t.text));
                ui.ctx().accesskit_node_builder(title.id, |node| {
                    node.set_role(egui::accesskit::Role::Heading);
                    node.set_label(tl!("Join a project"));
                });
                let what = if start {
                    tl!("Open a project someone shared with you, from the link they sent.")
                } else {
                    tl!("Paste the link someone sent you.")
                };
                ui.add(egui::Label::new(RichText::new(what).font(if start { t.body() } else { t.small() }).color(t.text_muted)).wrap());
            });
        });
        ui.add_space(2.0 * t.unit);
        let height = if start { 34.0 } else { 30.0 };
        let named = texcraft_engine::live_link_name(&app.live.link);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0 * t.unit;
            let join_width = ui.painter().layout_no_wrap(tl!("Join").to_owned(), t.strong(), t.on_accent).size().x + 6.0 * t.unit;
            let edit = egui::TextEdit::singleline(&mut app.live.link)
                .id_salt(("join-link", place == Place::Start))
                .hint_text(tl!("Paste the link"))
                .align(egui::Align2::LEFT_CENTER)
                .margin(vec2(2.5 * t.unit, 0.0));
            let field = ui.add_sized(vec2((ui.available_width() - join_width - 2.0 * t.unit).max(80.0), height), edit);
            let field = field.accessible_name(tl!("The link you were sent"));
            let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let button = widgets::accent_button(ui, t, None, (tl!("Join"), tl!("Join the Project")), named.is_some(), height);
            join = (button.clicked() || entered) && named.is_some();
        });
        if !app.live.link.trim().is_empty() && named.is_none() {
            note(ui, t, tl!("This is not a project link from TeXCraft: it starts with texcraft://join#."), t.error);
        }
        if let (Some(name), Some(parent)) = (&named, parent(app)) {
            folder(app, ui, t, &parent, name);
        }
        if start {
            note(ui, t, tl!("Or paste the link anywhere on this page."), t.text_muted);
        }
    });
    if start {
        // A soft ring around the card: the page's main way in for those who were sent a link.
        ui.painter().rect_stroke(shown.response.rect.expand(1.0), t.corner_large(), egui::Stroke::new(3.0, t.accent_soft), egui::StrokeKind::Outside);
    }
    if join {
        let link = app.live.link.trim().to_owned();
        join_link(app, &link);
    }
}

/// Where the project of a link goes, on the desktop: "Into …", with Change… to type a folder.
fn folder(app: &mut App, ui: &mut egui::Ui, t: &Tokens, parent: &std::path::Path, name: &str) {
    if app.live.link_folder_shown {
        crate::forge::field(ui, t, tl!("A new folder for the project"), &mut app.live.link_folder, "", false);
        return;
    }
    let into = texcraft_engine::free_folder(parent, name);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = t.unit;
        note(ui, t, &tl!("Into {folder}").replace("{folder}", &home_short(&into)), t.text_muted);
        if widgets::text_button(ui, t, tl!("Change…"), true).on_hover_text(tl!("Choose another folder for the project")).clicked() {
            app.live.link_folder = into.display().to_string();
            app.live.link_folder_shown = true;
        }
    });
}

/// The folder where new projects go: the one chosen for them, or the documents folder; none in
/// the browser, which keeps its projects itself.
fn parent(app: &App) -> Option<PathBuf> {
    app.prefs.clone_folder.as_ref().map(PathBuf::from).or_else(|| app.documents.clone())
}

/// `path` with the home folder written as `~`.
fn home_short(path: &std::path::Path) -> String {
    let shown = path.display().to_string();
    match std::env::var("HOME").ok().filter(|h| !h.is_empty()) {
        Some(home) if shown.starts_with(&format!("{home}/")) => format!("~{}", &shown[home.len()..]),
        _ => shown,
    }
}

fn note(ui: &mut egui::Ui, t: &Tokens, text: &str, color: egui::Color32) -> egui::Response {
    ui.add(egui::Label::new(RichText::new(text).font(t.small()).color(color)).wrap())
}

/// Joins the project of `link`: cloned into a new folder where new projects go (the one typed,
/// else a free one named after the project), or in the browser opened from its forge. Its card
/// shows on the start page while it comes. Whether it started.
pub(crate) fn join_link(app: &mut App, link: &str) -> bool {
    let Some(name) = texcraft_engine::live_link_name(link) else {
        app.view.status = Some((tl!("This is not a project link from TeXCraft: it starts with texcraft://join#.").to_owned(), true));
        return false;
    };
    let Some(parent) = parent(app) else {
        let started = crate::live::open_given_link(app, link);
        if started {
            app.live.link.clear();
        }
        return started;
    };
    let typed = app.live.link_folder.trim();
    let folder = if app.live.link_folder_shown && !typed.is_empty() { PathBuf::from(typed) } else { texcraft_engine::free_folder(&parent, &name) };
    let params = json!({"link": link, "folder": folder.display().to_string(), "background": true, "open": false});
    match app.session.execute("live.open_link", &params) {
        Ok(v) if v["started"] == true => {
            let shown = folder.file_name().map_or(name, |n| n.to_string_lossy().into_owned());
            crate::import::begin(app, shown, false);
            app.live.link.clear();
            app.live.link_folder.clear();
            app.live.link_folder_shown = false;
            true
        }
        Ok(v) => {
            crate::import::cloned(app, &v);
            true
        }
        Err(e) => {
            app.view.status = Some((crate::i18n::msg(&e), true));
            false
        }
    }
}

/// A project's link pasted on the start page, not into one of its fields: joins it.
pub(crate) fn pasted(app: &mut App, ui: &egui::Ui) {
    let link = ui.input_mut(|i| {
        let at = i.events.iter().position(|e| matches!(e, egui::Event::Paste(text) if texcraft_engine::live_link_name(text).is_some()))?;
        match i.events.remove(at) {
            egui::Event::Paste(text) => Some(text.trim().to_owned()),
            _ => None,
        }
    });
    let Some(link) = link else { return };
    app.live.link.clone_from(&link);
    if join_link(app, &link) {
        app.view.status = Some((tl!("Joining the project of the link you pasted…").to_owned(), false));
    }
}

/// The people-and-link mark: two people on a disc of the accent's tint, and a link on a small
/// accent disc at its corner. Drawn from the theme's tokens, so it reads in every theme.
pub(crate) fn mark(ui: &egui::Ui, t: &Tokens, rect: egui::Rect) {
    let p = ui.painter();
    let r = rect.width().min(rect.height()) / 2.0;
    p.circle_filled(rect.center(), r, blend(t.surface, t.accent.gamma_multiply(0.18)));
    icons::paint(ui, rect, "people", r * 1.15, t.accent);
    let small = r * 0.84;
    let center = rect.right_bottom() - vec2(small / 2.0 - 2.0, small / 2.0 - 2.0);
    p.circle_filled(center, small / 2.0 + 2.0, t.surface);
    p.circle_filled(center, small / 2.0, t.accent);
    icons::paint(ui, egui::Rect::from_center_size(center, vec2(small, small)), "link", small * 0.58, t.on_accent);
}

/// The start page's section for those sent a link: its title and the card.
pub(crate) fn section(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let region = egui::UiBuilder::new()
        .layout(Layout::top_down(Align::Min))
        .accessibility_role(egui::accesskit::Role::Region)
        .accessibility_label(tl!("Work with others"));
    ui.scope_builder(region, |ui| {
        ui.horizontal(|ui| widgets::section_title(ui, t, tl!("Work with others")));
        ui.add_space(t.unit * 3.0);
        card(app, ui, t, Place::Start);
    });
}
