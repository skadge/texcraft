//! The pickers of the formatted view (docs/ROADMAP.md, F3) and of the source (E13): a citation
//! from the project's `.bib` entries, a cross-reference to a label of its `.tex` files (with its
//! caption or heading), an image for a new figure. A typed query keeps the entries holding it (in
//! the key or the description, ignoring case); Up and Down move the selection, Enter or a click
//! inserts it through `edit.cite {key}`, `edit.ref {key}` or `edit.figure {image}`, Escape closes.
//! A key the project does not have yet can be typed and used. Like Go to File, the picker traps
//! focus and announces the selected entry through a live region.
//!
//! The image picker (#148) shows each image with a thumbnail, decoded when its row is first
//! shown, one image a frame so that opening it never waits on a large one, and kept for the next
//! time it opens. Under the list it says that an image can also be dropped on the document, and
//! (where the shell has a file chooser) offers to add one from the computer: it is copied into the
//! project beside its other images, then made a figure at the caret as the dropped ones are.

use std::collections::HashMap;

use egui::{Key, Modifiers, Rect, RichText, Sense, vec2};
use serde_json::json;
use texcraft_engine::project::{Contents, Project, ProjectPath};

use crate::App;
use crate::dialogs::Dialog;
use crate::theme::Tokens;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Citation,
    Reference,
    Image,
}

/// An entry: what is inserted and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Choice {
    pub key: String,
    pub detail: String,
}

pub(crate) struct Chooser {
    kind: Kind,
    choices: Vec<Choice>,
    query: String,
    selected: usize,
    focus: bool,
    scroll: bool,
}

/// The project's entries of `kind`.
pub(crate) fn choices(app: &App, kind: Kind) -> Vec<Choice> {
    let project = app.session.project();
    let mut out = Vec::new();
    for path in project.paths() {
        match kind {
            Kind::Citation if path.extension() == "bib" => {
                let Ok(text) = project.text(path) else { continue };
                for e in texcraft_latex::refs::entries(text) {
                    let title = e.title.clone().unwrap_or_default();
                    let detail = format!("{}, {}", texcraft_latex::refs::author_year(&e), title.trim_matches(['{', '}']));
                    out.push(Choice { key: e.key, detail: detail.trim_end_matches([',', ' ']).to_owned() });
                }
            }
            Kind::Reference if path.extension() == "tex" => {
                let Ok(text) = project.text(path) else { continue };
                for l in texcraft_latex::refs::labels(text) {
                    out.push(Choice { key: l.key, detail: format!("{}, {}", l.what, path.file_name()).trim_start_matches([',', ' ']).to_owned() });
                }
            }
            Kind::Image if texcraft_engine::cmd::is_image(path) => out.push(Choice { key: path.as_str().to_owned(), detail: String::new() }),
            _ => {}
        }
    }
    out
}

/// Opens the picker of `kind`; for an image with none in the project and no file chooser to add
/// one with, says how to add one.
pub(crate) fn open(app: &mut App, kind: Kind) {
    let choices = choices(app, kind);
    if kind == Kind::Image && choices.is_empty() && !app.native_pickers {
        let said = tl!("The project has no images yet: drop an image file on the view, or add one with Add Files, to make a figure of it.");
        app.view.status = Some((said.to_owned(), true));
        return;
    }
    app.view.dialog = Some(Dialog::Choose(Box::new(Chooser { kind, choices, query: String::new(), selected: 0, focus: true, scroll: false })));
}

/// The entries holding `query` (ignoring case), and a typed key when nothing has it exactly.
pub(crate) fn filter(query: &str, choices: &[Choice], free: bool) -> Vec<Choice> {
    let q = query.trim().to_lowercase();
    let mut out: Vec<Choice> =
        choices.iter().filter(|c| q.is_empty() || c.key.to_lowercase().contains(&q) || c.detail.to_lowercase().contains(&q)).cloned().collect();
    out.sort_by_key(|c| !c.key.to_lowercase().starts_with(&q));
    let typed = query.trim();
    let usable = !typed.is_empty() && !typed.contains(['{', '}', '%', '\\', ',', ' ']);
    if free && usable && !choices.iter().any(|c| c.key == typed) {
        out.push(Choice { key: typed.to_owned(), detail: tl!("not in the project yet").to_owned() });
    }
    out
}

