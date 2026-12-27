//! Turns a frame's key presses into the commands they run, before the interface reads its keys.
//!
//! **A local copy (AGENTS.md rule 9).** This is craft-keymap's `egui::Dispatcher`, copied from
//! storytold/craft-libs at `f8c3cef36fbf8f735b373b66c4f81911993aba1f` (`crates/keymap/src/egui.rs`),
//! MIT OR Apache-2.0, Copyright (c) 2026 ArtCraft Team and the craft-libs contributors (NOTICE).
//! craft-libs' `main` removed it with no public replacement: its `Matcher` only matches, without
//! taking the presses from the input or knowing typed text, the clipboard events, AltGr, the web
//! build's order of text and key, or what the layout types; and the only dispatcher left is its UI
//! runtime's key stage, which TeXCraft does not host. It keeps only what TeXCraft uses (no
//! repeats, clipboard-event bindings, layout seeding, filtering or hit details) and is built on
//! craft-keymap's public API, the same at `f8c3cef` and at `main`: [`Keymap::lookup`],
//! [`Layout::resolve`], [`Layout::candidates`], [`Layout::observe`], [`Layout::set_latin`],
//! [`KeyInput::from_egui`] and [`Mods::from_egui`]. Drop this copy if TeXCraft moves its key
//! dispatch onto craft-libs' runtime, or craft-libs offers a dispatcher for egui again.
//!
//! It reads key presses, not their repeats. A press that runs a command is removed from the
//! events, together with the text it typed when it has no command modifier, so no widget sees it
//! too. Other events stay.
//!
//! On the desktop, egui-winit sends egui's Copy, Cut and Paste events in place of the key press
//! for any chord of Cmd with C, X or V (Ctrl off macOS; on Windows also Shift+Delete, Ctrl+Insert
//! and Shift+Insert). The web build sends the key press and then the event. The plain clipboard
//! chords' events and presses (Cmd+C, Cmd+X, Cmd+V, Cmd+Insert, Shift+Delete, Shift+Insert) stay
//! with the app. An event with more modifiers held counts as its chord, read from the frame's
//! modifiers (Cmd+Shift+V), and runs that chord's binding; without one, it stays.
//!
//! While [`Active::typing`], the text field keeps, without lookup:
//! - the plain clipboard chords' events and presses (other clipboard chords are looked up);
//! - a press with a Text event of its own in the frame, since it typed that text. This covers
//!   AltGr: the browser on Windows reports AltGr+Q (`@` on a German layout) as Ctrl+Alt+Q, and
//!   the web build's text agent sends the `@` after it. egui-winit reports AltGr with neither Ctrl
//!   nor Alt. A Ctrl+Alt press without text is a command chord.
//!
//! Other presses are looked up; the keymap's typing rule and text-editing chords leave plain keys
//! and the text-editing chords (Cmd+Z, word moves) to the field.

use craft_keymap::{Active, CommandRef, DOUBLE_PRESS, Key, KeyInput, Keymap, Layout, Lookup, Mods, Platform};
use egui::{Event, InputState, Key as EguiKey};

#[derive(Clone, Debug)]
struct LastPress {
    chord: craft_keymap::Chord,
    at: f64,
    ran_double: bool,
    /// The focused panel: a press in another panel never completes the pair.
    panel: Option<String>,
}

/// Runs a keymap against egui's input, one call per frame before the interface reads its keys.
#[derive(Clone, Debug)]
pub(crate) struct Dispatcher {
    last: Option<LastPress>,
    /// Whether a press's Text event comes before it when no text field has focus, as eframe's
    /// web build sends them.
    text_first: bool,
    layout: Layout,
    /// Whether right Alt is held. egui-winit reports AltGr with neither Ctrl nor Alt, so its
    /// presses would otherwise teach the layout as plain ones.
    right_alt: bool,
}

/// eframe's web build sends a press's Text event first when no text field has focus.
const TEXT_FIRST: bool = cfg!(target_arch = "wasm32");

impl Default for Dispatcher {
    fn default() -> Dispatcher {
        Dispatcher { last: None, text_first: TEXT_FIRST, layout: Layout::new(), right_alt: false }
    }
}

impl Dispatcher {
    pub(crate) fn new() -> Dispatcher {
        Dispatcher::default()
    }

