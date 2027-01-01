//! The Settings dialog: a sidebar of pages grouped by what they are about, the page shown with
//! its title, a line saying what it holds, and its settings in sections that fold, each setting
//! a row of a two-column form (its name, then its control with its explanation under it). Each
//! change applies at once and is kept in the preferences; engine settings change through engine
//! commands. The search finds settings in every page.

use egui::{Align, Color32, Layout, RichText, vec2};
use serde_json::json;
use texcraft_engine::{Engine, Output, PdfX};

use crate::dialogs::Dialog;
use crate::i18n::trn;
use crate::prefs::ThemePref;
use crate::theme::Tokens;
use crate::{App, widgets};

/// A page of Settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Page {
    General,
    Collaborators,
    Appearance,
    Keyboard,
    Shortcuts,
    Editor,
    Ai,
    Building,
    Accounts,
}

/// A page's row in the sidebar.
struct PageInfo {
    page: Page,
    /// Its name, in English the key `{"tab": …}` chooses it by (in lower case).
    label: &'static str,
    icon: &'static str,
    /// The group of pages it is listed under.
    group: &'static str,
    /// What it holds, in a line under its title.
    about: &'static str,
}

/// The pages, in the sidebar's order (`App::view.settings_tab` indexes them).
const PAGES: &[PageInfo] = &[
    PageInfo {
        page: Page::General,
        label: tn!("General"),
        icon: "user",
        group: tn!("You"),
        about: tn!("Your name and email, which comments, versions and live sessions carry, and your key."),
    },
    PageInfo {
        page: Page::Collaborators,
        label: tn!("Collaborators"),
        icon: "people",
        group: tn!("You"),
        about: tn!("The people you work with, by their user names on GitLab, GitHub and others, to invite them again."),
    },
    PageInfo {
        page: Page::Appearance,
        label: tn!("Appearance"),
        icon: "eye",
        group: tn!("Interface"),
        about: tn!("Theme, colour, language, and what shows at startup."),
    },
    PageInfo {
        page: Page::Keyboard,
        label: tn!("Keyboard"),
        icon: "text-cursor-input",
        group: tn!("Interface"),
        about: tn!("The editor's keys, and the shortcut of every command."),
    },
    PageInfo { page: Page::Shortcuts, label: tn!("Shortcuts"), icon: "list", group: tn!("Interface"), about: tn!("Keys for each command.") },
    PageInfo {
        page: Page::Editor,
        label: tn!("Editor"),
        icon: "pencil",
        group: tn!("Writing"),
        about: tn!("The source and the formatted view, typing, spelling and grammar."),
    },
    PageInfo {
        page: Page::Ai,
        label: tn!("AI"),
        icon: crate::ai::ICON,
        group: tn!("Writing"),
        about: tn!("The model that suggests and checks, and what it may read."),
    },
    PageInfo {
        page: Page::Building,
        label: tn!("Building"),
        icon: "play",
        group: tn!("Projects"),
        about: tn!("How the PDF is built, and where builds look for files."),
    },
    PageInfo {
        page: Page::Accounts,
        label: tn!("Accounts"),
        icon: "link",
        group: tn!("Projects"),
        about: tn!("The servers your projects live on, and your sign-ins there."),
    },
];

/// The section shown, by its English name (`app.settings {tab}`).
pub(crate) fn tab_name(app: &App) -> &'static str {
    PAGES.get(app.view.settings_tab).map_or("", |p| p.label)
}

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let narrow = crate::sheet::narrow(ctx, &t);
    // Escape closes an open menu or colour picker first, then clears the search; the next one
    // closes Settings.
    if !app.view.settings_search.is_empty()
        && !egui::Popup::is_any_open(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        app.view.settings_search.clear();
    }
    // On a phone the pages are a list, each opening as a page of its own with Back to it.
    let page = narrow && app.view.settings_page;
    if narrow && starts_over(app, ctx) {
        crate::sheet::to_top(ctx, "texcraft-settings");
    }
    let leave = if page { crate::sheet::Leave::Back(tl!("Back to Settings")) } else { crate::sheet::Leave::Close };
    let mut close = false;
    let shown = crate::sheet::show(ctx, &t, "texcraft-settings", t.settings_width, leave, |ui| {
        if narrow {
            if page {
                let label = PAGES.get(app.view.settings_tab).map_or("", |p| crate::i18n::t(p.label));
                crate::dialogs::title(ui, &t, label);
                about_line(app, ui, &t);
                page_body(app, ui, &t);
            } else {
                crate::dialogs::title(ui, &t, tl!("Settings"));
                let down = search_field(app, ui, &t, ui.available_width());
                ui.add_space(t.unit * 2.0);
                if app.view.settings_search.trim().is_empty() {
                    sidebar(app, ui, &t, true, down);
                } else {
                    found_line(ui, &t);
                    page_body(app, ui, &t);
                }
            }
            return;
        }
        let mut down = false;
        close = crate::dialogs::header(ui, &t, tl!("Settings"), None, true, |ui| down = search_field(app, ui, &t, t.settings_search_width)).close;
        let foot = tl!("Changes apply at once.");
        two_panes(
            app,
            ui,
            &t,
            Some(foot),
            |app, ui| sidebar(app, ui, &t, false, down),
            |app, ui, room| {
                // Another page, or other results, start at their top.
                let over = starts_over(app, ui.ctx());
                if shows_shortcuts(app) {
                    ui.vertical(|ui| {
                        ui.set_height(room);
                        page_title(app, ui, &t);
                        ui.add_space(t.unit * 3.0);
                        shortcuts_page(app, ui, &t);
                    });
                    return;
                }
                scrolled(ui, &t, "settings-tab", room, over, |ui| {
                    page_title(app, ui, &t);
                    page_body(app, ui, &t);
                });
            },
        );
    });
    if shown.back {
        app.view.settings_page = false;
        app.view.settings_focus = true;
    }
    // Escape while the Keyboard Shortcuts dialog is open over Settings is the dialog's, not a way
    // out of Settings.
    let recording = app.keys.dialog.is_some();
    if close || (shown.close && !recording) {
        app.view.dialog = None;
        app.view.settings_page = false;
        app.view.settings_search.clear();
    }
}

/// The body of Settings, and of Project Settings: the sidebar on its panel, `foot` (a few words) at its foot,
/// and the page shown beside it, given its height. As tall as the window allows, whatever the
/// page (so nothing jumps between them); a page taller than that scrolls ([`scrolled`]), so the
/// title and Close stay. The room is taken explicitly: a centred box sized from its last frame
/// would otherwise never grow.
pub(crate) fn two_panes(
    app: &mut App,
    ui: &mut egui::Ui,
    t: &Tokens,
    foot: Option<&str>,
    sidebar: impl FnOnce(&mut App, &mut egui::Ui),
    page: impl FnOnce(&mut App, &mut egui::Ui, f32),
) {
    let room = (ui.ctx().content_rect().height() - 160.0).max(200.0);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), room), Layout::left_to_right(Align::TOP), |ui| {
        ui.set_min_height(room);
        egui::Frame::new().fill(t.frame).corner_radius(t.corner_large()).inner_margin(egui::Margin::same((t.unit * 2.0) as i8)).show(ui, |ui| {
            ui.set_width(t.settings_sidebar_width);
            ui.set_height(room - t.unit * 4.0);
            ui.vertical(|ui| {
                sidebar(app, ui);
                let Some(foot) = foot else { return };
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(t.unit * 3.0);
                        ui.add(egui::Label::new(RichText::new(foot).font(t.small()).color(t.text_muted)).wrap());
                    });
                });
            });
        });
        ui.add_space(t.unit * 6.0);
        page(app, ui, room);
    });
}

/// A page of [`two_panes`] that scrolls, from its top when it `starts_over`.
pub(crate) fn scrolled(ui: &mut egui::Ui, t: &Tokens, salt: &str, room: f32, starts_over: bool, add: impl FnOnce(&mut egui::Ui)) {
    let mut area = egui::ScrollArea::vertical().id_salt(salt).max_height(room).auto_shrink([false, false]);
    if starts_over {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show(ui, |ui| {
        ui.vertical(|ui| {
            // Room on the right for the scroll bar.
            ui.set_max_width(ui.available_width() - t.unit * 3.0);
            add(ui);
            ui.add_space(t.unit * 4.0);
        });
    });
}

/// A page's title, a heading.
pub(crate) fn page_name(ui: &mut egui::Ui, t: &Tokens, title: &str) {
    let r = ui.add(egui::Label::new(RichText::new(title).font(t.page_title())).selectable(false));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_level(1);
        node.set_label(title);
    });
}

/// The page's title, and what it holds under it; while searching, the results' title and count.
fn page_title(app: &App, ui: &mut egui::Ui, t: &Tokens) {
    let searching = !app.view.settings_search.trim().is_empty();
    let title = if searching { tl!("Search Results") } else { PAGES.get(app.view.settings_tab).map_or("", |p| crate::i18n::t(p.label)) };
    page_name(ui, t, title);
    if searching {
        found_line(ui, t);
    } else {
        about_line(app, ui, t);
    }
}

/// What the page shown holds, a muted line.
fn about_line(app: &App, ui: &mut egui::Ui, t: &Tokens) {
    if let Some(p) = PAGES.get(app.view.settings_tab) {
        ui.add(egui::Label::new(RichText::new(crate::i18n::t(p.about)).color(t.text_muted)).wrap());
    }
}

/// The page shown, or the search's results.
fn page_body(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    ui.spacing_mut().item_spacing.y = t.unit * 2.0;
    if app.view.settings_search.trim().is_empty() {
        section_at(app, ui, t, app.view.settings_tab);
    } else {
        results(app, ui, t);
    }
}

