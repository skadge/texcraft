//! The start page, shown when TeXCraft starts without a project and from the app mark in the top bar:
//! creating or opening a project, and the recent projects as cards with the first page of their
//! last PDF, or as a list with a search (issues #62, #63). On a wide screen, two columns: the
//! projects on the left, and on the right joining a project one was sent a link to (issue #116;
//! heading the projects instead in a short window) and starting a new one. Thumbnails are made here after a successful build and stored by the
//! shell (the desktop app keeps them in its data folder), which hands them back when the start
//! page first shows the project.

use std::collections::{HashMap, HashSet};

use egui::{Align, Layout, RichText, Sense, vec2};

use crate::dialogs::{Confirm, Dialog, Next};
use crate::prefs::{ProjectsSort, ProjectsView};
use crate::theme::{Tokens, blend};
use crate::{App, icons, widgets};

/// Width of a thumbnail, in pixels.
pub const THUMBNAIL_WIDTH: u32 = 240;
const CARD: egui::Vec2 = egui::vec2(184.0, 290.0);

/// The first page of a project's last PDF, small.
#[derive(Debug, Clone)]
pub struct Thumbnail {
    /// The project's folder, as kept in the recent projects.
    pub project: String,
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8.
    pub rgba: Vec<u8>,
}

/// What the browser says of the room for the projects it keeps (`navigator.storage`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BrowserStorage {
    /// Whether the browser keeps the site's data until the user deletes it (persistent storage
    /// granted), or may remove it when space runs low; `None` when it did not say.
    pub persisted: Option<bool>,
    /// The bytes the site uses, and may use at most, when the browser says.
    pub used: Option<u64>,
    pub quota: Option<u64>,
}

/// `bytes` in the unit that suits it.
fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        crate::i18n::measure(b / 1e9, 1, "{n} GB")
    } else if b >= 1e6 {
        crate::i18n::measure(b / 1e6, 1, "{n} MB")
    } else {
        crate::i18n::measure((b / 1e3).ceil(), 0, "{n} kB")
    }
}

/// What the start page says of where the browser keeps the projects: whether they are kept for
/// good, and the room used and left.
fn storage(app: &App, ui: &mut egui::Ui, t: &Tokens) {
    let Some(storage) = app.browser_storage else { return };
    let mut lines = Vec::new();
    match storage.persisted {
        Some(true) => lines.push(tl!("Kept until you delete them.").to_owned()),
        Some(false) => lines
            .push(tl!("The browser may remove them when space runs low: download each as a zip (File menu) to keep a copy elsewhere.").to_owned()),
        None => {}
    }
    if let (Some(used), Some(quota)) = (storage.used, storage.quota) {
        let left = quota.saturating_sub(used);
        lines.push(tl!("{used} used, {left} available.").replace("{used}", &size_text(used)).replace("{left}", &size_text(left)));
    }
    if lines.is_empty() {
        return;
    }
    // One quiet line under the title.
    let line = lines.join(" ");
    ui.horizontal_wrapped(|ui| ui.label(RichText::new(line).font(t.small()).color(t.text_muted)));
    ui.add_space(t.unit * 2.0);
}

/// Thumbnails known to the interface: drawn ones, and ones to hand to the shell.
#[derive(Default)]
pub(crate) struct Thumbnails {
    images: HashMap<String, egui::ColorImage>,
    textures: HashMap<String, egui::TextureHandle>,
    new: Vec<Thumbnail>,
    /// Projects whose thumbnail the start page wants, for the shell to read; and every one asked
    /// for, so each is asked once.
    wanted: Vec<String>,
    asked: HashSet<String>,
}

impl App {
    /// A stored thumbnail for `project`, from the shell at start.
    pub fn set_thumbnail(&mut self, thumbnail: Thumbnail) {
        let size = [thumbnail.width as usize, thumbnail.height as usize];
        if size[0] * size[1] * 4 != thumbnail.rgba.len() {
            return;
        }
        self.thumbs.textures.remove(&thumbnail.project);
        self.thumbs.images.insert(thumbnail.project, egui::ColorImage::from_rgba_premultiplied(size, &thumbnail.rgba));
    }

    /// The projects whose stored thumbnail the start page wants to show, for the shell to read and
    /// hand over with [`App::set_thumbnail`]; each project once.
    pub fn take_wanted_thumbnails(&mut self) -> Vec<String> {
        std::mem::take(&mut self.thumbs.wanted)
    }

    /// Thumbnails made since the last call, for the shell to store.
    pub fn take_thumbnails(&mut self) -> Vec<Thumbnail> {
        std::mem::take(&mut self.thumbs.new)
    }

    /// The thumbnail of the project at `old` is now that of `new`, for the shell to store too.
    pub(crate) fn move_thumbnail(&mut self, old: &str, new: &str) {
        self.thumbs.textures.remove(old);
        let Some(image) = self.thumbs.images.remove(old) else { return };
        let [width, height] = image.size;
        let rgba = image.pixels.iter().flat_map(|c| c.to_array()).collect();
        let (Ok(width), Ok(height)) = (u32::try_from(width), u32::try_from(height)) else { return };
        let thumbnail = Thumbnail { project: new.to_owned(), width, height, rgba };
        self.set_thumbnail(thumbnail.clone());
        self.thumbs.new.push(thumbnail);
    }

    /// Makes the open project's thumbnail from the PDF a build just wrote.
    pub(crate) fn update_thumbnail(&mut self) {
        let (Some(dir), Some(pdf)) = (self.session.dir(), self.session.pdf()) else { return };
        let project = dir.display().to_string();
        let Ok(doc) = texcraft_preview::Document::open(pdf.clone()) else { return };
        let Some([w, _]) = doc.page_sizes().first().copied() else { return };
        let Ok(image) = doc.render(0, THUMBNAIL_WIDTH as f32 / w.max(1.0)) else { return };
        let thumbnail = Thumbnail { project, width: image.width, height: image.height, rgba: image.rgba };
        self.set_thumbnail(thumbnail.clone());
        self.thumbs.new.push(thumbnail);
    }
}

/// At least this wide, the start page has two columns: the projects on the left, starting a new
/// one on the right (issue #62).
const WIDE: f32 = 1100.0;
/// The two columns together are at most this wide, centred.
const MAX_WIDE: f32 = 1680.0;
/// The space between the two columns.
const GAP: f32 = 48.0;
/// Below this width the projects' toolbar takes two lines, and a list row says when its project
/// changed under its place rather than at its end.
const NARROW_TOOLS: f32 = 560.0;
/// Up to this many projects show as cards until the user chooses; a list beyond (issue #63).
const AUTO_LIST_ABOVE: usize = 12;
/// A list row's height, and its page's.
const ROW: f32 = 56.0;
const ROW_PAGE: egui::Vec2 = egui::vec2(30.0, 40.0);

