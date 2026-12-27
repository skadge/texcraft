//! The suite's UI runtime (craft-ui) under TeXCraft's own egui interface.
//!
//! TeXCraft draws its window with its own egui code. Since craft-libs moved the Keyboard
//! Shortcuts dialog, shortcut recording and the macOS menu's key equivalents onto its UI runtime,
//! the window hosts that runtime (craft-libs' docs/craft-framework.md, 2.2), and keeps its own
//! keys:
//!
//! - **The runtime's own shortcuts are unbound.** Its library commands bind Ctrl+Q (Quit), F6 and
//!   Shift+F6 (panes), F10 (menu bar), Tab (panels), Ctrl+F6, Alt+F7 and Alt+F8 (tool windows),
//!   and the edit chords (Ctrl+C, Ctrl+Z, Delete…). TeXCraft's own key table runs its commands
//!   (F6 is Next Region, Ctrl+Z the editor's undo; no key quits), so every one of them
//!   is unbound in the runtime's overrides ([`frame_input`]). Keys then reach TeXCraft's egui input
//!   as before; the runtime fires nothing for them.
//! - **The source editor is the window's canvas** ([`declare_editor`]), with the Ctrl chords Vim
//!   uses claimed in each mode, so no runtime shortcut can take them while it has the keyboard.
//! - **An Escape with nothing focused** becomes the runtime's window Cancel, and a copy, cut or
//!   paste with nothing focused its Edit command's shortcut; TeXCraft reads both from egui (Escape
//!   leaves focus mode, a pasted reference lands in the bibliography), so [`give_back_window_keys`] puts
//!   them back as the events they were, unless a framework dialog (Keyboard Shortcuts) is open,
//!   which takes them.
//! - **egui's style stays TeXCraft's**: the runtime's root mode follows TeXCraft's light or dark
//!   theme, and its framework components (the Keyboard Shortcuts dialog) draw in TeXCraft's
//!   colours and bar heights ([`crate::framework_theme`]) and speak TeXCraft's interface language
//!   ([`crate::i18n::host`]).
//!
//! The input for each frame is handed over by an egui plugin registered before the runtime's
//! ([`install_runtime`]): eframe and the test harness both run plugin input hooks before every
//! pass, where the runtime wants its input, so the desktop app, the web app and the tests host it
//! alike.

use std::sync::Arc;

use craft_keymap::Overrides;
use craft_ui::runtime::InstallSpec;
use craft_ui::runtime::commands::CommandInput;
use craft_ui::runtime::env::RootEnv;
use craft_ui::runtime::frame::FrameInput;

/// The runtime's library commands that bind keys by default. TeXCraft binds its own keys, so each
/// is unbound: an override with no binding.
const RUNTIME_COMMANDS: &[&str] = &[
    "edit.cut",
    "edit.copy",
    "edit.paste",
    "edit.select_all",
    "edit.undo",
    "edit.redo",
    "edit.delete",
    "window.move",
    "window.size",
    "window.toggle_panels",
    "window.toggle_panels_keep_tools",
    "window.next_pane",
    "window.previous_pane",
    "window.focus_menu_bar",
    "window.next_tool_window",
    "window.previous_tool_window",
    "window.quit",
];

/// The runtime's overrides: every library command with a default key unbound.
fn unbound() -> Arc<Overrides> {
    let mut overrides = Overrides::new();
    for id in RUNTIME_COMMANDS {
        overrides.insert(*id, Vec::new());
    }
    Arc::new(overrides)
}

/// What the window tells the runtime each frame, from its last pass.
#[derive(Clone, Default)]
pub(crate) struct Wanted {
    pub dark: bool,
    /// TeXCraft's theme for the framework components, with the accent chosen.
    pub theme: Option<Arc<craft_theme::ThemeDef>>,
    /// TeXCraft's bar heights.
    pub sizes: Option<Arc<craft_theme::AppSizes>>,
    /// The catalogs in the interface language.
    pub host: Option<Arc<craft_host::Host>>,
}

fn wanted_id() -> egui::Id {
    egui::Id::unique("texcraft-runtime-wanted")
}

/// Hands the runtime its input before each pass, from a plugin registered before its own.
struct Feed {
    overrides: Arc<Overrides>,
}

impl egui::Plugin for Feed {
    fn debug_name(&self) -> &'static str {
        "texcraft runtime input"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        // Once a frame, before the main window's pass: the windows shown inside it (the PDF's own,
        // a presentation's slides) are drawn during it, when the runtime takes no input.
        if input.viewport_id != egui::ViewportId::ROOT {
            return;
        }
        take_tabs(ctx, input);
        let wanted = ctx.data(|d| d.get_temp::<Wanted>(wanted_id())).unwrap_or_default();
        let overrides = Arc::clone(&self.overrides);
        craft_ui::shell::embed::before_input(ctx, |output| {
            for (request, error) in &output.open_failures {
                log::warn!("open request {request:?} failed: {error}");
            }
            frame_input(overrides, wanted)
        });
    }
}