/// The picker, when it is the open dialog.
pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    let t = app.tokens;
    let can_add = app.native_pickers;
    let project = app.session.project();
    let thumbs = &mut app.editor.formatted.thumbs;
    let Some(Dialog::Choose(p)) = app.view.dialog.as_mut() else { return };
    let (title, field, list_name, none) = match p.kind {
        Kind::Citation => (
            tl!("Insert a Citation"),
            tl!("Type part of a key, an author or a title"),
            tl!("Bibliography entries"),
            tl!("No entry matches. The project's .bib files have the entries to cite."),
        ),
        Kind::Reference => {
            (tl!("Insert a Cross-Reference"), tl!("Type part of a label or of what it labels"), tl!("Labels"), tl!("No label matches."))
        }
        Kind::Image if p.choices.is_empty() => (
            tl!("Insert a Figure"),
            tl!("Type part of the image's name or folder"),
            tl!("Images"),
            tl!("The project has no images yet: add one from your computer."),
        ),
        Kind::Image => (tl!("Insert a Figure"), tl!("Type part of the image's name or folder"), tl!("Images"), tl!("No image matches.")),
    };
    let mut add = false;
    let matches = filter(&p.query, &p.choices, p.kind != Kind::Image);
    let mut chosen: Option<String> = None;
    let field_id = egui::Id::unique("texcraft-insert-pick-query");
    if ctx.memory(|m| m.has_focus(field_id)) {
        let (down, up, enter) = ctx.input_mut(|i| {
            (i.consume_key(Modifiers::NONE, Key::ArrowDown), i.consume_key(Modifiers::NONE, Key::ArrowUp), i.consume_key(Modifiers::NONE, Key::Enter))
        });
        if !matches.is_empty() {
            if down {
                p.selected = (p.selected + 1) % matches.len();
                p.scroll = true;
            }
            if up {
                p.selected = (p.selected + matches.len() - 1) % matches.len();
                p.scroll = true;
            }
        }
        if enter {
            chosen = matches.get(p.selected).map(|m| m.key.clone());
        }
    }
    // A box like the other dialogs, a sheet on a phone (`sheet.rs`).
    let modal = crate::sheet::show(ctx, &t, "texcraft-insert-pick", 520.0, crate::sheet::Leave::Close, |ui| {
        crate::dialogs::title(ui, &t, title);
        let label = ui.label(RichText::new(field).color(t.text_muted));
        let edit = ui
            .add(egui::TextEdit::singleline(&mut p.query).id(field_id).desired_width(f32::INFINITY).margin(egui::vec2(8.0, 6.0)))
            .labelled_by(label.id);
        if std::mem::take(&mut p.focus) {
            edit.request_focus();
        }
        if edit.changed() {
            p.selected = 0;
        }
        ui.add_space(t.unit * 2.0);
        let shown = filter(&p.query, &p.choices, p.kind != Kind::Image);
        p.selected = p.selected.min(shown.len().saturating_sub(1));
        let summary = match shown.get(p.selected) {
            Some(m) => tl!("{key}, {n} of {total}")
                .replace("{key}", &m.key)
                .replace("{n}", &(p.selected + 1).to_string())
                .replace("{total}", &shown.len().to_string()),
            None => none.to_owned(),
        };
        let status = ui.label(RichText::new(&summary).font(t.small()).color(t.text_muted));
        crate::status::announce(ui, &status, &summary);
        ui.add_space(t.unit);
        let list = ui.scope(|ui| {
            egui::ScrollArea::vertical().max_height(320.0).auto_shrink([false, true]).show(ui, |ui| {
                // One image decoded a frame, and only one whose row is shown.
                let mut budget = 1;
                for (i, m) in shown.iter().enumerate() {
                    let selected = i == p.selected;
                    if p.kind == Kind::Image {
                        let row = image_row(ui, &t, thumbs, project, &mut budget, m, selected);
                        if selected && p.scroll {
                            row.scroll_to_me(None);
                        }
                        if row.clicked() {
                            chosen = Some(m.key.clone());
                        }
                        continue;
                    }
                    let mut job = egui::text::LayoutJob::default();
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    job.append(&m.key, 0.0, egui::TextFormat { font_id: font, color: t.text, ..Default::default() });
                    if !m.detail.is_empty() {
                        job.append(
                            &format!("   {}", m.detail),
                            0.0,
                            egui::TextFormat { font_id: t.small(), color: t.text_muted, ..Default::default() },
                        );
                    }
                    let row = ui.add(egui::Button::selectable(selected, job).truncate().min_size(egui::vec2(ui.available_width(), 26.0)));
                    let name = if m.detail.is_empty() { m.key.clone() } else { format!("{}, {}", m.key, m.detail) };
                    crate::widgets::item_info(&row, egui::Role::ListBoxOption, true, selected, &name);
                    if selected && p.scroll {
                        row.scroll_to_me(None);
                    }
                    if row.clicked() {
                        chosen = Some(m.key.clone());
                    }
                }
            });
        });
        ctx.accesskit_node_builder(list.response.id, |node| {
            node.set_role(egui::accesskit::Role::ListBox);
            node.set_label(list_name);
        });
        p.scroll = false;
        if p.kind == Kind::Image {
            ui.add_space(t.unit * 2.0);
            ui.label(
                RichText::new(tl!("You can also drag an image from your computer and drop it on the document: it becomes a figure there."))
                    .font(t.small())
                    .color(t.text_muted),
            );
            if can_add {
                ui.add_space(t.unit * 2.0);
                let label = tl!("Add an Image from Your Computer…");
                let button = ui.add(egui::Button::image_and_text(crate::icons::image("upload", t.icon_size, t.text), label));
                if button.clicked() {
                    add = true;
                }
            }
        }
    });
    let kind = p.kind;
    if add {
        app.view.dialog = None;
        app.request_pick(crate::picks::Pick::FigureImage);
    } else if let Some(key) = chosen {
        app.view.dialog = None;
        let (id, params) = match kind {
            Kind::Citation => ("edit.cite", json!({"key": key})),
            Kind::Reference => ("edit.ref", json!({"key": key})),
            Kind::Image => ("edit.figure", json!({"image": key})),
        };
        crate::ui_cmd::run_with(app, id, &params);
    } else if modal.close || ctx.input(|i| i.key_pressed(Key::Escape)) {
        app.view.dialog = None;
        // The keyboard goes back to the view the picker opened from.
        if app.session.current().is_some_and(|p| app.editor.formatted.shows(p)) {
            app.editor.formatted.editing.focus = true;
        } else {
            app.editor.focus = true;
        }
    }
}

