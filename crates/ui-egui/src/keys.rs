//! Keyboard shortcuts through craft-keymap. The catalog is every engine command with a menu or a
//! default shortcut and every view and edit command, so a shortcut runs exactly what its menu
//! entry runs. The user's changes (made in the shared Keyboard Shortcuts dialog) are kept in the
//! preferences. While the editor has the keyboard, plain keys and the text-editing chords stay with
//! it; command chords (Ctrl+S, Ctrl+B) still run.

use craft_keymap::{Active, Binding, Chord, CommandDef, Key, Keymap, Overrides, Platform, Scope, Scopes};
use texcraft_engine::cmd;
use texcraft_engine::snippets::Snippet;

use crate::dispatch::Dispatcher;
use crate::shortcut_schemes::{self, Scheme};
use crate::ui_cmd::{ALSO, FIRST_OFF_MAC, UI_COMMANDS};

pub(crate) struct Keys {
    pub keymap: Keymap,
    dispatcher: Dispatcher,
    platform: Platform,
    /// What the commands' shortcuts start from, under the user's changes.
    scheme: Scheme,
    snippets: Vec<Snippet>,
    /// The Keyboard Shortcuts dialog's state while it is open (craft-menu's).
    pub dialog: Option<craft_menu::shortcuts::DialogState>,
}

/// A command with its default shortcuts, the first the one menus show.
fn bindable<'a>(id: &'static str, label: &'static str, menu: &[&str], shortcuts: impl IntoIterator<Item = &'a str>) -> CommandDef {
    let mut path: Vec<String> = menu.iter().map(|m| (*m).to_owned()).collect();
    path.push(label.to_owned());
    let b = CommandDef::new(id, label, Scope::app()).with_path(path);
    shortcuts.into_iter().filter_map(|s| Binding::parse(s).ok()).fold(b, CommandDef::with_default)
}

/// Every command a shortcut can run on `platform`, the user's snippets last (`snippet.insert`
/// with each one's id).
fn catalog(platform: Platform, snippets: &[Snippet]) -> Vec<CommandDef> {
    let engine = cmd::all().iter().filter(|c| !c.menu.is_empty() || c.shortcut.is_some()).map(|c| bindable(c.id, c.label, c.menu, c.shortcut));
    // `view.zoom` needs its percentage, and `edit.rewrite` its way of rewriting, which a key
    // cannot give.
    let ui = UI_COMMANDS.iter().filter(|c| !matches!(c.id, "view.zoom" | "edit.rewrite")).map(|c| {
        let first = FIRST_OFF_MAC.iter().filter(|(id, _)| *id == c.id && platform != Platform::Mac).map(|(_, keys)| *keys);
        let also = ALSO.iter().filter(|(id, _, off_mac)| *id == c.id && !(*off_mac && platform == Platform::Mac)).map(|(_, keys, _)| *keys);
        bindable(c.id, c.label, &[c.menu], first.chain(c.shortcut).chain(also))
    });
    let mine = snippets.iter().map(|s| {
        let command = craft_keymap::CommandRef::with_params("snippet.insert", serde_json::json!({ "id": s.id }));
        CommandDef::new(command, s.name.clone(), Scope::app()).with_path(vec!["Insert".to_owned(), "My Snippets".to_owned(), s.name.clone()])
    });
    engine.chain(ui).chain(mine).collect()
}

impl Keys {
    /// The user's changes and scheme, as the preferences have them.
    pub fn new(overrides: Overrides, scheme: &str, snippets: &[Snippet]) -> Self {
        let platform = Platform::current();
        let scheme = Scheme::saved(scheme, platform);
        let keymap = keymap(platform, snippets, scheme, overrides);
        Self { keymap, dispatcher: Dispatcher::new(), platform, scheme, snippets: snippets.to_vec(), dialog: None }
    }

    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// The keymap of `scheme` with the user's changes `overrides`, for a look at it.
    pub fn with(&self, scheme: Scheme, overrides: Overrides) -> Keymap {
        keymap(self.platform, &self.snippets, scheme, overrides)
    }

    /// Uses `scheme` and the user's changes `overrides`.
    pub fn set(&mut self, scheme: Scheme, overrides: Overrides) {
        self.scheme = scheme;
        self.keymap = self.with(scheme, overrides);
    }

    /// The scheme again for the user's changes as they are now: a shortcut they gave up goes back to
    /// the scheme's command.
    pub fn refresh(&mut self) {
        self.set(self.scheme, self.keymap.overrides().clone());
    }