/// The start page's own state: the projects' search, and the list's selected row.
#[derive(Default)]
pub(crate) struct StartPage {
    pub search: String,
    /// The search field gets the keyboard on the next frame (Ctrl+F, `/`, `start.search`).
    pub focus_search: bool,
    /// The list's selected row, by project: the one the keyboard is on.
    selected: Option<String>,
    /// The selected row gets the keyboard on the next frame (the arrows, Down from the search).
    focus_selected: bool,
    /// Whether each project's folder is there, and when that was looked at (seconds, egui's
    /// clock): looked at again every few seconds, not at every frame for each of 200 projects.
    exists: HashMap<String, (bool, f64)>,
    /// How the projects were shown last (the automatic choice resolved), for `ui.inspect`.
    pub shown: Option<ProjectsView>,
    /// Whether the page was opened over a project, which Back returns to: not when TeXCraft
    /// started on it.
    pub over_project: bool,
    /// Whether a text field of the page had the keyboard last frame: its Escape leaves the field,
    /// not the page (egui has taken the focus away by the time the frame sees the key).
    typing: bool,
}

/// Whether there is a project to go back to from the start page: the one open when it was shown,
/// unless it was deleted from the browser since.
pub(crate) fn can_go_back(app: &App) -> Result<(), String> {
    let gone = || app.session.library().is_some() && app.session.dir().is_some_and(|d| !app.project_exists(&d.display().to_string()));
    if app.start && app.start_page.over_project && !gone() { Ok(()) } else { Err(tl!("There is no open project to go back to.").to_owned()) }
}

/// Back to the project the start page was opened over, as it was left.
fn go_back(app: &mut App) {
    match can_go_back(app) {
        Ok(()) => {
            app.start = false;
            app.editor.focus = true;
        }
        Err(why) => app.view.status = Some((why, true)),
    }
}

/// Escape on the start page goes back to the project, when nothing else is there to close: a
/// menu, a dialog, or a text field, which it leaves first.
pub(crate) fn escape(app: &mut App, ctx: &egui::Context) {
    if can_go_back(app).is_err()
        || app.view.dialog.is_some()
        || app.gallery.open
        || app.view.menu_nav.is_some()
        || app.start_page.typing
        || ctx.memory(|m| m.top_modal_layer().is_some())
        || egui::Popup::is_any_open(ctx)
    {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        go_back(app);
    }
}

/// The button back to the project the page was opened over, at the page's top. Whether it is there.
fn back_button(app: &mut App, ui: &mut egui::Ui, t: &Tokens) -> bool {
    if can_go_back(app).is_err() {
        return false;
    }
    let words = tl!("Back to {project}");
    let full = words.replace("{project}", &app.project_name());
    let room = (ui.available_width() - widgets::framed_button_width(t, 0.0, true)).min(360.0);
    let text = crate::breadcrumbs::elide(ui, &full, &t.body(), room);
    if widgets::framed_button(ui, t, Some("arrow-left"), &text, &full, true).clicked() {
        go_back(app);
    }
    true
}

/// A project the start page lists.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// The folder, or in the browser the project's name.
    pub path: String,
    pub name: String,
    /// Where it is: its folder's parent (`~/papers`), or in the browser the forge it is kept on
    /// ("GitHub"), else "In this browser".
    pub place: String,
    /// It is shared live (#257).
    pub live: bool,
    /// When it last changed here, in milliseconds since 1970 (UTC).
    pub time: Option<i64>,
}

/// The projects, in the order chosen: the recent projects (in the browser, every project it
/// keeps), the last changed first or by name.
pub(crate) fn entries(app: &App) -> Vec<Entry> {
    let mut all: Vec<Entry> = match app.session.library() {
        Some(library) => library
            .names()
            .into_iter()
            .map(|name| Entry {
                time: library.saved(&name),
                path: name.clone(),
                live: app.prefs.live_projects.contains(&name),
                place: library.forge(&name).map_or_else(|| tl!("In this browser").to_owned(), |link| crate::sync::forge_partner(&link.address).name),
                name,
            })
            .collect(),
        None => app
            .prefs
            .recent
            .iter()
            .map(|path| {
                let p = std::path::Path::new(path);
                let name = p.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
                let live = app.prefs.live_projects.contains(path);
                Entry { path: path.clone(), name, place: home_parent(p), live, time: app.prefs.recent_times.get(path).copied() }
            })
            .collect(),
    };
    match app.prefs.projects_sort {
        // Stable: projects without a time keep the recent projects' order, after the others.
        ProjectsSort::Recent => all.sort_by_key(|e| std::cmp::Reverse(e.time.unwrap_or(i64::MIN))),
        ProjectsSort::Name => all.sort_by_cached_key(|e| e.name.to_lowercase()),
    }
    all
}

