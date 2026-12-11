//! The editor toolbar's buttons, which the user chooses and orders (#128): a list per view, the
//! source's and the formatted view's, since their buttons and their order differ (the formatted
//! view's show where the caret is, it has a paragraph style where the source has a Heading menu).
//! A list holds commands by id, the menus of several commands as units ([`HEADING`],
//! [`PARAGRAPH_STYLE`], [`FORMULA`], [`REFERENCES`]; Table is its size grid) and separators.
//! A view without a list of its own shows [`defaults`], the toolbar as it was before it could be
//! chosen, so a later default reaches those who never changed it.
//!
//! The list is a preference, changed through `view.toolbar.set` and `view.toolbar.reset` (the
//! Customize Toolbar dialog, [`crate::toolbar_dialog`], runs them, as agents can). When the pane is
//! narrow, the buttons at the end give way to the More formatting menu one at a time, each with
//! the separator before it; the paragraph style goes there first, alone, when it does not fit with
//! the buttons after it.

use egui::{Sense, Ui, vec2};
use serde_json::Value;

use crate::App;
use crate::theme::{Tokens, blend};
use crate::ui_cmd::{self, UI_COMMANDS};
use crate::widgets;

/// Which toolbar: the source's or the formatted view's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Bar {
    Source,
    Formatted,
}

impl Bar {
    pub(crate) const ALL: [Self; 2] = [Self::Source, Self::Formatted];

    /// Its name in the preferences and the commands' parameters.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Formatted => "formatted",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }
}

/// A line between two buttons.
pub(crate) const SEPARATOR: &str = "separator";
/// The source's Heading menu: Body Text, and Section to Subparagraph Heading.
pub(crate) const HEADING: &str = "toolbar.heading";
/// The formatted view's paragraph style: Body Text, Heading 1 to 3, showing the caret's.
pub(crate) const PARAGRAPH_STYLE: &str = "toolbar.paragraph_style";
/// The Formula menu: inline, displayed and numbered formulas (and Symbols… in the source).
pub(crate) const FORMULA: &str = "toolbar.formula";
/// The References menu: Cross-Reference and Citation.
pub(crate) const REFERENCES: &str = "toolbar.references";

const SOURCE: &[&str] = &[
    SEPARATOR,
    HEADING,
    "edit.bold",
    "edit.italic",
    SEPARATOR,
    FORMULA,
    REFERENCES,
    "edit.link",
    SEPARATOR,
    "edit.figure",
    "edit.table",
    SEPARATOR,
    "edit.itemize",
    "edit.enumerate",
    SEPARATOR,
    "edit.comment",
    SEPARATOR,
    "edit.symbols",
];

const FORMATTED: &[&str] = &[
    SEPARATOR,
    PARAGRAPH_STYLE,
    "edit.bold",
    "edit.italic",
    "edit.code",
    SEPARATOR,
    "edit.itemize",
    "edit.enumerate",
    "edit.outdent",
    "edit.indent",
    SEPARATOR,
    "edit.link",
    "edit.footnote",
    "edit.cite",
    "edit.ref",
    "edit.comment",
    SEPARATOR,
    FORMULA,
    "edit.symbols",
    SEPARATOR,
    "edit.table",
    "edit.figure",
    SEPARATOR,
    "view.hide_commands",
];

/// The toolbar `bar` shows by default.
pub(crate) fn defaults(bar: Bar) -> &'static [&'static str] {
    match bar {
        Bar::Source => SOURCE,
        Bar::Formatted => FORMATTED,
    }
}

/// The menus of several commands `bar` can show, each a unit of the toolbar.
pub(crate) fn menus(bar: Bar) -> &'static [&'static str] {
    match bar {
        Bar::Source => &[HEADING, FORMULA, REFERENCES],
        Bar::Formatted => &[PARAGRAPH_STYLE, FORMULA, REFERENCES],
    }
}

