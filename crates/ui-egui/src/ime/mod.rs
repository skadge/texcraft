//! Input methods for the text editors drawn outside egui's `TextEdit`: the source editor and the
//! formatted view's text each use one [`Composer`].
//!
//! **A local copy (AGENTS.md rule 9).** This is craft-ui's IME composer, copied from
//! storytold/craft-libs at `f8c3cef36fbf8f735b373b66c4f81911993aba1f`
//! (`crates/ui/src/ime/composer.rs` and `crates/ui/src/ime/tests.rs`), MIT OR Apache-2.0,
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors (NOTICE). craft-libs' `main`
//! removed it with no public replacement: its runtime's IME engine is private to the framework,
//! and framework editors take input as `EditorInput`, which has no raw keys for Vim. It keeps
//! only what TeXCraft uses: no `end`, `discard`, `interrupted`, owner or purpose setters, and no
//! docking hook for native floating windows. TeXCraft's suite egui always has
//! `ImeEvent::DeleteSurroundingBytes`, so that event is matched directly. Drop this copy once
//! craft-libs offers a host editor's composer again.
//!
//! Every pass, before the editor's other keyboard handling, [`Composer::update`] turns the pass's
//! events into ordered [`Edit`]s, which the editor applies; after laying out its text, the editor
//! gives [`Composer::set_caret`] the caret in screen points and paints [`Composer::preedit`] there,
//! underlined. The composer changes no text. Keys and clipboard events it hands over as edits
//! also stay in the input, so the editor takes each from one of the two.
//!
//! The composer covers:
//!
//! - Events stay in the order the platform sent them, so a Telex Backspace that replaces a
//!   letter lands between the right two inserts.
//! - Keys, text and clipboard events belong to the IME while it composes. Enter, Escape,
//!   Backspace, Delete and Space that end a composition are its too, once: Enter that confirms a
//!   word doesn't also start a line or submit, Backspace that empties the marked text doesn't
//!   delete the character before it, and Escape that cancels doesn't leave the editor.
//! - Text committed with no composition (IBus and fcitx send plain letters this way) leaves the
//!   keys after it to the editor; only the Space that typed a committed space is dropped.
//! - A bare line break committed by the IME confirms the marked text instead of breaking the line,
//!   and interrupts the IME as a click does. With nothing composing, a line break sent as text or
//!   committed arrives as [`Edit::LineBreak`], and the line break typed by a pressed Enter is
//!   dropped, so each Enter arrives once.
//! - Empty preedits outside a composition (Wayland sends them on every state change) are ignored.
//! - A click while composing keeps the marked text as typed and tells the IME to drop its copy;
//!   a late commit of the same text is dropped. Giving up the keyboard does the same.
//! - Text that repeats the commit just made, as the text of the key the IME took (Apple Korean's
//!   Space), is typed once. A key the editor gets in between, or a new pass, ends that.
//! - Cmd/Ctrl chords don't type their letter if the host sends it; Alt and AltGr still type.
//! - The candidate window is placed at the caret, clamped into the window.
//!
//! Platform bugs below egui (lost commits on macOS, the Korean first key, X11 focus) belong in
//! winit and are fixed there; the composer doesn't work around them.

mod composer;

pub(crate) use composer::{Composer, Edit, surrounding_chars};

#[cfg(test)]
mod tests;