    /// The commands this frame's key presses run with `active` focus, in press order.
    ///
    /// A chord pressed again within [`DOUBLE_PRESS`] in the same panel runs its double binding
    /// when it has one; the first press has already run the single binding. The press after a
    /// double starts over.
    pub(crate) fn dispatch(&mut self, input: &mut InputState, keymap: &Keymap, active: &Active) -> Vec<CommandRef> {
        let platform = keymap.platform();
        let now = input.time;
        let frame_mods = Mods::from_egui(&input.modifiers, platform);
        let mut hits = Vec::new();
        let mut kept = Vec::with_capacity(input.events.len());
        let events = std::mem::take(&mut input.events);
        let text_of = text_of_press(&events, self.text_first && !active.typing);
        self.report_latin(input.keyboard_layout_is_latin());
        self.learn(&events, &text_of, platform);
        let mut drop = vec![false; events.len()];
        // The web build sends both a clipboard key press and the clipboard event it causes. The
        // press decides: its event goes with it when it runs a command and stays otherwise.
        let causes = clipboard_event_follows(&events, &self.layout, platform, input);
        let mut caused_taken: Vec<Option<bool>> = vec![None; events.len()];
        for (i, event) in events.into_iter().enumerate() {
            match &event {
                Event::Key { pressed: true, repeat: false, .. } => {
                    let press = key_input(&event, platform, input);
                    let held = press.mods;
                    if let Some(chord) = self.layout.resolve(&press) {
                        let plain_clip = is_plain_clipboard(chord.key, chord.mods);
                        let keep = if active.typing { text_of[i].is_some() || plain_clip } else { plain_clip && causes[i].is_some() };
                        if keep {
                            if let Some(j) = causes[i] {
                                caused_taken[j] = Some(false);
                            }
                            kept.push((i, event));
                            continue;
                        }
                        let hit = self.press(&press, now, keymap, active);
                        if let Some(j) = causes[i] {
                            caused_taken[j] = Some(hit.is_some());
                        }
                        if let Some(hit) = hit {
                            hits.push(hit);
                            if let Some(j) = text_of[i].filter(|_| !(held.cmd || held.ctrl)) {
                                drop[j] = true;
                            }
                            continue;
                        }
                    }
                }
                // A repeat runs nothing and leaves its clipboard event in place with it.
                Event::Key { pressed: true, repeat: true, .. } => {
                    if let Some(j) = causes[i] {
                        caused_taken[j] = Some(false);
                    }
                }
                // Desktop clipboard events, and web ones whose press stayed or ran nothing.
                Event::Copy | Event::Cut | Event::Paste(_) => match caused_taken[i] {
                    Some(true) => continue,
                    Some(false) => {}
                    None => {
                        let (key, held) = clipboard_chord(&event, frame_mods);
                        // The plain chords' events stay: a focused text field copies and pastes
                        // on them itself, and the app handles them elsewhere.
                        if !is_plain_clipboard(key, held)
                            && let Some(hit) = self.press(&KeyInput::new(held).with_typed(key), now, keymap, active)
                        {
                            hits.push(hit);
                            continue;
                        }
                    }
                },
                _ => {}
            }
            kept.push((i, event));
        }
        input.events = kept.into_iter().filter(|(i, _)| !drop[*i]).map(|(_, e)| e).collect();
        hits
    }

    /// Takes the platform's answer on whether the layout is Latin. `None` (not reported) leaves
    /// the layout as it is, so an earlier report or typing decides.
    fn report_latin(&mut self, reported: Option<bool>) {
        if reported.is_some() {
            self.layout.set_latin(reported);
        }
    }

    /// Teaches the layout what this frame's presses typed.
    fn learn(&mut self, events: &[Event], text_of: &[Option<usize>], platform: Platform) {
        for (event, text) in events.iter().zip(text_of) {
            match event {
                Event::Key { physical_key: Some(EguiKey::AltRight), pressed, .. } => self.right_alt = *pressed,
                Event::WindowFocused(false) => self.right_alt = false,
                _ => {}
            }
            if self.right_alt {
                continue;
            }
            let Some(Event::Text(text)) = text.and_then(|j| events.get(j)) else { continue };
            if let Some(KeyInput { mods, physical: Some(physical), .. }) = KeyInput::from_egui(event, platform) {
                self.layout.observe(physical, mods, text);
            }
        }
    }

    fn press(&mut self, input: &KeyInput, now: f64, keymap: &Keymap, active: &Active) -> Option<CommandRef> {
        let chords = self.layout.candidates(input);
        let first = *chords.first()?;
        let find = |double: bool| chords.iter().find_map(|chord| command(keymap.lookup(chord, double, active)));
        let again = self
            .last
            .as_ref()
            .is_some_and(|l| l.chord == first && !l.ran_double && l.panel.as_deref() == active.panel && now >= l.at && now - l.at < DOUBLE_PRESS);
        let double = if again { find(true) } else { None };
        self.last = Some(LastPress { chord: first, at: now, ran_double: double.is_some(), panel: active.panel.map(str::to_owned) });
        double.or_else(|| find(false))
    }
}

