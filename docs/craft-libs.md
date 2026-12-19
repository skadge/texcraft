# TeXCraft and craft-libs

TeXCraft builds on [storytold/craft-libs](https://github.com/storytold/craft-libs), the Craft
suite's shared libraries. This page records where TeXCraft departs from what craft-libs offers or
expects, and why, so each departure can be closed when craft-libs gains what is missing. Licence
notices for the copied code are in `NOTICE`.

All craft-libs crates are pinned at one `rev` in the workspace `Cargo.toml`:
`5fa69061996d4eaf877218f322fcba4a10dff976` (craft-libs `main` on 2026-12-18), with the egui fork at
327a96f and winit at 60d49be. Moving the pin is a change of its own (AGENTS.md rule 10).

## Local copies (AGENTS.md rule 9)

Copied from craft-libs at `f8c3cef36fbf8f735b373b66c4f81911993aba1f`, because its `main` no longer
offers them in the form TeXCraft needs. Each file says so at its top.

| Copy | From | Why it stays local | What would let it go |
|---|---|---|---|
| `crates/ui-egui/src/ime/` | craft-ui `ime/composer.rs` | The source and formatted editors are TeXCraft's own text widgets; the composer for a host-drawn editor is gone from craft-ui. | A composer craft-ui offers to an editor the app draws. |
| `crates/ui-egui/src/combo.rs` | craft-ui `combo.rs`, its menu only | The forge picker's project field shows suggestions that arrive while you type; the suite's `Select` has fixed choices and `PopupList` was not wired to this case. Every other drop-down is the suite's `Select`. | `PopupList` (or `Select`) under a text field, with entries that change while it is open. |
| `crates/ui-egui/src/dispatch.rs` | craft-keymap `egui::Dispatcher` | TeXCraft keeps its own key dispatch (see below). | Dispatch through the runtime's command catalog (port step C2). |
| `apps/texcraft/src/desktop_theme.rs`, the native window theme | craft-platform `appearance.rs` | Nothing at 5fa6906 sets the system title bar's light or dark theme from the desktop's. | The runtime following the desktop's theme for the native decorations. |
| `crates/ui-egui/src/title_bar.rs` | craft-window `title_bar.rs` | TeXCraft draws its own title bar strip (integrated frame) and needs its empty area to drag the window and follow the double-click setting. | The suite's title bar hosting an app's own strip. |
| The SVG icon set in `crates/ui-egui/src/icons.rs` | craft-ui `icons/mod.rs` | craft-libs replaced it with `primitives::AppIcons`, which draws with the framework's tokens and strokes (1.25 or 1.5 pt); TeXCraft's Lucide subset is drawn at 1.75 px, tinted with its own tokens. | TeXCraft taking the framework's icons (a visible change, for the owner to decide). |

## The UI runtime

TeXCraft hosts craft-ui's runtime (`crates/ui-egui/src/host.rs`; desktop, browser and tests the
same way), with these departures:

- **TeXCraft's keys win.** Every runtime library command with a default key is unbound (edit cut,
  copy, paste, select all, undo, redo, delete; window move, size, panels, panes, menu bar, tool
  windows, quit). TeXCraft's own keymap and dispatcher stay, and the user's TeXCraft overrides are
  not passed to the runtime, because the two share command ids. So Ctrl+Q does nothing, F6, F10 and
  Ctrl+Z stay TeXCraft's, and Ctrl+= and Ctrl+- never zoom the interface.
- **Vim claims its keys per mode.** The source editor declares itself the window's canvas each
  frame (`KeyUse::CODE`) and claims the Ctrl chords Vim uses in its current mode: 18 in Normal,
  Visual and the command line, 6 in Insert and Replace, none with Vim off.
- **Escape and the clipboard with nothing focused** go back to TeXCraft
  (`host::give_back_window_keys`): the runtime would take them, and TeXCraft needs them to leave
  focus mode and to paste a reference into the bibliography table. Not while a suite dialog, popup
  or prompt is open.
- **Alt and Shift chords fire while typing**: craft-keymap's default became `CommandKeysOnly`;
  TeXCraft sets `PlainKeysWait`, so Alt+Up and Alt+Down still move slides and snippets from the text.
- **Not used yet:** the runtime's command catalog and dispatch (C2), and
  `InstallSpec::frame` for the root frame.

## Suite components in use, and those not adopted

In use: the shortcuts dialog (`craft_menu::shortcuts`), drawn in TeXCraft's theme; `Select` for
every fixed-choice drop-down; `Prompt` for confirmations and the unsaved-changes question in wide
windows (phones keep TeXCraft's sheet).

The suite theme is built from TeXCraft's tokens (`framework_theme.rs`). Pinned on purpose: hover
and pressed are mixed over the raised surface (over the window frame, muted text on pressed falls
short of 4.5:1); "selected" is the colour TeXCraft's selected rows draw, not its selection colour;
disabled text. TeXCraft's bar heights (44/36/32/24) are kept.

Where TeXCraft keeps its own:

| TeXCraft's | Suite component | What is missing |
|---|---|---|
| Unsaved-changes question | `UnsavedChangesDialog` | Its buttons are fixed; TeXCraft adds "Commit to GitLab/GitHub…" for a forge project. TeXCraft uses the plain `Prompt` instead, with its own title, message and Cancel wording. |
| One-line prompts (New File, Go to Line…) | `Prompt` with a text field | The prompt does not give its text field the keyboard when it opens. |
| Document tabs | `DocumentTab` | No leading icon or badge: the file-type icons and the main-document star would be lost. |
| File tree rows | `List` | The "main" and "in conflict" tags, and drag-and-drop between folders. |
| Status bar | `Bar` | Its leading and trailing groups are two closures that both borrow the app mutably; TeXCraft's status items would first have to return actions. |
| Problems list | `FindingsList` | No groups: TeXCraft groups messages by category, errors open and others folded (#208). |
| Command palette | the suite's palette | It needs the command catalog (C2); the faint text on the active palette row has no suite token. |
| Window frame | the suite's window chrome | Not tried yet; needs checks by hand on Linux, macOS and Windows. |
| Settings | `PreferencesWindow` | Not tried yet. |
