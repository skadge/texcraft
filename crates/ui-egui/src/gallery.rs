//! The New Project gallery (docs/ROADMAP.md): a blank project, or one of the
//! publishers' templates, in three tabs (articles, presentations, other documents) by category and
//! search, each card showing the template's first page, with its source and licence shown before
//! it is used. A template that is not kept yet is downloaded on a background thread (the
//! window never waits), then copied into the chosen folder by `project.from_template`. In the browser
//! the shell fetches it from the web build's own site ([`App::take_template_requests`]), and the
//! project is made in the browser's library under a name the user gives.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use egui::{Align, Layout, RichText, Sense, vec2};
use serde_json::json;
use texcraft_templates::{Catalog, Kind, Template};

use crate::dialogs::Next;
use crate::picks::Pick;
use crate::theme::{Tokens, blend};
use crate::{App, icons, widgets};

const CATEGORIES: &[(&str, &str, &str)] = &[
    ("", tn!("All"), "list"),
    ("journal", tn!("Journals"), "book-open"),
    ("conference", tn!("Conferences"), "file-text"),
    ("cv", tn!("CVs"), "file-code"),
    ("poster", tn!("Posters"), "image"),
    ("report", tn!("Reports"), "file-text"),
    ("thesis", tn!("Theses"), "book-open"),
    ("slides", tn!("Slides"), "columns-2"),
    ("letter", tn!("Letters"), "pencil"),
];

/// The tabs: the templates of each kind, its name, and a shorter one for a phone's width.
const TABS: &[(Kind, &str, &str)] = &[
    (Kind::Article, tn!("Article templates"), tn!("Articles")),
    (Kind::Presentation, tn!("Presentation templates"), tn!("Presentations")),
    (Kind::Other, tn!("Other documents"), tn!("Other")),
];

/// The kind of the templates tab `i` shows.
fn kind_of(tab: usize) -> Kind {
    TABS.get(tab).map_or(Kind::Article, |(kind, _, _)| *kind)
}

/// A download running on its own thread: one template, or every one.
pub(crate) struct Job {
    rx: Receiver<Result<String, String>>,
    /// What to do when it has finished: `project.from_template` with these parameters, or nothing.
    then: Option<serde_json::Value>,
    pub label: String,
}

/// The gallery's state while it is open.
#[derive(Default)]
pub(crate) struct Gallery {
    pub open: bool,
    /// The tab shown (of [`TABS`]): articles at first.
    tab: usize,
    category: usize,
    search: String,
    pub selected: Option<String>,
    /// The second step, where the project is kept, once a template was chosen.
    pub place_step: Option<Box<crate::where_step::WhereStep>>,
    /// The second step as Back left it: Create Project… on the same template returns to it.
    pub left_step: Option<Box<crate::where_step::WhereStep>>,
    /// Create Project… gets the keyboard next frame (back from the second step).
    pub focus_create: bool,
    pub job: Option<Job>,
    pub error: Option<String>,
    /// The template a folder is being picked for.
    pub pending: Option<String>,
    /// Focus goes to the search box on the next frame (when the gallery opens).
    focus_search: bool,
    /// In the browser: the templates the shell is asked to fetch, and where to say it did.
    requests: Vec<String>,
    fetched: Option<Sender<Result<String, String>>>,
}

fn icon_for(category: &str) -> &'static str {
    CATEGORIES.iter().find(|(c, _, _)| *c == category).map_or("file-text", |(_, _, icon)| icon)
}

impl App {
    /// Opens the gallery (File › New Project from Template, the start page's New Project).
    pub(crate) fn open_gallery(&mut self) {
        self.gallery.open = true;
        self.gallery.place_step = None;
        self.gallery.left_step = None;
        self.gallery.error = None;
        self.gallery.focus_search = true;
    }

    /// Whether template `t` can be used without downloading it.
    pub(crate) fn template_kept(&self, t: &Template) -> bool {
        self.session.has_template(&t.id) || t.is_builtin() || self.session.template_store().is_some_and(|s| s.kept(t).is_some())
    }

    /// The templates to fetch for the browser's page (the shell's work), oldest first; each is
    /// answered with [`App::template_fetched`].
    pub fn take_template_requests(&mut self) -> Vec<String> {
        std::mem::take(&mut self.gallery.requests)
    }

