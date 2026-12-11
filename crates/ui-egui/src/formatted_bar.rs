//! The formatted view's toolbar (docs/ROADMAP.md, F3): the paragraph style (body text, or
//! Heading 1 to 3 as the document's sectioning levels), Bold, Italic and Code, the lists and their
//! nesting, a link, a footnote, a citation and a cross-reference, formulas, a table and a figure.
//! Each button runs its `edit.*` command, which the view makes as a minimal edit of the source
//! ([`crate::formatted_edit`]), and shows its shortcut in its tooltip. The styles, the paragraph
//! style and the lists show where the caret is (Bold pressed in `\textbf`). These are its default
//! buttons; the user can choose others ([`crate::toolbar`], #128).

use egui::{Align, Align2, Layout, Sense, vec2};
use texcraft_latex::edit::Here;
use texcraft_latex::view::ListKind;

use crate::App;
use crate::theme::{Tokens, blend};
use crate::toolbar::{self, Bar};
use crate::widgets;

/// Where the caret is, for the buttons' state: worked out again when the text or the caret moves.
#[derive(Default)]
pub(crate) struct State {
    /// The buffer's version and the caret's byte it is for.
    of: Option<(u64, usize)>,
    here: Here,
    /// The session revision the heading commands are for, and them.
    headings: Option<(u64, [&'static str; 3])>,
}

/// The sectioning commands of Heading 1, 2 and 3 for the main document's class.
pub(crate) fn heading_commands(app: &mut App) -> [&'static str; 3] {
    let revision = app.session.revision();
    if let Some((r, names)) = app.editor.formatted.bar.headings
        && r == revision
    {
        return names;
    }
    let project = app.session.project();
    let main = project.main().and_then(|m| project.text(m).ok()).or_else(|| app.session.current().and_then(|p| project.text(p).ok()));
    let names = texcraft_latex::edit::heading_commands(main.unwrap_or_default());
    app.editor.formatted.bar.headings = Some((revision, names));
    names
}

/// What encloses the caret.
pub(crate) fn here(app: &mut App) -> Here {
    let d = &app.editor.source.doc;
    let key = (d.buffer.version(), d.buffer.char_to_byte(d.selection.primary().head));
    let state = &app.editor.formatted.bar;
    if state.of == Some(key) {
        return state.here;
    }
    let here = texcraft_latex::edit::here(&d.buffer.text(), key.1);
    app.editor.formatted.bar.of = Some(key);
    app.editor.formatted.bar.here = here;
    here
}

/// The paragraph style at the caret: 0 for body text, 1 to 3 for the headings, `None` for
/// another level (a `\paragraph`, a `\part`).
fn style_index(here: &Here, names: &[&'static str; 3]) -> Option<usize> {
    let Some(level) = here.heading else { return Some(0) };
    names.iter().position(|n| texcraft_latex::view::heading_level(n) == Some(level)).map(|i| i + 1)
}

/// The toolbar's buttons after the mode switch, `items` in their order ([`crate::toolbar`]); the
/// command chosen goes in `chosen`.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, items: &[&'static str], chosen: &mut Option<&'static str>) {
    let t = app.tokens;
    let mut here = here(app);
    // A style pressed with nothing selected shows pressed (or not) until text is typed.
    let pending = crate::formatted_edit::pending_styles(app);
    here.bold = texcraft_latex::edit::pending_shows(pending, &["textbf"], here.bold);
    here.italic = texcraft_latex::edit::pending_shows(pending, &["textit", "emph"], here.italic);
    here.code = texcraft_latex::edit::pending_shows(pending, &["texttt"], here.code);
    let names = heading_commands(app);
    // Room for the More menu on the right: its button and the margin after it. Each item's width
    // is what its widgets take, so one is never sent to the menu while it fits (the faces' widths
    // change the paragraph style's, and a few pixels decided it, #47's test).
    let room = ui.max_rect().right() - ui.cursor().left() - (toolbar::button_width(ui, &t) + 2.0 * t.unit);
    let style_width = style_width(ui, &t);
    let app_ref: &App = app;
    let overflow = toolbar::lay_out(ui, &t, items, room, |ui, id| item(app_ref, ui, (&here, &names, style_width), id, chosen));
    if !overflow.any() {
        return;
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(t.unit * 2.0);
        toolbar::more_menu(app, ui, Bar::Formatted, &overflow, chosen);
    });
}

/// Item `id` of the toolbar ([`toolbar::SEPARATOR`] aside): the styles, the lists and the symbol
/// palette show their state at the caret.
fn item(
    app: &App,
    ui: &mut egui::Ui,
    (here, names, style_width): (&Here, &[&'static str; 3], f32),
    id: &'static str,
    chosen: &mut Option<&'static str>,
) {
    let t = app.tokens;
    let label = toolbar::name(app, id);
    let tip = toolbar::tip(app, &label, id);
    let kind = here.list.map(|(k, _)| k);
    let state = match id {
        "edit.bold" => Some(here.bold),
        "edit.italic" => Some(here.italic),
        "edit.code" => Some(here.code),
        "edit.itemize" => Some(kind == Some(ListKind::Bullets)),
        "edit.enumerate" => Some(kind == Some(ListKind::Numbers)),
        "edit.symbols" => Some(app.view.side == Some(crate::Side::Symbols)),
        _ => None,
    };
    let r = match id {
        toolbar::PARAGRAPH_STYLE => {
            paragraph_style(app, ui, (here, names, style_width), chosen);
            return;
        }
        toolbar::FORMULA | toolbar::REFERENCES => {
            let (icon, name) = if id == toolbar::FORMULA { ("sigma", tl!("Formula")) } else { ("tag", tl!("References")) };
            let menu = widgets::icon_button(ui, &t, icon, name, true);
            widgets::keyboard_menu(ui, &menu);
            egui::Popup::menu(&menu).show(|ui| {
                ui.set_min_width(200.0);
                for e in toolbar::entries(Bar::Formatted, id) {
                    if toolbar::menu_entry(app, ui, Bar::Formatted, e) {
                        *chosen = Some(e);
                    }
                }
            });
            return;
        }
        // The table's size from a grid (#138).
        "edit.table" => {
            let _ = crate::table_pick::button(ui, &t, &label);
            return;
        }
        "edit.bold" | "edit.footnote" => {
            toolbar::glyph_button(ui, &t, &toolbar::glyph(id, &label), (&label, &tip), Some(state.unwrap_or(false)), true)
        }
        // Outdent and Indent apply in a list.
        "edit.outdent" | "edit.indent" => {
            widgets::icon_button_tip(ui, &t, toolbar::icon(id).unwrap_or_default(), (&label, &tip), here.list.is_some())
        }
        _ => match (state, toolbar::icon(id)) {
            (Some(on), Some(icon)) => widgets::icon_toggle_tip(ui, &t, icon, (&label, &tip), on),
            _ => toolbar::command_button(app, ui, id, true),
        },
    };
    if r.clicked() {
        *chosen = Some(id);
    }
}

/// The paragraph style drop-down's width: its longest style's, with its chevron.
pub(crate) fn style_width(ui: &egui::Ui, t: &Tokens) -> f32 {
    let widest = [tl!("Body Text"), tl!("Heading 1"), tl!("Heading 2"), tl!("Heading 3"), tl!("Other Heading")]
        .iter()
        .map(|s| ui.painter().layout_no_wrap((*s).to_owned(), t.small(), t.text).size().x)
        .fold(0.0, f32::max);
    widest + 4.0 * t.unit + 20.0
}

/// The paragraph style's drop-down: the style at the caret, and Body Text, Heading 1 to 3 (each
/// named with its sectioning command).
fn paragraph_style(app: &App, ui: &mut egui::Ui, (here, names, width): (&Here, &[&'static str; 3], f32), chosen: &mut Option<&'static str>) {
    let t = app.tokens;
    let current = style_index(here, names);
    let styles = [tl!("Body Text"), tl!("Heading 1"), tl!("Heading 2"), tl!("Heading 3")];
    let shown = current.and_then(|i| styles.get(i).copied()).unwrap_or(tl!("Other Heading"));
    let name = tl!("{style}, paragraph style").replace("{style}", shown);
    let height = t.toolbar_height - 2.0 * t.unit;
    let (rect, r) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &name));
    if ui.is_rect_visible(rect) {
        let fill = widgets::state_fill(&t, &r, t.frame);
        ui.painter().rect_filled(rect, t.corner(), if fill == t.frame { blend(t.frame, t.hover) } else { fill });
        let text_at = rect.left_center() + vec2(2.0 * t.unit, 0.0);
        ui.painter().text(text_at, Align2::LEFT_CENTER, shown, t.small(), t.text);
        let chevron = egui::Rect::from_center_size(rect.right_center() - vec2(10.0, 0.0), vec2(14.0, 14.0));
        crate::icons::paint(ui, chevron, "chevron-down", 12.0, t.text_muted);
        widgets::focus_ring(ui, &t, &r, rect, t.corner());
    }
    let r = r.on_hover_text(tl!("Paragraph style"));
    widgets::keyboard_menu(ui, &r);
    let ids = ["edit.body", "edit.heading_1", "edit.heading_2", "edit.heading_3"];
    egui::Popup::menu(&r).show(|ui| {
        ui.set_min_width(220.0);
        for (i, (label, id)) in styles.iter().zip(ids).enumerate() {
            let size = [13.0, 17.0, 15.0, 13.5][i];
            let detail = names.get(i.wrapping_sub(1)).map(|n| format!("  \\{n}")).unwrap_or_default();
            let mut job = egui::text::LayoutJob::default();
            let strong = egui::FontId::new(size, if i == 0 { egui::FontFamily::Proportional } else { crate::fonts::semibold() });
            job.append(label, 0.0, egui::TextFormat { font_id: strong, color: t.text, ..Default::default() });
            job.append(&detail, 0.0, egui::TextFormat { font_id: t.small(), color: t.text_muted, ..Default::default() });
            let entry = ui.add(egui::Button::selectable(current == Some(i), job).frame_when_inactive(false));
            entry.widget_info(|| egui::WidgetInfo::selected(egui::Role::MenuItem, true, current == Some(i), *label));
            if entry.clicked() {
                // The style it has already: nothing to change.
                if current != Some(i) {
                    *chosen = Some(id);
                }
                ui.close();
            }
        }
    });
}