/// The command a lookup runs; for tools sharing the chord, the first of them.
fn command(lookup: Lookup) -> Option<CommandRef> {
    match lookup {
        Lookup::Run(command) => Some(command),
        Lookup::Cycle(cycle) => cycle.into_iter().next(),
        _ => None,
    }
}

/// A clipboard event: Copy, Cut or Paste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clip {
    Copy,
    Cut,
    Paste,
}

/// A press as [`KeyInput::from_egui`] reads it, with the Latin layout's character `input` reports
/// for its key (the suite's egui reports it; crates.io egui does not).
fn key_input(event: &Event, platform: Platform, input: &InputState) -> KeyInput {
    let mut key = KeyInput::from_egui(event, platform).unwrap_or_default();
    if let Event::Key { physical_key: Some(physical), .. } = event {
        key.latin = input.latin_layout_char(*physical);
    }
    key
}

/// For each clipboard key press whose clipboard event comes later in the frame, as the web build
/// sends them: the index of that event.
fn clipboard_event_follows(events: &[Event], layout: &Layout, platform: Platform, input: &InputState) -> Vec<Option<usize>> {
    let mut out = vec![None; events.len()];
    let mut ahead: [Option<usize>; 3] = [None; 3];
    for (i, event) in events.iter().enumerate().rev() {
        if let Some(seen) = event_clip(event).and_then(|c| ahead.get_mut(c as usize)) {
            *seen = Some(i);
        } else if let Event::Key { pressed: true, .. } = event {
            let chord = layout.resolve(&key_input(event, platform, input));
            let clip = chord.and_then(|c| clipboard_kind(c.key, c.mods));
            out[i] = clip.and_then(|c| ahead.get_mut(c as usize)).and_then(Option::take);
        }
    }
    out
}

/// For each key press, the index of the Text event it typed. egui-winit, and eframe's web text
/// agent while a text field has focus, send the Text after the press, before the next one.
/// With `text_first`, eframe's web build with no text field focused, the Text comes right before
/// its press, and only for a press without Ctrl or Cmd.
fn text_of_press(events: &[Event], text_first: bool) -> Vec<Option<usize>> {
    let is_text = |e: Option<&Event>| matches!(e, Some(Event::Text(t)) if !t.is_empty());
    let mut out = vec![None; events.len()];
    if text_first {
        for (i, event) in events.iter().enumerate().skip(1) {
            if let Event::Key { pressed: true, modifiers, .. } = event
                && !(modifiers.ctrl || modifiers.command || modifiers.mac_cmd)
                && is_text(events.get(i - 1))
            {
                out[i] = Some(i - 1);
            }
        }
        return out;
    }
    let mut text_ahead = None;
    for (i, event) in events.iter().enumerate().rev() {
        match event {
            Event::Key { pressed: true, .. } => out[i] = text_ahead.take(),
            _ if is_text(Some(event)) => text_ahead = Some(i),
            _ => {}
        }
    }
    out
}

fn event_clip(event: &Event) -> Option<Clip> {
    match event {
        Event::Copy => Some(Clip::Copy),
        Event::Cut => Some(Clip::Cut),
        Event::Paste(_) => Some(Clip::Paste),
        _ => None,
    }
}

/// The clipboard event a backend sends for a press, if any.
fn clipboard_kind(key: Key, held: Mods) -> Option<Clip> {
    match key {
        Key::C if held.cmd => Some(Clip::Copy),
        Key::X if held.cmd => Some(Clip::Cut),
        Key::V if held.cmd => Some(Clip::Paste),
        Key::Delete if held.shift => Some(Clip::Cut),
        Key::Insert if held.shift => Some(Clip::Paste),
        Key::Insert if held.cmd || held.ctrl => Some(Clip::Copy),
        _ => None,
    }
}

/// Whether a chord is one of the plain clipboard chords, which egui's text fields act on: Cmd+C,
/// Cmd+X, Cmd+V, Cmd+Insert, Shift+Delete and Shift+Insert.
fn is_plain_clipboard(key: Key, held: Mods) -> bool {
    match key {
        Key::C | Key::X | Key::V => held == Mods::CMD,
        Key::Insert => held == Mods::CMD || held == Mods::SHIFT,
        Key::Delete => held == Mods::SHIFT,
        _ => false,
    }
}

