//! The interface icons: a subset of Lucide (ISC AND MIT, `assets/icons/`, ATTRIBUTION.md), drawn
//! with a 1.75 px stroke and tinted at draw time with a theme token (docs/design.md, Space and
//! shape).
//!
//! **A local copy (AGENTS.md rule 9).** [`SvgIconSet`] is craft-ui's `icons::SvgIconSet`, copied
//! from storytold/craft-libs at `f8c3cef36fbf8f735b373b66c4f81911993aba1f`
//! (`crates/ui/src/icons/mod.rs`, the parts TeXCraft uses), MIT OR Apache-2.0, Copyright (c) 2026
//! ArtCraft Team and the craft-libs contributors (NOTICE). craft-libs' `main` replaced it with
//! `primitives::AppIcons`, which draws with the framework's tokens and strokes (1.25 or 1.5 pt
//! against TeXCraft's 1.75). Drop this copy when TeXCraft takes the framework's icons.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use egui::ImageSource;
use egui::load::Bytes;

include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// The embedded SVG icons, prepared once: `currentColor` drawn white for tinting at draw time,
/// and the catalog's two-unit stroke at TeXCraft's width.
struct SvgIconSet {
    icons: HashMap<&'static str, Arc<[u8]>>,
    uri_prefix: &'static str,
    fallback: &'static str,
}

impl SvgIconSet {
    /// `uri_prefix` includes the scheme and trailing separator; `fallback` names the icon shown
    /// for a name the catalog lacks. The last entry wins for duplicate names.
    fn new(
        icons: &'static [(&'static str, &'static [u8])],
        current_color: &str,
        stroke_width: &str,
        uri_prefix: &'static str,
        fallback: &'static str,
    ) -> Self {
        let stroke = format!("stroke-width=\"{stroke_width}\"");
        let icons = icons
            .iter()
            .map(|(name, bytes)| {
                let svg = String::from_utf8_lossy(bytes).replace("currentColor", current_color).replace("stroke-width=\"2\"", &stroke);
                (*name, Arc::from(svg.into_bytes()))
            })
            .collect();
        Self { icons, uri_prefix, fallback }
    }

    /// A source for `egui::Image::new`, with shared bytes and the requested name in the URI (egui
    /// caches by URI), the fallback's bytes for a name the catalog lacks.
    fn source(&self, name: &str) -> ImageSource<'static> {
        let bytes = self.icons.get(name).or_else(|| self.icons.get(self.fallback)).cloned().unwrap_or_default();
        ImageSource::Bytes { uri: format!("{}{name}.svg", self.uri_prefix).into(), bytes: Bytes::Shared(bytes) }
    }
}

fn set() -> &'static SvgIconSet {
    static SET: OnceLock<SvgIconSet> = OnceLock::new();
    SET.get_or_init(|| SvgIconSet::new(ICONS, "white", "1.75", "bytes://texcraft/icons/", "file"))
}

/// Installs the SVG loader the icons need; once per context.
pub fn install(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
}

/// Icon `name` at `size` points, tinted `color`.
pub fn image(name: &str, size: f32, color: egui::Color32) -> egui::Image<'static> {
    egui::Image::new(set().source(name)).fit_to_exact_size(egui::vec2(size, size)).tint(color)
}

/// Icon `name` beside text that already says what it shows: drawn, but hidden from screen readers
/// (a decorative image, which would otherwise be read as an unnamed one).
pub fn decorative(ui: &mut egui::Ui, name: &str, size: f32, color: egui::Color32) {
    let r = ui.add(image(name, size, color));
    let _ = ui.ctx().accesskit_node_builder(r.id, |node| node.set_hidden());
}

/// Paints icon `name` centred in `rect`.
pub fn paint(ui: &egui::Ui, rect: egui::Rect, name: &str, size: f32, color: egui::Color32) {
    let target = egui::Rect::from_center_size(rect.center(), egui::vec2(size, size));
    image(name, size, color).paint_at(ui, target);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(source: ImageSource<'static>) -> (String, Arc<[u8]>) {
        match source {
            ImageSource::Bytes { uri, bytes: Bytes::Shared(bytes) } => (uri.to_string(), bytes),
            _ => panic!("expected shared SVG bytes"),
        }
    }

    #[test]
    fn icons_are_drawn_white_at_texcraft_stroke_and_a_missing_one_falls_back_under_its_own_name() {
        let (_, file) = bytes(set().source("file"));
        let svg = String::from_utf8_lossy(&file);
        assert!(!svg.contains("currentColor") && svg.contains("white"), "{svg}");
        assert!(svg.contains("stroke-width=\"1.75\"") && !svg.contains("stroke-width=\"2\""), "{svg}");
        let (uri, missing) = bytes(set().source("no such icon"));
        assert!(uri.ends_with("no such icon.svg"));
        assert!(Arc::ptr_eq(&file, &missing));
    }
}
