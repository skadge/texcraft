//! TeXCraft's look for the suite's framework components: a craft-theme theme made from
//! [`Tokens`], and the bar heights TeXCraft keeps.
//!
//! The craft-ui runtime draws its components (the Keyboard Shortcuts dialog today) from
//! craft-theme tokens, while TeXCraft's own code draws from [`Tokens`]. The theme here is made from
//! the same [`Tokens`] the window uses, accent included, so the two cannot drift: the runtime's
//! root gets it as a library theme ([`craft_ui::runtime::env::RootEnv::set_library_theme`]) each
//! time the tokens change. egui's own style stays TeXCraft's (the runtime's `EguiStyle::App`).
//!
//! Every colour a framework component shows is pinned to TeXCraft's, with the two the suite's
//! derivation would give otherwise: a selected row as TeXCraft's own rows draw one (its accent
//! tint, not the theme's grey), and text on an accent fill in TeXCraft's own ink.

use std::sync::Arc;

use craft_theme::{AppSizes, ThemeDef};
use egui::Color32;

use crate::theme::{Tokens, blend};

/// The theme's id: not a built-in one, so the root resolves from the definition given.
pub const THEME_ID: &str = "texcraft.default";

fn hex(c: Color32) -> String {
    // Pins are opaque: a translucent token is laid on the surface it is drawn over first.
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// The colours of one mode, by craft-theme token path.
fn pins(t: &Tokens) -> serde_json::Value {
    let over_frame = |c: Color32| hex(blend(t.frame, c));
    let over_surface = |c: Color32| hex(blend(t.surface, c));
    // Framework components are mostly dialogs, menus and lists over a raised surface.
    let over_raised = |c: Color32| hex(blend(t.raised, c));
    serde_json::json!({
        "seeds": { "accent": hex(t.accent) },
        "surface.background": hex(t.frame),
        "surface.panel": hex(t.frame),
        "surface.chrome": hex(t.frame),
        "surface.lane": hex(t.frame),
        "surface.title": hex(t.frame),
        "surface.raised": hex(t.raised),
        "surface.sunken": hex(t.surface),
        "surface.control": hex(t.surface),
        "surface.page": hex(t.surface),
        "surface.canvas": hex(t.canvas),
        "surface.primary": hex(t.accent),
        "text.normal": hex(t.text),
        "text.muted": hex(t.text_muted),
        // egui paints a disabled widget at half its opacity; TeXCraft's disabled text is that.
        "text.disabled": hex(t.raised.lerp_to_gamma(t.text, 0.5)),
        "text.on_primary": hex(t.on_accent),
        "text.on_accent_fill": hex(t.on_accent),
        "text.on_accent_indicator": hex(t.on_accent),
        "text.on_selected": hex(t.text),
        "line.divider": hex(t.separator),
        "line.border": hex(t.separator),
        "line.control_edge": hex(t.control_border),
        "line.button_edge": hex(t.control_border),
        "line.focus": hex(t.accent),
        "accent.indicator": hex(t.accent),
        "accent.fill": hex(t.accent),
        "accent.text": hex(t.accent),
        "accent.soft": over_surface(t.accent_soft),
        "state.hover": over_raised(t.hover),
        "state.pressed": over_raised(t.pressed),
        // As TeXCraft's own rows draw a selected row.
        "state.selected": over_frame(t.accent_soft),
        "state.text_selection": over_surface(t.selection),
        "status.bad.text": hex(t.error),
        "status.warn.text": hex(t.warning),
        "status.good.text": hex(t.success),
        "status.info.text": hex(t.note),
    })
}

/// The theme file for `light` and `dark`, TeXCraft's tokens of each mode with the accent chosen.
fn file(light: &Tokens, dark: &Tokens) -> String {
    let radius = f32::from(light.radius);
    let large = f32::from(light.radius_large);
    serde_json::json!({
        "schema": "craft-design-theme",
        "schema_version": 1,
        "id": THEME_ID,
        "name": "TeXCraft",
        "version": 1,
        "variants": "both",
        "seeds": {
            "neutral": hex(light.text_muted),
            "accent": hex(light.accent),
            "status": { "good": hex(light.success), "warn": hex(light.warning), "bad": hex(light.error), "info": hex(light.note) },
        },
        "shape": { "radius": { "control": radius, "surface": large, "window": large, "button": radius, "pill": "full" } },
        "light": pins(light),
        "dark": pins(dark),
    })
    .to_string()
}

/// TeXCraft's theme for the framework, from its tokens of each mode; `None` (logged) if
/// craft-theme refuses it, when the components keep the suite's default look.
pub fn theme_def(light: &Tokens, dark: &Tokens) -> Option<Arc<ThemeDef>> {
    match craft_theme::format::parse(file(light, dark).as_bytes()) {
        Ok(parsed) => Some(Arc::new(parsed.theme)),
        Err(errors) => {
            for e in &errors.0 {
                log::error!("TeXCraft's framework theme: {e}");
            }
            None
        }
    }
}

/// The sizes file: TeXCraft's bar heights (top bar, toolbar, tab strip, status bar) over the
/// framework's.
fn sizes_file(t: &Tokens) -> String {
    serde_json::json!({
        "all": {
            "size.bar.title": t.top_bar_height,
            "size.bar.options": t.toolbar_height,
            "size.bar.tab": t.tab_height,
            "size.bar.status": t.status_height,
        }
    })
    .to_string()
}

/// TeXCraft's bar heights for the framework's bars.
pub fn sizes(t: &Tokens) -> Arc<AppSizes> {
    Arc::new(AppSizes::parse_or_default(sizes_file(t).as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sizes_file_is_one_craft_theme_reads() {
        let t = Tokens::light();
        assert!(AppSizes::parse(sizes_file(&t).as_bytes()).is_ok_and(|s| !s.is_empty()));
    }
}
