//! The Settings dialog: appearance, the editor, building and the keyboard. Each change applies at
//! once and is kept in the preferences; engine settings change through engine commands.

use egui::{Align, Color32, Layout, RichText};
use serde_json::json;
use texcraft_engine::{Engine, Output, PdfX};

use crate::dialogs::Dialog;
use crate::i18n::trn;
use crate::prefs::ThemePref;
use crate::theme::Tokens;
use crate::{App, widgets};

const TABS: &[(&str, &str)] = &[
    (tn!("Appearance"), "settings"),
    (tn!("Editor"), "file-code"),
    (tn!("Building"), "play"),
    (tn!("Keyboard"), "text-cursor-input"),
    (tn!("Review"), "message-square-text"),
    (tn!("AI"), crate::ai::ICON),
    (tn!("Accounts"), "link"),
];

pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let narrow = crate::sheet::narrow(ctx, &t);
    // Escape clears the search first; the next one closes Settings.
    if !app.view.settings_search.is_empty() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
        app.view.settings_search.clear();
    }
    // On a phone the sections are a list, each opening as a page of its own with Back to it.
    let page = narrow && app.view.settings_page;
    if narrow && starts_over(app, ctx) {
        crate::sheet::to_top(ctx, "texcraft-settings");
    }
    let leave = if page { crate::sheet::Leave::Back(tl!("Back to Settings")) } else { crate::sheet::Leave::Close };
    let mut close = false;
    let shown = crate::sheet::show(ctx, &t, "texcraft-settings", 720.0, leave, |ui| {
        if narrow {
            if page {
                let label = TABS.get(app.view.settings_tab).map_or("", |(l, _)| crate::i18n::t(l));
                crate::dialogs::title(ui, &t, label);
                ui.spacing_mut().item_spacing.y = t.unit * 3.0;
                section(app, ui, &t);
            } else {
                crate::dialogs::title(ui, &t, tl!("Settings"));
                search_field(app, ui, ui.available_width());
                if app.view.settings_search.trim().is_empty() {
                    sections(app, ui, &t, true);
                } else {
                    ui.spacing_mut().item_spacing.y = t.unit * 3.0;
                    results(app, ui, &t);
                }
            }
            return;
        }
        // The search beside the title: it takes no room from the sections.
        close = crate::dialogs::header(ui, &t, tl!("Settings"), None, true, |ui| search_field(app, ui, 260.0)).close;
        // As tall as the window allows (the AI tab's Connect is not below the fold); a tab taller
        // than that (a long language, a small window) scrolls, so the title and Close stay.
        // As tall as the window allows, whatever the section (so nothing jumps between them); a
        // section taller than that scrolls, so the title and Close stay. The room is taken
        // explicitly: a centred box sized from its last frame would otherwise never grow.
        let room = (ui.ctx().content_rect().height() - 160.0).max(200.0);
        let searching = !app.view.settings_search.trim().is_empty();
        ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), room), Layout::left_to_right(Align::TOP), |ui| {
            ui.set_min_height(room);
            ui.vertical(|ui| {
                ui.set_width(160.0);
                sections(app, ui, &t, false);
            });
            ui.add_space(t.unit * 4.0);
            // Another section, or other results, start at their top.
            let mut area = egui::ScrollArea::vertical().id_salt("settings-tab").max_height(room).auto_shrink([false, false]);
            if starts_over(app, ui.ctx()) {
                area = area.vertical_scroll_offset(0.0);
            }
            area.show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = t.unit * 3.0;
                    if searching { results(app, ui, &t) } else { section(app, ui, &t) }
                });
            });
        });
    });
    if shown.back {
        app.view.settings_page = false;
        app.view.settings_focus = true;
    }
    if close || shown.close {
        app.view.dialog = None;
        app.view.settings_page = false;
        app.view.settings_search.clear();
    }
}

/// Ctrl+F (Cmd+F on a Mac) while Settings is open gives the keyboard to its search.
pub(crate) fn claim_keys(app: &mut App, ctx: &egui::Context) {
    if !matches!(app.view.dialog, Some(Dialog::Settings)) {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
        app.view.settings_search_focus = true;
        // On a phone the search is on the list of sections.
        app.view.settings_page = false;
    }
}

/// Whether Settings shows something else than on the pass before (another section, or the
/// search's results for other words): it then starts at its top.
fn starts_over(app: &App, ctx: &egui::Context) -> bool {
    let key = egui::Id::unique("texcraft-settings-shown");
    let shown = (app.view.settings_tab, app.view.settings_page, app.view.settings_search.trim().to_owned());
    let last: Option<(usize, bool, String)> = ctx.data_mut(|d| d.get_temp(key));
    ctx.data_mut(|d| d.insert_temp(key, shown.clone()));
    last.is_some_and(|l| l != shown)
}

