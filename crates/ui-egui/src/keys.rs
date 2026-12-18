//! Keyboard shortcuts through craft-keymap. The catalog is every engine command with a menu or a
//! default shortcut and every view and edit command, so a shortcut runs exactly what its menu
//! entry runs. The user's changes (made in the shared Keyboard Shortcuts dialog) are kept in the
//! preferences. While the editor has the keyboard, plain keys and the text-editing chords stay with
//! it; command chords (Ctrl+S, Ctrl+B) still run.

use craft_keymap::{Active, Binding, Chord, CommandDef, Key, Keymap, Overrides, Platform, Scope, Scopes};
use texcraft_engine::cmd;

use crate::dispatch::Dispatcher;
use crate::ui_cmd::{ALSO, FIRST_OFF_MAC, UI_COMMANDS};

pub(crate) struct Keys {
    pub keymap: Keymap,
    dispatcher: Dispatcher,
    platform: Platform,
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
fn catalog(platform: Platform, snippets: &[texcraft_engine::snippets::Snippet]) -> Vec<CommandDef> {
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
    pub fn new(overrides: Overrides, snippets: &[texcraft_engine::snippets::Snippet]) -> Self {
        let platform = Platform::current();
        Self { keymap: keymap(platform, snippets).with_overrides(overrides), dispatcher: Dispatcher::new(), platform, dialog: None }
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
    pub fn set_snippets(&mut self, snippets: &[texcraft_engine::snippets::Snippet]) {
        let overrides = self.keymap.overrides().clone();
        self.keymap = keymap(self.platform, snippets).with_overrides(overrides);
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
fn keymap(platform: Platform, snippets: &[texcraft_engine::snippets::Snippet]) -> Keymap {
    Keymap::new(catalog(platform, snippets), Scopes::new(), platform).with_typing_rule(craft_keymap::TypingRule::PlainKeysWait)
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
        Keys::new(Overrides::default(), &[]).command_keys()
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