/// Ctrl+F (Cmd+F on a Mac) while Settings is open gives the keyboard to its search.
pub(crate) fn claim_keys(app: &mut App, ctx: &egui::Context) {
    if !matches!(app.view.dialog, Some(Dialog::Settings)) {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
        app.view.settings_search_focus = true;
        // On a phone the search is on the list of pages.
        app.view.settings_page = false;
    }
}

/// Whether Settings shows something else than on the pass before (another page, or the
/// search's results for other words): it then starts at its top.
fn starts_over(app: &App, ctx: &egui::Context) -> bool {
    let key = egui::Id::unique("texcraft-settings-shown");
    let shown = (app.view.settings_tab, app.view.settings_page, app.view.settings_search.trim().to_owned());
    let last: Option<(usize, bool, String)> = ctx.data_mut(|d| d.get_temp(key));
    ctx.data_mut(|d| d.insert_temp(key, shown.clone()));
    last.is_some_and(|l| l != shown)
}

/// The search field, `width` wide: a magnifier at its start and, until it has the keyboard, the
/// shortcut that gives it the keyboard at its end. Returns whether Down was pressed in it (on to
/// the first page found).
fn search_field(app: &mut App, ui: &mut egui::Ui, t: &Tokens, width: f32) -> bool {
    let shortcut = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::F));
    let hint_width = ui.fonts_mut(|f| f.layout_no_wrap(shortcut.clone(), t.small(), t.text_muted).size().x);
    let side = t.icon_size + t.unit * 3.0;
    let margin = egui::Margin { left: side as i8, right: (hint_width + t.unit * 3.0) as i8, top: (t.unit * 1.5) as i8, bottom: (t.unit * 1.5) as i8 };
    let edit = egui::TextEdit::singleline(&mut app.view.settings_search)
        .id_salt("settings-search")
        .hint_text(tl!("Search settings"))
        .desired_width(width - side - hint_width - t.unit * 3.0)
        .margin(margin);
    let r = ui.add(edit);
    if std::mem::take(&mut app.view.settings_search_focus) {
        r.request_focus();
    }
    let icon = egui::Rect::from_min_size(r.rect.min, vec2(side, r.rect.height()));
    crate::icons::paint(ui, icon, "search", t.icon_size - 2.0, t.text_muted);
    if !r.has_focus() {
        let at = egui::pos2(r.rect.right() - t.unit * 2.0, r.rect.center().y);
        ui.painter().text(at, egui::Align2::RIGHT_CENTER, shortcut, t.small(), t.text_muted);
    }
    let r = r.accessible_name(tl!("Search settings"));
    if !r.has_focus() {
        return false;
    }
    // Down is the field's: on to the first page found, not egui's move to the control below.
    let keys = egui::EventFilter { vertical_arrows: true, horizontal_arrows: true, ..Default::default() };
    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keys));
    ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown))
}

/// How many settings the search found, said to screen readers as it changes. Counted on the
/// pass before: the results are drawn after this line.
fn found_line(ui: &mut egui::Ui, t: &Tokens) {
    let found: usize = ui.data(|d| d.get_temp(found_key())).unwrap_or(0);
    let said = if found == 0 { tl!("No setting matches the search.").to_owned() } else { trn(found, "{n} setting found", "{n} settings found") };
    let label = ui.label(RichText::new(&said).color(t.text_muted));
    crate::status::announce(ui, &label, &said);
}

fn found_key() -> egui::Id {
    egui::Id::unique("texcraft-settings-found")
}

/// How many settings the search found on each page, on the pass before (the sidebar, drawn
/// first, lists the pages that have some).
fn found_on_key() -> egui::Id {
    egui::Id::unique("texcraft-settings-found-on")
}

/// What the search looks for while results are drawn, and how many settings matched.
#[derive(Clone, Default)]
struct Filter {
    /// The words looked for, folded ([`fold`]): a setting matches when it has them all.
    words: Vec<String>,
    /// The page being searched, by name: its settings match its name's words too.
    section: &'static str,
    /// Its name is not shown yet (it is, above its first match).
    heading: bool,
    /// The settings shown, by name and help, so a setting in two pages shows once.
    shown: Vec<(String, String)>,
}

fn filter_key() -> egui::Id {
    egui::Id::unique("texcraft-settings-filter")
}

/// The search's filter, while results are drawn.
fn filter(ui: &egui::Ui) -> Option<Filter> {
    ui.data(|d| d.get_temp::<Filter>(filter_key()))
}

/// `text` in lower case, without accents, so "théme" finds "Theme" and "thème".
fn fold(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    text.nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

impl Filter {
    fn new(search: &str) -> Self {
        Self { words: fold(search).split_whitespace().map(str::to_owned).collect(), section: "", heading: false, shown: Vec::new() }
    }

    /// Whether the texts, as shown and as their English, have every word.
    fn matches(&self, texts: &[&str]) -> bool {
        let mut all = String::new();
        for text in texts {
            all.push_str(&fold(text));
            all.push('\n');
            if let Some(english) = crate::i18n::english(text) {
                all.push_str(&fold(english));
                all.push('\n');
            }
        }
        self.words.iter().all(|w| all.contains(w.as_str()))
    }
}

/// While results are drawn: whether the setting `name` (with `help`) is one, its page's name
/// shown above the first of them. Otherwise every setting is shown.
fn wanted(ui: &mut egui::Ui, t: &Tokens, name: &str, help: &str) -> bool {
    let Some(mut f) = filter(ui) else { return true };
    let key = (name.to_owned(), help.to_owned());
    if !f.matches(&[name, help, f.section]) || f.shown.contains(&key) {
        return false;
    }
    f.shown.push(key);
    if std::mem::take(&mut f.heading) {
        page_heading(ui, t, f.section);
    }
    ui.data_mut(|d| d.insert_temp(filter_key(), f));
    true
}

/// A page's name above its settings found.
fn page_heading(ui: &mut egui::Ui, t: &Tokens, name: &str) {
    ui.add_space(t.unit * 4.0);
    let r = ui.label(RichText::new(name).font(t.title()));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_level(2);
        node.set_label(name);
    });
}

/// A section of a page: its heading (a chevron, its name in small capitals and a rule to the
/// page's edge), which folds it and unfolds it, then its settings. Search results go without
/// headings, every section unfolded.
fn section(app: &mut App, ui: &mut egui::Ui, t: &Tokens, name: &str, body: impl FnOnce(&mut App, &mut egui::Ui)) {
    if searching(ui) {
        body(app, ui);
        return;
    }
    let key = egui::Id::unique(("texcraft-settings-folded", crate::i18n::english(name).unwrap_or(name)));
    let folded: bool = ui.data(|d| d.get_temp(key)).unwrap_or(false);
    ui.add_space(t.unit * 4.0);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), t.row_height), egui::Sense::click());
    widgets::item_info(&r, egui::accesskit::Role::Button, true, false, name);
    ui.ctx().accesskit_node_builder(r.id, |node| node.set_expanded(!folded));
    if ui.is_rect_visible(rect) {
        let color = if r.hovered() || r.has_focus() { t.text } else { t.text_muted };
        let chevron = egui::Rect::from_min_size(rect.min, vec2(t.icon_size, rect.height()));
        crate::icons::paint(ui, chevron, if folded { "chevron-right" } else { "chevron-down" }, t.icon_size - 4.0, color);
        let font = egui::FontId::new(t.small_size - 0.5, crate::fonts::semibold());
        let mut job = egui::text::LayoutJob::default();
        job.append(&name.to_uppercase(), 0.0, egui::TextFormat { font_id: font, color, extra_letter_spacing: 0.6, ..Default::default() });
        let galley = ui.painter().layout_job(job);
        let x = chevron.right() + t.unit;
        let text_rect = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - galley.size().y / 2.0), galley.size());
        ui.painter().galley(text_rect.min, galley, color);
        let rule = (text_rect.right() + t.unit * 3.0)..=rect.right();
        if rule.start() < rule.end() {
            ui.painter().hline(rule, rect.center().y.round() + 0.5, t.hairline());
        }
        widgets::focus_ring(ui, t, &r, egui::Rect::from_min_max(rect.min, egui::pos2(text_rect.right() + t.unit, rect.max.y)), t.corner());
    }
    if r.clicked() {
        ui.data_mut(|d| d.insert_temp(key, !folded));
    }
    if !folded {
        ui.add_space(t.unit);
        body(app, ui);
    }
}

/// Whether results are drawn (a page's text that is not a setting is left out then).
fn searching(ui: &egui::Ui) -> bool {
    filter(ui).is_some()
}