    /// The files of template `id` (project paths and bytes), or why they could not be fetched.
    pub fn template_fetched(&mut self, id: String, files: Result<Vec<(String, Vec<u8>)>, String>) {
        let result = files.map(|files| {
            self.session.keep_template(id.clone(), files);
            id
        });
        if let Some(tx) = &self.gallery.fetched {
            let _ = tx.send(result);
        }
    }

    /// Starts downloading `ids` on a thread; `then` creates a project from the first when done.
    pub(crate) fn start_download(&mut self, ids: Vec<String>, then: Option<serde_json::Value>, label: String) {
        if self.session.library().is_some() {
            // The browser: the shell fetches them.
            let (tx, rx) = channel();
            self.gallery.requests.extend(ids);
            self.gallery.fetched = Some(tx);
            self.gallery.job = Some(Job { rx, then, label });
            return;
        }
        let Some(store) = self.session.template_store().cloned() else {
            self.gallery.error = Some(tl!("This build of TeXCraft has no folder to keep templates in.").to_owned());
            return;
        };
        let (tx, rx) = channel();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new().name("texcraft-templates".to_owned()).spawn(move || {
            let result = (|| -> Result<String, String> {
                let catalog = Catalog::builtin().map_err(|e| e.to_string())?;
                for id in &ids {
                    let template = catalog.find(id).map_err(|e| e.to_string())?;
                    store.fetch(template).map_err(|e| e.to_string())?;
                }
                Ok(ids.join(", "))
            })();
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        match spawned {
            Ok(_) => self.gallery.job = Some(Job { rx, then, label }),
            Err(e) => self.gallery.error = Some(e.to_string()),
        }
    }

    /// Starts a project from template `id`: the second step asks where it is kept.
    pub(crate) fn create_from_template(&mut self, id: String) {
        if self.gallery.job.is_some() {
            return;
        }
        crate::where_step::open(self, id);
    }

    /// Makes the project with `project.from_template`'s `params`: the second step's, or the
    /// example's folder or name.
    pub(crate) fn make_from_template(&mut self, params: serde_json::Value) {
        if self.gallery.place_step.is_some() {
            crate::where_step::run(self, params);
        } else if self.run("project.from_template", params).is_some() {
            self.template_project_opened();
        } else {
            self.gallery.error = self.view.status.take().map(|(m, _)| m);
        }
    }

    /// The example project: asks for a new or empty folder (or, in the browser, a name), then
    /// downloads it if it is not kept yet and opens the project made from it.
    fn create_example(&mut self, id: String) {
        if self.gallery.job.is_some() {
            return;
        }
        self.gallery.error = None;
        self.gallery.place_step = None;
        if self.session.library().is_some() {
            // The browser: fetched first if it is not yet, then named.
            let kept = Catalog::builtin().ok().and_then(|c| c.find(&id).ok().map(|t| self.template_kept(t))).unwrap_or(false);
            if kept {
                self.ask_template_project_name(id);
            } else {
                self.gallery.pending = Some(id.clone());
                self.start_download(vec![id], None, tl!("Fetching the template…").to_owned());
            }
        } else if self.native_pickers {
            self.gallery.pending = Some(id);
            self.request_pick(Pick::TemplateFolder);
        } else {
            // Without pickers the folder is typed, and the template is copied (and downloaded
            // where downloads exist) by the command itself.
            let prompt = crate::dialogs::Prompt {
                title: tl!("Open the Example Project"),
                label: tl!("A new or empty folder for the project"),
                value: String::new(),
                action: tl!("Create"),
                command: "project.from_template",
                params: Box::new(move |v| json!({"template": id, "folder": v})),
                focus: true,
            };
            self.gallery.open = false;
            self.view.dialog = Some(crate::dialogs::Dialog::Prompt(prompt));
        }
    }

    /// `help.example`: the example project, made as a template's project is (in a folder the
    /// user picks, or in the browser under a name).
    pub(crate) fn open_example(&mut self) {
        let example = Catalog::builtin().ok().and_then(|c| c.templates().iter().find(|t| t.is_example()).map(|t| t.id.clone()));
        match example {
            Some(id) => self.create_example(id),
            None => self.view.status = Some((tl!("This build has no example project.").to_owned(), true)),
        }
    }

    /// Asks for the name of the project of the browser's library made from template `id`.
    fn ask_template_project_name(&mut self, id: String) {
        // The example gets a name to accept as it is.
        let example = Catalog::builtin().ok().and_then(|c| c.find(&id).ok().map(Template::is_example)).unwrap_or(false);
        let prompt = crate::dialogs::Prompt {
            title: if example { tl!("Open the Example Project") } else { tl!("New Project from Template") },
            label: tl!("A name for the project, kept in this browser"),
            value: if example { tl!("Example paper").to_owned() } else { String::new() },
            action: tl!("Create"),
            command: "project.from_template",
            params: Box::new(move |v| json!({"template": id, "folder": v})),
            focus: true,
        };
        self.gallery.open = false;
        self.view.dialog = Some(crate::dialogs::Dialog::Prompt(prompt));
    }

    /// A project made from a template was opened: the editor shows it.
    pub(crate) fn template_project_opened(&mut self) {
        self.gallery.open = false;
        self.gallery.place_step = None;
        self.gallery.left_step = None;
        self.start = false;
        self.remember_project();
        self.pdf = crate::pdf_view::PdfView::default();
        self.view.last_edit = Some(0.0);
    }

    /// The folder for `template`'s project was chosen.
    pub(crate) fn template_folder_chosen(&mut self, folder: String) {
        let Some(id) = self.gallery.pending.take() else { return };
        let label = tl!("Downloading the template from TeX Live…").to_owned();
        self.start_download(vec![id.clone()], Some(json!({"template": id, "folder": folder})), label);
    }

    /// Checks the running download, each frame.
    pub(crate) fn poll_gallery(&mut self) {
        let Some(job) = &self.gallery.job else { return };
        let result = match job.rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(tl!("The download stopped unexpectedly.").to_owned()),
        };
        let then = self.gallery.job.take().and_then(|j| j.then);
        match (result, then) {
            (Err(e), _) => {
                // Shown in the gallery, and in the status bar when the gallery is closed.
                self.view.status = Some((e.clone(), true));
                self.gallery.error = Some(e);
            }
            (Ok(_), Some(params)) => self.make_from_template(params),
            (Ok(_), None) => {
                // The browser: the fetched template is named next.
                if self.session.library().is_some()
                    && let Some(id) = self.gallery.pending.take()
                {
                    self.ask_template_project_name(id);
                }
            }
        }
    }
}

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    if !app.gallery.open {
        return;
    }
    if app.gallery.place_step.is_some() {
        crate::where_step::show(app, ctx);
        return;
    }
    let t = app.tokens;
    let catalog = Catalog::builtin().ok();
    // The example project is offered on the start page and in the Help menu, not as a template.
    let all: Vec<Template> = catalog.map(|c| c.templates().iter().filter(|t| !t.is_example()).cloned().collect()).unwrap_or_default();
    let kind = kind_of(app.gallery.tab);
    let templates: Vec<Template> = all.iter().filter(|t| t.kind == kind).cloned().collect();
    let kept_ids: Vec<String> =
        Catalog::builtin().map(|c| c.templates().iter().filter(|t| app.template_kept(t)).map(|t| t.id.clone()).collect()).unwrap_or_default();
    let kept = |t: &Template| kept_ids.contains(&t.id);
    let mut close = false;
    let mut create: Option<String> = None;
    let mut blank = false;
    let narrow = crate::sheet::narrow(ctx, &t);
    let listing = Listing { templates: &templates, all: &all, kept: &kept };
    let modal = crate::sheet::show(ctx, &t, "texcraft-gallery", 866.0, crate::sheet::Leave::Close, |ui| {
        // Four cards and their gaps beside the categories, with no leftover strip.
        if narrow {
            // A phone: the search and the categories above the cards, which make one column.
            crate::dialogs::title(ui, &t, tl!("New Project"));
            search(app, ui, f32::INFINITY);
            ui.add_space(t.unit * 2.0);
            tabs(app, ui, &t, true);
            ui.add_space(t.unit * 2.0);
            let (_, label, _) = CATEGORIES.get(app.gallery.category).copied().unwrap_or(("", "", ""));
            let combo = crate::combo::ComboBox::from_id_salt("gallery-category")
                .width(ui.available_width())
                .selected_text(crate::i18n::t(label))
                .show_ui(ui, |ui| {
                    for (i, (key, label, _)) in CATEGORIES.iter().enumerate() {
                        let count = templates.iter().filter(|t| key.is_empty() || t.category == *key).count();
                        if count > 0 || key.is_empty() {
                            let text = format!("{} ({count})", crate::i18n::t(label));
                            if ui.selectable_label(app.gallery.category == i, text).clicked() {
                                app.gallery.category = i;
                            }
                        }
                    }
                });
            let _ = combo.response.accessible_name(tl!("Category"));
            ui.add_space(t.unit * 3.0);
            cards(app, ui, &t, &listing, &mut blank, None);
            ui.add_space(t.unit * 3.0);
            details(app, ui, &t, &listing, &mut create);
            return;
        }
        close = crate::dialogs::header(ui, &t, tl!("New Project"), None, true, |ui| search(app, ui, 280.0)).close;
        tabs(app, ui, &t, false);
        ui.add_space(t.unit * 3.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(170.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                for (i, (key, label, icon)) in CATEGORIES.iter().enumerate() {
                    let count = templates.iter().filter(|t| key.is_empty() || t.category == *key).count();
                    if count == 0 && !key.is_empty() {
                        continue;
                    }
                    let tag = count.to_string();
                    let row = widgets::Row {
                        depth: 0,
                        icon,
                        label: crate::i18n::t(label),
                        selected: app.gallery.category == i,
                        disclosure: None,
                        tag: Some(&tag),
                        icon_color: None,
                        muted: false,
                        italic: false,
                    };
                    if widgets::row(ui, &t, &row).clicked() {
                        app.gallery.category = i;
                    }
                }
            });
            ui.add_space(t.unit * 3.0);
            ui.vertical(|ui| {
                cards(app, ui, &t, &listing, &mut blank, Some(560.0));
                ui.add_space(t.unit * 3.0);
                widgets::hairline(ui, &t);
                ui.add_space(t.unit * 2.0);
                details(app, ui, &t, &listing, &mut create);
            });
        });
    });
    // While a download runs the gallery stays open, showing its progress.
    if (modal.close || close) && app.gallery.job.is_none() {
        app.gallery.open = false;
    }
    if blank {
        app.gallery.open = false;
        app.guard(Next::NewProject);
    }
    if let Some(id) = create {
        app.create_from_template(id);
    }
}

