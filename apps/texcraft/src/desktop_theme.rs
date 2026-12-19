//! The desktop's light or dark preference, for the System theme: craft-platform's appearance
//! [`Watcher`] (on Linux and the BSDs, the settings portal, which the window system often does not
//! pass on), followed as it changes.
//!
//! The window's own decorations (the system title bar) are told the same preference: on Linux
//! and the BSDs the window system cannot resolve "the system's" theme itself.
//! [`sync_native_window_theme`] and its plugin are a local copy (AGENTS.md rule 9) of craft-platform's,
//! from storytold/craft-libs at `f8c3cef36fbf8f735b373b66c4f81911993aba1f`
//! (`crates/platform/src/appearance.rs`, feature `egui`), MIT OR Apache-2.0, Copyright (c) 2026
//! ArtCraft Team and the craft-libs contributors (NOTICE). craft-libs' `main` removed them, with
//! `egui_service`. The UI runtime TeXCraft now hosts does not do it either (at craft-libs
//! `5fa6906` nothing sends `SetTheme`), so the copy stays.
//!
//! The same watcher reports GNOME's window-button layout, which the app's own title bar follows.

use std::rc::Rc;

use craft_platform::appearance::{Theme, Watcher};

/// What the desktop says, as the app asks for it each frame.
pub struct Desktop {
    /// The light or dark preference.
    pub theme: texcraft_ui_egui::SystemTheme,
    /// GNOME's window-button layout.
    pub button_layout: texcraft_ui_egui::ButtonLayout,
}

/// The desktop's preferences, or `None` where no watcher starts (the app then takes egui's theme
/// and the button layout read at start). Wakes `ctx` when one changes.
pub fn service(ctx: &egui::Context) -> Option<Desktop> {
    let wake = ctx.clone();
    let watcher = Rc::new(Watcher::start(move || wake.request_repaint())?);
    let layout = Rc::clone(&watcher);
    Some(Desktop {
        theme: Box::new(move |ctx| {
            let observed = watcher.current();
            sync_native_window_theme(ctx, observed);
            observed.map(|t| match t {
                Theme::Dark => egui::Theme::Dark,
                Theme::Light => egui::Theme::Light,
            })
        }),
        button_layout: Box::new(move || layout.button_layout()),
    })
}

/// Supplies the portal's answer for the native window decorations without changing egui's theme
/// choice or either palette. A missing portal answer falls back to egui's system theme; when both
/// are absent the native pin is released. The output hook runs after egui's own window-theme
/// synchronization, so a later automatic `SetTheme(SystemDefault)` in the same pass cannot
/// overwrite it.
fn sync_native_window_theme(ctx: &egui::Context, observed: Option<Theme>) {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        ctx.add_plugin(NativeWindowTheme::default());
        ctx.with_plugin(|plugin: &mut NativeWindowTheme| plugin.observed = observed);
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = (ctx, observed);
}

#[cfg(all(unix, not(target_os = "macos")))]
#[derive(Default)]
struct NativeWindowTheme {
    observed: Option<Theme>,
    sent: std::collections::HashMap<egui::ViewportId, egui::SystemTheme>,
}

#[cfg(all(unix, not(target_os = "macos")))]
impl egui::Plugin for NativeWindowTheme {
    fn debug_name(&self) -> &'static str {
        "desktop window appearance"
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        if !ctx.options(|o| o.sync_window_theme) {
            // Another owner may alter the native theme while synchronization is disabled.
            self.sent.clear();
            return;
        }
        let desired = match ctx.options(|o| o.theme_preference) {
            egui::ThemePreference::Dark => egui::SystemTheme::Dark,
            egui::ThemePreference::Light => egui::SystemTheme::Light,
            egui::ThemePreference::System => match self.observed.or_else(|| {
                ctx.system_theme().map(|theme| match theme {
                    egui::Theme::Dark => Theme::Dark,
                    egui::Theme::Light => Theme::Light,
                })
            }) {
                Some(Theme::Dark) => egui::SystemTheme::Dark,
                Some(Theme::Light) => egui::SystemTheme::Light,
                None => egui::SystemTheme::SystemDefault,
            },
        };
        // The output can carry child windows' commands too. Rewrite every viewport so a deferred
        // or immediate child cannot bring back egui's inherited hint after its own pass.
        for (id, viewport) in &mut output.viewport_output {
            let had_sync = viewport.commands.iter().any(|command| matches!(command, egui::ViewportCommand::SetTheme(_)));
            viewport.commands.retain(|command| !matches!(command, egui::ViewportCommand::SetTheme(_)));
            if had_sync || self.sent.get(id) != Some(&desired) {
                viewport.commands.push(egui::ViewportCommand::SetTheme(desired));
                self.sent.insert(*id, desired);
            }
        }
        // Forget closed windows: a reused viewport id must receive its hint.
        self.sent.retain(|id, _| output.viewport_output.contains_key(id));
    }
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    use super::{Theme, sync_native_window_theme};

    /// One pass with `observed` from the portal and the app's `preference`: the native themes it
    /// asks for.
    fn pass(ctx: &egui::Context, observed: Option<Theme>, preference: egui::ThemePreference) -> Vec<egui::SystemTheme> {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            sync_native_window_theme(ui.ctx(), observed);
            // The app's choice after the observer, as TeXCraft applies it.
            ui.ctx().set_theme(preference);
        });
        output.textures_delta.clear();
        output
            .viewport_output
            .values()
            .flat_map(|v| &v.commands)
            .filter_map(|command| match command {
                egui::ViewportCommand::SetTheme(theme) => Some(*theme),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_window_follows_the_portal_for_the_system_theme_and_the_app_otherwise() {
        use egui::{SystemTheme as Native, ThemePreference as Choice};
        let ctx = egui::Context::default();
        assert_eq!(pass(&ctx, Some(Theme::Light), Choice::System), [Native::Light]);
        assert!(pass(&ctx, Some(Theme::Light), Choice::System).is_empty(), "the same hint is not sent again");
        assert_eq!(pass(&ctx, Some(Theme::Dark), Choice::System), [Native::Dark]);
        // A portal change does not override the app's own choice.
        assert_eq!(pass(&ctx, Some(Theme::Light), Choice::Dark), [Native::Dark]);
        assert_eq!(pass(&ctx, Some(Theme::Dark), Choice::Light), [Native::Light]);
        assert_eq!(pass(&ctx, Some(Theme::Dark), Choice::System), [Native::Dark]);
    }
}