/// Item `id` of `bar` with the program's lifetime: a separator, one of its menus, or a command;
/// `None` for anything else (a command a later version dropped).
pub(crate) fn known(bar: Bar, id: &str) -> Option<&'static str> {
    if id == SEPARATOR {
        return Some(SEPARATOR);
    }
    menus(bar)
        .iter()
        .find(|m| **m == id)
        .copied()
        .or_else(|| texcraft_engine::cmd::find(id).map(|c| c.id))
        .or_else(|| UI_COMMANDS.iter().find(|c| c.id == id).map(|c| c.id))
}

/// The items chosen for `bar`, in order: the user's, or the default.
pub(crate) fn chosen(app: &App, bar: Bar) -> Vec<&'static str> {
    match app.prefs.toolbar.get(bar) {
        Some(list) => list.iter().filter_map(|id| known(bar, id)).collect(),
        None => defaults(bar).to_vec(),
    }
}

/// The items `bar` shows, in order: those [`chosen`], AI's commands only while AI is offered, as
/// in the menus.
pub(crate) fn items(app: &App, bar: Bar) -> Vec<&'static str> {
    let ai = crate::ai::offered(app);
    chosen(app, bar).into_iter().filter(|id| ai || !ui_cmd::is_ai(id)).collect()
}

/// The name item `id` has on the toolbar and in the Customize Toolbar dialog, translated: a
/// command's as in the menus.
pub(crate) fn name(app: &App, id: &'static str) -> String {
    match id {
        SEPARATOR => tl!("Separator").to_owned(),
        HEADING => tl!("Heading").to_owned(),
        PARAGRAPH_STYLE => tl!("Paragraph Style").to_owned(),
        FORMULA => tl!("Formula").to_owned(),
        REFERENCES => tl!("References").to_owned(),
        // What the button does to the selection, as Overleaf's says (#137).
        "edit.comment" => tl!("Add Comment").to_owned(),
        _ => ui_cmd::menu_entry(app, id).0.to_owned(),
    }
}

/// The icon of item `id` on the toolbar, if it has one.
pub(crate) fn icon(id: &str) -> Option<&'static str> {
    Some(match id {
        HEADING => "heading-1",
        PARAGRAPH_STYLE => "type",
        FORMULA => "sigma",
        REFERENCES => "tag",
        "edit.italic" => "italic",
        "edit.code" => "code",
        "edit.itemize" => "list",
        "edit.enumerate" => "list-ordered",
        "edit.outdent" => "chevron-left",
        "edit.indent" => "chevron-right",
        "edit.link" => "link",
        "edit.cite" => "book-open",
        "edit.ref" => "tag",
        "edit.comment" => "message-square-plus",
        "edit.figure" => "image",
        "edit.table" => "table",
        "edit.find" | "edit.replace" => "search",
        "view.hide_commands" => "eye-off",
        _ => return crate::top_bar::icon_for(id),
    })
}

/// The glyph item `id` shows in place of an icon: its own (B for Bold), or the first letter of its
/// `name`.
pub(crate) fn glyph(id: &str, name: &str) -> String {
    match id {
        "edit.bold" => "B".to_owned(),
        "edit.footnote" => "¹".to_owned(),
        _ => name.chars().find(|c| c.is_alphanumeric()).map_or_else(|| "?".to_owned(), |c| c.to_uppercase().collect()),
    }
}

/// `label`, with the shortcut of `id` after it when it has one: a button's tooltip.
pub(crate) fn tip(app: &App, label: &str, id: &str) -> String {
    match app.keys.shortcut_text(id) {
        Some(keys) => format!("{label} ({keys})"),
        None => label.to_owned(),
    }
}

/// The width a toolbar button takes, with the spacing after it.
pub(crate) fn button_width(ui: &Ui, t: &Tokens) -> f32 {
    t.toolbar_height - 2.0 * t.unit + ui.spacing().item_spacing.x
}

/// The width a separator takes: a line between two margins.
fn separator_width(ui: &Ui, t: &Tokens) -> f32 {
    2.0 * t.unit + 1.0 + ui.spacing().item_spacing.x
}