/// The templates the gallery offers, and what it says of each.
#[derive(Clone, Copy)]
struct Listing<'a> {
    /// Those of the tab shown.
    templates: &'a [Template],
    /// Those of every tab, for a search that finds nothing in this one.
    all: &'a [Template],
    kept: &'a dyn Fn(&Template) -> bool,
}

/// The tabs above the categories; on a phone (`short`) with their shorter names. A tab whose
/// templates lack the category chosen shows them all.
fn tabs(app: &mut App, ui: &mut egui::Ui, t: &Tokens, short: bool) {
    let labels: Vec<&str> = TABS.iter().map(|(_, long, brief)| crate::i18n::t(if short { brief } else { long })).collect();
    if let Some(i) = widgets::tab_bar(ui, t, "gallery-tabs", tl!("Kind of document"), &labels, app.gallery.tab) {
        app.gallery.tab = i;
        let (category, _, _) = CATEGORIES.get(app.gallery.category).copied().unwrap_or(("", "", ""));
        let has = Catalog::builtin().is_ok_and(|c| c.templates().iter().any(|t| t.kind == kind_of(i) && !t.is_example() && t.category == category));
        if !has {
            app.gallery.category = 0;
        }
    }
}

/// Whether `t` is one a search for `needle` (in lower case) finds.
fn matches(t: &Template, needle: &str) -> bool {
    needle.is_empty()
        || [&t.title, &crate::i18n::msg(&t.title), &t.publisher, &t.source_text(), &t.id].iter().any(|s| s.to_lowercase().contains(needle))
}

