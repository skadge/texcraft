//! The parts of the pages in view, for the zooms at which a whole page would take too much memory
//! or more than the GPU's largest texture (#230). Past [`whole_page_scale`] the page itself is
//! drawn at that scale only, and over it go tiles: squares of the page at the screen's own
//! resolution, those the pane shows and a margin around it. What is kept depends on the pane's
//! size, not on the zoom or the page's. Until a tile is drawn, those of the zoom before (or of the
//! PDF before) show in its place, stretched, over the coarser page.

use std::sync::Arc;

use texcraft_preview::{Document, Image};

use super::{Drawings, Key};

/// The most pixels a page is drawn whole with (32 MB of RGBA): an A4 page at 400 % on a screen of
/// one pixel per point, at 200 % on one of two.
const WHOLE_PAGE_PIXELS: f32 = 8_000_000.0;
/// A tile's side, in pixels, where the GPU's textures may be that large.
const SIDE: u32 = 1024;
/// Tiles are drawn ahead of scrolling this far around the pane, and kept that far, in panes.
const AHEAD: f32 = 0.25;
const KEPT: f32 = 0.5;

/// The scale (pixels per point) to draw whole pages of `sizes` at when the screen shows them at
/// `scale`: the same, or less when the largest would take over [`WHOLE_PAGE_PIXELS`].
pub(super) fn whole_page_scale(sizes: &[[f32; 2]], scale: f32) -> f32 {
    let largest = sizes.iter().map(|s| s[0] * s[1]).fold(1.0, f32::max);
    scale.min((WHOLE_PAGE_PIXELS / largest).sqrt())
}

/// A part of a page: `size` pixels from `offset`, in pixels of the whole page at some scale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Tile {
    pub page: usize,
    pub offset: [u32; 2],
    pub size: [u32; 2],
}

impl Key for Tile {
    fn page(self) -> usize {
        self.page
    }

    fn draw(self, doc: &Document, scale: f32) -> Result<Image, texcraft_preview::Error> {
        doc.render_part(self.page, scale, self.offset, self.size)
    }
}

/// The tiles, `side` pixels square (less at the page's right and bottom), of page `page`, `size`
/// points large at `scale` pixels per point, that `area` (in pixels of the page) meets.
fn tiles(page: usize, size: [f32; 2], scale: f32, side: u32, area: egui::Rect) -> Vec<Tile> {
    let side = side.max(1);
    let pixels = size.map(|s| (s * scale).ceil().max(1.0) as u32);
    // The columns (or rows) between two pixels: conversions from floats stop at 0 and the page.
    let range = |d: usize| {
        let (from, to) = (area.min[d].floor() as u32, area.max[d].ceil().max(0.0) as u32);
        from / side..to.min(pixels[d]).div_ceil(side)
    };
    let mut out = Vec::new();
    for row in range(1) {
        for column in range(0) {
            let offset = [column * side, row * side];
            out.push(Tile { page, offset, size: [0, 1].map(|d| side.min(pixels[d] - offset[d])) });
        }
    }
    out
}

/// What the tiles are drawn for.
pub(super) struct View<'a> {
    pub doc: &'a Arc<Document>,
    pub generation: u64,
    /// Pixels per point of a page on the screen, and those its whole pages are drawn at.
    pub scale: f32,
    pub whole: f32,
    /// The part of the pages the pane shows.
    pub viewport: egui::Rect,
}

pub(super) struct Tiles {
    drawings: Drawings<Tile>,
    /// The scale and the PDF's generation of the tiles asked for.
    at: (f32, u64),
    /// Every tile in view is drawn.
    complete: bool,
    /// The tiles of the zoom (or PDF) before and their scale, until those in view are drawn.
    before: Vec<(Tile, f32, egui::TextureHandle)>,
}

impl Tiles {
    pub fn new() -> Self {
        Self { drawings: Drawings::new("pdf-tile"), at: (0.0, 0), complete: false, before: Vec::new() }
    }

    /// Takes the tiles the renderer drew; those of a zoom left behind come too late.
    pub fn receive(&mut self, ctx: &egui::Context, generation: u64) {
        self.drawings.receive(ctx, generation);
        let (scale, _) = self.at;
        self.drawings.textures.retain(|_, (s, _, _)| (*s - scale).abs() < 0.01);
    }

    /// Forgets what was asked for: another PDF comes.
    pub fn restart(&mut self) {
        self.drawings.pending.clear();
    }