/// The thumbnails of the project's images, by path and length: a texture, or `None` for one that
/// cannot be drawn (it shows its file type's icon).
#[derive(Default)]
pub(crate) struct Thumbs {
    drawn: HashMap<(String, usize), Option<egui::TextureHandle>>,
}

impl Thumbs {
    /// The thumbnail of `path`, decoded now when `budget` allows (and taking one from it); with
    /// none left, `None` and a repaint to decode it next frame.
    fn get(&mut self, ctx: &egui::Context, project: &Project, path: &str, side: f32, budget: &mut usize) -> Option<egui::TextureHandle> {
        let p = ProjectPath::new(path).ok()?;
        let bytes = match project.get(&p)? {
            Contents::Binary(b) => b.as_slice(),
            Contents::Text(t) => t.as_bytes(),
        };
        let key = (path.to_owned(), bytes.len());
        if let Some(drawn) = self.drawn.get(&key) {
            return drawn.clone();
        }
        if texcraft_preview::figure::kind(path).is_none() {
            self.drawn.insert(key, None);
            return None;
        }
        if *budget == 0 {
            ctx.request_repaint();
            return None;
        }
        *budget -= 1;
        let lookup = |href: &str| -> Option<Vec<u8>> {
            let p = ProjectPath::new(href).ok()?;
            match project.get(&p)? {
                Contents::Binary(b) => Some(b.clone()),
                Contents::Text(t) => Some(t.clone().into_bytes()),
            }
        };
        // Sharp at the screen's density; a vector figure is drawn at most this large.
        let max_side = (side * ctx.pixels_per_point() * 2.0).ceil() as u32;
        let texture = texcraft_preview::figure::decode(path, bytes, 0, 8.0, max_side, &lookup).ok().map(|f| {
            let pixels = egui::ColorImage::from_rgba_premultiplied([f.image.width as usize, f.image.height as usize], &f.image.rgba);
            ctx.load_texture(format!("thumb:{path}"), pixels, egui::TextureOptions::LINEAR)
        });
        self.drawn.insert(key, texture.clone());
        texture
    }
}