/// The search field.
fn search_field(app: &mut App, ui: &mut egui::Ui, width: f32) {
    let edit = ui.add(egui::TextEdit::singleline(&mut app.view.settings_search).hint_text(tl!("Search settings")).desired_width(width));
    if std::mem::take(&mut app.view.settings_search_focus) {
        edit.request_focus();
    }
    let _ = edit.accessible_name(tl!("Search settings"));
}

/// How many settings the search found, said to screen readers as it changes. Counted on the
/// pass before: the results are drawn after this line.
fn found_line(ui: &mut egui::Ui, t: &Tokens) {
    let found: usize = ui.data(|d| d.get_temp(found_key())).unwrap_or(0);
    let said = if found == 0 { tl!("No setting matches the search.").to_owned() } else { trn(found, "{n} setting found", "{n} settings found") };
    let label = ui.label(RichText::new(&said).font(t.small()).color(t.text_muted));
    crate::status::announce(ui, &label, &said);
}

fn found_key() -> egui::Id {
    egui::Id::unique("texcraft-settings-found")
}

/// What the search looks for while results are drawn, and how many settings matched.
#[derive(Clone, Default)]
struct Filter {
    /// The words looked for, folded ([`fold`]): a setting matches when it has them all.
    words: Vec<String>,
    /// The section being searched, by name: its settings match its name's words too.
    section: &'static str,
    /// Its name is not shown yet (it is, above its first match).
    heading: bool,
    /// The settings shown, by name and help, so a setting in two sections shows once.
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

/// While results are drawn: whether the setting `name` (with `help`) is one, its section's name
/// shown above the first of them. Otherwise every setting is shown.
fn wanted(ui: &mut egui::Ui, t: &Tokens, name: &str, help: &str) -> bool {
    let Some(mut f) = filter(ui) else { return true };
    let key = (name.to_owned(), help.to_owned());
    if !f.matches(&[name, help, f.section]) || f.shown.contains(&key) {
        return false;
    }
    f.shown.push(key);
    if std::mem::take(&mut f.heading) {
        section_heading(ui, t, f.section);
    }
    ui.data_mut(|d| d.insert_temp(filter_key(), f));
    true
}

/// A section's name above its settings found.
fn section_heading(ui: &mut egui::Ui, t: &Tokens, name: &str) {
    ui.add_space(t.unit * 2.0);
    let r = ui.label(RichText::new(name).font(t.title()));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(name);
    });
}

/// A heading over a group of a section's settings (#97); search results go without them.
fn group(ui: &mut egui::Ui, t: &Tokens, name: &str) {
    if searching(ui) {
        return;
    }
    ui.add_space(t.unit * 3.0);
    let r = ui.label(RichText::new(name).font(t.strong()).color(t.text_muted));
    ui.ctx().accesskit_node_builder(r.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(name);
    });
    widgets::hairline(ui, t);
    ui.add_space(t.unit);
}

/// Whether results are drawn (a section's text that is not a setting is left out then).
fn searching(ui: &egui::Ui) -> bool {
    filter(ui).is_some()
}

/// The search's results: the settings that match, under their sections' names, each usable here.
/// AI and Accounts, not made of settings, show whole when their words match.
fn results(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    found_line(ui, t);
    let mut filter = Filter::new(&app.view.settings_search);
    for (i, (label, _)) in TABS.iter().enumerate() {
        let name = crate::i18n::t(label);
        (filter.section, filter.heading) = (name, true);
        ui.data_mut(|d| d.insert_temp(filter_key(), filter.clone()));
        match i {
            0..=4 => section_at(app, ui, t, i),
            _ => {
                let terms = whole_section_terms(i);
                let mut texts = vec![name];
                texts.extend(terms.iter().map(|t| crate::i18n::t(t)));
                if filter.matches(&texts) {
                    ui.data_mut(|d| d.remove::<Filter>(filter_key()));
                    section_heading(ui, t, name);
                    section_at(app, ui, t, i);
                    filter.shown.push((name.to_owned(), String::new()));
                    continue;
                }
            }
        }
        if let Some(f) = ui.data_mut(|d| d.remove_temp::<Filter>(filter_key())) {
            filter.shown = f.shown;
        }
    }
    ui.data_mut(|d| d.remove::<Filter>(filter_key()));
    let found = filter.shown.len();
    if ui.data(|d| d.get_temp::<usize>(found_key())) != Some(found) {
        ui.data_mut(|d| d.insert_temp(found_key(), found));
        ui.ctx().request_repaint();
    }
}