/// The projects a search for `search` finds: each of its words in the name or the place.
pub(crate) fn matching(entries: Vec<Entry>, search: &str) -> Vec<Entry> {
    let words: Vec<String> = search.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return entries;
    }
    entries
        .into_iter()
        .filter(|e| {
            let hay = format!("{} {}", e.name.to_lowercase(), e.place.to_lowercase());
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

/// Cards or a list: the user's choice, or cards for a few projects on a screen wide enough.
pub(crate) fn view_for(app: &App, count: usize, narrow: bool) -> ProjectsView {
    match app.prefs.projects_view {
        ProjectsView::Auto if narrow || count > AUTO_LIST_ABOVE => ProjectsView::List,
        ProjectsView::Auto => ProjectsView::Grid,
        chosen => chosen,
    }
}

/// Whether command `id` is the start page's: its own, and Find while it shows.
pub(crate) fn takes(app: &App, id: &str) -> bool {
    id.starts_with("start.") || (app.start && id == "edit.find")
}

/// `start.view`, `start.sort` and `start.search`: what the start page's toolbar does, for the
/// automation interface. Each shows the start page; `start.back` leaves it for the project it was
/// opened over. Find (`edit.find`) on it goes to the search.
pub(crate) fn command(app: &mut App, id: &str, params: &serde_json::Value) {
    let word = |key: &str| params.get(key).and_then(serde_json::Value::as_str);
    if id == "start.back" {
        go_back(app);
        return;
    }
    app.start = true;
    match id {
        "start.view" => {
            let view = match word("view") {
                Some("grid") => ProjectsView::Grid,
                Some("list") => ProjectsView::List,
                Some("auto") => ProjectsView::Auto,
                None => match app.start_page.shown {
                    Some(ProjectsView::List) => ProjectsView::Grid,
                    _ => ProjectsView::List,
                },
                Some(_) => {
                    app.view.status = Some((tl!("Give the view as grid, list or auto.").to_owned(), true));
                    return;
                }
            };
            set_view(app, view);
        }
        "start.sort" => {
            let sort = match word("by") {
                Some("recent") => ProjectsSort::Recent,
                Some("name") => ProjectsSort::Name,
                None if app.prefs.projects_sort == ProjectsSort::Recent => ProjectsSort::Name,
                None => ProjectsSort::Recent,
                Some(_) => {
                    app.view.status = Some((tl!("Give the order as recent or name.").to_owned(), true));
                    return;
                }
            };
            app.prefs.projects_sort = sort;
            app.prefs_changed = true;
        }
        "edit.find" => app.start_page.focus_search = true,
        _ => match word("text") {
            Some(text) => text.clone_into(&mut app.start_page.search),
            None => app.start_page.focus_search = true,
        },
    }
}

fn set_view(app: &mut App, view: ProjectsView) {
    app.prefs.projects_view = view;
    app.prefs_changed = true;
}

/// The start page's state for `ui.inspect`: shown or not, the view, the order, the search and the
/// projects it lists, in order.
pub(crate) fn inspect(app: &App) -> serde_json::Value {
    let view = match app.start_page.shown {
        Some(ProjectsView::List) => "list",
        Some(_) => "grid",
        None => "none",
    };
    let sort = if app.prefs.projects_sort == ProjectsSort::Name { "name" } else { "recent" };
    let listed: Vec<String> = matching(entries(app), &app.start_page.search).into_iter().map(|e| e.path).collect();
    serde_json::json!({"shown": app.start, "back": can_go_back(app).is_ok(), "view": view, "sort": sort, "search": app.start_page.search, "projects": listed})
}

pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    egui::CentralPanel::default().frame(egui::Frame::new().fill(t.canvas)).show(ui, |ui| {
        keys(app, ui);
        if ui.available_width() >= WIDE {
            wide(app, ui, &t);
        } else {
            single(app, ui, &t);
        }
    });
    app.start_page.typing = ui.ctx().text_edit_focused();
}

/// `/` takes the keyboard to the projects' search while no field has it (Ctrl+F does too, as
/// Edit › Find).
fn keys(app: &mut App, ui: &egui::Ui) {
    if app.view.dialog.is_some() || app.gallery.open || ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let slash = ui.input_mut(|i| {
        let pressed = i.consume_key(egui::Modifiers::NONE, egui::Key::Slash);
        if pressed {
            i.events.retain(|e| !matches!(e, egui::Event::Text(text) if text == "/"));
        }
        pressed
    });
    if slash {
        app.start_page.focus_search = true;
    }
    // A project's link pasted on the page, not into a field: joins it (issue #116).
    crate::join::pasted(app, ui);
}

/// A screen wide enough for two columns: the header and the tip across, then the projects on the
/// left and starting a new one on the right, each scrolled on its own.
fn wide(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let full = ui.max_rect();
    let content = (full.width() - 2.0 * GAP).min(MAX_WIDE);
    let left = full.center().x - content / 2.0;
    let area = egui::Rect::from_min_max(egui::pos2(left, full.top() + 28.0), egui::pos2(left + content, full.bottom()));
    ui.scope_builder(egui::UiBuilder::new().max_rect(area).layout(Layout::top_down(Align::Min)), |ui| {
        compact_header(app, ui, t);
        ui.add_space(t.unit * 4.0);
        if app.prefs.show_tips {
            crate::tips::show(app, ui, t);
        }
        ui.add_space(t.unit * 6.0);
        // As many template cards across as about two fifths of the width holds: two or three.
        let step = crate::gallery::CARD.x + 12.0;
        let across = ((content * 0.38 + 12.0) / step).floor().clamp(2.0, 3.0);
        // Wide enough for the start page's buttons on one row too, up to half the width.
        let right_width = (across * step - 12.0).max(buttons_width(app, ui, t).min(content / 2.0));
        let top = ui.cursor().top();
        let bottom = ui.max_rect().bottom();
        let projects_rect = egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(left + content - right_width - GAP, bottom));
        let new_rect = egui::Rect::from_min_max(egui::pos2(left + content - right_width, top), egui::pos2(left + content, bottom));
        let column = |rect: egui::Rect, name: &str| {
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::top_down(Align::Min))
                .accessibility_role(egui::accesskit::Role::Region)
                .accessibility_label(name)
        };
        // Joining a project is above starting one when the column holds both and the first
        // template whole; in a shorter window it heads the projects instead.
        let join_beside = bottom - top >= JOIN_ABOVE_NEW;
        let title = projects_title(app);
        ui.scope_builder(column(projects_rect, title), |ui| {
            if !join_beside {
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width().min(JOIN_WIDTH));
                    crate::join::section(app, ui, t);
                });
                ui.add_space(t.unit * 8.0);
            }
            projects(app, ui, t, true);
        });
        ui.scope_builder(column(new_rect, tl!("Start a new project")), |ui| {
            if join_beside {
                crate::join::section(app, ui, t);
                ui.add_space(t.unit * 8.0);
            }
            new_column(app, ui, t);
        });
    });
}

/// A window too narrow for two columns: one, scrolled as a whole: the header with its buttons,
/// the tip, the projects, then starting a new one.
fn single(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    egui::ScrollArea::vertical().id_salt("start-page").auto_shrink([false, false]).show(ui, |ui| {
        // As wide as a whole number of template cards, so the header, the projects and the
        // templates all end on one edge.
        let step = crate::gallery::CARD.x + 12.0;
        let phone = ui.available_width() < NARROW_HEADER;
        let room = if phone { ui.available_width() - 32.0 } else { (ui.available_width() - 96.0).clamp(320.0, 1040.0) };
        let width = if phone { room } else { ((room + 12.0) / step).floor().max(2.0) * step - 12.0 };
        ui.vertical_centered(|ui| {
            ui.set_max_width(width);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add_space(if phone { 24.0 } else { 48.0 });
                if back_button(app, ui, t) {
                    ui.add_space(t.unit * 4.0);
                }
                header(app, ui, t);
                ui.add_space(t.unit * 6.0);
                // Joining a project one was sent, near the top: as common as starting one.
                ui.scope(|ui| {
                    ui.set_max_width(ui.available_width().min(JOIN_WIDTH));
                    crate::join::section(app, ui, t);
                });
                ui.add_space(t.unit * 8.0);
                if app.prefs.show_tips {
                    crate::tips::show(app, ui, t);
                    ui.add_space(t.unit * 6.0);
                }
                projects(app, ui, t, false);
                ui.add_space(32.0);
                templates(app, ui, t, false);
                if app.session.library().is_some() {
                    ui.add_space(24.0);
                    desktop_app(app, ui, t);
                }
                ui.add_space(48.0);
            });
        });
    });
}

/// Join a project is at most this wide when it heads a column of its own: a field, not a banner.
const JOIN_WIDTH: f32 = 560.0;

/// The height from which the wide page's right column holds Join a project above Start a new
/// project and still shows the first template whole (the join card, about 240 points, over the
/// buttons, the blank and example projects and a template card).
const JOIN_ABOVE_NEW: f32 = 780.0;

/// In the browser, one quiet line at the page's end: the desktop app, and what it adds.
fn desktop_app(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let mut get = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(tl!(
                "TeXCraft is also a desktop app: it works with Overleaf and other git servers, with folders on your computer, and offline."
            ))
            .font(t.small())
            .color(t.text_muted),
        );
        get = widgets::text_button(ui, t, tl!("Get the Desktop App"), true).clicked();
    });
    if get {
        crate::ui_cmd::run(app, "help.desktop_app");
    }
}

/// Below this width the start page's buttons go under the title, one per line, the main one first.
const NARROW_HEADER: f32 = 600.0;