/// The frame's input: the runtime's own shortcuts unbound, the root in TeXCraft's light or dark,
/// look and language.
fn frame_input(overrides: Arc<Overrides>, wanted: Wanted) -> FrameInput {
    let mut root = RootEnv::default();
    root.mode = if wanted.dark { craft_theme::ModeChoice::Dark } else { craft_theme::ModeChoice::Light };
    if let Some(theme) = wanted.theme {
        root.set_library_theme(theme);
    }
    if let Some(sizes) = wanted.sizes {
        root.sizes = sizes;
    }
    if let Some(host) = &wanted.host {
        root.direction = craft_i18n::direction(host.language_code());
    }
    let mut input = FrameInput::new(root).commands(CommandInput::new().overrides(overrides));
    input.host = wanted.host;
    input
}

/// Installs the runtime on `ctx`, once, before its first frame: in eframe's creator, or the test
/// harness's context setup. Twice is an error.
pub fn install_runtime(ctx: &egui::Context) -> Result<(), String> {
    ctx.add_plugin(Feed { overrides: unbound() });
    #[cfg(not(target_arch = "wasm32"))]
    let windows: Arc<dyn craft_window::system::WindowSystem> = Arc::new(craft_window::system::SystemWindows);
    #[cfg(target_arch = "wasm32")]
    let windows: Arc<dyn craft_window::system::WindowSystem> = Arc::new(craft_window::system::NoWindows);
    let shell = craft_host::target::ShellInfo::default().backend(craft_host::target::Backend::from_env());
    let spec = InstallSpec::new(shell, windows).app_id(crate::APP_ID);
    craft_ui::install(ctx, spec).map_err(|e| format!("the craft-ui runtime could not be installed: {e}"))
}

/// The test harness's context setup: the runtime installed as the apps install it.
pub fn install_for_tests(ctx: &egui::Context) {
    if let Err(e) = install_runtime(ctx) {
        log::error!("{e}");
    }
}

/// At the end of the window's pass: what the next frame's input tells the runtime.
pub(crate) fn after_pass(ctx: &egui::Context, wanted: Wanted) {
    ctx.data_mut(|d| d.insert_temp(wanted_id(), wanted));
}

/// Before TeXCraft reads its keys: an Escape the runtime made the window's Cancel (nothing had the
/// keyboard) goes back into egui's input as the key press it was, so TeXCraft's own Escape
/// handling sees it as before. Not while a framework dialog is open (`framework_dialog`) or a
/// framework popup is open, whose Escape it is.
pub(crate) fn give_back_window_keys(ctx: &egui::Context, framework_dialog: bool) {
    if framework_dialog || craft_ui::runtime::frame::running(ctx).is_none() {
        return;
    }
    give_back_clipboard(ctx);
    // An Escape while a framework popup is open (a select's list) is the popup's: the runtime
    // closes it with the window's Cancel, which is left to it. TeXCraft's dialogs, which close on
    // Escape, do not see it.
    if !craft_ui::runtime::overlay::open_popups(ctx).is_empty() {
        return;
    }
    let mut taken = 0;
    craft_ui::runtime::keys::with_window_intents(ctx, false, |intents| {
        while intents.take(craft_ui::runtime::keys::Intent::Cancel) {
            taken += 1;
        }
        taken > 0
    });
    if taken == 0 {
        return;
    }
    ctx.input_mut(|i| {
        let modifiers = i.modifiers;
        for _ in 0..taken {
            for pressed in [true, false] {
                i.events.push(egui::Event::Key { key: egui::Key::Escape, physical_key: Some(egui::Key::Escape), pressed, repeat: false, modifiers });
            }
            i.keys_down.remove(&egui::Key::Escape);
        }
    });
}

/// A copy, cut or paste with nothing focused: the runtime takes the platform's clipboard event as
/// its Edit command's shortcut, which TeXCraft leaves unbound, and hands it back to the host as left
/// over. TeXCraft reads those events from egui (a reference pasted into the bibliography's table,
/// a snippet into its list), so they go back into egui's input.
fn give_back_clipboard(ctx: &egui::Context) {
    let clips: Vec<egui::Event> = craft_ui::runtime::keys::leftover_events(ctx)
        .into_iter()
        .filter(|e| matches!(e, egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) | egui::Event::PasteImage(_)))
        .collect();
    if clips.is_empty() {
        return;
    }
    ctx.input_mut(|i| {
        for clip in clips {
            if !i.events.contains(&clip) {
                i.events.push(clip);
            }
        }
    });
}