/// What the sections not made of settings are searched by, besides their names.
fn whole_section_terms(tab: usize) -> &'static [&'static str] {
    match tab {
        5 => &[
            tn!("Endpoint"),
            tn!("Model"),
            tn!("Token"),
            tn!("Connect"),
            tn!("Test Connection"),
            tn!("Use AI features"),
            tn!("Suggest the next words as I type"),
            tn!("Use AI in this project"),
        ],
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

/// Opens Settings: `{"tab": "editor"}` on that tab (by its English name, in lower case);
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
/// Settings at the section its choices come from, with the settings `search` finds, so a quick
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

/// Chooses the tab named `name` (its English name in lower case: `editor`, `ai`), if there is one.
fn choose_tab(app: &mut App, name: &str) {
    if let Some(i) = TABS.iter().position(|(label, _)| label.eq_ignore_ascii_case(name)) {
        app.view.settings_tab = i;
        app.view.settings_page = true;
    }
}

/// The sections: tabs beside the section shown, or on a phone a list whose rows open them.
fn sections(app: &mut App, ui: &mut egui::Ui, t: &Tokens, list: bool) {
    for (i, (label, icon)) in TABS.iter().enumerate() {
        // While the search's results are shown, no section is.
        let selected = !list && app.view.settings_search.trim().is_empty() && app.view.settings_tab == i;
        let row = widgets::Row {
            depth: 0,
            icon,
            label: crate::i18n::t(label),
            selected,
            disclosure: None,
            tag: None,
            icon_color: None,
            muted: false,
            italic: false,
        };
        let r = widgets::row(ui, t, &row);
        // A tab of a tab list, or a button opening its page; not a tree's item.
        let role = if list { egui::accesskit::Role::Button } else { egui::accesskit::Role::Tab };
        // The tab shown is said to be selected (a tab list's state, standards/accessibility.md).
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_role(role);
            if !list {
                node.set_selected(selected);
            }
        });
        if list && app.view.settings_tab == i && std::mem::take(&mut app.view.settings_focus) {
            r.request_focus();
        }
        if r.clicked() {
            app.view.settings_tab = i;
            if list {
                app.view.settings_page = true;
                crate::sheet::focus_leave(ui.ctx(), "texcraft-settings");
            }
        }
    }
}

/// The section chosen.
fn section(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    section_at(app, ui, t, app.view.settings_tab);
}

/// The section `tab`.
fn section_at(app: &mut App, ui: &mut egui::Ui, t: &Tokens, tab: usize) {
    match tab {
        0 => appearance(app, ui, t),
        1 => editor(app, ui, t),
        2 => building(app, ui, t),
        3 => keyboard(app, ui, t),
        4 => review(app, ui, t),
        5 => crate::ai::settings(app, ui, t),
        _ => crate::accounts::settings(app, ui, t),
    }
}

/// A setting: its name and explanation on the left, its control on the right. The control's
/// response, when it returns one, is named after the setting (AGENTS.md rule 21).
pub(crate) fn setting(ui: &mut egui::Ui, t: &Tokens, name: &str, help: &str, control: impl FnOnce(&mut egui::Ui) -> Option<egui::Response>) {
    if !wanted(ui, t, name, help) {
        return;
    }
    // Too narrow for both side by side (a phone): the control goes under its explanation.
    if ui.available_width() < 480.0 {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).font(t.strong()));
            ui.label(RichText::new(help).font(t.small()).color(t.text_muted));
            ui.add_space(t.unit);
            ui.horizontal_wrapped(|ui| {
                if let Some(response) = control(ui) {
                    let _ = response.accessible_name(name);
                }
            });
        });
        return;
    }
    // The explanation 300 points wide, narrower when the control (as wide as it was last frame)
    // would not fit beside it: a slider and its value would cover its end.
    let key = ui.scope_id().with(("setting-control", name));
    let known: Option<f32> = ui.data(|d| d.get_temp(key));
    let gap = 2.0 * ui.spacing().item_spacing.x;
    let text_width = (ui.available_width() - known.unwrap_or(0.0) - gap).clamp(160.0, 300.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(text_width);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).font(t.strong()));
            if !help.is_empty() {
                ui.label(RichText::new(help).font(t.small()).color(t.text_muted));
            }
        });
        let shown = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(response) = control(ui) {
                let _ = response.accessible_name(name);
            }
        });
        let width = shown.response.rect.width();
        if known.is_none_or(|w| (w - width).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(key, width));
            if text_width + gap + width > ui.max_rect().width() + 0.5 {
                ui.ctx().request_discard("a setting's control did not fit beside its explanation");
            }
        }
    });
}