/// The app's mark, name and what it does, on one row: the wide page's header, whose buttons are
/// in the right column. The way back to the project is on it too: a row of its own would push the
/// projects' cards down.
fn compact_header(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    ui.horizontal(|ui| {
        if back_button(app, ui, t) {
            ui.add_space(t.unit * 3.0);
        }
        let (icon, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
        crate::app_icon::paint(ui, icon);
        ui.add_space(t.unit * 2.0);
        ui.label(RichText::new("TeXCraft").font(egui::FontId::new(22.0, crate::fonts::semibold())));
        ui.add_space(t.unit * 2.0);
        ui.label(RichText::new(tl!("Write LaTeX, see the PDF as you type.")).color(t.text_muted));
    });
}

fn header(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let narrow = ui.available_width() < NARROW_HEADER;
    let mut chosen = None;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 64.0), Layout::left_to_right(Align::Center), |ui| {
        let (icon, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        crate::app_icon::paint(ui, icon);
        ui.add_space(t.unit * 3.0);
        ui.vertical(|ui| {
            ui.label(RichText::new("TeXCraft").font(egui::FontId::new(28.0, crate::fonts::semibold())));
            ui.label(RichText::new(tl!("Write LaTeX, see the PDF as you type.")).color(t.text_muted));
        });
        if !narrow {
            // At the row's end, in reading order (the keyboard meets New Project first).
            let buttons = buttons(app, t);
            widgets::right_aligned(ui, "start-buttons", |ui| {
                ui.spacing_mut().item_spacing.x = t.unit * 2.0;
                for (id, button) in buttons {
                    let r = ui.add(button);
                    chosen = chosen.or(pressed(id, &r));
                }
            });
        }
    });
    if narrow {
        // A phone: each button as wide as the page, so none is cut off at its edges.
        ui.add_space(t.unit * 4.0);
        for (id, button) in buttons(app, t) {
            let r = ui.add_sized(vec2(ui.available_width(), 40.0), button);
            chosen = chosen.or(pressed(id, &r));
        }
    }
    run_button(app, chosen);
}

/// What a start page button asks for.
#[derive(Clone, Copy)]
enum Choice {
    /// A command, or [`NEW`].
    Command(&'static str),
    /// Import a Project straight at its Folder or Zip File card (`project.import_dialog`'s
    /// `source`), which shows its picker.
    FromComputer(&'static str),
}

/// Runs the start page's button chosen.
fn run_button(app: &mut App, choice: Option<Choice>) {
    match choice {
        // A blank project or a template, from the gallery.
        Some(Choice::Command(NEW)) => app.open_gallery(),
        Some(Choice::Command(id)) => crate::ui_cmd::run(app, id),
        Some(Choice::FromComputer(source)) => crate::ui_cmd::run_with(app, "project.import_dialog", &serde_json::json!({ "source": source })),
        None => {}
    }
}

/// The start page's New Project button, which opens the gallery rather than running a command.
const NEW: &str = "";

/// The browser's Import from Your Computer… button, a menu of a folder or a zip file.
const FROM_COMPUTER: &str = "start.from_computer";

/// What button `id`, shown as `r`, asks for: its command when clicked, or for Import from Your
/// Computer… the entry chosen in its menu.
fn pressed(id: &'static str, r: &egui::Response) -> Option<Choice> {
    if id != FROM_COMPUTER {
        return r.clicked().then_some(Choice::Command(id));
    }
    let mut chosen = None;
    egui::Popup::menu(r).show(|ui| {
        ui.set_min_width(180.0);
        for (source, label) in [("folder", tl!("Import a Folder…")), ("zip", tl!("Import a Zip File…"))] {
            if ui.button(label).clicked() {
                chosen = Some(Choice::FromComputer(source));
                ui.close();
            }
        }
    });
    chosen
}

/// The button that opens a project already on this computer: Open Folder… on the desktop; in the
/// browser, which keeps its projects itself, Import from Your Computer… (a folder or a zip file).
fn open_button(app: &App, t: &Tokens) -> (&'static str, egui::Button<'static>) {
    if app.session.library().is_some() {
        let b = egui::Button::image_and_text(icons::image("upload", t.icon_size, t.text), tl!("Import from Your Computer…"));
        (FROM_COMPUTER, b.min_size(vec2(0.0, 34.0)))
    } else {
        let b = egui::Button::image_and_text(icons::image("folder-open", t.icon_size, t.text), tl!("Open Folder…"));
        ("project.open", b.min_size(vec2(0.0, 34.0)))
    }
}

/// The width the start page's buttons take on one row ([`buttons`], spaced as in [`new_column`]).
fn buttons_width(app: &App, ui: &egui::Ui, t: &Tokens) -> f32 {
    let open = if app.session.library().is_some() { tl!("Import from Your Computer…") } else { tl!("Open Folder…") };
    let body = egui::TextStyle::Button.resolve(ui.style());
    let spacing = &ui.style().spacing;
    let labels = [(tl!("New Project"), t.strong()), (open, body.clone()), (tl!("Import…"), body)];
    let text: f32 = labels.into_iter().map(|(label, font)| ui.fonts_mut(|f| f.layout_no_wrap(label.to_owned(), font, t.text).size().x)).sum();
    text + 3.0 * (t.icon_size + spacing.icon_spacing + 2.0 * spacing.button_padding.x) + 2.0 * t.unit * 2.0 + 1.0
}

/// The start page's buttons with their commands, the main one first: New Project, the way to open
/// a project on this computer ([`open_button`]), and Import… (Import a Project: GitLab, GitHub,
/// Overleaf, a git address, a folder or a zip).
fn buttons(app: &App, t: &Tokens) -> Vec<(&'static str, egui::Button<'static>)> {
    let new = egui::Button::image_and_text(
        icons::image("file-plus", t.icon_size, t.on_accent),
        RichText::new(tl!("New Project")).color(t.on_accent).font(t.strong()),
    )
    .fill(t.accent)
    .stroke(egui::Stroke::NONE)
    .min_size(vec2(0.0, 34.0));
    let import = egui::Button::image_and_text(icons::image("import", t.icon_size, t.text), tl!("Import…")).min_size(vec2(0.0, 34.0));
    vec![(NEW, new), open_button(app, t), ("project.import_dialog", import)]
}

/// The wide page's right column: the start page's buttons, then a blank project, the example and
/// the templates, scrolled on their own.
fn new_column(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    ui.horizontal(|ui| widgets::section_title(ui, t, tl!("Start a new project")));
    ui.add_space(t.unit * 3.0);
    let mut chosen = None;
    // Wrapped: three buttons in a longer language may not fit the column's width on one line.
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(t.unit * 2.0, t.unit * 2.0);
        for (id, button) in buttons(app, t) {
            let r = ui.add(button);
            chosen = chosen.or(pressed(id, &r));
        }
    });
    run_button(app, chosen);
    ui.add_space(t.unit * 4.0);
    egui::ScrollArea::vertical().id_salt("start-new").auto_shrink([false, false]).show(ui, |ui| {
        templates(app, ui, t, true);
        if app.session.library().is_some() {
            ui.add_space(24.0);
            desktop_app(app, ui, t);
        }
        ui.add_space(24.0);
    });
}