/// Tab as a key of the presenter view, not the one that moves the keyboard on: the runtime and egui
/// each act on it before the window is drawn, so it is taken out of the input before both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum TabClaim {
    /// It moves the keyboard on, as everywhere.
    #[default]
    No,
    /// It is the view's when no control has the keyboard.
    Unfocused,
    Always,
}

#[derive(Debug, Clone, Copy, Default)]
struct Tabs {
    claim: TabClaim,
    pressed: usize,
}

fn tabs_id() -> egui::Id {
    egui::Id::unique("texcraft-claimed-tabs")
}

/// Who takes Tab from the next frame on, in the main window.
pub(crate) fn claim_tab(ctx: &egui::Context, claim: TabClaim) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Tabs>(tabs_id()).claim = claim);
}

/// How many times the Tab claimed was pressed since last asked.
pub(crate) fn claimed_tabs(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| std::mem::take(&mut d.get_temp_mut_or_default::<Tabs>(tabs_id()).pressed))
}

fn take_tabs(ctx: &egui::Context, input: &mut egui::RawInput) {
    let claim = ctx.data(|d| d.get_temp::<Tabs>(tabs_id())).unwrap_or_default().claim;
    let focused = ctx.memory(|m| m.focused().is_some());
    if claim == TabClaim::No || (claim == TabClaim::Unfocused && focused) {
        return;
    }
    let mut taken = 0;
    input.events.retain(|e| match e {
        egui::Event::Key { key: egui::Key::Tab, pressed, modifiers, .. } if modifiers.is_none() => {
            taken += usize::from(*pressed);
            false
        }
        _ => true,
    });
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Tabs>(tabs_id()).pressed += taken);
}

/// The Ctrl chords Vim uses in Normal, Visual and on its command line (`source::vim_claims`), on
/// the platform's command key.
const VIM_NORMAL: &[craft_keymap::Chord] = &claims([
    craft_keymap::Key::W,
    craft_keymap::Key::R,
    craft_keymap::Key::D,
    craft_keymap::Key::U,
    craft_keymap::Key::F,
    craft_keymap::Key::B,
    craft_keymap::Key::O,
    craft_keymap::Key::I,
    craft_keymap::Key::V,
    craft_keymap::Key::A,
    craft_keymap::Key::X,
    craft_keymap::Key::E,
    craft_keymap::Key::Y,
    craft_keymap::Key::N,
    craft_keymap::Key::P,
    craft_keymap::Key::H,
    craft_keymap::Key::J,
    craft_keymap::Key::OpenBracket,
]);

/// The Ctrl chords Vim uses in Insert and Replace mode.
const VIM_INSERT: &[craft_keymap::Chord] = &claims([
    craft_keymap::Key::W,
    craft_keymap::Key::U,
    craft_keymap::Key::O,
    craft_keymap::Key::R,
    craft_keymap::Key::H,
    craft_keymap::Key::OpenBracket,
]);

const fn claims<const N: usize>(keys: [craft_keymap::Key; N]) -> [craft_keymap::Chord; N] {
    let mut out = [craft_keymap::Chord::plain(craft_keymap::Key::A); N];
    let mut i = 0;
    while i < N {
        out[i] = craft_keymap::Chord::new(craft_keymap::Mods::CMD, keys[i]);
        i += 1;
    }
    out
}

/// Which keys the source editor claims while it has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EditorKeys {
    /// The standard bindings: Tab indents, nothing else claimed.
    Standard,
    /// Vim in Normal or Visual mode, or on its command line.
    VimNormal,
    /// Vim in Insert or Replace mode.
    VimInsert,
}

/// Declares the source editor, the egui widget `id` drawn this pass, as the window's document
/// canvas: it keeps Tab (indenting) and, in Vim mode, the Ctrl chords Vim uses in its mode, so no
/// runtime shortcut takes them while it has the keyboard. Escape, Enter and the arrows stay with it
/// as with every focused egui widget of the app's own.
pub(crate) fn declare_editor(ctx: &egui::Context, id: egui::Id, keys: EditorKeys) {
    use craft_ui::runtime::focus::KeyUse;
    if craft_ui::runtime::frame::running(ctx).is_none() {
        return;
    }
    let claims: &'static [craft_keymap::Chord] = match keys {
        EditorKeys::Standard => &[],
        EditorKeys::VimNormal => VIM_NORMAL,
        EditorKeys::VimInsert => VIM_INSERT,
    };
    craft_ui::runtime::focus::host_canvas(ctx, id, KeyUse::CODE.with_claims(claims));
}