/// A setting whose control is too wide to stand beside its explanation (a row of swatches): its
/// name and explanation, and the control under them.
pub(crate) fn setting_below(ui: &mut egui::Ui, t: &Tokens, name: &str, help: &str, control: impl FnOnce(&mut egui::Ui)) {
    if !wanted(ui, t, name, help) {
        return;
    }
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(name).font(t.strong()));
        ui.label(RichText::new(help).font(t.small()).color(t.text_muted));
        ui.add_space(t.unit);
        control(ui);
    });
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
    setting(
        ui,
        t,
        tl!("Dim the PDF in the dark theme"),
        tl!("The PDF's pages a little darker while the theme is dark, for long sessions; the PDF itself does not change."),
        |ui| {
            let mut on = app.prefs.dim_pdf;
            let r = ui.add(egui::Checkbox::without_text(&mut on));
            if r.changed() {
                crate::ui_cmd::run_with(app, "view.dim_pdf", &json!({"on": on}));
            }
            Some(r)
        },
    );
    let languages = crate::i18n::languages();
    let help = if languages.len() > 1 {
        tl!("The language of menus and messages.")
    } else {
        tl!("This build has English only: translations come from the craft-i18n catalogs.")
    };
    setting(ui, t, tl!("Interface language"), help, |ui| {
        let current = if app.prefs.language == "auto" {
            tl!("System").to_owned()
        } else {
            languages.iter().find(|(c, _)| *c == app.prefs.language).map_or_else(|| app.prefs.language.clone(), |(_, n)| n.clone())
        };
        ui.add_enabled_ui(languages.len() > 1, |ui| {
            let combo =
                craft_ui::ComboBox::from_id_salt("settings-language").width(180.0).height(f32::INFINITY).selected_text(current).show_ui(ui, |ui| {
                    let mut choose = |ui: &mut egui::Ui, code: &str, name: &str| {
                        if ui.selectable_label(app.prefs.language == code, name).clicked() {
                            app.prefs.language = code.to_owned();
                            app.prefs_changed = true;
                            crate::i18n::set_language(code);
                            app.session.set_interface_language(&crate::i18n::spelling_fallback());
                        }
                    };
                    choose(ui, "auto", tl!("System"));
                    for (code, name) in &languages {
                        choose(ui, code, name);
                    }
                });
            let _ = combo.response.accessible_name(tl!("Interface language"));
        });
        None
    });
    // Where it changes nothing (a tiling desktop, an override in the environment), not shown.
    if app.desktop_window && app.title_bar_choice() {
        let detail = if cfg!(target_os = "macos") {
            tl!(
                "The system's title bar above the window, in place of the top bar under the window's buttons. Takes effect when TeXCraft starts again."
            )
        } else {
            tl!("The system's title bar above the window, in place of the window's buttons in the top bar.")
        };
        setting(ui, t, tl!("System title bar"), detail, |ui| {
            let mut on = app.prefs.system_title_bar;
            let r = ui.checkbox(&mut on, "");
            if r.changed() {
                app.prefs.system_title_bar = on;
                app.prefs_changed = true;
            }
            Some(r)
        });
    }
    crate::updates::setting(app, ui, t);
    setting(ui, t, tl!("Show tips at startup"), tl!("A tip of the day on the start page, about a feature that is easy to miss."), |ui| {
        let mut on = app.prefs.show_tips;
        let r = ui.checkbox(&mut on, "");
        if r.changed() {
            crate::tips::set_shown(app, on);
        }
        Some(r)
    });
}