/// A blank project and the example as two tiles, then a card per publisher's template. Choosing
/// one asks for a folder and downloads that template only, if it is not kept yet. In the wide
/// page's column (`column`) the templates have a title of their own under the tiles.
fn templates(app: &mut App, ui: &mut egui::Ui, t: &Tokens, column: bool) {
    let Ok(catalog) = texcraft_templates::Catalog::builtin() else { return };
    let in_browser = app.session.library().is_some();
    let mut all_templates = false;
    let title_row = |ui: &mut egui::Ui, title: &str, all: &mut bool| {
        ui.horizontal(|ui| {
            widgets::section_title(ui, t, title);
            widgets::right_aligned(ui, "all-templates", |ui| *all = widgets::text_button(ui, t, tl!("All Templates…"), true).clicked());
        });
        ui.add_space(t.unit * 3.0);
    };
    if !column {
        title_row(ui, tl!("Start a new project"), &mut all_templates);
    }
    let mut blank = false;
    let mut example = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
        blank = tile(ui, t, "file-plus", tl!("Blank project"), None);
        let about = tl!("A short paper to explore: sections, a list, a table, a figure, equations and a citation.");
        example = tile(ui, t, "book-open", tl!("Example project"), Some(about));
    });
    ui.add_space(t.unit * 6.0);
    if column {
        title_row(ui, tl!("Templates"), &mut all_templates);
    }
    if let Some(job) = &app.gallery.job {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
            widgets::spinner(ui, rect.center(), 6.0, t.accent);
            ui.label(RichText::new(&job.label).color(t.text_muted));
        });
        ui.add_space(t.unit * 2.0);
    } else if let Some(error) = &app.gallery.error {
        ui.horizontal_wrapped(|ui| ui.colored_label(t.error, crate::i18n::msg(error)));
        ui.add_space(t.unit * 2.0);
    }
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
        for template in catalog.templates().iter().filter(|t| !t.is_example()) {
            let kept = app.template_kept(template);
            if crate::gallery::card(ui, t, template, None, kept, crate::gallery::PICTURE_HEIGHT) {
                chosen = Some(template.id.clone());
            }
        }
    });
    if all_templates {
        app.open_gallery();
    }
    if blank {
        app.guard(Next::NewProject);
        app.start = false;
    }
    if example {
        crate::ui_cmd::run(app, "help.example");
    }
    if let Some(id) = chosen {
        if app.session.template_store().is_some() || in_browser {
            app.create_from_template(id);
        } else {
            app.gallery.error = Some(tl!("This build of TeXCraft has no folder to keep templates in.").to_owned());
        }
    }
}

/// A small tile beside the template cards: an icon and a title (what it is, when given, is its
/// tooltip and accessible description). Returns whether it was clicked.
fn tile(ui: &mut egui::Ui, t: &Tokens, icon: &str, title: &str, about: Option<&str>) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(crate::gallery::CARD.x, 52.0), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if let Some(about) = about {
        ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(about));
    }
    let base = if about.is_some() { blend(t.surface, t.accent_soft) } else { t.surface };
    ui.painter().rect_filled(rect, t.corner_large(), widgets::state_fill(t, &r, base));
    ui.painter().rect_stroke(rect, t.corner_large(), egui::Stroke::new(1.0, t.control_border), egui::StrokeKind::Inside);
    let icon_rect = egui::Rect::from_center_size(egui::pos2(rect.left() + 26.0, rect.center().y), vec2(22.0, 22.0));
    icons::paint(ui, icon_rect, icon, 20.0, if about.is_some() { t.accent } else { t.text_muted });
    let mut job = egui::text::LayoutJob::simple_singleline(title.to_owned(), t.strong(), t.text);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 56.0);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(egui::pos2(rect.left() + 46.0, rect.center().y - galley.size().y / 2.0), galley, t.text);
    widgets::focus_ring(ui, t, &r, rect, t.corner_large());
    let r = match about {
        Some(about) => r.on_hover_text(about),
        None => r,
    };
    r.clicked()
}

/// The projects' title: on the desktop the recent projects, in the browser every one it keeps.
fn projects_title(app: &App) -> &'static str {
    if app.session.library().is_some() { tl!("Projects in this browser") } else { tl!("Your projects") }
}

/// The projects: their title, a toolbar (search, order, cards or list), then the projects as cards
/// or as a list; with `scroll`, in an area scrolled on its own under the toolbar (the wide page's
/// column). Without any, what to do first.
fn projects(app: &mut App, ui: &mut egui::Ui, t: &Tokens, scroll: bool) {
    let in_browser = app.session.library().is_some();
    let all = entries(app);
    ui.horizontal(|ui| {
        widgets::section_title(ui, t, projects_title(app));
        if !all.is_empty() {
            ui.label(RichText::new(crate::i18n::number(all.len() as f64, 0)).font(t.small()).color(t.text_muted));
        }
    });
    ui.add_space(t.unit * 2.0);
    if in_browser {
        storage(app, ui, t);
    }
    let importing = app.importing.is_some();
    if all.is_empty() && !importing {
        app.start_page.shown = None;
        first_visit(app, ui, t, in_browser);
        return;
    }
    ui.add_space(t.unit);
    toolbar(app, ui, t);
    ui.add_space(t.unit * 3.0);
    let narrow = ui.available_width() < NARROW_TOOLS;
    let view = view_for(app, all.len(), narrow);
    app.start_page.shown = Some(view);
    let search = app.start_page.search.trim().to_owned();
    let shown = matching(all, &search);
    let mut action = None;
    let mut body = |app: &mut App, ui: &mut egui::Ui| {
        if !search.is_empty() {
            found(app, ui, t, &search, shown.len());
        }
        if shown.is_empty() && !importing {
            return;
        }
        action = match view {
            ProjectsView::List => list(app, ui, t, &shown),
            _ => grid(app, ui, t, &shown),
        };
    };
    if scroll {
        egui::ScrollArea::vertical().id_salt("start-projects").auto_shrink([false, false]).show(ui, |ui| {
            body(app, ui);
            ui.add_space(24.0);
        });
    } else {
        body(app, ui);
    }
    match action {
        Some(CardAction::Open(path)) => app.guard(Next::OpenProject(path)),
        Some(CardAction::Forget(path)) => forget(app, path),
        None => {}
    }
}

/// The toolbar over the projects: the search, the order, and cards or a list. On two lines when
/// narrow.
fn toolbar(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let controls = |app: &mut App, ui: &mut egui::Ui| {
        ui.spacing_mut().item_spacing.x = t.unit * 2.0;
        let sort = [(tl!("Recent"), None), (tl!("Name"), None)];
        let on = usize::from(app.prefs.projects_sort == ProjectsSort::Name);
        let group = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::RadioGroup).accessibility_label(tl!("Order"));
        let picked = ui.scope_builder(group, |ui| widgets::segmented(ui, t, "projects-sort", &sort, on)).inner;
        if let Some(i) = picked {
            app.prefs.projects_sort = if i == 1 { ProjectsSort::Name } else { ProjectsSort::Recent };
            app.prefs_changed = true;
        }
        let views = [(tl!("Grid"), None), (tl!("List"), None)];
        let on = usize::from(app.start_page.shown == Some(ProjectsView::List));
        let group = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::RadioGroup).accessibility_label(tl!("Show as"));
        let picked = ui
            .scope_builder(group, |ui| {
                widgets::segmented_with(ui, t, "projects-view", &views, on, widgets::SegmentIcons::Only(&["layout-grid", "list"]))
            })
            .inner;
        if let Some(i) = picked {
            set_view(app, if i == 1 { ProjectsView::List } else { ProjectsView::Grid });
        }
    };
    if ui.available_width() < NARROW_TOOLS {
        search_field(app, ui, t, ui.available_width());
        ui.add_space(t.unit * 2.0);
        ui.horizontal(|ui| controls(app, ui));
    } else {
        ui.horizontal(|ui| {
            let room = widgets::room_before_right(ui, "project-tools") - t.unit * 4.0;
            search_field(app, ui, t, room.clamp(160.0, 420.0));
            widgets::right_aligned(ui, "project-tools", |ui| controls(app, ui));
        });
    }
}