/// The search's results: the settings that match, under their pages' names, each usable here.
/// AI and Accounts, not made of settings, show whole when their words match.
fn results(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let mut filter = Filter::new(&app.view.settings_search);
    let mut found_on = vec![0_usize; PAGES.len()];
    for (i, p) in PAGES.iter().enumerate() {
        let name = crate::i18n::t(p.label);
        let before = filter.shown.len();
        (filter.section, filter.heading) = (name, true);
        ui.data_mut(|d| d.insert_temp(filter_key(), filter.clone()));
        match p.page {
            Page::Ai | Page::Accounts | Page::Collaborators => {
                let terms = whole_page_terms(p.page);
                let mut texts = vec![name];
                texts.extend(terms.iter().map(|t| crate::i18n::t(t)));
                if filter.matches(&texts) {
                    ui.data_mut(|d| d.remove::<Filter>(filter_key()));
                    page_heading(ui, t, name);
                    section_at(app, ui, t, i);
                    filter.shown.push((name.to_owned(), String::new()));
                    found_on[i] = 1;
                    continue;
                }
            }
            // The shortcuts are found by the Keyboard page's row, which opens them.
            Page::Shortcuts => continue,
            _ => section_at(app, ui, t, i),
        }
        if let Some(f) = ui.data_mut(|d| d.remove_temp::<Filter>(filter_key())) {
            filter.shown = f.shown;
        }
        found_on[i] = filter.shown.len() - before;
    }
    ui.data_mut(|d| d.remove::<Filter>(filter_key()));
    let found = filter.shown.len();
    if ui.data(|d| d.get_temp::<usize>(found_key())) != Some(found)
        || ui.data(|d| d.get_temp::<Vec<usize>>(found_on_key())).as_ref() != Some(&found_on)
    {
        ui.data_mut(|d| {
            d.insert_temp(found_key(), found);
            d.insert_temp(found_on_key(), found_on);
        });
        ui.ctx().request_repaint();
    }
}

/// What the pages not made of settings are searched by, besides their names.
fn whole_page_terms(page: Page) -> &'static [&'static str] {
    match page {
        Page::Ai => &[
            tn!("Endpoint"),
            tn!("Model"),
            tn!("Token"),
            tn!("Connect"),
            tn!("Test Connection"),
            tn!("Use AI features"),
            tn!("Suggest the next words as I type"),
            tn!("Use AI in this project"),
        ],
        Page::Collaborators => &[tn!("Add a Collaborator…"), tn!("People"), tn!("User name"), tn!("Invite")],
        _ => &[
            tn!("Add a Connection…"),
            tn!("Sign In with GitLab"),
            tn!("Sign In with GitHub"),
            tn!("GitLab Server"),
            tn!("GitHub Enterprise Server"),
            tn!("Overleaf"),
            tn!("Token"),
            tn!("Disconnect…"),
            tn!("Set as Default"),
        ],
    }
}

/// Opens Settings: `{"tab": "editor"}` on that page (by its English name, in lower case);
/// `{"search": "font"}` with the settings that match those words.
pub(crate) fn open(app: &mut App, params: &serde_json::Value) {
    if let Some(tab) = params.get("tab").and_then(serde_json::Value::as_str) {
        choose_tab(app, tab);
    }
    if let Some(words) = params.get("search").and_then(serde_json::Value::as_str) {
        app.view.settings_search = words.to_owned();
        app.view.settings_page = false;
    }
    app.view.dialog = Some(Dialog::Settings);
}

/// A quick menu's last entry (the Compile button's, the status bar's spelling language): opens
/// Settings at the page its choices come from, with the settings `search` finds, so a quick
/// choice and the whole setting are one click apart.
pub(crate) fn menu_link(app: &mut App, ui: &mut egui::Ui, label: &str, tab: &str, search: Option<&str>) {
    let t = app.tokens;
    if crate::top_bar::item(ui, &t, Some("settings"), label, None, Ok(())) {
        ui.close();
        let mut params = json!({"tab": tab});
        if let Some(words) = search {
            params["search"] = json!(words);
        }
        crate::ui_cmd::run_with(app, "app.settings", &params);
    }
}

/// Chooses the page named `name` (its English name in lower case: `editor`, `ai`), if there is one.
/// `review`, the name's page before it moved to General (#108), is General.
fn choose_tab(app: &mut App, name: &str) {
    let name = if name.eq_ignore_ascii_case("review") { "general" } else { name };
    if let Some(i) = PAGES.iter().position(|p| p.label.eq_ignore_ascii_case(name)) {
        app.view.settings_tab = i;
        app.view.settings_page = true;
    }
}

/// The sidebar: the pages under their groups' names, a tab list beside the page shown, or on a
/// phone a list whose rows open them. While searching, only the pages with settings found, each
/// with how many. Up and Down move between the rows; `first` gives the keyboard to the first.
fn sidebar(app: &mut App, ui: &mut egui::Ui, t: &Tokens, list: bool, first: bool) {
    let search = !app.view.settings_search.trim().is_empty();
    let found_on: Vec<usize> = if search { ui.data(|d| d.get_temp(found_on_key())).unwrap_or_default() } else { Vec::new() };
    ui.spacing_mut().item_spacing.y = 2.0;
    let mut group = "";
    let mut rows: Vec<(usize, egui::Response)> = Vec::new();
    for (i, p) in PAGES.iter().enumerate() {
        let count = found_on.get(i).copied().unwrap_or(0);
        if search && count == 0 {
            continue;
        }
        if p.group != group {
            group = p.group;
            sidebar_group(ui, t, crate::i18n::t(group), rows.is_empty());
        }
        // While the search's results are shown, no page is.
        let selected = !list && !search && app.view.settings_tab == i;
        let tag = search.then(|| count.to_string());
        let r = sidebar_row(ui, t, p.icon, crate::i18n::t(p.label), tag.as_deref(), selected);
        // A tab of a tab list, or a button opening its page; not a tree's item.
        let role = if list || search { egui::accesskit::Role::Button } else { egui::accesskit::Role::Tab };
        // How many settings were found there, said after its name.
        let found = search.then(|| trn(count, "{n} setting found", "{n} settings found"));
        // The page shown is said to be selected (a tab list's state, standards/accessibility.md).
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(role);
            if let Some(found) = found {
                node.set_description(found);
            }
            if role == egui::accesskit::Role::Tab {
                node.set_selected(selected);
            }
        });
        if app.view.settings_tab == i && std::mem::take(&mut app.view.settings_focus) {
            r.request_focus();
        }
        if r.clicked() {
            app.view.settings_tab = i;
            if search {
                // A page found: shown whole, the keyboard on its row.
                app.view.settings_search.clear();
                app.view.settings_focus = true;
            }
            if list {
                app.view.settings_page = true;
                crate::sheet::focus_leave(ui.ctx(), "texcraft-settings");
            }
        }
        rows.push((i, r));
    }
    if first && let Some((_, r)) = rows.first() {
        r.request_focus();
        ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    between_rows(ui, &rows);
}

/// A group's name in the sidebar; `first`, at its top.
pub(crate) fn sidebar_group(ui: &mut egui::Ui, t: &Tokens, name: &str, first: bool) {
    ui.add_space(if first { t.unit } else { t.unit * 4.0 });
    ui.horizontal(|ui| {
        ui.add_space(t.unit * 3.0);
        widgets::section_title(ui, t, name);
    });
    ui.add_space(t.unit);
}

/// A page's row in the sidebar, on the accent's tint when it is the page shown. Its role is the
/// caller's to set.
pub(crate) fn sidebar_row(ui: &mut egui::Ui, t: &Tokens, icon: &str, label: &str, tag: Option<&str>, selected: bool) -> egui::Response {
    let row = widgets::Row {
        depth: 0,
        icon,
        label,
        // Drawn here: the row's own mark of a selection is fainter than the page's needs.
        selected: false,
        disclosure: None,
        tag,
        icon_color: selected.then_some(t.accent),
        muted: false,
        italic: false,
    };
    // The tint goes under the row.
    let under = ui.painter().add(egui::Shape::Noop);
    let r = widgets::row(ui, t, &row);
    if selected {
        let tint = egui::epaint::RectShape::filled(r.rect.shrink2(vec2(t.unit, 0.0)), t.corner(), t.tint(t.accent));
        ui.painter().set(under, tint);
    }
    r
}

/// Up and Down between the sidebar's rows (a tab list's keys), not egui's move to whatever is
/// nearest.
pub(crate) fn between_rows(ui: &mut egui::Ui, rows: &[(usize, egui::Response)]) {
    let Some(at) = rows.iter().position(|(_, r)| r.has_focus()) else { return };
    let step = ui.input_mut(|i| {
        if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
            1
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
            -1
        } else {
            0
        }
    });
    if step == 0 {
        return;
    }
    let next = at.checked_add_signed(step).filter(|n| *n < rows.len());
    if let Some((_, r)) = next.and_then(|n| rows.get(n)) {
        r.request_focus();
    }
    ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
}

/// The page `tab`.
fn section_at(app: &mut App, ui: &mut egui::Ui, t: &Tokens, tab: usize) {
    match PAGES.get(tab).map_or(Page::Appearance, |p| p.page) {
        Page::General => general(app, ui, t),
        Page::Collaborators => crate::collaborators::settings(app, ui, t),
        Page::Appearance => appearance(app, ui, t),
        Page::Editor => editor(app, ui, t),
        Page::Building => building(app, ui, t),
        Page::Keyboard => keyboard(app, ui, t),
        // Drawn whole by `show` in a wide window; on a phone, a way to the shortcuts' dialog.
        Page::Shortcuts => shortcuts_row(app, ui, t),
        Page::Ai => crate::ai::settings(app, ui, t),
        Page::Accounts => crate::accounts::settings(app, ui, t),
    }
}

/// Whether `ui` is too narrow for a setting's name beside its control (a phone): its name goes
/// above it.
fn stacked(ui: &egui::Ui, t: &Tokens) -> bool {
    ui.available_width() < t.settings_label_width * 2.5
}

/// A setting: its name in the form's first column; its control in the second, its explanation
/// under the control. The control's response, when it returns one, is named after the setting
/// (AGENTS.md rule 21).
pub(crate) fn setting(ui: &mut egui::Ui, t: &Tokens, name: &str, help: &str, control: impl FnOnce(&mut egui::Ui) -> Option<egui::Response>) {
    if !wanted(ui, t, name, help) {
        return;
    }
    let control = |ui: &mut egui::Ui| {
        ui.horizontal_wrapped(|ui| {
            if let Some(response) = control(ui) {
                let _ = response.accessible_name(name);
            }
        });
    };
    form_row(ui, t, Some(name), help, control);
}