/// The width item `id` takes on the toolbar.
fn width(ui: &Ui, t: &Tokens, id: &str) -> f32 {
    match id {
        SEPARATOR => separator_width(ui, t),
        PARAGRAPH_STYLE => crate::formatted_bar::style_width(ui, t) + ui.spacing().item_spacing.x,
        _ => button_width(ui, t),
    }
}

/// The width `items` take when they all show (a separator at the end does not).
pub(crate) fn full_width(ui: &Ui, t: &Tokens, items: &[&str]) -> f32 {
    let last = items.iter().rposition(|id| *id != SEPARATOR).map_or(0, |i| i + 1);
    items.iter().take(last).map(|id| width(ui, t, id)).sum()
}

/// The width of `items` up to their `n`th button (separators between them included): what the
/// mode switch's and the Suggest switch's labels give way to.
pub(crate) fn leading_width(ui: &Ui, t: &Tokens, items: &[&str], n: usize) -> f32 {
    let mut buttons = 0;
    let mut sum = 0.0;
    for id in items {
        if buttons == n {
            break;
        }
        sum += width(ui, t, id);
        buttons += usize::from(*id != SEPARATOR);
    }
    sum
}

/// What did not fit on the toolbar: the items for the More formatting menu, each with whether a
/// separator came before it, and whether the paragraph style went there alone.
#[derive(Default)]
pub(crate) struct Overflow {
    pub hidden: Vec<(bool, &'static str)>,
    pub style_hidden: bool,
}

impl Overflow {
    pub(crate) fn any(&self) -> bool {
        !self.hidden.is_empty() || self.style_hidden
    }
}

/// Draws `items` in the `room` left, with `draw` for each but the separators; those that do not
/// fit, from the first that does not on, are left for the More menu.
pub(crate) fn lay_out(ui: &mut Ui, t: &Tokens, items: &[&'static str], mut room: f32, mut draw: impl FnMut(&mut Ui, &'static str)) -> Overflow {
    let mut out = Overflow::default();
    let mut separator = false;
    for (i, id) in items.iter().enumerate() {
        if *id == SEPARATOR {
            separator = true;
            continue;
        }
        let w = width(ui, t, id) + if separator { separator_width(ui, t) } else { 0.0 };
        if !out.hidden.is_empty() {
            out.hidden.push((separator, id));
            separator = false;
            continue;
        }
        if *id == PARAGRAPH_STYLE && !out.style_hidden {
            // It shows only with the buttons after it, up to the next separator; on a phone
            // they stay and it goes alone, its separator going to the next.
            let run: f32 = items.iter().skip(i + 1).take_while(|x| **x != SEPARATOR).map(|x| width(ui, t, x)).sum();
            if w + run > room {
                out.style_hidden = true;
                continue;
            }
        }
        if w <= room {
            if separator {
                crate::editor::divider(ui, t);
            }
            draw(ui, id);
            room -= w;
        } else {
            out.hidden.push((separator, id));
        }
        separator = false;
    }
    out
}

/// The commands item `id` of `bar` stands for, as the More menu lists them.
pub(crate) fn entries(bar: Bar, id: &'static str) -> Vec<&'static str> {
    match id {
        HEADING => vec!["edit.body", "edit.section", "edit.subsection", "edit.subsubsection", "edit.paragraph", "edit.subparagraph"],
        PARAGRAPH_STYLE => vec!["edit.body", "edit.heading_1", "edit.heading_2", "edit.heading_3"],
        FORMULA if bar == Bar::Source => vec!["edit.math_inline", "edit.math_display", "edit.equation", "edit.symbols"],
        FORMULA => vec!["edit.math_inline", "edit.math_display", "edit.equation"],
        REFERENCES => vec!["edit.ref", "edit.cite"],
        _ => vec![id],
    }
}

/// A command's entry in a toolbar menu, with its shortcut on `bar` Formatted (whose buttons'
/// tooltips give theirs); whether it was chosen.
pub(crate) fn menu_entry(app: &App, ui: &mut Ui, bar: Bar, id: &'static str) -> bool {
    let t = app.tokens;
    let label = name(app, id);
    let item = match bar {
        Bar::Formatted => crate::top_bar::item_response(ui, &t, None, &label, app.keys.shortcut_text(id), Ok(())),
        Bar::Source => ui.add(egui::Button::new(label).frame_when_inactive(false)),
    };
    let chosen = item.clicked();
    if chosen {
        ui.close();
    }
    chosen
}

/// The More formatting button, its menu holding what did not fit.
pub(crate) fn more_menu(app: &App, ui: &mut Ui, bar: Bar, overflow: &Overflow, chosen: &mut Option<&'static str>) {
    let t = app.tokens;
    let more = widgets::icon_button(ui, &t, "ellipsis", tl!("More formatting"), true);
    widgets::keyboard_menu(ui, &more);
    egui::Popup::menu(&more).show(|ui| {
        ui.set_min_width(200.0);
        if overflow.style_hidden {
            for e in entries(bar, PARAGRAPH_STYLE) {
                if menu_entry(app, ui, bar, e) {
                    *chosen = Some(e);
                }
            }
        }
        for (n, (separator, id)) in overflow.hidden.iter().enumerate() {
            if *separator && (n > 0 || overflow.style_hidden) {
                ui.separator();
            }
            for e in entries(bar, id) {
                if menu_entry(app, ui, bar, e) {
                    *chosen = Some(e);
                }
            }
        }
    });
}

/// The button of command `id` that has no drawing of its own on `bar`: its icon, or its glyph (a
/// letter), pressed while it is on; `shortcut`: its tooltip gives its shortcut.
pub(crate) fn command_button(app: &App, ui: &mut Ui, id: &'static str, shortcut: bool) -> egui::Response {
    let t = app.tokens;
    let label = name(app, id);
    let tip = if shortcut { tip(app, &label, id) } else { label.clone() };
    let (_, enabled) = ui_cmd::menu_entry(app, id);
    let on = ui_cmd::checked(app, id);
    match (icon(id), on) {
        (Some(icon), Some(on)) => widgets::icon_toggle_tip(ui, &t, icon, (&label, &tip), on),
        (Some(icon), None) => widgets::icon_button_tip(ui, &t, icon, (&label, &tip), enabled.is_ok()),
        (None, on) => glyph_button(ui, &t, &glyph(id, &label), (&label, &tip), on, enabled.is_ok()),
    }
}

/// A toolbar button showing a glyph (B, ¹, a command's first letter) in the icons' colour; `name`
/// is its accessible name, `tip` its tooltip. With `on`, it is a switch, highlighted while on.
pub(crate) fn glyph_button(ui: &mut Ui, t: &Tokens, glyph: &str, (name, tip): (&str, &str), on: Option<bool>, enabled: bool) -> egui::Response {
    let side = t.toolbar_height - 2.0 * t.unit;
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, r) = ui.allocate_exact_size(vec2(side, side), sense);
    r.widget_info(|| match on {
        Some(on) => egui::WidgetInfo::selected(egui::Role::Button, enabled, on, name),
        None => egui::WidgetInfo::labeled(egui::Role::Button, enabled, name),
    });
    if ui.is_rect_visible(rect) {
        let pressed = on == Some(true);
        let base = if pressed { blend(t.frame, t.accent_soft) } else { t.frame };
        let fill = if enabled { widgets::state_fill(t, &r, base) } else { base };
        if fill != t.frame {
            ui.painter().rect_filled(rect, t.corner(), fill);
        }
        let color = if !enabled {
            t.text_muted.gamma_multiply(0.55)
        } else if pressed {
            t.accent
        } else if r.hovered() {
            t.text
        } else {
            t.text_muted
        };
        let font = egui::FontId::new(15.0, crate::fonts::semibold());
        let galley = ui.painter().layout_no_wrap(glyph.to_owned(), font, color);
        let at = rect.center() - galley.size() / 2.0;
        ui.painter().galley(at, galley, color);
        widgets::focus_ring(ui, t, &r, rect, t.corner());
    }
    r.on_hover_text(tip)
}

/// The context menu of the toolbar drawn in `rect`: Customize Toolbar…, an advanced tool; nothing
/// without them. A right click anywhere on the toolbar opens it, on its buttons too (which have no
/// menu of their own), so it senses nothing itself and is called once the toolbar is drawn.
pub(crate) fn context_menu(app: &App, ui: &Ui, rect: egui::Rect, chosen: &mut Option<&'static str>) {
    if !app.prefs.advanced {
        return;
    }
    let r = ui.interact(rect, ui.scope_id().with("toolbar-context"), Sense::hover());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Toolbar, true, tl!("Editor toolbar")));
    let layer = ui.layer_id();
    let opened = ui.input(|i| i.pointer.secondary_clicked() && i.pointer.interact_pos().is_some_and(|p| rect.contains(p)))
        && ui.ctx().pointer_interact_pos().and_then(|p| ui.ctx().layer_id_at(p)) == Some(layer);
    egui::Popup::menu(&r).open_memory(opened.then_some(egui::SetOpenCommand::Bool(true))).at_pointer_fixed().show(|ui| {
        let (label, enabled) = ui_cmd::menu_entry(app, "view.toolbar.customize");
        if crate::top_bar::item(ui, &app.tokens, None, label, app.keys.shortcut_text("view.toolbar.customize"), enabled) {
            *chosen = Some("view.toolbar.customize");
            ui.close();
        }
    });
}

