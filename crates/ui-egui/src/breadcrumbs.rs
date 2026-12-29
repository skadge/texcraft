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
    let trail: Vec<usize> =
        texcraft_latex::heading_path(&headings, caret).into_iter().filter(|&i| headings.get(i).is_some_and(|h| !h.title.trim().is_empty())).collect();
    let mut goto = None;
    let font = t.body();
    let height = font.size + 2.0 * t.unit;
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
        ui.label(RichText::new(path.file_name()).font(font.clone()).color(t.text_muted));
        let titles = elided_titles(ui, &headings, &trail, path.file_name(), bar.width(), &font, &t);
        for (&i, title) in trail.iter().zip(titles) {
            let Some(h) = headings.get(i) else { continue };
            ui.label(RichText::new("›").font(font.clone()).color(t.text_muted));
            let fill = ui.painter().add(egui::Shape::Noop);
            let crumb = ui.add(egui::Button::new(RichText::new(title.as_str()).font(font.clone()).color(t.text)).frame(false));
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
            // The full title stays available on hover when the crumb had to be shortened.
            if title != h.title {
                crumb.on_hover_text(&h.title);
            }
        }
    }
    ui.advance_cursor_after_rect(bar);
    widgets::hairline(ui, &t);
    if let Some(line) = goto {
        app.view.goto = Some((path.clone(), line));
    }
}

/// The widths of the text in `font`.
fn text_width(ui: &egui::Ui, text: &str, font: &egui::FontId) -> f32 {
    ui.painter().layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::PLACEHOLDER).size().x
}

/// `text` fitting `max_width` in `font`, ending in `…` when it has to be shortened.
pub(crate) fn elide(ui: &egui::Ui, text: &str, font: &egui::FontId, max_width: f32) -> String {
    if text_width(ui, text, font) <= max_width {
        return text.to_owned();
    }
    if max_width <= 0.0 {
        return "…".to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        if text_width(ui, &candidate, font) <= max_width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let mut out: String = chars[..lo].iter().collect();
    while out.ends_with(|c: char| c.is_whitespace()) {
        out.pop();
    }
    out.push('…');
    out
}

/// The titles of the trail's crumbs, shortened where needed so that the whole trail fits
/// comfortably on one line of the bar. All crumbs share the room left after the file's name,
/// separators and padding; short titles keep their width and the long ones share the rest.
fn elided_titles(
    ui: &egui::Ui,
    headings: &[Heading],
    trail: &[usize],
    file: &str,
    bar_width: f32,
    font: &egui::FontId,
    t: &crate::theme::Tokens,
) -> Vec<String> {
    let titles: Vec<&str> = trail.iter().map(|&i| headings.get(i).map_or("", |h| h.title.as_str())).collect();
    let n = titles.len() as f32;
    let gap = t.unit;
    let left_pad = t.unit * 1.5;
    let right_pad = t.unit * 1.5;
    let separator = text_width(ui, "›", font);
    let fixed = left_pad + text_width(ui, file, font) + n * (separator + t.unit) + (2.0 * n + 1.0) * gap + right_pad;
    let available = (bar_width - fixed).max(0.0);
    let natural: Vec<f32> = titles.iter().map(|s| text_width(ui, s, font)).collect();
    // Give each short title its natural width; share what is left among the long ones.
    let mut budgets = vec![0.0f32; titles.len()];
    let mut remaining = available;
    let mut pending: Vec<usize> = (0..titles.len()).collect();
    while !pending.is_empty() {
        let share = remaining / pending.len() as f32;
        let mut still = Vec::new();
        let mut assigned = false;
        for i in pending {
            if natural[i] <= share {
                budgets[i] = natural[i];
                remaining -= natural[i];
                assigned = true;
            } else {
                still.push(i);
            }
        }
        if !assigned {
            for i in still {
                budgets[i] = share.max(0.0);
            }
            break;
        }
        pending = still;
    }
    titles
        .iter()
        .enumerate()
        .map(|(i, title)| if budgets[i] >= natural[i] { (*title).to_owned() } else { elide(ui, title, font, budgets[i]) })
        .collect()
}