/// The projects' search field, `width` wide: Down goes on to the first project found.
fn search_field(app: &mut App, ui: &mut egui::Ui, t: &Tokens, width: f32) {
    let edit = egui::TextEdit::singleline(&mut app.start_page.search)
        .id_salt("start-projects-search")
        .hint_text(tl!("Search projects"))
        .desired_width(width - 2.0 * t.unit)
        .margin(vec2(t.unit * 2.0, t.unit * 1.5));
    let r = ui.add(edit);
    if std::mem::take(&mut app.start_page.focus_search) {
        r.request_focus();
    }
    let r = r.accessible_name(tl!("Search projects"));
    if !r.has_focus() {
        return;
    }
    // Down is the field's: on to the first project, not egui's move to the control below.
    let keys = egui::EventFilter { vertical_arrows: true, horizontal_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keys));
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
        app.start_page.selected = None;
        app.start_page.focus_selected = true;
    }
}

/// While searching: how many projects match, said as it changes; none, with a way back to all.
fn found(app: &mut App, ui: &mut egui::Ui, t: &Tokens, search: &str, count: usize) {
    ui.horizontal_wrapped(|ui| {
        let said = if count == 0 {
            tf!("No project matches “{search}”.", search = search)
        } else {
            crate::i18n::trn(count, "{n} project matches.", "{n} projects match.")
        };
        let label = ui.label(RichText::new(&said).color(t.text_muted));
        crate::status::announce(ui, &label, &said);
        if widgets::text_button(ui, t, tl!("Clear Search"), true).clicked() {
            app.start_page.search.clear();
            app.start_page.focus_search = true;
        }
    });
    ui.add_space(t.unit * 3.0);
}

/// Removes `path` from the recent projects, or in the browser asks to delete it.
fn forget(app: &mut App, path: String) {
    if app.session.library().is_some() {
        app.view.dialog = Some(Dialog::Confirm(Confirm {
            title: tl!("Delete {project}?").replace("{project}", &path),
            message: tl!("The project and its files are removed from this browser. This cannot be undone.").to_owned(),
            action: tl!("Delete"),
            command: "project.delete",
            params: serde_json::json!({"name": path}),
        }));
    } else {
        app.forget_recent(&path);
    }
}

/// The projects as cards, the import under way first.
fn grid(app: &mut App, ui: &mut egui::Ui, t: &Tokens, entries: &[Entry]) -> Option<CardAction> {
    let width = ui.available_width();
    let columns = ((width + 16.0) / (CARD.x + 16.0)).floor().max(1.0) as usize;
    let mut action = None;
    // The import under way first, as a card of its own (none: the import's).
    let all: Vec<Option<&Entry>> = app.importing.is_some().then_some(None).into_iter().chain(entries.iter().map(Some)).collect();
    for row in all.chunks(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            for entry in row {
                let Some(entry) = entry else {
                    crate::import::card_of_import(app, ui, t, CARD);
                    continue;
                };
                if let Some(a) = card(app, ui, t, entry) {
                    action = Some(a);
                }
            }
        });
        ui.add_space(16.0);
    }
    action
}

/// Whether the project at `path` is there, looked at again every few seconds.
fn exists(app: &mut App, ui: &egui::Ui, path: &str) -> bool {
    if app.session.library().is_some() {
        return app.project_exists(path);
    }
    let now = ui.input(|i| i.time);
    if let Some((there, at)) = app.start_page.exists.get(path)
        && now - at < 3.0
    {
        return *there;
    }
    let there = app.project_exists(path);
    app.start_page.exists.insert(path.to_owned(), (there, now));
    there
}

/// The thumbnail of `path` as a texture; asked of the shell the first time it is wanted.
fn thumbnail(app: &mut App, ui: &egui::Ui, path: &str) -> Option<egui::TextureHandle> {
    if let Some(texture) = app.thumbs.textures.get(path) {
        return Some(texture.clone());
    }
    let Some(image) = app.thumbs.images.get(path).cloned() else {
        if app.thumbs.asked.insert(path.to_owned()) {
            app.thumbs.wanted.push(path.to_owned());
        }
        return None;
    };
    let handle = ui.ctx().load_texture(format!("thumbnail-{path}"), image, egui::TextureOptions::LINEAR);
    app.thumbs.textures.insert(path.to_owned(), handle.clone());
    Some(handle)
}

/// When `entry` changed, in words ("2 hours ago", or the date), when it is known.
fn changed(entry: &Entry) -> Option<String> {
    let at = chrono::DateTime::from_timestamp_millis(entry.time?)?;
    Some(crate::i18n::ago(at, chrono::Utc::now()))
}