/// The bar named by `params`' `view`, or why there is none.
fn bar_of(params: &Value) -> Result<Bar, String> {
    match params.get("view").and_then(Value::as_str) {
        Some(name) => Bar::from_name(name).ok_or_else(|| tf!("There is no toolbar “{view}”: give source or formatted.", view = name)),
        None => Err(tl!("Say which toolbar: give view, source or formatted.").to_owned()),
    }
}

/// `view.toolbar.set {view, items}`: the buttons of the toolbar of `view` (`source` or
/// `formatted`), in order; each a command's id, one of the toolbar's menus or `separator`.
pub(crate) fn set(app: &mut App, params: &Value) {
    let bar = match bar_of(params) {
        Ok(bar) => bar,
        Err(e) => {
            app.view.status = Some((e, true));
            return;
        }
    };
    let Some(list) = params.get("items").and_then(Value::as_array) else {
        app.view.status = Some((tl!("Give the toolbar's items, a list of command ids.").to_owned(), true));
        return;
    };
    let mut items = Vec::with_capacity(list.len());
    for item in list {
        let id = item.as_str().map_or_else(|| item.to_string(), str::to_owned);
        match known(bar, &id) {
            Some(id) => items.push(id),
            None => {
                app.view.status = Some((tf!("“{item}” is not a command nor an item of this toolbar.", item = id), true));
                return;
            }
        }
    }
    store(app, bar, &items);
}

/// Keeps `items` as `bar`'s list: none of its own when it is the default.
pub(crate) fn store(app: &mut App, bar: Bar, items: &[&'static str]) {
    let saved = (items != defaults(bar)).then(|| items.iter().map(|s| (*s).to_owned()).collect());
    app.prefs.toolbar.set(bar, saved);
    app.prefs_changed = true;
}

/// `view.toolbar.reset {view?}`: the toolbar of `view` as it is by default; both without one.
pub(crate) fn reset(app: &mut App, params: &Value) {
    let bars = match params.get("view") {
        None => Bar::ALL.to_vec(),
        Some(_) => match bar_of(params) {
            Ok(bar) => vec![bar],
            Err(e) => {
                app.view.status = Some((e, true));
                return;
            }
        },
    };
    for bar in bars {
        app.prefs.toolbar.set(bar, None);
    }
    app.prefs_changed = true;
}