/// The search field, `width` wide.
fn search(app: &mut App, ui: &mut egui::Ui, width: f32) {
    let edit = ui.add(egui::TextEdit::singleline(&mut app.gallery.search).hint_text(tl!("Search by title, publisher or class")).desired_width(width));
    if std::mem::take(&mut app.gallery.focus_search) {
        edit.request_focus();
    }
    let _ = edit.accessible_name(tl!("Search templates"));
}

/// The templates of the chosen category that match the search, as cards (in a scrolled area at
/// most `height` tall, when given), the blank project first.
fn cards(app: &mut App, ui: &mut egui::Ui, t: &Tokens, listing: &Listing<'_>, blank: &mut bool, height: Option<f32>) {
    let Listing { templates, all, kept } = *listing;
    let (category, _, _) = CATEGORIES.get(app.gallery.category).copied().unwrap_or(("", "", ""));
    let needle = app.gallery.search.to_lowercase();
    let shown: Vec<&Template> = templates.iter().filter(|t| category.is_empty() || t.category == category).filter(|t| matches(t, &needle)).collect();
    // One picture height for the cards shown, so the grid's rows align: that of their usual shape
    // (portrait pages for papers, 16:9 for slides).
    let picture_height = picture_height(&shown);
    let mut add = |ui: &mut egui::Ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 12.0);
            if category.is_empty() && needle.is_empty() && blank_card(ui, t, card_size(ui, picture_height)) {
                *blank = true;
            }
            for template in &shown {
                let selected = app.gallery.selected.as_deref() == Some(template.id.as_str());
                if card(ui, t, template, Some(selected), kept(template), picture_height) {
                    app.gallery.selected = Some(template.id.clone());
                }
            }
        });
        if shown.is_empty() {
            // A search that finds templates in the other tabs says which.
            let elsewhere: Vec<String> = TABS
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != app.gallery.tab)
                .filter_map(|(_, (kind, label, _))| {
                    let n = all.iter().filter(|t| t.kind == *kind && matches(t, &needle)).count();
                    (n > 0 && !needle.is_empty()).then(|| format!("{} ({n})", crate::i18n::t(label)))
                })
                .collect();
            let text = if elsewhere.is_empty() {
                tl!("No template matches.").to_owned()
            } else {
                tl!("No template here matches; some in other tabs do: {tabs}.").replace("{tabs}", &elsewhere.join(", "))
            };
            ui.label(RichText::new(text).color(t.text_muted));
        }
    };
    match height {
        Some(height) => {
            // Two rows of slides; a row and a half of pages, which shows there are more.
            let rows = 2.0 * card_size(ui, picture_height).y + 12.0;
            egui::ScrollArea::vertical().max_height(height.min(rows)).auto_shrink([false, true]).show(ui, |ui| add(ui));
        }
        None => add(ui),
    }
}