/// A setting whose control is wide (a row of swatches): as [`setting`], the control wrapping
/// onto more lines when it needs to.
pub(crate) fn setting_below(ui: &mut egui::Ui, t: &Tokens, name: &str, help: &str, control: impl FnOnce(&mut egui::Ui)) {
    if !wanted(ui, t, name, help) {
        return;
    }
    form_row(ui, t, Some(name), help, |ui| {
        ui.horizontal_wrapped(control);
    });
}

/// A setting that is on or off: its name in the form's first column, a checkbox named after it
/// in the second, its explanation under the checkbox. Gives the new state when it was changed.
pub(crate) fn toggle(ui: &mut egui::Ui, t: &Tokens, name: &str, help: &str, on: bool, enabled: bool) -> Option<bool> {
    if !wanted(ui, t, name, help) {
        return None;
    }
    let mut on = on;
    let mut changed = false;
    form_row(ui, t, Some(name), help, |ui| {
        let r = ui.add_enabled(enabled, egui::Checkbox::without_text(&mut on)).accessible_name(name);
        changed = r.changed();
    });
    changed.then_some(on)
}

/// Something shown under the controls, in their column, that is not a setting (a sample).
pub(crate) fn note(ui: &mut egui::Ui, t: &Tokens, add: impl FnOnce(&mut egui::Ui)) {
    form_row(ui, t, None, "", add);
}

/// A row of the form: `name` in the first column (none for a note of the page's, under the controls),
/// `control` in the second with `help` under it.
fn form_row(ui: &mut egui::Ui, t: &Tokens, name: Option<&str>, help: &str, control: impl FnOnce(&mut egui::Ui)) {
    let help_line = |ui: &mut egui::Ui| {
        if !help.is_empty() {
            ui.add(egui::Label::new(RichText::new(help).font(t.small()).color(t.text_muted)).wrap());
        }
    };
    if stacked(ui, t) {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = t.unit;
            if let Some(name) = name {
                ui.label(RichText::new(name).font(t.strong()));
            }
            control(ui);
            help_line(ui);
        });
        ui.add_space(t.unit);
        return;
    }
    ui.horizontal_top(|ui| {
        let column = t.settings_label_width;
        ui.allocate_ui_with_layout(vec2(column, ui.spacing().interact_size.y), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(column);
            ui.set_min_height(ui.spacing().interact_size.y);
            if let Some(name) = name {
                ui.add(egui::Label::new(RichText::new(name).color(t.text)).wrap());
            }
        });
        ui.add_space(t.unit * 2.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = t.unit;
            ui.set_width(ui.available_width());
            control(ui);
            help_line(ui);
        });
    });
    ui.add_space(t.unit);
}

/// Accent colour: the desktop's, TeXCraft's, or a colour of the palette, each swatch showing the
/// accent it gives in the theme in use (`accent.rs`).
fn accent(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    use crate::accent;
    let desktop = app.desktop_accent();
    let help =
        tl!("The colour of buttons, selections, links and the keyboard's focus: the desktop's, which it follows, TeXCraft's blue, or one of ours.");
    let help = match desktop {
        Some(_) => help.to_owned(),
        None => format!("{help} {}", accent::unavailable()),
    };
    setting_below(ui, t, tl!("Accent colour"), &help, |ui| {
        let own = Tokens::for_scheme(t.scheme);
        let shown = |base: Color32| accent::derive(&own, base).map_or(own.accent, |d| d.accent);
        let mut items = vec![
            widgets::Swatch {
                name: tl!("Desktop"),
                color: desktop.map(shown),
                caption: Some(tl!("Desktop")),
                disabled: desktop.is_none().then(accent::unavailable),
            },
            widgets::Swatch { name: tl!("TeXCraft"), color: Some(own.accent), caption: Some(tl!("TeXCraft")), disabled: None },
        ];
        items.extend(accent::PALETTE.iter().map(|n| widgets::Swatch {
            name: crate::i18n::t(n.label),
            color: Some(shown(n.base)),
            caption: None,
            disabled: None,
        }));
        let source = app.prefs.accent.as_str();
        let selected = match source {
            accent::DESKTOP if desktop.is_some() => 0,
            _ => accent::PALETTE.iter().position(|n| n.key == source).map_or(1, |i| i + 2),
        };
        if let Some(i) = widgets::swatches(ui, t, "settings-accent", &items, selected, 2) {
            let key = match i {
                0 => accent::DESKTOP,
                1 => accent::TEXCRAFT,
                _ => accent::PALETTE.get(i - 2).map_or(accent::TEXCRAFT, |n| n.key),
            };
            crate::ui_cmd::run_with(app, "view.accent", &json!({"source": key}));
        }
    });
}

fn appearance(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    section(app, ui, t, tl!("Look"), |app, ui| {
        setting(ui, t, tl!("Theme"), tl!("Light or dark, or as the system is set."), |ui| {
            let themes = [ThemePref::System, ThemePref::Light, ThemePref::Dark];
            let selected = themes.iter().position(|th| *th == app.prefs.theme).unwrap_or(0);
            let options = [(tl!("System"), None), (tl!("Light"), None), (tl!("Dark"), None)];
            if let Some(i) = widgets::segmented(ui, t, "settings-theme", &options, selected) {
                let ctx = ui.ctx().clone();
                app.set_theme(&ctx, themes.get(i).copied().unwrap_or_default());
            }
            None
        });
        accent(app, ui, t);
        let help = tl!("The PDF's pages a little darker while the theme is dark, for long sessions; the PDF itself does not change.");
        if let Some(on) = toggle(ui, t, tl!("Dim the PDF in the dark theme"), help, app.prefs.dim_pdf, true) {
            crate::ui_cmd::run_with(app, "view.dim_pdf", &json!({"on": on}));
        }
        // Where it changes nothing (a tiling desktop, an override in the environment), not shown.
        if app.desktop_window && app.title_bar_choice() {
            let detail = if cfg!(target_os = "macos") {
                tl!(
                    "The system's title bar above the window, in place of the top bar under the window's buttons. Takes effect when TeXCraft starts again."
                )
            } else {
                tl!("The system's title bar above the window, in place of the window's buttons in the top bar.")
            };
            if let Some(on) = toggle(ui, t, tl!("System title bar"), detail, app.prefs.system_title_bar, true) {
                app.prefs.system_title_bar = on;
                app.prefs_changed = true;
            }
        }
    });
    section(app, ui, t, tl!("Language"), |app, ui| {
        let languages = crate::i18n::languages();
        let help = if languages.len() > 1 {
            tl!("The language of menus and messages.")
        } else {
            tl!("This build has English only: translations come from the craft-i18n catalogs.")
        };
        setting(ui, t, tl!("Interface language"), help, |ui| {
            let mut choices = vec![("auto".to_owned(), tl!("System").to_owned())];
            choices.extend(languages.iter().cloned());
            let shown = app.prefs.language.clone();
            ui.add_enabled_ui(languages.len() > 1, |ui| {
                let field = t.settings_field_width;
                let (_, chosen) =
                    crate::widgets::select(ui, "settings-language", tl!("Interface language"), field, &app.prefs.language, Some(&shown), &choices);
                if let Some(code) = chosen {
                    app.prefs.language = code.clone();
                    app.prefs_changed = true;
                    crate::i18n::set_language(&code);
                    app.session.set_interface_language(&crate::i18n::spelling_fallback());
                }
            });
            None
        });
    });
    section(app, ui, t, tl!("On startup"), |app, ui| {
        crate::updates::setting(app, ui, t);
        let help = tl!("A tip of the day on the start page, about a feature that is easy to miss.");
        if let Some(on) = toggle(ui, t, tl!("Show tips at startup"), help, app.prefs.show_tips, true) {
            crate::tips::set_shown(app, on);
        }
    });
    // The longest, so last.
    let results = searching(ui);
    section(app, ui, t, tl!("Syntax colours"), |app, ui| crate::syntax_colors::section(app, ui, t, results));
}