/// The press a clipboard event stands for, with the modifiers held. Off macOS egui-winit also
/// sends Cut for Shift+Delete and Paste for Shift+Insert.
fn clipboard_chord(event: &Event, held: Mods) -> (Key, Mods) {
    let with_cmd = Mods { cmd: true, ..held };
    let shift_only = held.shift && !held.cmd;
    match event {
        Event::Cut if shift_only => (Key::Delete, held),
        Event::Cut => (Key::X, with_cmd),
        Event::Paste(_) if shift_only => (Key::Insert, held),
        Event::Paste(_) => (Key::V, with_cmd),
        _ => (Key::C, with_cmd),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Modifiers;

    /// TeXCraft's own keymap, with no changes.
    fn keymap() -> Keymap {
        crate::keys::Keys::new(craft_keymap::Overrides::default(), "", &[]).keymap
    }

    fn press(key: EguiKey, modifiers: Modifiers) -> Event {
        Event::Key { key, physical_key: Some(key), pressed: true, repeat: false, modifiers }
    }

    fn run(d: &mut Dispatcher, events: Vec<Event>, modifiers: Modifiers, typing: bool) -> (Vec<String>, Vec<Event>) {
        let mut input = InputState::default();
        input.events = events;
        input.modifiers = modifiers;
        let hits = d.dispatch(&mut input, &keymap(), &Active { panel: None, contexts: &[], typing });
        (hits.iter().map(CommandRef::key).collect(), input.events)
    }

    #[test]
    fn web_text_before_its_press_goes_with_that_press() {
        let mut d = Dispatcher { text_first: true, ..Dispatcher::new() };
        let none = Modifiers::NONE;
        let events = vec![Event::Text("m".into()), press(EguiKey::F7, none), Event::Text("q".into()), press(EguiKey::Q, none)];
        let (hits, left) = run(&mut d, events, none, false);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(left, [Event::Text("q".into()), press(EguiKey::Q, none)]);
    }

    #[test]
    fn a_chord_that_types_text_while_typing_stays_with_the_text() {
        // AltGr+E types € on many layouts, and the browser reports it as Ctrl+Alt+E, Inline
        // Formula's chord: with its text, it types; without, it runs the command.
        let mut d = Dispatcher::new();
        let chord = Modifiers::COMMAND | Modifiers::ALT;
        let (hits, left) = run(&mut d, vec![press(EguiKey::E, chord), Event::Text("€".into())], chord, true);
        assert!(hits.is_empty(), "{hits:?}");
        assert_eq!(left.len(), 2);
        let (hits, left) = run(&mut d, vec![press(EguiKey::E, chord)], chord, true);
        assert_eq!(hits, ["edit.math_inline"]);
        assert!(left.is_empty(), "the press that ran a command stays in the input");
    }

    #[test]
    fn the_plain_clipboard_events_stay_and_others_run_their_chord() {
        let mut d = Dispatcher::new();
        let cmd = Modifiers::COMMAND;
        for typing in [true, false] {
            let (hits, left) = run(&mut d, vec![Event::Paste("x".into()), Event::Copy, Event::Cut], cmd, typing);
            assert!(hits.is_empty(), "typing {typing}: {hits:?}");
            assert_eq!(left.len(), 3, "typing {typing}");
        }
        // Cmd+Shift+C (Add Comment) arrives as a Copy event with Shift held.
        let (hits, left) = run(&mut d, vec![Event::Copy], cmd | Modifiers::SHIFT, true);
        assert_eq!(hits, ["edit.comment"]);
        assert!(left.is_empty());
    }

    #[test]
    fn the_platforms_latin_report_overrides_typing() {
        let typing = |text: &str| vec![press(EguiKey::C, Modifiers::NONE), Event::Text(text.into())];
        // Nothing reported: typing decides.
        let mut d = Dispatcher::new();
        run(&mut d, typing("с"), Modifiers::NONE, false);
        assert!(!d.layout.is_latin());
        // A report wins over typing, and frames without one keep it.
        d.report_latin(Some(true));
        assert!(d.layout.is_latin());
        d.report_latin(None);
        run(&mut d, typing("с"), Modifiers::NONE, false);
        assert!(d.layout.is_latin());
        d.report_latin(Some(false));
        run(&mut d, typing("c"), Modifiers::NONE, false);
        assert!(!d.layout.is_latin());
    }
}
