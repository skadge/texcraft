//! The keys of each shortcut scheme: our own table of key and TeXCraft command, written from the
//! editors' public documentation and, for Kile, from an export of its defaults. A command is here when
//! the source shows a default shortcut of something that does the same; what none shows is not here.
//! Read on 27 December 2026:
//!
//! - VS Code: <https://code.visualstudio.com/docs/reference/default-keybindings> (dated 15 December
//!   2026), which gives macOS, Windows and Linux. For LaTeX, the wiki of the LaTeX Workshop
//!   extension: <https://github.com/James-Yu/LaTeX-Workshop/wiki/Compile>, `/View` and `/Snippets`.
//!   It names no Mac keys for building, viewing and cleaning, so the Mac has none here.
//! - JetBrains IDEs: the help of IntelliJ IDEA 2026.3,
//!   <https://www.jetbrains.com/help/idea/reference-keymap-win-default.html> (12 December 2024) and
//!   <https://www.jetbrains.com/help/idea/reference-keymap-mac-default.html> (18 March 2024). Linux
//!   takes the first.
//! - TeXstudio: the user manual of 4.9.10, <https://texstudio-org.github.io/>, its pages
//!   `getting_started`, `editing`, `compiling` and `viewing`. It gives no Mac keys, so the scheme is
//!   not offered on a Mac.
//!
//! - Kile: observed in a default export made by the maintainer, 27 December 2026, on Linux. It says
//!   nothing of building, viewing the PDF or deleting a line: those three are from the handbook
//!   (<https://docs.kde.org/trunk_kf6/en/kile/kile/>, revision 2.1 of 2011, "PDFLaTeX" and
//!   "Delete"). Neither gives Mac keys, so the scheme is not offered on a Mac.
//!   The maintainer confirmed these three in a current Kile on 27 December 2026.
//!
//! No scheme takes the keys that reach the parts of the window without a mouse (F6, Shift+F6, F10,
//! Tab, Escape): those are in [`MISSING`], with what they would have been for.

use craft_keymap::Platform;

use super::{Scheme, Why};

/// A command's shortcuts, those shown in menus first, on each platform.
pub(super) struct Entry {
    pub command: &'static str,
    mac: &'static [&'static str],
    windows: &'static [&'static str],
    linux: &'static [&'static str],
}

impl Entry {
    pub fn keys(&self, platform: Platform) -> &'static [&'static str] {
        by_platform(platform, self.mac, self.windows, self.linux)
    }
}

/// A documented shortcut the scheme does not set, as a person reads it.
pub(super) struct Missing {
    pub command: &'static str,
    mac: &'static str,
    windows: &'static str,
    linux: &'static str,
    pub why: Why,
}

impl Missing {
    /// Empty where the page gives none.
    pub fn keys(&self, platform: Platform) -> &'static str {
        by_platform(platform, self.mac, self.windows, self.linux)
    }
}

fn by_platform<T>(platform: Platform, mac: T, windows: T, linux: T) -> T {
    match platform {
        Platform::Mac => mac,
        Platform::Windows => windows,
        _ => linux,
    }
}

type Keys = &'static [&'static str];

const fn each(command: &'static str, mac: Keys, windows: Keys, linux: Keys) -> Entry {
    Entry { command, mac, windows, linux }
}

/// The same on Windows and Linux.
const fn key(command: &'static str, mac: Keys, pc: Keys) -> Entry {
    each(command, mac, pc, pc)
}

const fn chords(command: &'static str, mac: &'static str, pc: &'static str) -> Missing {
    Missing { command, mac, windows: pc, linux: pc, why: Why::Sequence }
}

const fn kept(command: &'static str, mac: &'static str, pc: &'static str) -> Missing {
    Missing { command, mac, windows: pc, linux: pc, why: Why::Reach }
}

pub(super) fn entries(scheme: Scheme) -> &'static [Entry] {
    match scheme {
        Scheme::TexCraft => &[],
        Scheme::VsCode => VS_CODE,
        Scheme::JetBrains => JETBRAINS,
        Scheme::TexStudio => TEXSTUDIO,
        Scheme::Kile => KILE,
    }
}

pub(super) fn missing(scheme: Scheme) -> &'static [Missing] {
    match scheme {
        Scheme::TexCraft => &[],
        Scheme::VsCode => VS_CODE_MISSING,
        Scheme::JetBrains => JETBRAINS_MISSING,
        Scheme::TexStudio => TEXSTUDIO_MISSING,
        Scheme::Kile => KILE_MISSING,
    }
}