/// The details of the selected template, and Create.
fn details(app: &mut App, ui: &mut egui::Ui, t: &Tokens, listing: &Listing<'_>, create: &mut Option<String>) {
    let Listing { templates, kept, .. } = *listing;
    let selected = app.gallery.selected.as_ref().and_then(|id| templates.iter().find(|t| &t.id == id));
    let sheet = crate::sheet::in_sheet(ui);
    let body = |ui: &mut egui::Ui| {
        ui.set_min_height(56.0);
        match selected {
            None => {
                ui.label(RichText::new(tl!("Choose a template to see where it comes from and its licence.")).color(t.text_muted));
            }
            Some(template) => {
                ui.vertical(|ui| {
                    ui.label(RichText::new(crate::i18n::msg(&template.title)).font(t.strong()));
                    if !template.description.is_empty() {
                        ui.label(RichText::new(crate::i18n::msg(&template.description)).color(t.text_muted));
                    }
                    let where_ = tl!("{publisher} · from the {source} · {licence}")
                        .replace("{publisher}", &template.publisher)
                        .replace("{source}", &template.source_text())
                        .replace("{licence}", &licence_words(&template.licence));
                    ui.label(RichText::new(where_).font(t.small()).color(t.text_muted));
                    let state = state(kept(template), app.session.library().is_some());
                    ui.label(RichText::new(state).font(t.small()).color(t.text_muted));
                });
            }
        }
        if !sheet {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| create_button(app, ui, t, selected, create));
        }
    };
    // On a phone's sheet the details go under each other, and Create to its bottom bar.
    if sheet {
        ui.vertical(body);
        crate::dialogs::actions(ui, |ui| create_button(app, ui, t, selected, create));
    } else {
        ui.horizontal(body);
    }
    if let Some(error) = &app.gallery.error {
        ui.colored_label(t.error, crate::i18n::msg(error));
    }
}

