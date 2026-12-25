//! What a link to a place in the document leads to, shown under it while the pointer is over the
//! link or the keyboard on it (#245): the strip of the page around the destination, so that a
//! citation is checked without leaving the page being read. Drawn off the window's thread, as the
//! pages are; until then the paper shows at its size.

use texcraft_preview::Glyph;

use super::tiles::Tile;
use super::{Drawings, PdfView};
use crate::theme::Tokens;

/// The page's zoom in the preview stays in this range: readable beside a page zoomed out, not a
/// few words wide beside one zoomed in.
const ZOOM: std::ops::RangeInclusive<f32> = 1.0..=1.5;
/// The strip's height, in points of the page, and how much of it is above the destination. A page
/// not much higher (a slide) shows whole.
const HEIGHT: f32 = 200.0;
const ABOVE: f32 = 30.0;
/// Kept beside the text when the page's margins are cut, in points.
const BESIDE: f32 = 18.0;
/// The most of the window a preview takes, across and down.
const OF_WINDOW: egui::Vec2 = egui::vec2(0.9, 0.42);

/// The strips drawn: the last one looked at.
pub(super) type Strips = Drawings<Tile>;

/// The part of a page, `size` points large with this text on it, that shows a destination `y`
/// points from its top: as wide as the text, `height` points high, on the page.
fn strip(size: [f32; 2], text: &[Glyph], y: f32, height: f32) -> egui::Rect {
    let page = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
    let (left, right) =
        text.iter().filter(|g| !g.text.trim().is_empty()).fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(g.rect[0]), r.max(g.rect[2])));
    let (left, right) = ((left - BESIDE).max(0.0), (right + BESIDE).min(size[0]));
    let across = if left < right { egui::Rangef::new(left, right) } else { page.x_range() };
    let height = height.min(size[1]);
    let top = (y - ABOVE).min(size[1] - height).max(0.0);
    egui::Rect::from_x_y_ranges(across, top..=top + height)
}

impl PdfView {
    /// Shows, in the tooltip `ui`, the place `y` points from the top of page `page`. `zoom` is the
    /// pages' on the screen.
    pub(super) fn link_preview(&mut self, ui: &mut egui::Ui, t: &Tokens, page: usize, y: f32, zoom: f32) {
        let Some(size) = self.sizes.get(page).copied() else { return };
        let (Some(doc), Some(text)) = (self.doc.clone(), self.page_glyphs(page)) else { return };
        let room = ui.ctx().content_rect().size() * OF_WINDOW;
        let zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
        let height = if size[1] < HEIGHT * 1.5 { size[1] } else { HEIGHT.min(room.y / zoom) };
        let part = strip(size, &text, y, height);
        let zoom = zoom.min(room.x / part.width()).min(room.y / part.height());
        let scale = zoom * ui.ctx().pixels_per_point();
        let pixels = |v: egui::Vec2| [v.x, v.y].map(|v| (v * scale).round() as u32);
        let tile = Tile { page, offset: pixels(part.min.to_vec2()), size: pixels(part.size()).map(|s| s.max(1)) };
        self.strips.textures.retain(|k, _| *k == tile);
        self.strips.request(ui.ctx(), &doc, self.generation, &[tile], scale);

        let (rect, r) = ui.allocate_exact_size(part.size() * zoom, egui::Sense::hover());
        let name = tl!("Preview of page {n}").replace("{n}", &(page + 1).to_string());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
        ui.painter().rect_filled(rect, t.corner(), self.paper);
        if let Some(texture) = self.strips.texture(tile) {
            egui::Image::new(texture).tint(self.paper).corner_radius(t.corner()).paint_at(ui, rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::strip;

    /// Wherever the destination is, even off the page, the strip is on the page and shows it.
    #[test]
    fn the_strip_stays_on_the_page_and_shows_the_destination() {
        let size = [595.0, 842.0];
        let page = egui::Rect::from_min_size(egui::Pos2::ZERO, size.into());
        for (y, height) in [(0.0, 200.0), (400.0, 200.0), (835.0, 200.0), (5000.0, 200.0), (400.0, 2000.0)] {
            let part = strip(size, &[], y, height);
            assert!(page.contains_rect(part), "{y}: {part:?}");
            assert!(part.y_range().contains(y.min(size[1])), "{y}: {part:?}");
        }
    }
}
