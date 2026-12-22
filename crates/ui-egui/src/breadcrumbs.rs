//! Breadcrumbs (#142): above the source, the file and the headings the caret is under, as in
//! Overleaf. A heading's crumb lists the headings beside it, to go to one. Settings › Editor, or
//! View › Show Breadcrumbs, turns them off.

use egui::{Align, Layout, RichText, vec2};
use texcraft_engine::project::ProjectPath;
use texcraft_latex::Heading;

use crate::App;
use crate::widgets;

/// The file's headings, kept while its text is the same.
fn headings(ui: &egui::Ui, app: &App) -> std::sync::Arc<Vec<Heading>> {
    let doc = &app.editor.source.doc;
    let version = doc.buffer.version();
    let key = egui::Id::unique("breadcrumb-headings");
    if let Some((v, h)) = ui.data(|d| d.get_temp::<(u64, std::sync::Arc<Vec<Heading>>)>(key))
        && v == version
    {
        return h;
    }
    let h = std::sync::Arc::new(texcraft_latex::outline(&doc.buffer.text()));
    ui.data_mut(|d| d.insert_temp(key, (version, h.clone())));
    h
}

/// The bar, for `path` shown in the source.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui, path: &ProjectPath) {
    let t = app.tokens;
    let headings = headings(ui, app);
    let caret = app.view.cursor.map_or(0, |(line, _)| line.saturating_sub(1));
    let trail = texcraft_latex::heading_path(&headings, caret);
    let mut goto = None;
    let height = t.small().size + 2.0 * t.unit;
    let whole = ui.available_rect_before_wrap();
    let bar = egui::Rect::from_min_size(whole.min, vec2(whole.width(), height));
    // A bar of its own, clipped to its width: a long heading must not widen the editor's UI and
    // push the file map away (#218).
    let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar).layout(Layout::left_to_right(Align::Center)));
    bar_ui.set_clip_rect(bar.intersect(ui.clip_rect()));
    {
        let ui = &mut bar_ui;
        ui.painter().rect_filled(ui.max_rect(), 0.0, t.surface);
        ui.spacing_mut().item_spacing.x = t.unit;
        // Crumbs are text, as the file's name is (#147): no button padding to set them off its
        // baseline, and only a faint fill under the one pointed at.
        ui.spacing_mut().button_padding = vec2(t.unit * 0.5, 0.0);
        ui.spacing_mut().interact_size.y = 0.0;
        ui.add_space(t.unit * 1.5);
        ui.label(RichText::new(path.file_name()).font(t.small()).color(t.text_muted));
        for &i in &trail {
            let Some(h) = headings.get(i) else { continue };
            ui.label(RichText::new("›").font(t.small()).color(t.text_muted));
            let fill = ui.painter().add(egui::Shape::Noop);
            let crumb = ui.add(egui::Button::new(RichText::new(&h.title).font(t.small()).color(t.text)).frame(false));
            if crumb.hovered() || crumb.has_focus() || egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&crumb)) {
                let rect = crumb.rect.expand2(vec2(0.0, t.unit * 0.25));
                ui.painter().set(fill, egui::Shape::rect_filled(rect, t.unit * 0.5, t.hover));
            }
            widgets::keyboard_menu(ui, &crumb);
            egui::Popup::menu(&crumb).show(|ui| {
                ui.set_min_width(200.0);
                for k in texcraft_latex::heading_siblings(&headings, i) {
                    let Some(s) = headings.get(k) else { continue };
                    if ui.add(egui::Button::selectable(k == i, s.title.as_str()).frame_when_inactive(false)).clicked() {
                        goto = Some(s.line + 1);
                        ui.close();
                    }
                }
            });
        }
    }
    ui.advance_cursor_after_rect(bar);
    widgets::hairline(ui, &t);
    if let Some(line) = goto {
        app.view.goto = Some((path.clone(), line));
    }
}