    /// Asks for the tiles of `pages` (each with its size and its place) that `view` shows, those
    /// nearest its middle first, then the margin's, and lets go of those far from it. None are
    /// needed when the pages are drawn whole at the screen's resolution.
    pub fn want<'p>(&mut self, ctx: &egui::Context, view: &View<'_>, pages: impl Iterator<Item = (usize, [f32; 2], &'p egui::Rect)>) {
        if view.scale <= view.whole + 0.01 {
            if !self.drawings.textures.is_empty() || !self.drawings.pending.is_empty() || !self.before.is_empty() {
                self.drawings.request(ctx, view.doc, view.generation, &[], view.scale);
                self.drawings.textures.clear();
                self.before.clear();
            }
            self.complete = false;
            return;
        }
        if (self.at.0 - view.scale).abs() >= 0.01 || self.at.1 != view.generation {
            let drawn = self.drawings.textures.drain().map(|(tile, (scale, _, texture))| (tile, scale, texture));
            // A pinch changes the zoom before all its tiles are drawn: the last whole set stays.
            if self.complete || self.before.is_empty() {
                self.before = drawn.collect();
            } else {
                drop(drawn);
            }
            self.at = (view.scale, view.generation);
        }
        let scale = self.at.0;
        let side = SIDE.min(ctx.input(|i| i.max_texture_side) as u32);
        // Pixels per point of the scroll area.
        let density = ctx.pixels_per_point();
        let (mut wanted, mut ahead, mut kept) = (Vec::new(), Vec::new(), std::collections::HashSet::new());
        for (page, size, place) in pages {
            let shown = |by: f32| {
                let area = view.viewport.expand2(view.viewport.size() * by).translate(-place.min.to_vec2());
                tiles(page, size, scale, side, egui::Rect::from_min_max(area.min * density, area.max * density))
            };
            let middle = (view.viewport.center() - place.min) * density;
            let distance = |t: &Tile| (egui::vec2(t.offset[0] as f32, t.offset[1] as f32) + egui::Vec2::splat(side as f32 / 2.0) - middle).length();
            wanted.extend(shown(0.0).into_iter().map(|t| (distance(&t), t)));
            ahead.extend(shown(AHEAD).into_iter().map(|t| (distance(&t), t)));
            kept.extend(shown(KEPT));
        }
        let in_order = |tiles: &mut Vec<(f32, Tile)>| {
            tiles.sort_by(|a, b| a.0.total_cmp(&b.0));
            tiles.iter().map(|t| t.1).collect::<Vec<_>>()
        };
        let mut wanted = in_order(&mut wanted);
        self.complete = wanted.iter().all(|t| self.drawings.textures.contains_key(t));
        if self.complete {
            self.before.clear();
        }
        let seen: std::collections::HashSet<Tile> = wanted.iter().copied().collect();
        wanted.extend(in_order(&mut ahead).into_iter().filter(|t| !seen.contains(t)));
        self.drawings.request(ctx, view.doc, view.generation, &wanted, scale);
        self.drawings.textures.retain(|t, _| kept.contains(t));
    }

    /// Paints the tiles of page `index`, which is at `page` on the screen, tinted as the page is.
    pub fn paint(&self, painter: &egui::Painter, index: usize, page: egui::Rect, zoom: f32, tint: egui::Color32) {
        let density = painter.pixels_per_point();
        // On the screen's pixels, so that the tiles' own fall on them.
        let origin = egui::pos2((page.min.x * density).round() / density, (page.min.y * density).round() / density);
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        let drawn = self.drawings.textures.iter().map(|(tile, (scale, _, texture))| (tile, *scale, texture));
        for (tile, scale, texture) in self.before.iter().map(|(tile, scale, texture)| (tile, *scale, texture)).chain(drawn) {
            if tile.page != index {
                continue;
            }
            let at = |d: usize, pixel: u32| origin[d] + pixel as f32 * (zoom / scale);
            let [x, y] = tile.offset;
            let [w, h] = tile.size;
            let rect = egui::Rect::from_min_max(egui::pos2(at(0, x), at(1, y)), egui::pos2(at(0, x + w), at(1, y + h)));
            if painter.clip_rect().intersects(rect) {
                painter.image(texture.id(), rect, uv, tint);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Tile, tiles};

    const A4: [f32; 2] = [595.0, 842.0];

    fn rect(t: &Tile) -> egui::Rect {
        let [x, y] = t.offset.map(|v| v as f32);
        let [w, h] = t.size.map(|v| v as f32);
        egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
    }

    /// Whatever the zoom, the tiles cover the part in view, each once, stay on the page and within
    /// a tile's side, and take no more than the pane and a tile's side around it.
    #[test]
    fn the_tiles_cover_the_view_and_their_memory_does_not_grow_with_the_zoom() {
        let pane = egui::vec2(1400.0, 1800.0);
        for scale in [5.0, 50.0, 200.0] {
            let page = egui::vec2(A4[0], A4[1]) * scale;
            for corner in [egui::Vec2::ZERO, (page - pane) / 2.0, page - pane, page - pane / 2.0, -pane / 3.0] {
                let area = egui::Rect::from_min_size(corner.to_pos2(), pane);
                let seen = area.intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, page));
                let tiles = tiles(0, A4, scale, 1024, area);
                let covered: f32 = tiles.iter().map(|t| rect(t).intersect(seen).area()).sum();
                assert!((covered - seen.area()).abs() < seen.area() * 1e-3, "at {scale}, {corner:?}: {covered} px of {}", seen.area());
                let taken: f32 = tiles.iter().map(|t| rect(t).area()).sum();
                assert!(taken <= (pane.x + 2048.0) * (pane.y + 2048.0), "at {scale}: {taken} px");
                assert!(tiles.iter().all(|t| t.size.iter().all(|s| (1..=1024).contains(s))), "{tiles:?}");
            }
        }
    }

    #[test]
    fn a_page_out_of_view_has_no_tiles() {
        for corner in [[-5000.0, 0.0], [0.0, -5000.0], [1e6, 0.0], [0.0, 1e6]] {
            let area = egui::Rect::from_min_size(corner.into(), egui::vec2(1000.0, 1000.0));
            assert_eq!(tiles(0, A4, 100.0, 1024, area), []);
        }
    }
}
