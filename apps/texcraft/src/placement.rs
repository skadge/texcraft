//! The main window opens where it was left: its size, its place where the system tells it
//! (not on Wayland), and whether it was maximized (craft-window's store and craft-behavior's placement, `window.json` beside
//! the preferences' `config.toml`). The PDF's own window opens at its default size.

use craft_behavior::placement::{Defaults, Placement, place};
use craft_window::restore::{MAIN, Store};

/// The window's size the first time, and the smallest it opens at, in points.
const SIZE: [f32; 2] = [1400.0, 900.0];
const MIN: [f32; 2] = [640.0, 480.0];

pub(crate) struct Remembered {
    store: Store,
    placement: Placement,
    /// Wayland tells no window positions.
    wayland: bool,
}

impl Remembered {
    /// The saved placement, kept to what can open. eframe lists no monitors before the window
    /// exists, so the system keeps a window placed off every screen on one.
    pub(crate) fn open(wayland: bool) -> Self {
        let store = Store::open("texcraft");
        let defaults = Defaults::new(SIZE, MIN).with_no_position(wayland);
        let placement = place(store.get(MAIN).as_ref(), &[], None, &defaults);
        Self { store, placement, wayland }
    }

    /// The window opened as it was left.
    pub(crate) fn apply(&self, builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
        let p = &self.placement;
        let mut builder = builder.with_inner_size(p.normal.size).with_maximized(p.maximized);
        if let Some([x, y]) = p.position_px {
            let scale = p.scale.max(0.1);
            builder = builder.with_position([x as f32 / scale, y as f32 / scale]);
        }
        builder
    }

    /// Follows the window: called once a frame. Its size is kept while it is neither maximized
    /// nor full screen, in points at zoom 1.
    pub(crate) fn follow(&mut self, ctx: &egui::Context) {
        let zoom = ctx.zoom_factor();
        let (inner, outer, scale, maximized, fullscreen) = ctx.input(|i| {
            let v = i.viewport();
            (v.inner_rect, v.outer_rect, v.native_pixels_per_point, v.maximized, v.fullscreen)
        });
        let p = &mut self.placement;
        p.maximized = maximized.unwrap_or(p.maximized);
        p.fullscreen = fullscreen.unwrap_or(p.fullscreen);
        if p.maximized || p.fullscreen {
            return;
        }
        if let Some(scale) = scale {
            p.scale = scale;
        }
        if let Some(inner) = inner {
            p.normal.size = [inner.width() * zoom, inner.height() * zoom];
        }
        // Where the system tells: outer corner in points at the current zoom, back to pixels.
        if let Some(outer) = outer.filter(|_| !self.wayland) {
            let px = zoom * p.scale;
            p.position_px = Some([(outer.min.x * px).round() as i32, (outer.min.y * px).round() as i32]);
            p.normal.pos = [outer.min.x * zoom, outer.min.y * zoom];
        }
    }

    /// Writes `window.json`, at exit.
    pub(crate) fn save(&mut self) {
        self.store.set(MAIN, &self.placement);
        if let Err(e) = self.store.save() {
            log::warn!("saving the window's placement: {e}");
        }
    }
}