const VS_CODE: &[Entry] = &[
    key("edit.undo", &["Cmd+Z"], &["Ctrl+Z"]),
    key("edit.redo", &["Cmd+Shift+Z"], &["Ctrl+Y"]),
    key("edit.cut", &["Cmd+X"], &["Ctrl+X"]),
    key("edit.copy", &["Cmd+C"], &["Ctrl+C"]),
    key("edit.paste", &["Cmd+V"], &["Ctrl+V"]),
    key("edit.find", &["Cmd+F"], &["Ctrl+F"]),
    key("edit.replace", &["Cmd+Alt+F"], &["Ctrl+H"]),
    key("edit.goto_line", &["Ctrl+G"], &["Ctrl+G"]),
    key("edit.delete_line", &["Cmd+Shift+K"], &["Ctrl+Shift+K"]),
    key("edit.indent_lines", &["Cmd+]"], &["Ctrl+]"]),
    key("edit.unindent_lines", &["Cmd+["], &["Ctrl+["]),
    key("edit.fold", &["Cmd+Alt+["], &["Ctrl+Shift+["]),
    key("edit.unfold", &["Cmd+Alt+]"], &["Ctrl+Shift+]"]),
    key("edit.toggle_line_comment", &["Cmd+/"], &["Ctrl+/"]),
    key("edit.quick_fix", &["Cmd+."], &["Ctrl+."]),
    key("view.go_to_file", &["Cmd+P"], &["Ctrl+P"]),
    key("view.commands", &["Cmd+Shift+P", "F1"], &["Ctrl+Shift+P", "F1"]),
    key("view.find_in_project", &["Cmd+Shift+F"], &["Ctrl+Shift+F"]),
    key("view.replace_in_project", &["Cmd+Shift+H"], &["Ctrl+Shift+H"]),
    key("view.side.files", &["Cmd+Shift+E"], &["Ctrl+Shift+E"]),
    key("view.side.ask", &["Ctrl+Cmd+I"], &["Ctrl+Alt+I"]),
    key("view.logs", &["Cmd+Shift+M"], &["Ctrl+Shift+M"]),
    key("view.open_terminal", &["Cmd+Shift+C"], &["Ctrl+Shift+C"]),
    key("file.new", &["Cmd+N"], &["Ctrl+N"]),
    key("project.save", &["Cmd+S"], &["Ctrl+S"]),
    key("project.save_as", &["Cmd+Shift+S"], &["Ctrl+Shift+S"]),
    each("file.close", &["Cmd+W"], &["Ctrl+F4"], &["Ctrl+W"]),
    key("file.reopen_closed", &["Cmd+Shift+T"], &["Ctrl+Shift+T"]),
    key("file.move_tab_left", &[], &["Ctrl+Shift+PageUp"]),
    key("file.move_tab_right", &[], &["Ctrl+Shift+PageDown"]),
    key("app.settings", &["Cmd+,"], &["Ctrl+,"]),
    // The build task's, and LaTeX Workshop's own.
    key("build.compile", &["Cmd+Shift+B"], &["Ctrl+Shift+B", "Ctrl+Alt+B"]),
    key("build.clean", &[], &["Ctrl+Alt+C"]),
    key("view.pane.pdf", &[], &["Ctrl+Alt+V"]),
    key("view.show_in_pdf", &["Cmd+Alt+J"], &["Ctrl+Alt+J"]),
];

const VS_CODE_MISSING: &[Missing] = &[
    chords("edit.fold_all", "⌘K ⌘0", "Ctrl+K Ctrl+0"),
    chords("edit.unfold_all", "⌘K ⌘J", "Ctrl+K Ctrl+J"),
    chords("edit.comment_lines", "⌘K ⌘C", "Ctrl+K Ctrl+C"),
    chords("edit.uncomment_lines", "⌘K ⌘U", "Ctrl+K Ctrl+U"),
    chords("file.close_all", "⌘K ⌘W", "Ctrl+K Ctrl+W"),
    chords("file.move_tab_left", "⌘K ⇧⌘←", ""),
    chords("file.move_tab_right", "⌘K ⇧⌘→", ""),
    chords("view.focus_mode", "⌘K Z", "Ctrl+K Z"),
    chords("help.shortcuts", "⌘K ⌘S", "Ctrl+K Ctrl+S"),
    // LaTeX Workshop's, whose page says that Ctrl is ⌘ on a Mac.
    chords("edit.bold", "⌘L ⌘B", "Ctrl+L Ctrl+B"),
    chords("edit.italic", "⌘L ⌘I", "Ctrl+L Ctrl+I"),
    chords("edit.code", "⌘L ⌘T", "Ctrl+L Ctrl+T"),
    chords("edit.small_caps", "⌘L ⌘C", "Ctrl+L Ctrl+C"),
    chords("edit.slanted", "⌘L ⌘S", "Ctrl+L Ctrl+S"),
    chords("edit.superscript", "⌘L ⌘6", "Ctrl+L Ctrl+6"),
    chords("edit.subscript", "⌘L ⌘-", "Ctrl+L Ctrl+-"),
];