fn editor(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    section(app, ui, t, tl!("View"), |app, ui| {
        advanced_tools(app, ui, t);
        // The toolbar's buttons, an advanced tool (#128).
        if app.prefs.advanced {
            let mut customize = false;
            let help = tl!("Choose the editor toolbar's buttons and their order, in the source and in the formatted view.");
            setting(ui, t, tl!("Toolbar"), help, |ui| {
                customize = ui.button(tl!("Customize Toolbar…")).clicked();
                None
            });
            if customize {
                crate::ui_cmd::run(app, "view.toolbar.customize");
            }
        }
        let help = tl!("Above the source, the file and the headings the caret is under; each lists the headings beside it.");
        if let Some(on) = toggle(ui, t, tl!("Show breadcrumbs"), help, app.prefs.breadcrumbs, true) {
            app.prefs.breadcrumbs = on;
            app.prefs_changed = true;
        }
        let help = tl!(
            "At the source's right edge, the whole file drawn small, with the part in view, problems, matches, the caret and comments marked. Click it to show that place; drag it to scroll."
        );
        if let Some(on) = toggle(ui, t, tl!("Show the file map"), help, app.prefs.file_map, true) {
            app.prefs.file_map = on;
            app.prefs_changed = true;
        }
        let help = tl!("With the caret in a formula in the source, the formula typeset above it.");
        if let Some(on) = toggle(ui, t, tl!("Show formula preview"), help, app.prefs.formula_preview, true) {
            app.prefs.formula_preview = on;
            app.prefs_changed = true;
        }
        text_width(app, ui, t);
    });
    section(app, ui, t, tl!("Indentation and line length"), |app, ui| {
        indentation(app, ui, t);
        let help = tl!(
            "How long Edit › Reflow Paragraph and Vim's gq make the source's lines, in characters: shorter lines stay easy to read at a low zoom."
        );
        let help = crate::project_settings::help(app, &["reflow_width"], help);
        setting(ui, t, tl!("Reflow width"), &help, |ui| {
            let mut width = app.prefs.reflow_width.clamp(crate::prefs::REFLOW_MIN, crate::prefs::REFLOW_MAX);
            let r = ui
                .add(egui::DragValue::new(&mut width).range(crate::prefs::REFLOW_MIN..=crate::prefs::REFLOW_MAX).suffix(tl!(" characters")))
                .accessible_name(tl!("Reflow width"));
            if r.changed() {
                app.prefs.reflow_width = width;
                app.prefs_changed = true;
            }
            Some(r)
        });
    });
    section(app, ui, t, tl!("Typing"), |app, ui| {
        let help = tl!(
            "The size of the source text, in points; the formatted view's text follows it. Ctrl with the mouse wheel over the text changes it too."
        );
        setting(ui, t, tl!("Font size"), help, |ui| {
            let mut size = app.prefs.editor_font_size;
            ui.label(crate::i18n::measure(f64::from(size), 1, "{n} pt"));
            let r = ui.add(egui::Slider::new(&mut size, crate::prefs::TEXT_SIZE_MIN..=crate::prefs::TEXT_SIZE_MAX).step_by(0.5).show_value(false));
            if r.changed() {
                app.set_text_size(size);
            }
            Some(r)
        });
        // The size chosen, on a line of LaTeX, under the font size's control.
        if !searching(ui) {
            let preview = egui::text::LayoutJob::simple_singleline(
                "\\section{Introduction} % E = mc^2".to_owned(),
                app.tokens.code_font(),
                app.tokens.syntax_command,
            );
            form_row(ui, t, None, "", |ui| {
                egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner()).inner_margin(egui::Margin::same(10)).show(
                    ui,
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(preview);
                    },
                );
            });
        }
        let help = tl!(
            "Write changes shortly after typing stops, and keep versions of the project by themselves. Off, File › Save saves, and closing asks about changes not saved."
        );
        if let Some(on) = toggle(ui, t, tl!("Save automatically"), help, app.session.settings.autosave, true) {
            app.run("project.autosave", json!({"on": on}));
        }
        key_bindings(app, ui, t, "settings-keys-editor");
        let help = tl!("Typing an opening bracket, parenthesis or brace adds the closing one, and \\begin{…} adds its \\end{…}.");
        if let Some(on) = toggle(ui, t, tl!("Close brackets and environments"), help, app.prefs.auto_close, true) {
            app.prefs.auto_close = on;
            app.prefs_changed = true;
        }
    });
    section(app, ui, t, tl!("Spelling"), |app, ui| spelling(app, ui, t));
    section(app, ui, t, tl!("Grammar"), |app, ui| grammar(app, ui, t));
}

/// The spelling languages offered, by tag; others can be set by agents (`language.spelling_options`).
pub(crate) const SPELLING_LANGUAGES: &[(&str, &str)] = &[
    ("en-US", tn!("English (United States)")),
    ("en-GB", tn!("English (United Kingdom)")),
    ("en-CA", tn!("English (Canada)")),
    ("en-AU", tn!("English (Australia)")),
    ("fr", tn!("French")),
    ("de", tn!("German")),
    ("es", tn!("Spanish")),
    ("it", tn!("Italian")),
    ("pt", tn!("Portuguese")),
    ("pt-BR", tn!("Portuguese (Brazil)")),
    ("nl", tn!("Dutch")),
    ("pl", tn!("Polish")),
    ("cs", tn!("Czech")),
    ("ru", tn!("Russian")),
    ("tr", tn!("Turkish")),
    ("hr", tn!("Croatian")),
    ("id", tn!("Indonesian")),
    ("sv", tn!("Swedish")),
    ("da", tn!("Danish")),
    ("nb", tn!("Norwegian")),
    ("fi", tn!("Finnish")),
];

/// A spelling language's name by its tag (`en-GB`: English (United Kingdom)); the tag itself for
/// one not offered.
pub(crate) fn spelling_language_name(tag: &str) -> String {
    SPELLING_LANGUAGES.iter().find(|(c, _)| c.eq_ignore_ascii_case(tag)).map_or_else(|| tag.to_owned(), |(_, n)| crate::i18n::t(n).to_owned())
}

/// What spelling checks now and where its language comes from, or why nothing is checked.
pub(crate) fn spelling_help(app: &App) -> String {
    let (language, from) = app.session.spelling_language();
    let name = spelling_language_name(&language);
    match (app.session.spelling_ready(), from) {
        (Err(why), _) if app.session.settings.spelling.on => crate::i18n::msg(&why),
        (_, texcraft_engine::spelling::LanguageFrom::Document) => {
            tl!("Checking {language}, as the document's babel or polyglossia sets it.").replace("{language}", &name)
        }
        (_, texcraft_engine::spelling::LanguageFrom::Project) => {
            tl!("Checking {language}, as the open project sets it (File › Project Settings…).").replace("{language}", &name)
        }
        (_, texcraft_engine::spelling::LanguageFrom::Interface) => {
            tl!("Checking {language}, from the interface's language and the system's region: the document names none.").replace("{language}", &name)
        }
        _ => tl!("Checking {language}.").replace("{language}", &name),
    }
}

/// Spell checking: on, the language (with what is checked now, or why nothing is), comments.
fn spelling(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let options = app.session.settings.spelling.clone();
    let help = tl!("Misspelled words in the text are underlined; commands, math and verbatim text are skipped.");
    if let Some(on) = toggle(ui, t, tl!("Check spelling"), help, options.on, true) {
        app.run("language.spelling_options", json!({"on": on}));
    }
    let name = spelling_language_name;
    let help = spelling_help(app);
    setting(ui, t, tl!("Spelling language"), &help, |ui| {
        let mut choices = vec![("auto".to_owned(), tl!("From the document").to_owned())];
        choices.extend(SPELLING_LANGUAGES.iter().map(|(tag, n)| ((*tag).to_owned(), crate::i18n::t(n).to_owned())));
        // The document's tag in any case is the list's.
        let now = choices
            .iter()
            .find(|(tag, _)| tag.eq_ignore_ascii_case(&options.language))
            .map_or_else(|| options.language.clone(), |(tag, _)| tag.clone());
        let shown = name(&options.language);
        let field = t.settings_field_width;
        let (_, chosen) = crate::widgets::select(ui, "settings-spelling-language", tl!("Spelling language"), field, &now, Some(&shown), &choices);
        if let Some(tag) = chosen {
            app.run("language.spelling_options", json!({"language": tag}));
        }
        None
    });
    if let Some(on) = toggle(ui, t, tl!("Check comments"), tl!("Also check the text after % in the source."), options.comments, options.on) {
        app.run("language.spelling_options", json!({"comments": on}));
    }
}

/// The name of a group of grammar rules (`grammar.rule`'s `group`).
fn grammar_group(id: &str) -> &'static str {
    match id {
        "agreement" => tl!("Agreement"),
        "grammar" => tl!("Grammar and word order"),
        "punctuation" => tl!("Punctuation and capitals"),
        "repetition" => tl!("Repeated and redundant words"),
        "usage" => tl!("Word choice and usage"),
        _ => tl!("Style and readability"),
    }
}

/// Grammar checking: on, its groups of rules, and the rules turned off from the text's menu.
fn grammar(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    // A build without Harper (the browser's) says so where the switch would be (AGENTS.md rule 15).
    if !texcraft_engine::grammar::OFFLINE {
        let help = if texcraft_engine::ai::available() && app.session.ai_enabled() {
            tl!("Grammar checking is not in this build; Check Grammar with AI is available.")
        } else {
            tl!("Grammar checking is not in this build.")
        };
        let _ = toggle(ui, t, tl!("Check grammar (English)"), help, false, false);
        return;
    }
    let options = app.session.settings.grammar.clone();
    let help = match app.session.grammar_ready() {
        Err(why) if options.on => crate::i18n::msg(&why),
        _ => tl!("Grammar problems in English text are underlined with a double line, checked on this computer by Harper; spelling stays with the spell checker.").to_owned(),
    };
    if let Some(on) = toggle(ui, t, tl!("Check grammar (English)"), &help, options.on, true) {
        app.run("grammar.options", json!({"on": on}));
        app.prefs_changed = true;
    }
    // The kinds of rules, a row each without an explanation of its own: one caption says what
    // they are (#97: six rows saying "Rules of this kind are checked." made the page long).
    if !searching(ui) {
        form_row(ui, t, None, tl!("The kinds of grammar rules checked:"), |_| {});
    }
    let mut turned = None;
    for &(id, _) in &texcraft_engine::grammar::GROUPS {
        if let Some(on) = toggle(ui, t, grammar_group(id), "", !options.groups_off.contains(id), options.on) {
            turned = Some((id, on));
        }
    }
    if let Some((id, on)) = turned {
        app.run("grammar.rule", json!({"group": id, "on": on}));
        app.prefs_changed = true;
    }
    for rule in &options.rules_off {
        setting(ui, t, rule, tl!("Turned off from the text's menu (Turn Off This Rule)."), |ui| {
            let r = ui.button(tl!("Turn On"));
            if r.clicked() {
                app.run("grammar.rule", json!({"rule": rule, "on": true}));
                app.prefs_changed = true;
            }
            Some(r)
        });
    }
}