fn editor(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    advanced_tools(app, ui, t);
    // The toolbar's buttons, an advanced tool (#128).
    if app.prefs.advanced {
        let mut customize = false;
        setting(ui, t, tl!("Toolbar"), tl!("Choose the editor toolbar's buttons and their order, in the source and in the formatted view."), |ui| {
            customize = ui.button(tl!("Customize Toolbar…")).clicked();
            None
        });
        if customize {
            crate::ui_cmd::run(app, "view.toolbar.customize");
        }
    }
    setting(
        ui,
        t,
        tl!("Show breadcrumbs"),
        tl!("Above the source, the file and the headings the caret is under; each lists the headings beside it."),
        |ui| {
            let r = ui.add(egui::Checkbox::without_text(&mut app.prefs.breadcrumbs));
            if r.changed() {
                app.prefs_changed = true;
            }
            Some(r)
        },
    );
    setting(
        ui,
        t,
        tl!("Show the file map"),
        tl!(
            "At the source's right edge, the whole file drawn small, with the part in view, problems, matches, the caret and comments marked. Click it to show that place; drag it to scroll."
        ),
        |ui| {
            let r = ui.add(egui::Checkbox::without_text(&mut app.prefs.file_map));
            if r.changed() {
                app.prefs_changed = true;
            }
            Some(r)
        },
    );
    text_width(app, ui, t);
    indentation(app, ui, t);
    setting(
        ui,
        t,
        tl!("Reflow width"),
        tl!("How long Edit › Reflow Paragraph and Vim's gq make the source's lines, in characters: shorter lines stay easy to read at a low zoom."),
        |ui| {
            let mut width = app.prefs.reflow_width.clamp(crate::prefs::REFLOW_MIN, crate::prefs::REFLOW_MAX);
            let r = ui
                .add(egui::DragValue::new(&mut width).range(crate::prefs::REFLOW_MIN..=crate::prefs::REFLOW_MAX).suffix(tl!(" characters")))
                .accessible_name(tl!("Reflow width"));
            if r.changed() {
                app.prefs.reflow_width = width;
                app.prefs_changed = true;
            }
            Some(r)
        },
    );
    setting(ui, t, tl!("Show formula preview"), tl!("With the caret in a formula in the source, the formula typeset above it."), |ui| {
        let r = ui.add(egui::Checkbox::without_text(&mut app.prefs.formula_preview));
        if r.changed() {
            app.prefs_changed = true;
        }
        Some(r)
    });
    group(ui, t, tl!("Typing"));
    setting(
        ui,
        t,
        tl!("Font size"),
        tl!("The size of the source text, in points; the formatted view's text follows it. Ctrl with the mouse wheel over the text changes it too."),
        |ui| {
            let mut size = app.prefs.editor_font_size;
            ui.label(crate::i18n::measure(f64::from(size), 1, "{n} pt"));
            let r = ui.add(egui::Slider::new(&mut size, crate::prefs::TEXT_SIZE_MIN..=crate::prefs::TEXT_SIZE_MAX).step_by(0.5).show_value(false));
            if r.changed() {
                app.set_text_size(size);
            }
            Some(r)
        },
    );
    // The size chosen, on a line of LaTeX.
    if !searching(ui) {
        let preview = egui::text::LayoutJob::simple_singleline(
            "\\section{Introduction} % E = mc^2".to_owned(),
            app.tokens.code_font(),
            app.tokens.syntax_command,
        );
        egui::Frame::new().fill(t.surface).stroke(t.hairline()).corner_radius(t.corner()).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(preview);
        });
    }
    let mut autosave = app.session.settings.autosave;
    setting(
        ui,
        t,
        tl!("Save automatically"),
        tl!(
            "Write changes shortly after typing stops, and keep versions of the project by themselves. Off, File › Save saves, and closing asks about changes not saved."
        ),
        |ui| {
            let r = ui.add(egui::Checkbox::without_text(&mut autosave));
            if r.changed() {
                app.run("project.autosave", json!({"on": autosave}));
            }
            Some(r)
        },
    );
    key_bindings(app, ui, t, "settings-keys-editor");
    setting(
        ui,
        t,
        tl!("Close brackets and environments"),
        tl!("Typing an opening bracket, parenthesis or brace adds the closing one, and \\begin{…} adds its \\end{…}."),
        |ui| {
            let mut on = app.prefs.auto_close;
            let r = ui.checkbox(&mut on, "");
            if r.changed() {
                app.prefs.auto_close = on;
                app.prefs_changed = true;
            }
            Some(r)
        },
    );
    group(ui, t, tl!("Spelling"));
    spelling(app, ui, t);
    group(ui, t, tl!("Grammar"));
    grammar(app, ui, t);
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
        (_, texcraft_engine::spelling::LanguageFrom::Interface) => {
            tl!("Checking {language}, from the interface's language and the system's region: the document names none.").replace("{language}", &name)
        }
        _ => tl!("Checking {language}.").replace("{language}", &name),
    }
}