const JETBRAINS: &[Entry] = &[
    key("edit.undo", &["Cmd+Z"], &["Ctrl+Z"]),
    key("edit.redo", &["Cmd+Shift+Z"], &["Ctrl+Shift+Z"]),
    key("edit.cut", &["Cmd+X"], &["Ctrl+X"]),
    key("edit.copy", &["Cmd+C"], &["Ctrl+C"]),
    key("edit.paste", &["Cmd+V"], &["Ctrl+V"]),
    key("edit.select_all", &["Cmd+A"], &["Ctrl+A"]),
    key("edit.find", &["Cmd+F"], &["Ctrl+F"]),
    key("edit.replace", &["Cmd+R"], &["Ctrl+R"]),
    key("edit.goto_line", &["Cmd+L"], &["Ctrl+G"]),
    key("edit.delete_line", &["Cmd+Backspace"], &["Ctrl+Y"]),
    key("edit.toggle_line_comment", &["Cmd+/"], &["Ctrl+/"]),
    key("edit.quick_fix", &["Alt+Enter"], &["Alt+Enter"]),
    key("view.go_to_file", &["Cmd+Shift+O"], &["Ctrl+Shift+N"]),
    key("view.commands", &["Cmd+Shift+A"], &["Ctrl+Shift+A"]),
    key("view.find_in_project", &["Cmd+Shift+F"], &["Ctrl+Shift+F"]),
    key("view.replace_in_project", &["Cmd+Shift+R"], &["Ctrl+Shift+R"]),
    key("view.side.files", &["Cmd+1"], &["Alt+1"]),
    key("view.side.outline", &["Cmd+7"], &["Alt+7"]),
    key("view.logs", &["Cmd+6"], &["Alt+6"]),
    key("view.text_larger", &["Ctrl+Shift+."], &["Alt+Shift+."]),
    key("view.text_smaller", &["Ctrl+Shift+,"], &["Alt+Shift+,"]),
    key("project.save", &["Cmd+S"], &["Ctrl+S"]),
    key("app.settings", &["Cmd+,"], &["Ctrl+Alt+S"]),
    key("build.compile", &["Cmd+F9"], &["Ctrl+F9"]),
    key("build.stop", &["Cmd+F2"], &["Ctrl+F2"]),
];

const fn keypad(command: &'static str, mac: &'static str, pc: &'static str) -> Missing {
    Missing { command, mac, windows: pc, linux: pc, why: Why::Keypad }
}

const JETBRAINS_MISSING: &[Missing] = &[
    kept("edit.indent_lines", "⇥", "Tab"),
    kept("edit.unindent_lines", "⇧⇥", "Shift+Tab"),
    keypad("edit.fold", "⌘ NumPad -", "Ctrl+NumPad -"),
    keypad("edit.unfold", "⌘ NumPad +", "Ctrl+NumPad +"),
    keypad("edit.fold_all", "⇧⌘ NumPad -", "Ctrl+Shift+NumPad -"),
    keypad("edit.unfold_all", "⇧⌘ NumPad +", "Ctrl+Shift+NumPad +"),
];

const TEXSTUDIO: &[Entry] = &[
    key("project.save", &[], &["Ctrl+S"]),
    key("edit.find", &[], &["Ctrl+F"]),
    key("edit.replace", &[], &["Ctrl+R"]),
    key("edit.bold", &[], &["Ctrl+B"]),
    key("edit.math_inline", &[], &["Ctrl+Shift+M"]),
    key("edit.math_display", &[], &["Alt+Shift+M"]),
    key("edit.equation", &[], &["Ctrl+Shift+N"]),
    // Building and then showing the PDF; building alone has F6.
    key("build.compile", &[], &["F5"]),
    key("view.pane.pdf", &[], &["F7"]),
    key("view.text_default", &[], &["Ctrl+0"]),
];

const TEXSTUDIO_MISSING: &[Missing] = &[kept("build.compile", "", "F6")];

const KILE: &[Entry] = &[
    key("file.new", &[], &["Ctrl+N"]),
    // Windows keeps Ctrl+Esc for itself.
    each("file.close", &[], &["Ctrl+W"], &["Ctrl+W", "Ctrl+Escape"]),
    key("app.settings", &[], &["Ctrl+Shift+,"]),
    key("help.shortcuts", &[], &["Ctrl+Alt+,"]),
    key("help.guide", &[], &["F1"]),
    key("view.commands", &[], &["Ctrl+Alt+I"]),
    key("edit.bold", &[], &["Alt+Shift+B"]),
    key("edit.italic", &[], &["Alt+Shift+I"]),
    key("edit.code", &[], &["Alt+Shift+T"]),
    key("edit.small_caps", &[], &["Alt+Shift+C"]),
    key("edit.slanted", &[], &["Alt+Shift+A"]),
    key("edit.math_inline", &[], &["Alt+Shift+M"]),
    key("view.logs", &[], &["Alt+0"]),
    key("view.zoom_in", &[], &["Ctrl+Alt++"]),
    key("view.zoom_out", &[], &["Ctrl+Alt+-"]),
    key("view.actual_size", &[], &["Ctrl+0"]),
    // The handbook's, confirmed in a current Kile.
    key("build.compile", &[], &["Alt+6"]),
    key("view.pane.pdf", &[], &["Alt+7"]),
    key("edit.delete_line", &[], &["Ctrl+K"]),
];

const KILE_MISSING: &[Missing] = &[kept("build.stop", "", "Esc")];