fn building(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    section(app, ui, t, tl!("Builds"), |app, ui| builds(app, ui, t));
    let options = app.session.settings.build;
    section(app, ui, t, tl!("PDF"), |app, ui| output(app, ui, t, options));
    // The browser's engine downloads from TeXCraft's package server; the desktop's retex from
    // TeX Live's repository, when this setting lets it.
    section(app, ui, t, tl!("Packages"), |app, ui| {
        if cfg!(target_arch = "wasm32") {
            package_server(app, ui, t);
        } else {
            missing_packages(app, ui, t);
            builtin_packages(ui, t);
        }
    });
    section(app, ui, t, tl!("Search folders"), |app, ui| search_folders(app, ui, t));
    section(app, ui, t, tl!("Hidden messages"), |app, ui| hidden_messages(app, ui, t));
}

/// When and how the PDF is built.
fn builds(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let mut auto = app.session.settings.auto_compile;
    let delay = app.session.settings.auto_compile_delay_ms;
    if let Some(on) = toggle(ui, t, tl!("Compile automatically"), tl!("Build the PDF when typing pauses."), auto, true) {
        auto = on;
        app.run("build.auto", json!({"on": auto, "delay_ms": delay}));
    }
    setting(ui, t, tl!("Pause before building"), tl!("How long typing must stop before an automatic build."), |ui| {
        let mut ms = delay as f64;
        ui.label(crate::i18n::measure(ms, 0, "{n} ms"));
        let r = ui.add_enabled(auto, egui::Slider::new(&mut ms, 300.0..=3000.0).step_by(100.0).show_value(false));
        if r.changed() {
            app.run("build.auto", json!({"on": auto, "delay_ms": ms as u64}));
        }
        Some(r)
    });
    let options = app.session.settings.build;
    let help =
        crate::project_settings::help(app, &["engine"], tl!("How the document is typeset: as LuaLaTeX, as pdfLaTeX, or chosen from the document."));
    setting(ui, t, tl!("Engine"), &help, |ui| {
        let engines = [(Engine::Auto, tl!("Chosen from the document")), (Engine::LuaLatex, "LuaLaTeX"), (Engine::PdfLatex, "pdfLaTeX")]
            .map(|(e, n)| (e, n.to_owned()));
        let (_, chosen) = crate::widgets::select(ui, "settings-engine", tl!("Engine"), t.settings_field_width, &options.engine, None, &engines);
        if let Some(engine) = chosen {
            let id = match engine {
                Engine::Auto => "auto",
                Engine::LuaLatex => "lualatex",
                Engine::PdfLatex => "pdflatex",
            };
            app.run("build.options", json!({"engine": id}));
        }
        None
    });
    if let Some(on) =
        toggle(ui, t, tl!("Stop at the first error"), tl!("Otherwise the build goes on and reports every error."), options.halt_on_error, true)
    {
        app.run("build.options", json!({"halt_on_error": on}));
    }
    let help = tl!("Draw images as framed boxes with their names, for faster builds.");
    if let Some(on) = toggle(ui, t, tl!("Draft images"), help, options.draft_images, true) {
        app.run("build.options", json!({"draft_images": on}));
    }
}

/// The project's search folders (`build.search_folders`): each with Remove, then a folder of the
/// project to add. They are kept in the project's latexmkrc, so they go wherever the project goes.
fn search_folders(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    use texcraft_engine::search::{FolderProblem, Kind, folder_of, is_font};
    let searching = searching(ui);
    let Some(folders) = app.session.search_folders() else {
        if !searching {
            let none = tl!("Open a project with a main document to choose the folders its builds search.");
            form_row(ui, t, None, none, |_| {});
        }
        return;
    };
    if !searching {
        let about = tf!(
            "Builds look for packages, classes, themes and other files next to the main document and in TeX Live. Folders added here are searched too, with their subfolders, and font folders for the project's own fonts. They are kept in the project's {file}, which latexmk and Overleaf also read.",
            file = folders.file
        );
        form_row(ui, t, None, &about, |_| {});
    }
    let mut remove = None;
    for f in &folders.folders {
        let shown = match &f.folder {
            Some(d) if d.is_empty() => tl!("The project's top folder").to_owned(),
            Some(d) => format!("{d}/"),
            None => f.written.clone(),
        };
        let fonts = f.kind == Kind::Fonts;
        let help = match (f.problem, f.subfolders) {
            (Some(FolderProblem::OutsideProject), _) => {
                tf!("Not searched: {written} is outside the project, and builds use a copy of the project.", written = f.written)
            }
            (Some(FolderProblem::NoSuchFolder), _) => tf!("Not searched: the project has no folder {written}.", written = f.written),
            (None, true) if fonts => tf!("Searched for fonts, with its subfolders (line {line} of {file}).", line = f.line, file = folders.file),
            (None, false) if fonts => tf!("Searched for fonts, without its subfolders (line {line} of {file}).", line = f.line, file = folders.file),
            (None, true) => tf!("Searched with its subfolders (line {line} of {file}).", line = f.line, file = folders.file),
            (None, false) => tf!("Searched without its subfolders (line {line} of {file}).", line = f.line, file = folders.file),
        };
        setting(ui, t, &shown, &help, |ui| {
            let folder = f.folder.clone();
            let r = ui.add_enabled(folder.is_some(), egui::Button::new(tl!("Remove")));
            if r.clicked() {
                remove = folder.map(|d| (d, f.kind));
            }
            let what = if fonts { tf!("{folder} (fonts)", folder = shown) } else { shown.clone() };
            let _ = r.accessible_name(format!("{}: {what}", tl!("Remove")));
            None
        });
    }
    if !folders.unread.is_empty() && !searching {
        let lines = folders.unread.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
        let said = tf!(
            "Lines {lines} of {file} set TEXINPUTS or TEXFONTS in a way TeXCraft does not read: write ensure_path('TEXINPUTS', './folder//'); instead (TEXFONTS for fonts).",
            lines = lines,
            file = folders.file
        );
        form_row(ui, t, None, &said, |_| {});
    }
    let main_dir = app.session.project().main().map(|m| folder_of(m.as_str()).to_owned()).unwrap_or_default();
    // The project's top folder first (#133): a document in a subfolder may use a class there.
    let offered: Vec<String> =
        std::iter::once(String::new()).chain(app.session.project_folders()).filter(|d| *d != main_dir && !folders.covers(d, Kind::Files)).collect();
    let mut add = None;
    let label = tl!("Add a search folder");
    let help = if offered.is_empty() {
        tl!("Every folder of the project is searched already, or it has none.")
    } else {
        tl!("A folder of the project whose files builds should find, as if they were next to the main document.")
    };
    setting(ui, t, label, help, |ui| {
        // A list of folders to add, not a value: it always shows its invitation.
        let choices: Vec<(Option<String>, String)> = offered
            .iter()
            .map(|d| (Some(d.clone()), if d.is_empty() { tl!("The project's top folder").to_owned() } else { format!("{d}/") }))
            .collect();
        let field = t.settings_field_width;
        add = crate::widgets::select(ui, "settings-search-folder", label, field, &None, Some(tl!("Choose a folder…")), &choices).1.flatten();
        None
    });
    // The folders with fonts in them, for a project that has some.
    let fonts: std::collections::BTreeSet<String> =
        app.session.project().paths().filter(|p| is_font(p.as_str())).map(|p| folder_of(p.as_str()).to_owned()).filter(|d| *d != main_dir).collect();
    let mut add_fonts = None;
    if !fonts.is_empty() {
        let choices: Vec<(Option<String>, String)> = fonts
            .into_iter()
            .filter(|d| !folders.covers(d, Kind::Fonts))
            .map(|d| (Some(d.clone()), if d.is_empty() { tl!("The project's top folder").to_owned() } else { format!("{d}/") }))
            .collect();
        let label = tl!("Add a font search folder");
        let help = if choices.is_empty() {
            tl!("Every folder of the project with fonts in it is searched for them already.")
        } else {
            tl!("A folder of the project whose fonts builds should find by name, as if they were installed.")
        };
        setting(ui, t, label, help, |ui| {
            let field = t.settings_field_width;
            add_fonts = crate::widgets::select(ui, "settings-font-folder", label, field, &None, Some(tl!("Choose a folder…")), &choices).1.flatten();
            None
        });
    }
    if let Some(d) = add {
        app.run("build.add_search_folder", json!({"folder": d}));
    }
    if let Some(d) = add_fonts {
        app.run("build.add_search_folder", json!({"folder": d, "for": Kind::Fonts}));
    }
    if let Some((d, kind)) = remove {
        app.run("build.remove_search_folder", json!({"folder": d, "for": kind}));
    }
}

/// What the desktop build does when a document needs a TeX Live package the installed TeX Live
/// lacks (`build.missing_packages`): asked the first time until chosen here or in that question.
fn missing_packages(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    use texcraft_engine::missing::MissingPackages;
    let now = app.session.settings.missing_packages;
    let choices = [
        (MissingPackages::Ask, tl!("Ask the first time")),
        (MissingPackages::Auto, tl!("Download automatically")),
        (MissingPackages::Manual, tl!("Install them myself")),
        (MissingPackages::Off, tl!("Don't download")),
    ];
    let help = tl!(
        "When a document needs a LaTeX package your TeX Live lacks. Download automatically: during the build, from TeX Live's own repository for the year of your TeX Live, so it matches the rest (needs the network). Install them myself: the build's message names the package and how to install it. Don't download: the build stops at the missing package."
    );
    let label = tl!("Missing packages");
    let shown = choices.iter().find(|(m, _)| *m == now).map_or("", |(_, n)| *n);
    let mut chosen = None;
    setting(ui, t, label, help, |ui| {
        let choices = choices.map(|(m, name)| (m, name.to_owned()));
        chosen = crate::widgets::select(ui, "settings-missing-packages", label, t.settings_field_width, &now, Some(shown), &choices).1;
        None
    });
    if let Some(m) = chosen {
        app.run("build.missing_packages", json!({"value": m.name()}));
        app.prefs_changed = true;
    }
}