/// A row of the image picker: the image's thumbnail, its file name and its folder.
fn image_row(
    ui: &mut egui::Ui,
    t: &Tokens,
    thumbs: &mut Thumbs,
    project: &Project,
    budget: &mut usize,
    m: &Choice,
    selected: bool,
) -> egui::Response {
    let side = t.thumbnail_width / 2.0;
    let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), side + 2.0 * t.unit), Sense::click());
    let (folder, name) = m.key.rsplit_once('/').unwrap_or(("", &m.key));
    let label = if folder.is_empty() { name.to_owned() } else { format!("{name}, {folder}") };
    crate::widgets::item_info(&row, egui::Role::ListBoxOption, true, selected, &label);
    if !ui.is_rect_visible(rect) {
        return row;
    }
    let painter = ui.painter();
    let fill = if selected {
        t.selection
    } else if row.hovered() {
        crate::theme::blend(t.surface, t.hover)
    } else {
        egui::Color32::TRANSPARENT
    };
    painter.rect_filled(rect, t.corner(), fill);
    if row.has_focus() {
        painter.rect_stroke(rect, t.corner(), egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    let thumb = Rect::from_min_size(rect.min + vec2(t.unit * 2.0, t.unit), vec2(side, side));
    painter.rect_filled(thumb, t.corner(), t.canvas);
    painter.rect_stroke(thumb, t.corner(), t.hairline(), egui::StrokeKind::Inside);
    match thumbs.get(ui.ctx(), project, &m.key, side, budget) {
        Some(texture) => {
            let size = texture.size_vec2();
            let fit = (side - 2.0 * t.unit) / size.x.max(size.y).max(1.0);
            let shown = Rect::from_center_size(thumb.center(), size * fit);
            painter.image(texture.id(), shown, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        None => {
            let icon = if m.key.to_ascii_lowercase().ends_with(".pdf") { "file-text" } else { "image" };
            crate::icons::paint(ui, thumb, icon, t.icon_size * 1.5, t.text_muted);
        }
    }
    let x = thumb.right() + t.unit * 3.0;
    let width = (rect.right() - x - t.unit * 2.0).max(0.0);
    let galley = |text: &str, font: egui::FontId, color| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let title = galley(name, t.body(), t.text);
    let under = galley(if folder.is_empty() { "" } else { folder }, t.small(), t.text_muted);
    let total = title.size().y + if folder.is_empty() { 0.0 } else { under.size().y };
    let top = rect.center().y - total / 2.0;
    painter.galley(egui::pos2(x, top), title.clone(), t.text);
    if !folder.is_empty() {
        painter.galley(egui::pos2(x, top + title.size().y), under, t.text_muted);
    }
    row
}

/// The folder most of the project's images are in (`""` for the project's top level), where an
/// image added for a figure goes.
pub(crate) fn images_folder(project: &Project) -> String {
    let mut counts: Vec<(String, usize)> = Vec::new();
    for path in project.paths().filter(|p| texcraft_engine::cmd::is_image(p)) {
        let folder = path.as_str().rsplit_once('/').map_or("", |(f, _)| f).to_owned();
        match counts.iter_mut().find(|(f, _)| *f == folder) {
            Some((_, n)) => *n += 1,
            None => counts.push((folder, 1)),
        }
    }
    // The first of the most used, in the project's order.
    let most = counts.iter().map(|(_, n)| *n).max().unwrap_or(0);
    counts.into_iter().find(|(_, n)| *n == most).map(|(f, _)| f).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(key: &str, detail: &str) -> Choice {
        Choice { key: key.to_owned(), detail: detail.to_owned() }
    }

    #[test]
    fn a_query_keeps_entries_by_key_or_description_and_offers_a_new_key() {
        let all = [c("knuth84", "Knuth (1984), The TeXbook"), c("lamport94", "Lamport (1994), LaTeX")];
        let found = filter("texbook", &all, true);
        assert_eq!(found.first().map(|m| m.key.as_str()), Some("knuth84"));
        assert!(found.iter().any(|m| m.key == "texbook"), "a typed key is offered when no entry has it");
        assert!(!filter("knuth84", &all, true).iter().any(|m| m.detail == tl!("not in the project yet")));
        assert!(filter("a b", &all, true).is_empty(), "a key with a space cannot be cited");
        assert_eq!(filter("", &all, false).len(), all.len());
    }
}