/// Create, or the download's progress while one runs.
fn create_button(app: &mut App, ui: &mut egui::Ui, t: &Tokens, selected: Option<&Template>, create: &mut Option<String>) {
    if let Some(job) = &app.gallery.job {
        ui.label(RichText::new(&job.label).color(t.text_muted));
        let (rect, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
        widgets::spinner(ui, rect.center(), 6.0, t.accent);
        return;
    }
    let r = crate::dialogs::primary(ui, t, tl!("Create Project…"), selected.is_some(), false);
    if app.gallery.focus_create && selected.is_some() {
        app.gallery.focus_create = false;
        r.request_focus();
    }
    if r.clicked() {
        *create = selected.map(|t| t.id.clone());
    }
}

/// A card's width, and its picture's.
const CARD_WIDTH: f32 = 168.0;
const PICTURE_WIDTH: f32 = CARD_WIDTH - 16.0;
/// The tallest picture: a portrait page (A4 at this height is 127 wide).
pub(crate) const PICTURE_HEIGHT: f32 = 180.0;
/// A card's height under its picture: its title, two lines at most. What it is for, who it is from,
/// its licence and its state are shown under the cards once it is chosen, and said to screen readers.
const TEXT_HEIGHT: f32 = 60.0;

/// A card with the tallest picture (the start page's, which mixes pages and slides).
pub(crate) const CARD: egui::Vec2 = egui::vec2(CARD_WIDTH, 8.0 + PICTURE_HEIGHT + TEXT_HEIGHT);

/// The width and height of a PNG, from its header.
fn png_size(bytes: &[u8]) -> Option<(f32, f32)> {
    let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    (w > 0 && h > 0).then_some((w as f32, h as f32))
}

/// The height of `template`'s picture at the card's width (at most [`PICTURE_HEIGHT`]).
fn natural_height(template: &Template) -> f32 {
    let page = |bytes: Option<&[u8]>| bytes.and_then(png_size).map(|(w, h)| PICTURE_WIDTH * h / w);
    match (page(template.thumbnail()), page(template.preview())) {
        // Slides: the first and a page from inside, one under the other.
        (Some(first), Some(inside)) => (first + PAGE_GAP + inside).min(PICTURE_HEIGHT),
        (Some(first), None) => first.min(PICTURE_HEIGHT),
        _ => PICTURE_HEIGHT,
    }
}

/// The space between a template's two pages, when it shows two.
const PAGE_GAP: f32 = 6.0;

/// The picture height of a row of `templates`' cards: the one most of them have (the taller of
/// two as common), so a slide among papers is shown smaller but whole, and a poster among slides
/// too.
fn picture_height(templates: &[&Template]) -> f32 {
    let heights: Vec<f32> = templates.iter().map(|t| natural_height(t).round()).collect();
    let common = |h: f32| heights.iter().filter(|x| (**x - h).abs() < 1.0).count();
    heights.iter().copied().max_by(|a, b| common(*a).cmp(&common(*b)).then(a.total_cmp(b))).unwrap_or(PICTURE_HEIGHT)
}

/// Template `template`'s thumbnail as a texture (with `preview`, its page from inside), decoded
/// the first time it is shown; none when it has none (or it does not decode).
fn thumbnail(ui: &egui::Ui, template: &Template, preview: bool) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(("template-thumbnail", &template.id, preview));
    if let Some(texture) = ui.ctx().data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return texture;
    }
    let bytes = if preview { template.preview() } else { template.thumbnail() };
    let name = if preview { format!("template-{}-preview", template.id) } else { format!("template-{}", template.id) };
    let texture = bytes.and_then(decode).map(|image| ui.ctx().load_texture(name, image, egui::TextureOptions::LINEAR));
    ui.ctx().data_mut(|d| d.insert_temp(id, texture.clone()));
    texture
}