/// The TeX Live packages shipped beside the program (`build.builtin_packages`): the file builds
/// use, or that it was not found and where it was looked for (AGENTS.md rule 15).
fn builtin_packages(ui: &mut egui::Ui, t: &Tokens) {
    use texcraft_engine::texlive_bundle::{FILE_NAME, status};
    let Some(b) = status() else { return };
    let (state, help) = match (&b.found, b.off) {
        (Some(p), _) => {
            (tl!("In use"), tf!("{file}: common documents build with no TeX Live installed and no network.", file = p.display()))
        }
        (None, true) => (
            tl!("Turned off"),
            tl!("RETEX_BUNDLE=none turns them off: builds use an installed TeX Live, and the packages it lacks are downloaded only when Missing packages allows it.")
                .to_owned(),
        ),
        (None, false) => {
            let places = b.looked_in.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
            (
                tl!("Not found"),
                tf!(
                    "The file {file} was not found. Looked in: {places}. Builds use an installed TeX Live, and the packages it lacks are downloaded only when Missing packages allows it. Installing TeXCraft again puts the file back.",
                    file = FILE_NAME,
                    places = places
                ),
            )
        }
    };
    let name = tl!("Built-in packages");
    setting(ui, t, name, &help, |ui| {
        let color = if b.found.is_some() { t.text } else { t.warning };
        let _ = ui.label(RichText::new(state).color(color)).accessible_name(format!("{name}: {state}"));
        None
    });
}

/// Where the browser build downloads the TeX Live packages its own TeX files lack: TeXCraft's
/// server, another one (its address typed, applied with Enter) or none (`build.package_server`).
fn package_server(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    use texcraft_engine::packages::PackageServer;
    let server = app.session.settings.package_server.clone();
    let help = tl!(
        "The LaTeX packages a document needs and the browser's own TeX files lack are downloaded from this server, once. Off: the build goes on without them."
    );
    // `default` is the site's server when its texcraft.toml names one.
    let default = if app.session.site_package_server().is_some() { tl!("This site's server") } else { tl!("TeXCraft's server") };
    let choices = [default, tl!("Another server"), tl!("Off")];
    let custom = matches!(server, PackageServer::Custom(_)) || app.view.package_server_draft.is_some();
    let shown = match server {
        PackageServer::Off if !custom => 2,
        _ if custom => 1,
        _ => 0,
    };
    let mut chosen = None;
    setting(ui, t, tl!("Package server"), help, |ui| {
        let choices: Vec<(usize, String)> = choices.iter().enumerate().map(|(i, name)| (i, (*name).to_owned())).collect();
        chosen = crate::widgets::select(ui, "settings-package-server", tl!("Package server"), t.settings_field_width, &shown, None, &choices).1;
        None
    });
    match chosen {
        Some(0) => {
            app.view.package_server_draft = None;
            app.run("build.package_server", json!({"server": "default"}));
        }
        Some(1) if !custom => app.view.package_server_draft = Some(String::new()),
        Some(2) => {
            app.view.package_server_draft = None;
            app.run("build.package_server", json!({"server": "off"}));
        }
        _ => {}
    }
    if !(custom || chosen == Some(1)) {
        return;
    }
    let mut text = app.view.package_server_draft.clone().unwrap_or_else(|| server.base().unwrap_or_default().to_owned());
    let mut apply = false;
    let help =
        tl!("The https:// address of a TeX Live mirror laid out by year, then snapshot, whose server lets this site read it. Press Enter to use it.");
    setting(ui, t, tl!("Server address"), help, |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text("https://…/tlnet").desired_width(t.settings_field_width));
        apply = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        Some(r)
    });
    if apply && app.run("build.package_server", json!({"server": text.trim()})).is_some() {
        app.view.package_server_draft = None;
    } else {
        app.view.package_server_draft = Some(text);
    }
}

/// The kinds of build message hidden from the log (Hide Like This), this project's then every
/// project's, each with Show Again.
fn hidden_messages(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let project = app.session.hidden_for_project();
    let user = app.session.hidden_for_user().to_vec();
    // The search finds the kinds hidden, not this heading.
    let searching = searching(ui);
    if project.is_empty() && user.is_empty() {
        if searching {
            return;
        }
        let none = tl!("No kind of message is hidden. In the build log, Hide Like This hides a warning's kind, here or in all projects.");
        form_row(ui, t, None, none, |_| {});
        return;
    }
    let mut show = None;
    for (kinds, scope, help) in [(&project, "project", tl!("Hidden in this project.")), (&user, "user", tl!("Hidden in all projects."))] {
        for kind in kinds {
            setting(ui, t, kind, help, |ui| {
                // Named after its label, then the kind it shows again.
                let r = ui.button(tl!("Show Again"));
                if r.clicked() {
                    show = Some((kind.clone(), scope));
                }
                let _ = r.accessible_name(format!("{}: {kind}", tl!("Show Again")));
                None
            });
        }
    }
    if let Some((kind, scope)) = show {
        app.run("build.show_messages", json!({"kind": kind, "scope": scope}));
        app.prefs_changed = true;
    }
}

/// The kind of PDF a build makes, and for print its standard, bleed and crop marks.
fn output(app: &mut App, ui: &mut egui::Ui, t: &Tokens, options: texcraft_engine::BuildOptions) {
    let help = tl!(
        "For reading on a screen; accessible (tagged, PDF/UA, checked for screen readers); or for print (a PDF/X, checked as printers check it)."
    );
    let help = crate::project_settings::help(app, &["output", "pdfx", "bleed_mm", "crop_marks"], help);
    setting(ui, t, tl!("PDF for"), &help, |ui| {
        let kinds = [Output::Screen, Output::Accessible, Output::Print];
        let labels = [(tl!("Screen"), None), (tl!("Accessible"), None), (crate::i18n::tc("pdf", "Print"), None)];
        let selected = kinds.iter().position(|k| *k == options.output).unwrap_or(0);
        if let Some(i) = widgets::segmented(ui, t, "settings-output", &labels, selected) {
            let kind = kinds.get(i).copied().unwrap_or_default();
            app.run("build.options", json!({"output": kind}));
        }
        None
    });
    if options.output != Output::Print {
        return;
    }
    setting(
        ui,
        t,
        tl!("PDF/X standard"),
        tl!("PDF/X-4 keeps colour profiles and transparency; PDF/X-1a is CMYK only, for older print workflows."),
        |ui| {
            let standards = [PdfX::X4, PdfX::X1a].map(|s| (s, s.name().to_owned()));
            let shown = options.pdfx.name();
            let field = t.settings_field_width;
            let (_, chosen) = crate::widgets::select(ui, "settings-pdfx", tl!("PDF/X standard"), field, &options.pdfx, Some(shown), &standards);
            if let Some(standard) = chosen {
                app.run("build.options", json!({"pdfx": standard}));
            }
            None
        },
    );
    setting(ui, t, tl!("Bleed"), tl!("How far the art may run past the page's edges, to be trimmed off; printers often ask for 3 mm."), |ui| {
        let mut mm = options.bleed_mm;
        let r = ui.add(egui::Slider::new(&mut mm, 0.0..=texcraft_engine::MAX_BLEED_MM).step_by(0.5).suffix(" mm"));
        // The slider's number has no unit for a screen reader: said as its box shows it.
        let _ = ui.ctx().accesskit_node_builder(r.id, |node| node.set_value(format!("{mm:.1} mm")));
        if r.changed() {
            app.run("build.options", json!({"bleed_mm": mm}));
        }
        Some(r)
    });
    if let Some(on) = toggle(ui, t, tl!("Crop marks"), tl!("Marks outside the bleed that show where to trim."), options.crop_marks, true) {
        app.run("build.options", json!({"crop_marks": on}));
    }
}

/// Show advanced tools: more editing commands in the menus, for those who want them; the menus
/// stay simple without (#124 is the first).
fn advanced_tools(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let help = tl!(
        "More editing commands in the menus, such as Edit › Change Case. Off, they stay in All Commands (Ctrl+Shift+P) and keep their shortcuts."
    );
    if let Some(on) = toggle(ui, t, tl!("Show advanced tools"), help, app.prefs.advanced, true) {
        app.prefs.advanced = on;
        app.prefs_changed = true;
    }
}

/// Standard or Vim key bindings in the editor; shown in the Editor and the Keyboard tabs, where
/// people look for it.
fn key_bindings(app: &mut App, ui: &mut egui::Ui, t: &Tokens, salt: &str) {
    setting(ui, t, tl!("Editor key bindings"), tl!("Standard editing keys, or Vim's modes and commands."), |ui| {
        let options = [(crate::i18n::tc("keys", "Standard"), None), (tl!("Vim"), None)];
        if let Some(i) = widgets::segmented(ui, t, salt, &options, usize::from(app.prefs.vim)) {
            app.prefs.vim = i == 1;
            app.prefs_changed = true;
        }
        None
    });
}