/// Spell checking: on, the language (with what is checked now, or why nothing is), comments.
fn spelling(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let options = app.session.settings.spelling.clone();
    setting(ui, t, tl!("Check spelling"), tl!("Misspelled words in the text are underlined; commands, math and verbatim text are skipped."), |ui| {
        let mut on = options.on;
        let r = ui.add(egui::Checkbox::without_text(&mut on));
        if r.changed() {
            app.run("language.spelling_options", json!({"on": on}));
        }
        Some(r)
    });
    let name = spelling_language_name;
    let help = spelling_help(app);
    setting(ui, t, tl!("Spelling language"), &help, |ui| {
        let current = if options.language == "auto" { tl!("From the document").to_owned() } else { name(&options.language) };
        let mut chosen = None;
        let combo = craft_ui::ComboBox::from_id_salt("settings-spelling-language").width(200.0).selected_text(current).show_ui(ui, |ui| {
            if ui.selectable_label(options.language == "auto", tl!("From the document")).clicked() {
                chosen = Some("auto");
            }
            for (tag, n) in SPELLING_LANGUAGES {
                if ui.selectable_label(options.language.eq_ignore_ascii_case(tag), crate::i18n::t(n)).clicked() {
                    chosen = Some(tag);
                }
            }
        });
        let _ = combo.response.accessible_name(tl!("Spelling language"));
        if let Some(tag) = chosen {
            app.run("language.spelling_options", json!({"language": tag}));
        }
        None
    });
    setting(ui, t, tl!("Check comments"), tl!("Also check the text after % in the source."), |ui| {
        let mut on = options.comments;
        let r = ui.add_enabled(options.on, egui::Checkbox::without_text(&mut on));
        if r.changed() {
            app.run("language.spelling_options", json!({"comments": on}));
        }
        Some(r)
    });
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
        setting(ui, t, tl!("Check grammar (English)"), help, |ui| {
            let mut off = false;
            Some(ui.add_enabled(false, egui::Checkbox::without_text(&mut off)))
        });
        return;
    }
    let options = app.session.settings.grammar.clone();
    let help = match app.session.grammar_ready() {
        Err(why) if options.on => crate::i18n::msg(&why),
        _ => tl!("Grammar problems in English text are underlined with a double line, checked on this computer by Harper; spelling stays with the spell checker.").to_owned(),
    };
    setting(ui, t, tl!("Check grammar (English)"), &help, |ui| {
        let mut on = options.on;
        let r = ui.add(egui::Checkbox::without_text(&mut on));
        if r.changed() {
            app.run("grammar.options", json!({"on": on}));
            app.prefs_changed = true;
        }
        Some(r)
    });
    // The kinds of rules, a row each without an explanation of its own: one caption says what
    // they are (#97: six rows saying "Rules of this kind are checked." made the page long).
    if !searching(ui) {
        ui.label(RichText::new(tl!("The kinds of grammar rules checked:")).font(t.small()).color(t.text_muted));
    }
    let mut turned = None;
    for &(id, _) in &texcraft_engine::grammar::GROUPS {
        setting(ui, t, grammar_group(id), "", |ui| {
            let mut on = !options.groups_off.contains(id);
            let r = ui.add_enabled(options.on, egui::Checkbox::without_text(&mut on));
            if r.changed() {
                turned = Some((id, on));
            }
            Some(r)
        });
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
    let mut auto = app.session.settings.auto_compile;
    let delay = app.session.settings.auto_compile_delay_ms;
    setting(ui, t, tl!("Compile automatically"), tl!("Build the PDF when typing pauses."), |ui| {
        let r = ui.add(egui::Checkbox::without_text(&mut auto));
        if r.changed() {
            app.run("build.auto", json!({"on": auto, "delay_ms": delay}));
        }
        Some(r)
    });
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
    setting(ui, t, tl!("Engine"), tl!("How the document is typeset: as LuaLaTeX, as pdfLaTeX, or chosen from the document."), |ui| {
        let engines = [(Engine::Auto, tl!("Chosen from the document")), (Engine::LuaLatex, "LuaLaTeX"), (Engine::PdfLatex, "pdfLaTeX")];
        let current = engines.iter().find(|(e, _)| *e == options.engine).map_or("", |(_, n)| *n);
        let mut chosen = None;
        let combo = craft_ui::ComboBox::from_id_salt("settings-engine").width(200.0).selected_text(current).show_ui(ui, |ui| {
            for (engine, name) in engines {
                if ui.selectable_label(options.engine == engine, name).clicked() {
                    chosen = Some(engine);
                }
            }
        });
        let _ = combo.response.accessible_name(tl!("Engine"));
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
    setting(ui, t, tl!("Stop at the first error"), tl!("Otherwise the build goes on and reports every error."), |ui| {
        let mut on = options.halt_on_error;
        let r = ui.add(egui::Checkbox::without_text(&mut on));
        if r.changed() {
            app.run("build.options", json!({"halt_on_error": on}));
        }
        Some(r)
    });
    setting(ui, t, tl!("Draft images"), tl!("Draw images as framed boxes with their names, for faster builds."), |ui| {
        let mut on = options.draft_images;
        let r = ui.add(egui::Checkbox::without_text(&mut on));
        if r.changed() {
            app.run("build.options", json!({"draft_images": on}));
        }
        Some(r)
    });
    output(app, ui, t, options);
    // The browser's engine downloads from TeXCraft's package server; the desktop's retex from
    // TeX Live's repository, when this setting lets it.
    if cfg!(target_arch = "wasm32") {
        package_server(app, ui, t);
    } else {
        missing_packages(app, ui, t);
    }
    search_folders(app, ui, t);
    hidden_messages(app, ui, t);
}

/// The project's search folders (`build.search_folders`): each with Remove, then a folder of the
/// project to add. They are kept in the project's latexmkrc, so they go wherever the project goes.
fn search_folders(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    use texcraft_engine::search::FolderProblem;
    let searching = searching(ui);
    if !searching {
        ui.add_space(t.unit * 3.0);
        ui.label(RichText::new(tl!("Search folders")).font(t.strong()));
    }
    let Some(folders) = app.session.search_folders() else {
        if !searching {
            let none = tl!("Open a project with a main document to choose the folders its builds search.");
            ui.label(RichText::new(none).font(t.small()).color(t.text_muted));
        }
        return;
    };
    if !searching {
        let about = tf!(
            "Builds look for packages, classes, themes and other files next to the main document and in TeX Live. Folders added here are searched too, with their subfolders. They are kept in the project's {file}, which latexmk and Overleaf also read.",
            file = folders.file
        );
        ui.label(RichText::new(about).font(t.small()).color(t.text_muted));
    }
    let mut remove = None;
    for f in &folders.folders {
        let shown = match &f.folder {
            Some(d) if d.is_empty() => tl!("The project's top folder").to_owned(),
            Some(d) => format!("{d}/"),
            None => f.written.clone(),
        };
        let help = match (f.problem, f.subfolders) {
            (Some(FolderProblem::OutsideProject), _) => {
                tf!("Not searched: {written} is outside the project, and builds use a copy of the project.", written = f.written)
            }
            (Some(FolderProblem::NoSuchFolder), _) => tf!("Not searched: the project has no folder {written}.", written = f.written),
            (None, true) => tf!("Searched with its subfolders (line {line} of {file}).", line = f.line, file = folders.file),
            (None, false) => tf!("Searched without its subfolders (line {line} of {file}).", line = f.line, file = folders.file),
        };
        setting(ui, t, &shown, &help, |ui| {
            let folder = f.folder.clone();
            let r = ui.add_enabled(folder.is_some(), egui::Button::new(tl!("Remove")));
            if r.clicked() {
                remove = folder;
            }
            let _ = r.accessible_name(format!("{}: {shown}", tl!("Remove")));
            None
        });
    }
    if !folders.unread.is_empty() && !searching {
        let lines = folders.unread.iter().map(usize::to_string).collect::<Vec<_>>().join(", ");
        let said = tf!(
            "Lines {lines} of {file} set TEXINPUTS in a way TeXCraft does not read: write ensure_path('TEXINPUTS', './folder//'); instead.",
            lines = lines,
            file = folders.file
        );
        ui.label(RichText::new(said).font(t.small()).color(t.text_muted));
    }
    let main_dir = app.session.project().main().map(|m| texcraft_engine::search::folder_of(m.as_str()).to_owned()).unwrap_or_default();
    // The project's top folder first (#133): a document in a subfolder may use a class there.
    let offered: Vec<String> =
        std::iter::once(String::new()).chain(app.session.project_folders()).filter(|d| *d != main_dir && !folders.covers(d)).collect();
    let mut add = None;
    let label = tl!("Add a search folder");
    let help = if offered.is_empty() {
        tl!("Every folder of the project is searched already, or it has none.")
    } else {
        tl!("A folder of the project whose files builds should find, as if they were next to the main document.")
    };
    setting(ui, t, label, help, |ui| {
        let combo =
            craft_ui::ComboBox::from_id_salt("settings-search-folder").width(200.0).selected_text(tl!("Choose a folder…")).show_ui(ui, |ui| {
                for d in &offered {
                    let shown = if d.is_empty() { tl!("The project's top folder").to_owned() } else { format!("{d}/") };
                    if ui.selectable_label(false, shown).clicked() {
                        add = Some(d.clone());
                    }
                }
            });
        let _ = combo.response.accessible_name(label);
        None
    });
    if let Some(d) = add {
        app.run("build.add_search_folder", json!({"folder": d}));
    }
    if let Some(d) = remove {
        app.run("build.remove_search_folder", json!({"folder": d}));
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
        let combo = craft_ui::ComboBox::from_id_salt("settings-missing-packages").width(200.0).selected_text(shown).show_ui(ui, |ui| {
            for (m, name) in choices {
                if ui.selectable_label(m == now, name).clicked() {
                    chosen = Some(m);
                }
            }
        });
        let _ = combo.response.accessible_name(label);
        None
    });
    if let Some(m) = chosen {
        app.run("build.missing_packages", json!({"value": m.name()}));
        app.prefs_changed = true;
    }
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
        let combo = craft_ui::ComboBox::from_id_salt("settings-package-server").width(200.0).selected_text(choices[shown]).show_ui(ui, |ui| {
            for (i, name) in choices.iter().enumerate() {
                if ui.selectable_label(i == shown, *name).clicked() {
                    chosen = Some(i);
                }
            }
        });
        let _ = combo.response.accessible_name(tl!("Package server"));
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
        let r = ui.add(egui::TextEdit::singleline(&mut text).hint_text("https://…/tlnet").desired_width(260.0));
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
    if !searching {
        ui.add_space(t.unit * 3.0);
        ui.label(RichText::new(tl!("Hidden messages")).font(t.strong()));
    }
    if project.is_empty() && user.is_empty() {
        if searching {
            return;
        }
        let none = tl!("No kind of message is hidden. In the build log, Hide Like This hides a warning's kind, here or in all projects.");
        ui.label(RichText::new(none).font(t.small()).color(t.text_muted));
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
    setting(ui, t, tl!("PDF for"), help, |ui| {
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
            let standards = [PdfX::X4, PdfX::X1a];
            let mut chosen = None;
            let combo = craft_ui::ComboBox::from_id_salt("settings-pdfx").width(200.0).selected_text(options.pdfx.name()).show_ui(ui, |ui| {
                for standard in standards {
                    if ui.selectable_label(options.pdfx == standard, standard.name()).clicked() {
                        chosen = Some(standard);
                    }
                }
            });
            let _ = combo.response.accessible_name(tl!("PDF/X standard"));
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
    setting(ui, t, tl!("Crop marks"), tl!("Marks outside the bleed that show where to trim."), |ui| {
        let mut on = options.crop_marks;
        let r = ui.add(egui::Checkbox::without_text(&mut on));
        if r.changed() {
            app.run("build.options", json!({"crop_marks": on}));
        }
        Some(r)
    });
}

/// Show advanced tools: more editing commands in the menus, for those who want them; the menus
/// stay simple without (#124 is the first).
fn advanced_tools(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    setting(
        ui,
        t,
        tl!("Show advanced tools"),
        tl!(
            "More editing commands in the menus, such as Edit › Change Case. Off, they stay in All Commands (Ctrl+Shift+P) and keep their shortcuts."
        ),
        |ui| {
            let r = ui.add(egui::Checkbox::without_text(&mut app.prefs.advanced));
            if r.changed() {
                app.prefs_changed = true;
            }
            Some(r)
        },
    );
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

/// The name comments carry, and the key that tells this person's from others of the same name.
fn review(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    let current = app.prefs.identity.clone();
    let mut name = current.as_ref().map_or_else(|| app.view.identity_draft.clone(), |i| i.name.clone());
    setting(ui, t, tl!("Your name"), tl!("Shown with your comments and replies."), |ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut name).desired_width(200.0));
        Some(r)
    });
    match current {
        Some(mut identity) => {
            if name.trim() != identity.name && !name.trim().is_empty() {
                identity.name = name.trim().to_owned();
                app.session.set_author(Some(identity.author()));
                app.prefs.identity = Some(identity.clone());
                app.prefs_changed = true;
            }
            let fingerprint = identity.author().fingerprint();
            setting(ui, t, tl!("Your key"), tl!("Made on this computer for your comments; others see this short form of it."), |ui| {
                Some(ui.label(RichText::new(fingerprint).font(t.code_font()).color(t.text)))
            });
            if !searching(ui) {
                ui.label(
                    RichText::new(tl!(
                        "The key's secret half is kept in the preferences file. There are no accounts: the name and key are all a comment carries."
                    ))
                    .font(t.small())
                    .color(t.text_muted),
                );
            }
        }
        None => {
            app.view.identity_draft = name.clone();
            setting(ui, t, tl!("Your key"), tl!("None yet: it is made with your first comment, or now."), |ui| {
                let r = ui.add_enabled(!name.trim().is_empty(), egui::Button::new(tl!("Make Key")));
                if r.clicked() {
                    match crate::prefs::Identity::new(&name) {
                        Ok(identity) => {
                            app.session.set_author(Some(identity.author()));
                            app.prefs.identity = Some(identity);
                            app.prefs_changed = true;
                        }
                        Err(e) => app.view.status = Some((e, true)),
                    }
                }
                Some(r)
            });
        }
    }
}

fn keyboard(app: &mut App, ui: &mut egui::Ui, t: &Tokens) {
    key_bindings(app, ui, t, "settings-keys-keyboard");
    setting(ui, t, tl!("Keyboard shortcuts"), tl!("See and change the shortcut of every command."), |ui| {
        if ui.button(tl!("Change Shortcuts…")).clicked() {
            app.view.dialog = Some(Dialog::Shortcuts);
        }
        None
    });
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
    setting(ui, t, label, help, |ui| {
        let mut changed = false;
        let combo = craft_ui::ComboBox::from_id_salt("settings-indent").width(160.0).selected_text(shown).show_ui(ui, |ui| {
            for (c, name) in choices {
                if ui.selectable_label(c == now, name).clicked() {
                    app.prefs.indent = c;
                    changed = true;
                }
            }
        });
        let _ = combo.response.accessible_name(label);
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
        let combo = craft_ui::ComboBox::from_id_salt("settings-text-width").width(180.0).selected_text(name(now)).show_ui(ui, |ui| {
            for w in TextWidth::ALL {
                if ui.selectable_label(w == now, name(w)).clicked() {
                    chosen = Some(w);
                }
            }
        });
        let _ = combo.response.accessible_name(label);
        None
    });
    if let Some(w) = chosen {
        crate::ui_cmd::run(app, &format!("view.text_width.{}", w.name()));
    }
}