/// A PNG's pixels (8-bit RGB or RGBA, as `cargo xtask template-thumbnails` writes them).
fn decode(png_bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png_bytes)).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let size = [info.width as usize, info.height as usize];
    let bytes = buf.get(..info.buffer_size())?;
    match (info.color_type, info.bit_depth) {
        (png::ColorType::Rgb, png::BitDepth::Eight) => Some(egui::ColorImage::from_rgb(size, bytes)),
        (png::ColorType::Rgba, png::BitDepth::Eight) => Some(egui::ColorImage::from_rgba_unmultiplied(size, bytes)),
        _ => None,
    }
}

/// Paints `template`'s pages in `rect`, each whole at its own shape (never cut or stretched),
/// centred: its thumbnail, and under it its page from inside when it has one (slides). Without a
/// thumbnail, the category's icon on a tinted ground.
fn picture(ui: &egui::Ui, t: &Tokens, template: &Template, rect: egui::Rect) {
    match (thumbnail(ui, template, false), thumbnail(ui, template, true)) {
        (Some(first), Some(inside)) => {
            let half = (rect.height() - PAGE_GAP) / 2.0;
            let top = egui::Rect::from_min_size(rect.min, vec2(rect.width(), half));
            let bottom = egui::Rect::from_min_size(rect.min + vec2(0.0, half + PAGE_GAP), vec2(rect.width(), half));
            page(ui, t, &first, top);
            page(ui, t, &inside, bottom);
        }
        (first, _) => page_or_icon(ui, t, template, first, rect),
    }
}

/// One page of `template` in `rect`, or the category's icon without one.
fn page_or_icon(ui: &egui::Ui, t: &Tokens, template: &Template, texture: Option<egui::TextureHandle>, rect: egui::Rect) {
    let corner = t.corner();
    match texture {
        Some(texture) => page(ui, t, &texture, rect),
        None => {
            ui.painter().rect_filled(rect, corner, blend(t.surface, t.accent_soft));
            icons::paint(ui, egui::Rect::from_center_size(rect.center(), vec2(28.0, 28.0)), icon_for(&template.category), 26.0, t.accent);
            ui.painter().rect_stroke(rect, corner, t.hairline(), egui::StrokeKind::Inside);
        }
    }
}

/// A page's picture in `rect`, whole at its own shape, centred.
fn page(ui: &egui::Ui, t: &Tokens, texture: &egui::TextureHandle, rect: egui::Rect) {
    let corner = t.corner();
    let [w, h] = texture.size().map(|v| v as f32);
    let scale = (rect.width() / w).min(rect.height() / h);
    let at = egui::Rect::from_center_size(rect.center(), vec2(w * scale, h * scale));
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().add(egui::epaint::RectShape::filled(at, corner, egui::Color32::WHITE).with_texture(texture.id(), uv));
    ui.painter().rect_stroke(at, corner, t.hairline(), egui::StrokeKind::Inside);
}

/// Whether the template is ready, or where it comes from when the project is made.
fn state(kept: bool, in_browser: bool) -> &'static str {
    match (kept, in_browser) {
        (true, false) => tl!("Downloaded: available offline."),
        (true, true) => tl!("Fetched: ready to use."),
        (false, false) => tl!("Downloaded from TeX Live when you create the project."),
        (false, true) => tl!("Fetched from TeXCraft's site when you create the project."),
    }
}

/// A card's short state, said to screen readers: ready without a download, or downloaded when used.
fn short_state(kept: bool) -> &'static str {
    if kept { tl!("Ready offline") } else { tl!("Downloads when used") }
}

/// A licence in words, for people who do not read SPDX ids (the id is shown on hover).
pub(crate) fn licence_words(id: &str) -> String {
    if id == "CC0-1.0" {
        tl!("Free to use (public domain)").to_owned()
    } else if id.starts_with("LPPL") {
        tl!("Free to use (LPPL)").to_owned()
    } else if id == "MIT" {
        tl!("Free to use (MIT)").to_owned()
    } else {
        tl!("Licence: {licence}").replace("{licence}", id)
    }
}

/// Who a template is from: the publisher, or "Built in" for TeXCraft's own.
fn publisher(template: &Template) -> String {
    if template.is_builtin() { tl!("Built in").to_owned() } else { template.publisher.clone() }
}