/// General: the one name that reviews, live sessions and versions carry (#108, #205), the email
/// versions carry, and the key that tells this person's comments from others of the same name.
fn general(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    section(app, ui, t, tl!("Name, email and key"), |app, ui| identity(app, ui, t));
}

/// The name comments and live sessions carry, and the key that tells this person's comments from
/// others of the same name.
fn identity(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let current = app.prefs.identity.clone();
    let mut name = current.as_ref().map(|i| i.name.clone()).unwrap_or_default();
    let before = name.clone();
    setting(ui, t, tl!("Your name"), tl!("Shown with your comments, to those you work with live, and carried by your versions."), |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(t.settings_field_width));
        Some(r)
    });
    if name != before && !name.trim().is_empty() {
        // One name for comments, live sessions and versions (#108, #205).
        app.run("git.set_identity", json!({"name": name.trim()}));
    }
    // Typed is set: there is no second step (the key is made with the name).
    if !name.trim().is_empty()
        && current.as_ref().is_none_or(|i| i.name != name.trim())
        && let Err(e) = crate::prefs::set_name(app, &name)
    {
        app.view.status = Some((e, true));
    }
    email(app, ui, t);
    if let Some(identity) = &app.prefs.identity {
        let fingerprint = identity.author().fingerprint();
        setting(ui, t, tl!("Your key"), tl!("Made on this computer with your name; others see this short form of it."), |ui| {
            Some(ui.label(RichText::new(fingerprint).font(t.code_font()).color(t.text)))
        });
        if !searching(ui) {
            let said =
                tl!("The key's secret half is kept in the preferences file. There are no accounts: the name and key are all a comment carries.");
            form_row(ui, t, None, said, |_| {});
        }
    }
}

/// The email versions carry (#205): TeXCraft's own, or where the one used comes from.
fn email(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let known = app.session.execute("git.identity", &json!({})).unwrap_or_default();
    let own = known["texcraft"]["email"].as_str().unwrap_or_default().to_owned();
    let git = known["git"]["email"].as_str().unwrap_or_default().to_owned();
    let help = if !own.is_empty() {
        tl!("Your versions (git commits) carry it with your name.").to_owned()
    } else if !git.is_empty() {
        tl!("Your versions use {email}, from git's own configuration (~/.gitconfig), until you give one here.").replace("{email}", &git)
    } else {
        tl!("Your versions (git commits) carry it with your name. None yet: TeXCraft asks for it at the first version.").to_owned()
    };
    let mut text = app.view.email_draft.clone().unwrap_or(own.clone());
    let mut field = None;
    setting(ui, t, tl!("Your email"), &help, |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text(git.as_str()).desired_width(t.settings_field_width));
        field = Some(r.clone());
        Some(r)
    });
    let Some(field) = field else { return };
    if field.changed() {
        let typed = text.trim();
        if typed.is_empty() || texcraft_engine::cmd::identity::check_email(typed).is_ok() {
            app.run("git.set_identity", json!({"email": typed}));
            app.view.email_draft = None;
        } else {
            app.view.email_draft = Some(text.clone());
        }
    }
    if app.view.email_draft.is_some() && !field.has_focus() {
        let said = tl!("Not an email yet: it reads as name@example.org. Versions keep the one before.");
        let label = ui.label(RichText::new(said).font(t.small()).color(t.error));
        crate::status::announce(ui, &label, said);
    }
    let repository = known["repository"]["email"].as_str().unwrap_or_default();
    if !repository.is_empty() && !searching(ui) {
        let said = tl!("This project's repository sets its own email, {email}, which its versions carry.").replace("{email}", repository);
        form_row(ui, t, None, &said, |_| {});
    }
}

fn keyboard(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    section(app, ui, t, tl!("Keys"), |app, ui| {
        key_bindings(app, ui, t, "settings-keys-keyboard");
        shortcuts_row(app, ui, t);
    });
}

/// Keyboard shortcuts, with Change Shortcuts…, which opens the Keyboard Shortcuts dialog over
/// Settings.
fn shortcuts_row(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    setting(ui, t, tl!("Keyboard shortcuts"), tl!("See and change the shortcut of every command."), |ui| {
        shortcut_buttons(app, ui);
        None
    });
    setting(ui, t, tl!("Shortcut scheme"), tl!("The shortcuts TeXCraft starts from: its own, or those of another editor you know."), |ui| {
        scheme_choice(app, ui);
        None
    });
}

/// The scheme in use, and Change Scheme…, which shows the others and what each would change.
fn scheme_choice(app: &mut App, ui: &mut egui::Ui) {
    ui.label(app.keys.scheme().label());
    if ui.button(tl!("Change Scheme…")).clicked() {
        crate::ui_cmd::run(app, "shortcuts.scheme");
    }
}

/// Whether Settings shows its Shortcuts page: the keys pressed are the shortcuts' editor's then.
pub(crate) fn shows_shortcuts(app: &App) -> bool {
    matches!(app.view.dialog, Some(Dialog::Settings))
        && app.view.settings_search.trim().is_empty()
        && PAGES.get(app.view.settings_tab).is_some_and(|p| p.page == Page::Shortcuts)
}

/// Settings › Shortcuts: what the page is for, and Change Shortcuts…, which opens the Keyboard
/// Shortcuts dialog over Settings (craft-menu's, a modal of its own since craft-libs moved it
/// onto its UI runtime). Each change in it is kept in the preferences at once.
fn shortcuts_page(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    ui.add(egui::Label::new(RichText::new(tl!("See and change the shortcut of every command.")).color(t.text_muted)).wrap());
    ui.add_space(t.unit * 3.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(tl!("Shortcut scheme:"));
        scheme_choice(app, ui);
    });
    let about = tl!("The shortcuts TeXCraft starts from: its own, or those of another editor you know. Shortcuts you set yourself stay on top.");
    ui.add(egui::Label::new(RichText::new(about).color(t.text_muted)).wrap());
    ui.add_space(t.unit * 3.0);
    ui.horizontal_wrapped(|ui| shortcut_buttons(app, ui));
    ui.add_space(t.unit);
    let about = tl!(
        "Import Shortcuts… reads the shortcuts you set in VS Code, a JetBrains IDE, TeXstudio or Kile from that editor's own file, and shows what would change first."
    );
    ui.add(egui::Label::new(RichText::new(about).color(t.text_muted)).wrap());
}

/// Change Shortcuts… and Import Shortcuts….
fn shortcut_buttons(app: &mut App, ui: &mut egui::Ui) {
    if ui.button(tl!("Change Shortcuts…")).clicked() {
        crate::dialogs::open_shortcuts(app, None);
    }
    if ui.button(tl!("Import Shortcuts…")).clicked() {
        crate::ui_cmd::run(app, "shortcuts.import");
    }
}

/// One level of indentation in the source (#122): as the file indents, a tab, or a number of
/// spaces. Tab and Shift+Tab on selected lines, Edit › Indent Lines and Unindent Lines, and a new
/// environment's contents use it.
fn indentation(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    use crate::prefs::{INDENT_WIDTHS, Indent};
    let choices = [(Indent::Detect, tl!("As the file does")), (Indent::Tab, tl!("A tab")), (Indent::Spaces, tl!("Spaces"))];
    let now = app.prefs.indent;
    let shown = choices.iter().find(|(c, _)| *c == now).map_or("", |(_, n)| *n);
    let label = tl!("Indentation");
    let help = tl!(
        "One level of indentation in the source, for Tab and Shift+Tab on selected lines and Edit › Indent Lines. As the file does: tabs or spaces as the file already indents, and the number of spaces here for a file that does not indent yet."
    );
    let help = crate::project_settings::help(app, &["indent", "indent_width"], help);
    setting(ui, t, label, &help, |ui| {
        let mut changed = false;
        let choices = choices.map(|(c, name)| (c, name.to_owned()));
        if let (_, Some(c)) = crate::widgets::select(ui, "settings-indent", label, t.settings_field_width, &now, Some(shown), &choices) {
            app.prefs.indent = c;
            changed = true;
        }
        if app.prefs.indent != Indent::Tab {
            let mut width = app.prefs.indent_width.clamp(*INDENT_WIDTHS.start(), *INDENT_WIDTHS.end());
            let r = ui.add(egui::DragValue::new(&mut width).range(INDENT_WIDTHS).suffix(tl!(" spaces"))).accessible_name(tl!("Spaces in one level"));
            if r.changed() {
                app.prefs.indent_width = width;
                changed = true;
            }
        }
        if changed {
            app.prefs_changed = true;
        }
        None
    });
}

/// How wide the formatted view's text is (#188): the same choice as View › Text Width, through
/// its commands.
fn text_width(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    use crate::prefs::TextWidth;
    let name = |w: TextWidth| match w {
        TextWidth::Narrow => tl!("Narrow"),
        TextWidth::Automatic => tl!("Automatic"),
        TextWidth::Wide => tl!("Wide"),
        TextWidth::Full => tl!("As wide as the pane"),
    };
    let now = app.prefs.text_width;
    let label = tl!("Formatted text width");
    let help = tl!(
        "How wide the formatted view's text is. Automatic: a comfortable line that grows with the pane, up to a long one. The widths follow the text's size, and never go past the pane."
    );
    let mut chosen = None;
    setting(ui, t, label, help, |ui| {
        let choices = TextWidth::ALL.map(|w| (w, name(w).to_owned()));
        chosen = crate::widgets::select(ui, "settings-text-width", label, t.settings_field_width, &now, None, &choices).1;
        None
    });
    if let Some(w) = chosen {
        crate::ui_cmd::run(app, &format!("view.text_width.{}", w.name()));
    }
}