    /// The commands the frame's key presses run, removing those presses from the input.
    pub fn dispatch(&mut self, ctx: &egui::Context) -> Vec<String> {
        let typing = ctx.egui_wants_keyboard_input();
        let active = Active { panel: None, contexts: &[], typing };
        let hits = ctx.input_mut(|i| self.dispatcher.dispatch(i, &self.keymap, &active));
        hits.iter().map(craft_keymap::CommandRef::key).collect()
    }

    /// The chords with Ctrl or ⌘ that run a command, for the browser, whose own action for such a
    /// chord (Ctrl+B: bookmarks) must not run as well.
    pub fn command_keys(&self) -> CommandKeys {
        let mut chords: Vec<Chord> = self
            .keymap
            .catalog()
            .iter()
            .flat_map(|b| self.keymap.bindings(&b.command))
            .filter_map(|b| b.trigger.chord())
            .filter(|c| browser_may_lose(c, self.platform))
            .collect();
        chords.sort();
        chords.dedup();
        CommandKeys { chords, platform: self.platform }
    }

    /// The catalog again with `snippets`, keeping the user's changes.
    pub fn set_snippets(&mut self, snippets: &[Snippet]) {
        self.snippets = snippets.to_vec();
        self.refresh();
    }

    /// The first shortcut of `id`, as this platform writes it.
    pub fn shortcut_text(&self, id: &str) -> Option<String> {
        self.keymap.bindings(&id.into()).first().map(|b| b.trigger.display(self.platform))
    }
}

/// The window's keymap. While the editor or a field has the keyboard, plain keys type and every
/// chord with a modifier runs its command: Alt+Up and Alt+Down move a slide or a snippet from the
/// text. craft-keymap's default since late 2026 holds Alt and Shift chords back for typing (Option
/// types characters on the Mac); TeXCraft keeps its own rule, as before.
pub(crate) fn keymap(platform: Platform, snippets: &[Snippet], scheme: Scheme, overrides: Overrides) -> Keymap {
    let mut catalog = catalog(platform, snippets);
    shortcut_schemes::apply(&mut catalog, scheme, platform, &overrides);
    Keymap::new(catalog, Scopes::new(), platform).with_typing_rule(craft_keymap::TypingRule::PlainKeysWait).with_overrides(overrides)
}

/// Whether the browser's own action for `chord` may be withheld: a chord with Ctrl or ⌘ (plain keys
/// and Alt chords type text), and not copy, cut or paste, whose clipboard events egui reads.
fn browser_may_lose(chord: &Chord, platform: Platform) -> bool {
    let mods = chord.mods.effective(platform);
    let clipboard = matches!(chord.key, Key::C | Key::X | Key::V) && mods.cmd && !mods.alt && !mods.shift && !mods.ctrl;
    (mods.cmd || mods.ctrl) && !clipboard
}

/// The chords that run a command (from [`crate::App::command_keys`]), for a host that must tell,
/// as a key is pressed and before egui's frame, whether TeXCraft takes it.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandKeys {
    chords: Vec<Chord>,
    platform: Platform,
}

impl CommandKeys {
    /// Whether a press of `key` with `mods` runs a command.
    pub fn runs(&self, key: egui::Key, mods: &egui::Modifiers) -> bool {
        self.chords.iter().any(|c| craft_keymap::egui::matches(c, key, mods, self.platform))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> CommandKeys {
        Keys::new(Overrides::default(), "", &[]).command_keys()
    }

    fn ctrl() -> egui::Modifiers {
        egui::Modifiers::COMMAND
    }

    #[test]
    fn the_browser_loses_a_chord_that_runs_a_command_and_keeps_the_clipboard_and_plain_keys() {
        let k = keys();
        // Bold, italic and save run commands: the browser's bookmarks, and so on, must not run too.
        assert!(k.runs(egui::Key::B, &ctrl()));
        assert!(k.runs(egui::Key::I, &ctrl()));
        assert!(k.runs(egui::Key::S, &ctrl()));
        // The clipboard's chords stay with the browser, which makes egui's copy and paste events.
        for key in [egui::Key::C, egui::Key::X, egui::Key::V] {
            assert!(!k.runs(key, &ctrl()), "{key:?}");
        }
        // A plain key types text.
        assert!(!k.runs(egui::Key::B, &egui::Modifiers::NONE));
    }
}