/// The size of a card whose picture is `picture_height` tall: on a phone's sheet as wide as the
/// sheet, so the cards make one column.
pub(crate) fn card_size(ui: &egui::Ui, picture_height: f32) -> egui::Vec2 {
    let height = 8.0 + picture_height + TEXT_HEIGHT;
    if crate::sheet::in_sheet(ui) { vec2(ui.available_width().max(CARD_WIDTH), height) } else { vec2(CARD_WIDTH, height) }
}

/// Draws `text` from `y` in `rows` lines at most, `width` wide; returns where the next line starts.
fn text_block(ui: &egui::Ui, text: &str, font: egui::FontId, color: egui::Color32, at: egui::Pos2, width: f32, rows: usize) -> f32 {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width);
    job.wrap.max_rows = rows;
    let galley = ui.painter().layout_job(job);
    let h = galley.size().y;
    ui.painter().galley(at, galley, color);
    at.y + h
}

/// A template's card: its page (`picture_height` tall) and its title; what it is for, who it is
/// from, its licence and whether it is ready offline are its accessible description. A template with a page from inside (slides)
/// shows it under its first. Returns whether it was clicked.
pub(crate) fn card(ui: &mut egui::Ui, t: &Tokens, template: &Template, choice: Option<bool>, kept: bool, picture_height: f32) -> bool {
    let size = card_size(ui, picture_height);
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    // The catalogue's titles and descriptions are English, shown through the catalogs' `@msg` rows.
    let title = crate::i18n::msg(&template.title);
    let description = crate::i18n::msg(&template.description);
    let from = publisher(template);
    let licence = licence_words(&template.licence);
    let short = short_state(kept);
    // In the gallery a choice among the cards, selected or not (not a button pressed or not); on
    // the start page a button that starts the project.
    match choice {
        Some(selected) => crate::widgets::item_info(&r, egui::Role::ListBoxOption, true, selected, &title),
        None => r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &title)),
    }
    let selected = choice.unwrap_or(false);
    let inside = if template.preview().is_some() { tl!("Its picture shows its first page and, under it, a page from inside") } else { "" };
    let said = [description.as_str(), &from, &licence, short, inside].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(". ");
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_description(said));
    let base = if selected { blend(t.surface, t.accent_soft) } else { t.surface };
    let fill = if r.hovered() { blend(base, t.hover) } else { base };
    ui.painter().rect_filled(rect, t.corner_large(), fill);
    let stroke = if selected { egui::Stroke::new(2.0, t.accent) } else { t.hairline() };
    ui.painter().rect_stroke(rect, t.corner_large(), stroke, egui::StrokeKind::Inside);
    let left = rect.left() + 12.0;
    let width = size.x - 24.0;
    // As on the desktop's cards, also on a phone's wider ones.
    let picture_rect = egui::Rect::from_min_size(rect.min + vec2(8.0, 8.0), vec2(PICTURE_WIDTH, picture_height));
    picture(ui, t, template, picture_rect);
    text_block(ui, &title, t.strong(), t.text, egui::pos2(left, picture_rect.bottom() + 8.0), width, 2);
    widgets::focus_ring(ui, t, &r, rect, t.corner_large());
    r.clicked()
}

/// The blank project's card, `size` as the cards beside it; returns whether it was clicked.
pub(crate) fn blank_card(ui: &mut egui::Ui, t: &Tokens, size: egui::Vec2) -> bool {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tl!("Blank project")));
    let fill = if r.hovered() { blend(t.surface, t.hover) } else { t.surface };
    ui.painter().rect_filled(rect, t.corner_large(), fill);
    ui.painter().rect_stroke(rect, t.corner_large(), egui::Stroke::new(1.0, t.control_border), egui::StrokeKind::Inside);
    icons::paint(ui, egui::Rect::from_center_size(rect.center() - vec2(0.0, 14.0), vec2(28.0, 28.0)), "file-plus", 26.0, t.text_muted);
    ui.painter().text(rect.center() + vec2(0.0, 20.0), egui::Align2::CENTER_CENTER, tl!("Blank project"), t.strong(), t.text);
    widgets::focus_ring(ui, t, &r, rect, t.corner_large());
    r.clicked()
}