/// The projects as a list box: a row each, with a small page, the name, the place and when it
/// changed. Only the selected row takes Tab; the arrows, Home and End move among the rows, Enter
/// opens and Delete removes (asks to delete, in the browser). Rows out of view are laid out but
/// not drawn.
fn list(app: &mut App, ui: &mut egui::Ui, t: &Tokens, entries: &[Entry]) -> Option<CardAction> {
    if app.importing.is_some() {
        crate::import::card_of_import(app, ui, t, CARD);
        ui.add_space(16.0);
    }
    let mut action = None;
    let current = app.start_page.selected.as_ref().and_then(|s| entries.iter().position(|e| e.path == *s)).unwrap_or(0);
    let focus_now = std::mem::take(&mut app.start_page.focus_selected);
    let in_browser = app.session.library().is_some();
    let narrow = ui.available_width() < NARROW_TOOLS;
    let mut focused = None;
    let mut ids = Vec::with_capacity(entries.len());
    let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::ListBox).accessibility_label(tl!("Projects"));
    ui.scope_builder(region, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let background = ui.painter().add(egui::Shape::Noop);
        let mut all = egui::Rect::NOTHING;
        for (i, entry) in entries.iter().enumerate() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
            all = all.union(rect);
            let id = egui::Id::unique(("start-project", &entry.path));
            ids.push(id);
            let selected = i == current;
            // Only the selected row is a Tab stop: the arrows move among the others.
            let r = ui.interact(rect, id, if selected { Sense::click() } else { Sense::CLICK });
            let there = exists(app, ui, &entry.path);
            let place = if there { entry.place.clone() } else { tl!("Folder not found").to_owned() };
            let place = if entry.live { format!("{place} · {}", tl!("shared live")) } else { place };
            let when = changed(entry);
            let label = match &when {
                Some(when) => tf!("{name}, {place}, changed {when}", name = entry.name, place = place, when = when),
                None => format!("{}, {place}", entry.name),
            };
            widgets::item_info(&r, egui::Role::ListBoxOption, there, selected, &label);
            if selected && focus_now {
                r.request_focus();
            }
            if r.gained_focus() {
                ui.scroll_to_rect(rect.expand(4.0), None);
            }
            if r.has_focus() {
                focused = Some(i);
                // Up and Down are the list's, not egui's move to the control above or below.
                let keys = egui::EventFilter { vertical_arrows: true, ..Default::default() };
                ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keys));
            }
            // Remove: shown on the row the pointer or the keyboard is on.
            let close = egui::Rect::from_center_size(egui::pos2(rect.right() - 22.0, rect.center().y), vec2(24.0, 24.0));
            let c = ui.interact(close, id.with("forget"), if selected { Sense::click() } else { Sense::CLICK });
            let (forget_name, forget_label) = forget_words(in_browser);
            c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{forget_label} {}", entry.name)));
            let active = r.hovered() || r.has_focus() || c.hovered() || c.has_focus();
            if ui.is_rect_visible(rect) {
                if i > 0 {
                    ui.painter().hline(rect.x_range().shrink(12.0), rect.top(), egui::Stroke::new(1.0, t.separator));
                }
                row(app, ui, t, (entry, rect), (&place, when.as_deref()), (there, active, selected && r.has_focus(), narrow));
                widgets::focus_ring(ui, t, &r, rect.shrink(1.0), t.corner());
                if active || !there {
                    let fill = if c.hovered() { blend(t.raised, t.pressed) } else { t.raised };
                    ui.painter().circle_filled(close.center(), 11.0, fill);
                    ui.painter().circle_stroke(close.center(), 11.0, t.hairline());
                    icons::paint(ui, close, "x", 13.0, t.text_muted);
                    widgets::focus_ring(ui, t, &c, close, 12);
                }
            }
            let (forget, open) = (c.on_hover_text(forget_name).clicked(), r.on_hover_text(&entry.path).clicked());
            if forget {
                action = Some(CardAction::Forget(entry.path.clone()));
            } else if open {
                app.start_page.selected = Some(entry.path.clone());
                if there {
                    action = Some(CardAction::Open(entry.path.clone()));
                }
            }
        }
        if all.is_positive() {
            ui.painter().set(background, egui::epaint::RectShape::new(all, t.corner_large(), t.surface, t.hairline(), egui::StrokeKind::Outside));
        }
    });
    // The keyboard on a row: the arrows move it, Delete removes the project.
    let Some(i) = focused else { return action };
    let (up, down, home, end, delete) = ui.input(|input| {
        let k = |key| input.key_pressed(key);
        (k(egui::Key::ArrowUp), k(egui::Key::ArrowDown), k(egui::Key::Home), k(egui::Key::End), k(egui::Key::Delete))
    });
    let last = entries.len().saturating_sub(1);
    let to = if up {
        Some(i.saturating_sub(1))
    } else if down {
        Some((i + 1).min(last))
    } else if home {
        Some(0)
    } else if end {
        Some(last)
    } else {
        None
    };
    if let Some(to) = to.filter(|to| *to != i)
        && let Some(entry) = entries.get(to)
    {
        app.start_page.selected = Some(entry.path.clone());
        app.start_page.focus_selected = true;
        // This row stops being a Tab stop: the keyboard goes on to the next one now.
        if let Some(id) = ids.get(to).copied() {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
        ui.ctx().request_repaint();
    }
    if delete && let Some(entry) = entries.get(i) {
        action = Some(CardAction::Forget(entry.path.clone()));
    }
    action
}

/// What removing a project is called: deleting it in the browser, forgetting it on the desktop.
fn forget_words(in_browser: bool) -> (&'static str, &'static str) {
    if in_browser {
        (tl!("Delete project"), tl!("Delete project:"))
    } else {
        (tl!("Remove from recent projects"), tl!("Remove from recent projects:"))
    }
}

/// Paints a list row: its page, its name and place, and when it changed (at the row's end, or
/// after the place when `narrow`).
fn row(
    app: &mut App,
    ui: &egui::Ui,
    t: &Tokens,
    (entry, rect): (&Entry, egui::Rect),
    (place, when): (&str, Option<&str>),
    (there, active, keyboard, narrow): (bool, bool, bool, bool),
) {
    let painter = ui.painter();
    if keyboard {
        painter.rect_filled(rect.shrink(1.0), t.corner(), blend(t.surface, t.accent_soft));
    } else if active && there {
        painter.rect_filled(rect.shrink(1.0), t.corner(), blend(t.surface, t.hover));
    }
    // The page.
    let room = egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0 + ROW_PAGE.x / 2.0, rect.center().y), ROW_PAGE);
    match thumbnail(app, ui, &entry.path) {
        Some(texture) => {
            let page = fitted(room, texture.size_vec2());
            ui.painter().rect_filled(page, 2, egui::Color32::WHITE);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(texture.id(), page, uv, egui::Color32::WHITE);
            ui.painter().rect_stroke(page, 2, t.hairline(), egui::StrokeKind::Outside);
        }
        None => {
            ui.painter().rect_filled(room, 2, t.surface);
            ui.painter().rect_stroke(room, 2, t.hairline(), egui::StrokeKind::Inside);
            icons::paint(ui, room, "file-text", 16.0, t.text_muted);
        }
    }
    if entry.live {
        live_mark(ui, t, room.right_bottom() - vec2(3.0, 5.0), 8.0);
    }
    let x = room.right() + 14.0;
    let end = rect.right() - 44.0;
    let when_width = if narrow { 0.0 } else { 140.0 };
    let text_width = (end - when_width - x).max(40.0);
    let color = if there { t.text } else { t.text_muted };
    let line = |text: String, font: egui::FontId, color: egui::Color32, width: f32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.painter().layout_job(job)
    };
    let name = line(entry.name.clone(), t.strong(), color, text_width);
    let below_text = match (narrow, when) {
        // When first: the place is the longer, and is cut at the row's end.
        (true, Some(when)) => format!("{when} · {place}"),
        _ => place.to_owned(),
    };
    let below_color = if there { t.text_muted } else { t.error };
    let below = line(below_text, t.small(), below_color, text_width);
    let top = rect.center().y - (name.size().y + below.size().y + 2.0) / 2.0;
    let below_top = top + name.size().y + 2.0;
    ui.painter().galley(egui::pos2(x, top), name, color);
    ui.painter().galley(egui::pos2(x, below_top), below, below_color);
    if !narrow && let Some(when) = when {
        let galley = line(when.to_owned(), t.small(), t.text_muted, when_width);
        ui.painter().galley(egui::pos2(end - galley.size().x, rect.center().y - galley.size().y / 2.0), galley, t.text_muted);
    }
}

