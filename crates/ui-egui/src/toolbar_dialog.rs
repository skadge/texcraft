//! Customize Toolbar (`view.toolbar.customize`, #128), an advanced tool: the buttons of the
//! source's or the formatted view's toolbar in their order, left to right from the top, to move
//! (Move Up and Move Down, Alt+Up and Alt+Down, or a drag) and remove (Remove, Delete); every
//! command that runs without more to say, and the toolbar's menus and a separator, to add (after
//! the button selected, or where one is dropped); and Reset to Default. Each change applies at
//! once, through `view.toolbar.set` and `view.toolbar.reset`, and is said through a live region.

use egui::{Align2, Key, Modifiers, RichText, Sense, Ui, vec2};
use serde_json::{Value, json};

use crate::App;
use crate::dialogs::Dialog;
use crate::theme::{Tokens, blend};
use crate::toolbar::{self, Bar, SEPARATOR};
use crate::widgets;

/// The dialog's state while it is open.
pub(crate) struct Form {
    bar: Bar,
    /// The button selected in the toolbar's list, by place.
    selected: Option<usize>,
    query: String,
    /// The list's selected button takes the keyboard next pass.
    focus: bool,
    /// What the last change did, for the live region.
    said: String,
}

/// What a pass of the dialog asks for.
enum Act {
    Done,
    Bar(Bar),
    Select(usize),
    /// From one place to another, counted in the list without it.
    Move(usize, usize),
    Remove,
    /// An item, at a place or after the one selected.
    Add(&'static str, Option<usize>),
    Reset,
}

/// A button of the list being dragged, by place.
struct Dragged(usize);
/// An item of Add a Button being dragged into the list.
struct Adding(&'static str);

/// One of Add a Button's entries.
struct Candidate {
    id: &'static str,
    name: String,
    /// Where it belongs (the command's menu), translated.
    place: String,
}

/// Opens the dialog on the toolbar of `{view}`, or the one shown.
pub(crate) fn open(app: &mut App, params: &Value) {
    let shown = app.session.current().is_some_and(|p| app.editor.formatted.shows(p));
    let bar = params.get("view").and_then(Value::as_str).and_then(Bar::from_name).unwrap_or(if shown { Bar::Formatted } else { Bar::Source });
    let any = !toolbar::chosen(app, bar).is_empty();
    app.view.dialog =
        Some(Dialog::Toolbar(Box::new(Form { bar, selected: any.then_some(0), query: String::new(), focus: any, said: String::new() })));
}

/// What can be added to `bar`: its menus and a separator, then every command All Commands lists.
fn candidates(app: &App, bar: Bar) -> Vec<Candidate> {
    let own = toolbar::menus(bar).iter().chain([&SEPARATOR]).map(|id| Candidate {
        id,
        name: toolbar::name(app, id),
        place: if *id == SEPARATOR { String::new() } else { tl!("Toolbar menu").to_owned() },
    });
    let commands = crate::commands::rows(app).into_iter().map(|r| Candidate { id: r.id, name: r.label, place: r.place });
    own.chain(commands).collect()
}

/// The entries of `all` that `query` finds: their name holding its letters in order, best first.
fn found(query: &str, all: Vec<Candidate>) -> Vec<Candidate> {
    let query: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    if query.is_empty() {
        return all;
    }
    let mut scored: Vec<(i64, Candidate)> = all.into_iter().filter_map(|c| crate::goto_file::score(&query, &c.name).map(|(s, _)| (s, c))).collect();
    scored.sort_by(|(a, ca), (b, cb)| b.cmp(a).then(ca.name.len().cmp(&cb.name.len())));
    scored.into_iter().map(|(_, c)| c).collect()
}

/// The dialog, when it is the open one.
pub(crate) fn dialog(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let Some(Dialog::Toolbar(form)) = app.view.dialog.as_ref() else { return };
    let bar = form.bar;
    let items = toolbar::chosen(app, bar);
    let names: Vec<String> = items.iter().map(|id| toolbar::name(app, id)).collect();
    let offered = candidates(app, bar);
    let mut act = None;
    let shown = crate::sheet::show(ctx, &t, "texcraft-toolbar", 760.0, crate::sheet::Leave::Close, |ui| {
        if let Some(Dialog::Toolbar(form)) = app.view.dialog.as_mut() {
            act = body(ui, &t, form, (&items, &names), offered);
        }
    });
    if shown.close || ctx.input(|i| i.key_pressed(Key::Escape)) {
        act = Some(Act::Done);
    }
    let Some(act) = act else { return };
    let Some(Dialog::Toolbar(mut form)) = app.view.dialog.take() else { return };
    if !apply(app, &mut form, act, &items) {
        app.view.dialog = Some(Dialog::Toolbar(form));
    }
}

/// Does what the dialog asked; true when it closes.
fn apply(app: &mut App, form: &mut Form, act: Act, items: &[&'static str]) -> bool {
    let mut list = items.to_vec();
    match act {
        Act::Done => return true,
        Act::Bar(bar) => {
            form.bar = bar;
            form.selected = (!toolbar::chosen(app, bar).is_empty()).then_some(0);
            form.said = String::new();
            return false;
        }
        Act::Select(i) => {
            form.selected = Some(i);
            form.focus = true;
            return false;
        }
        Act::Move(from, to) => {
            if from >= list.len() {
                return false;
            }
            let id = list.remove(from);
            let to = to.min(list.len());
            list.insert(to, id);
            form.selected = Some(to);
            form.focus = true;
            form.said = tf!("{name} moved to place {n} of {total}", name = toolbar::name(app, id), n = to + 1, total = list.len());
        }
        Act::Remove => {
            let Some(i) = form.selected.filter(|i| *i < list.len()) else { return false };
            let id = list.remove(i);
            form.selected = (!list.is_empty()).then(|| i.min(list.len() - 1));
            form.focus = form.selected.is_some();
            form.said = tf!("{name} removed", name = toolbar::name(app, id));
        }
        Act::Add(id, at) => {
            let at = at.or(form.selected.map(|i| i + 1)).unwrap_or(list.len()).min(list.len());
            list.insert(at, id);
            form.selected = Some(at);
            form.said = tf!("{name} added", name = toolbar::name(app, id));
        }
        Act::Reset => {
            crate::ui_cmd::run_with(app, "view.toolbar.reset", &json!({"view": form.bar.name()}));
            form.selected = Some(0);
            form.focus = true;
            form.said = tl!("The toolbar has its default buttons again.").to_owned();
            return false;
        }
    }
    crate::ui_cmd::run_with(app, "view.toolbar.set", &json!({"view": form.bar.name(), "items": list}));
    false
}

fn body(ui: &mut Ui, t: &Tokens, form: &mut Form, (items, names): (&[&'static str], &[String]), offered: Vec<Candidate>) -> Option<Act> {
    let mut act = None;
    crate::sheet::title(ui, t, tl!("Customize Toolbar"));
    ui.label(
        RichText::new(tl!(
            "The editor toolbar's buttons, from left to right. When the editor is narrow, those at the end go into its More formatting menu."
        ))
        .color(t.text_muted),
    );
    ui.add_space(2.0 * t.unit);
    let options = [(tl!("Source Toolbar"), None), (tl!("Formatted Toolbar"), None)];
    let now = usize::from(form.bar == Bar::Formatted);
    if let Some(i) = widgets::segmented(ui, t, "toolbar-which", &options, now)
        && i != now
    {
        act = Some(Act::Bar(if i == 1 { Bar::Formatted } else { Bar::Source }));
    }
    ui.add_space(2.0 * t.unit);
    let wide = ui.available_width() >= 560.0;
    let column = if wide { (ui.available_width() - 4.0 * t.unit) / 2.0 } else { ui.available_width() };
    let columns = |ui: &mut Ui| {
        ui.vertical(|ui| {
            ui.set_width(column);
            if let Some(a) = current(ui, t, form, items, names) {
                act = Some(a);
            }
        });
        if wide {
            ui.add_space(4.0 * t.unit);
        }
        ui.vertical(|ui| {
            ui.set_width(column);
            if let Some(a) = adding(ui, t, form, items, offered) {
                act = Some(a);
            }
        });
    };
    if wide {
        ui.horizontal_top(columns);
    } else {
        ui.vertical(columns);
    }
    // What changed, said through a live region.
    ui.add_space(t.unit);
    let r = ui.label(RichText::new(&form.said).color(t.text_muted));
    crate::status::announce(ui, &r, &form.said);
    crate::sheet::actions(ui, |ui| {
        if widgets::framed_button(ui, t, None, tl!("Done"), tl!("Done"), true).clicked() {
            act = Some(Act::Done);
        }
        if widgets::framed_button(ui, t, Some("rotate-ccw"), tl!("Reset to Default"), tl!("Reset to Default"), true).clicked() {
            act = Some(Act::Reset);
        }
    });
    act
}

/// The toolbar's buttons, in order, and what moves and removes the one selected.
fn current(ui: &mut Ui, t: &Tokens, form: &mut Form, items: &[&'static str], names: &[String]) -> Option<Act> {
    let mut act = None;
    ui.label(RichText::new(tl!("On the toolbar")).font(t.strong()).color(t.text));
    let focus = std::mem::take(&mut form.focus);
    egui::ScrollArea::vertical().id_salt("toolbar-items").max_height(320.0).show(ui, |ui| {
        if items.is_empty() {
            ui.label(RichText::new(tl!("No buttons: add some from the list beside, or reset to the default.")).color(t.text_muted));
        }
        for (i, (id, name)) in items.iter().zip(names).enumerate() {
            let selected = form.selected == Some(i);
            let r = item_row(ui, t, id, name, selected, None);
            if selected && focus {
                r.request_focus();
                r.scroll_to_me(None);
            }
            if r.clicked() {
                act = Some(Act::Select(i));
            }
            r.dnd_set_drag_payload(Dragged(i));
            // Where a drop puts it: before the row or after it, by the pointer's half.
            let after = ui.ctx().pointer_interact_pos().is_some_and(|p| p.y > r.rect.center().y);
            let at = i + usize::from(after);
            if r.dnd_hover_payload::<Dragged>().is_some() || r.dnd_hover_payload::<Adding>().is_some() {
                let y = if after { r.rect.bottom() } else { r.rect.top() };
                ui.painter().hline(r.rect.x_range(), y, egui::Stroke::new(2.0, t.accent));
            }
            if let Some(from) = r.dnd_release_payload::<Dragged>() {
                act = Some(Act::Move(from.0, if at > from.0 { at - 1 } else { at }));
            }
            if let Some(adding) = r.dnd_release_payload::<Adding>() {
                act = Some(Act::Add(adding.0, Some(at)));
            }
            if r.has_focus() {
                // Alt+Up and Alt+Down move it, Up and Down select another, Delete removes it.
                let keys = [
                    (Modifiers::ALT, Key::ArrowUp),
                    (Modifiers::ALT, Key::ArrowDown),
                    (Modifiers::NONE, Key::ArrowUp),
                    (Modifiers::NONE, Key::ArrowDown),
                    (Modifiers::NONE, Key::Delete),
                ];
                let pressed = ui.input_mut(|k| keys.iter().position(|(m, key)| k.consume_key(*m, *key)));
                let keyed = match pressed {
                    Some(0) if i > 0 => Some(Act::Move(i, i - 1)),
                    Some(1) if i + 1 < items.len() => Some(Act::Move(i, i + 1)),
                    Some(2) if i > 0 => Some(Act::Select(i - 1)),
                    Some(3) if i + 1 < items.len() => Some(Act::Select(i + 1)),
                    Some(4) => {
                        form.selected = Some(i);
                        Some(Act::Remove)
                    }
                    _ => None,
                };
                if keyed.is_some() {
                    act = keyed;
                }
            }
        }
    });
    ui.add_space(t.unit);
    let at = form.selected.filter(|i| *i < items.len());
    ui.horizontal_wrapped(|ui| {
        if widgets::framed_button(ui, t, Some("arrow-up"), tl!("Move Up"), tl!("Move Up"), at.is_some_and(|i| i > 0)).clicked()
            && let Some(i) = at
        {
            act = Some(Act::Move(i, i.saturating_sub(1)));
        }
        if widgets::framed_button(ui, t, Some("arrow-down"), tl!("Move Down"), tl!("Move Down"), at.is_some_and(|i| i + 1 < items.len())).clicked()
            && let Some(i) = at
        {
            act = Some(Act::Move(i, i + 1));
        }
        if widgets::framed_button(ui, t, Some("trash"), tl!("Remove"), tl!("Remove"), at.is_some()).clicked() {
            act = Some(Act::Remove);
        }
    });
    act
}

/// Add a Button: a search, and what it finds; a click or Enter adds one after the button selected.
fn adding(ui: &mut Ui, t: &Tokens, form: &mut Form, items: &[&'static str], offered: Vec<Candidate>) -> Option<Act> {
    let mut act = None;
    ui.label(RichText::new(tl!("Add a button")).font(t.strong()).color(t.text));
    let hint = tl!("Search commands");
    ui.add(egui::TextEdit::singleline(&mut form.query).hint_text(hint).desired_width(f32::INFINITY)).accessible_name(hint);
    ui.add_space(t.unit);
    egui::ScrollArea::vertical().id_salt("toolbar-offered").max_height(290.0).show(ui, |ui| {
        let shown = found(&form.query, offered);
        if shown.is_empty() {
            ui.label(RichText::new(tl!("No command has that name.")).color(t.text_muted));
        }
        for c in shown {
            // A command is on a toolbar once; separators as often as wanted.
            let there = c.id != SEPARATOR && items.contains(&c.id);
            let r = item_row(ui, t, c.id, &c.name, false, Some((&c.place, there)));
            if !there {
                r.dnd_set_drag_payload(Adding(c.id));
                if r.clicked() {
                    act = Some(Act::Add(c.id, None));
                }
            }
        }
    });
    act
}

/// A row of either list: the item's icon (or glyph, or a line for a separator) and its name; in
/// Add a Button, the command's menu after it, dimmed when it is on the toolbar already.
fn item_row(ui: &mut Ui, t: &Tokens, id: &'static str, name: &str, selected: bool, offered: Option<(&str, bool)>) -> egui::Response {
    let there = offered.is_some_and(|(_, there)| there);
    let sense = if there { Sense::hover() } else { Sense::click_and_drag() };
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), t.row_height), sense);
    let label = match offered {
        Some((_, true)) => tf!("{name}, on the toolbar", name = name),
        _ => name.to_owned(),
    };
    widgets::item_info(&r, egui::Role::ListItem, !there, selected, &label);
    if !ui.is_rect_visible(rect) {
        return r;
    }
    let base = if selected { blend(t.frame, t.accent_soft) } else { t.frame };
    let fill = if there { base } else { widgets::state_fill(t, &r, base) };
    if fill != t.frame {
        ui.painter().rect_filled(rect, t.corner(), fill);
    }
    let text = if there { t.text_muted } else { t.text };
    let mark = egui::Rect::from_min_size(rect.min + vec2(t.unit, 0.0), vec2(t.icon_size + t.unit, rect.height()));
    let color = if selected { t.accent } else { t.text_muted };
    if id == SEPARATOR {
        ui.painter().vline(mark.center().x, mark.y_range().shrink(5.0), egui::Stroke::new(1.0, t.separator));
    } else if let Some(icon) = toolbar::icon(id) {
        crate::icons::paint(ui, mark, icon, t.icon_size, color);
    } else {
        ui.painter().text(mark.center(), Align2::CENTER_CENTER, toolbar::glyph(id, name), egui::FontId::new(14.0, crate::fonts::semibold()), color);
    }
    let at = egui::pos2(mark.right() + t.unit, rect.center().y);
    let galley = ui.painter().layout_no_wrap(name.to_owned(), t.body(), text);
    let width = galley.size().x;
    ui.painter().galley(at - vec2(0.0, galley.size().y / 2.0), galley, text);
    if let Some((place, there)) = offered {
        let what = if there { tf!("{place} · on the toolbar", place = place) } else { place.to_owned() };
        ui.painter().text(at + vec2(width + 2.0 * t.unit, 0.0), Align2::LEFT_CENTER, what, t.small(), t.text_muted);
    }
    widgets::focus_ring(ui, t, &r, rect, t.corner());
    r
}