/// No projects yet: what to do first, with the example one click away.
fn first_visit(app: &mut App, ui: &mut egui::Ui, t: &Tokens, in_browser: bool) {
    let mut chosen = None;
    let frame =
        egui::Frame::new().stroke(egui::Stroke::new(1.0, t.control_border)).corner_radius(t.corner_large()).inner_margin(egui::Margin::same(16));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let none = if in_browser { tl!("No projects in this browser yet.") } else { tl!("No projects yet.") };
        ui.horizontal(|ui| ui.label(RichText::new(none).font(t.strong())));
        ui.add_space(t.unit);
        let what = if in_browser {
            tl!("To begin, try the example: a short paper you can change and build, to see how TeXCraft works. Or bring a project from your computer, as a folder or a zip file; you can also drop it here. Someone shared a project with you? Paste their link in Join a project.")
        } else {
            tl!("To begin, try the example: a short paper you can change and build, to see how TeXCraft works. Or open a project's folder on this computer; you can also drop a folder or zip file here. Someone shared a project with you? Paste their link in Join a project.")
        };
        ui.horizontal_wrapped(|ui| ui.label(RichText::new(what).color(t.text_muted)));
        ui.add_space(t.unit * 3.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = t.unit * 2.0;
            let button = egui::Button::image_and_text(icons::image("book-open", t.icon_size, t.text), tl!("Try an Example")).min_size(vec2(0.0, 34.0));
            if ui.add(button).clicked() {
                chosen = Some(Choice::Command("help.example"));
            }
            let (id, button) = open_button(app, t);
            let r = ui.add(button);
            chosen = chosen.or(pressed(id, &r));
        });
    });
    run_button(app, chosen);
}

enum CardAction {
    Open(String),
    Forget(String),
}

fn card(app: &mut App, ui: &mut egui::Ui, t: &Tokens, entry: &Entry) -> Option<CardAction> {
    let path = entry.path.as_str();
    let name = entry.name.clone();
    let in_browser = app.session.library().is_some();
    let exists = exists(app, ui, path);
    let (rect, r) = ui.allocate_exact_size(CARD, if exists { Sense::click() } else { Sense::hover() });
    let label = if exists { name.clone() } else { format!("{name} ({})", tl!("folder not found")) };
    let label = if entry.live { format!("{label}, {}", tl!("shared live")) } else { label };
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, exists, &label));
    let hovered = r.hovered() || r.has_focus();
    let fill = if hovered && exists { blend(t.surface, t.hover) } else { t.surface };
    ui.painter().rect_filled(rect, t.corner_large(), fill);
    ui.painter().rect_stroke(rect, t.corner_large(), t.hairline(), egui::StrokeKind::Inside);
    // The page: the thumbnail, or a blank sheet with an icon.
    // The room for a portrait page; a page of other proportions (16:9 slides) keeps its own,
    // centred in it.
    let room = egui::Rect::from_min_size(rect.min + vec2(12.0, 12.0), vec2(CARD.x - 24.0, (CARD.x - 24.0) * 1.294));
    let mut page = room;
    let texture = if ui.is_rect_visible(rect) { thumbnail(app, ui, path) } else { None };
    if let Some(tex) = &texture {
        page = fitted(room, tex.size_vec2());
    }
    ui.painter().add(egui::Shadow { offset: [0, 1], blur: 6, spread: 0, color: t.shadow }.as_shape(page, 2));
    match texture {
        Some(tex) => {
            // A page is white whatever the theme, as in the PDF pane.
            ui.painter().rect_filled(page, 2, egui::Color32::WHITE);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            ui.painter().image(tex.id(), page, uv, egui::Color32::WHITE);
        }
        // No PDF yet: a page in the theme's colours, not a white block in the dark theme.
        None => {
            ui.painter().rect_filled(page, 2, t.surface);
            ui.painter().rect_stroke(page, 2, t.hairline(), egui::StrokeKind::Inside);
            icons::paint(ui, page, "file-text", 28.0, t.text_muted);
        }
    }
    if entry.live {
        live_mark(ui, t, page.right_bottom() - vec2(17.0, 17.0), 13.0);
    }
    let text_top = room.bottom() + 10.0;
    let color = if exists { t.text } else { t.text_muted };
    // Two lines at most (the whole name is the card's label), and the place below them.
    let mut job = egui::text::LayoutJob::simple(name, t.strong(), color, CARD.x - 24.0);
    job.wrap.max_rows = 2;
    let name_galley = ui.painter().layout_job(job);
    let below_top = text_top + name_galley.size().y + 2.0;
    ui.painter().galley(egui::pos2(rect.left() + 12.0, text_top), name_galley, color);
    let below = if exists { entry.place.clone() } else { tl!("Folder not found").to_owned() };
    let below_color = if exists { t.text_muted } else { t.error };
    let mut job = egui::text::LayoutJob::simple_singleline(below, t.small(), below_color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(CARD.x - 24.0);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(egui::pos2(rect.left() + 12.0, below_top), galley, below_color);
    widgets::focus_ring(ui, t, &r, rect, t.corner_large());
    // Remove from the list: a small button on the card's corner, shown on hover.
    let close = egui::Rect::from_center_size(rect.right_top() + vec2(-16.0, 16.0), vec2(22.0, 22.0));
    let c = ui.interact(close, ui.scope_id().with(("forget", path)), Sense::click());
    let (forget, forget_label) = forget_words(in_browser);
    c.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{forget_label} {label}")));
    if hovered || c.hovered() || !exists {
        ui.painter().circle_filled(close.center(), 11.0, if c.hovered() { blend(t.raised, t.pressed) } else { t.raised });
        ui.painter().circle_stroke(close.center(), 11.0, t.hairline());
        icons::paint(ui, close, "x", 13.0, t.text_muted);
    }
    let c = c.on_hover_text(forget);
    let r = r.on_hover_text(path);
    if c.clicked() {
        return Some(CardAction::Forget(path.to_owned()));
    }
    if r.clicked() { Some(CardAction::Open(path.to_owned())) } else { None }
}

/// The mark of a project shared live, on its page's corner: people, on a disc (#257). The card's
/// or the row's words say it too.
fn live_mark(ui: &egui::Ui, t: &Tokens, center: egui::Pos2, radius: f32) {
    ui.painter().circle_filled(center, radius, t.accent);
    ui.painter().circle_stroke(center, radius, egui::Stroke::new(1.5, t.surface));
    icons::paint(ui, egui::Rect::from_center_size(center, egui::Vec2::splat(2.0 * radius)), "people", 1.25 * radius, t.on_accent);
}

/// The largest rectangle of `size`'s proportions in `room`, centred in it.
pub(crate) fn fitted(room: egui::Rect, size: egui::Vec2) -> egui::Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return room;
    }
    let scale = (room.width() / size.x).min(room.height() / size.y);
    egui::Rect::from_center_size(room.center(), size * scale)
}

/// The folder holding `path`, with the home folder written as `~`.
fn home_parent(path: &std::path::Path) -> String {
    let parent = path.parent().map(|d| d.display().to_string()).unwrap_or_default();
    match std::env::var("HOME").ok().filter(|h| !h.is_empty()) {
        Some(home) if parent == home => "~".to_owned(),
        Some(home) if parent.starts_with(&format!("{home}/")) => format!("~{}", &parent[home.len()..]),
        _ => parent,
    }
}
