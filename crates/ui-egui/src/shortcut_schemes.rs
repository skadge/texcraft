//! Shortcut Scheme… (`shortcuts.scheme`, #86): the shortcuts TeXCraft's commands start from, its
//! own or those people know from another editor ([`tables`]).
//!
//! A scheme takes the place of the commands' defaults in the keymap's catalog, under the user's own
//! changes: those stay in the preferences as they were (`shortcuts`), on top of any scheme, so
//! choosing one loses none, and a TeXCraft without schemes reads the same file. craft-keymap's
//! named sets (`Profiles`) were not taken: a set holds all the user's changes, so choosing another
//! puts them away.
//!
//! No two commands share a key by a scheme: a command loses the key a scheme gives to another, and
//! a scheme's key gives way to the user's own shortcut.

mod dialog;
mod tables;

use std::collections::{BTreeMap, BTreeSet};

use craft_keymap::{Binding, Chord, CommandDef, CommandRef, Key, Keymap, Overrides, Platform, Trigger};
use serde_json::{Value, json};

use crate::App;
use crate::shortcut_import::{Change, Loss, name_of};
use crate::shortcut_undo;

pub(crate) use dialog::{Form, browser_note, dialog, open, scheme_changes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scheme {
    TexCraft,
    VsCode,
    JetBrains,
    TexStudio,
    Kile,
}

/// Why a documented shortcut is not in the scheme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// Several keys pressed in a row.
    Sequence,
    /// The numeric keypad's own keys.
    Keypad,
    /// The key moves between the parts of the window.
    Reach,
    /// The user's own shortcut for another command has it.
    Yours,
}

impl Why {
    fn name(self) -> &'static str {
        match self {
            Why::Sequence => "sequence",
            Why::Keypad => "key_not_available",
            Why::Reach => "keyboard_access",
            Why::Yours => "your_shortcut",
        }
    }

    fn text(self) -> &'static str {
        match self {
            Why::Sequence => tl!("Several keys pressed in a row"),
            Why::Keypad => tl!("Keys of the numeric keypad, which TeXCraft does not tell apart"),
            Why::Reach => tl!("Kept for moving around the window by keyboard"),
            Why::Yours => tl!("Kept by a shortcut you set yourself"),
        }
    }
}

impl Scheme {
    pub const ALL: [Scheme; 5] = [Scheme::TexCraft, Scheme::VsCode, Scheme::JetBrains, Scheme::TexStudio, Scheme::Kile];

    /// As the preferences and the command write it.
    pub fn id(self) -> &'static str {
        match self {
            Scheme::TexCraft => "texcraft",
            Scheme::VsCode => "vscode",
            Scheme::JetBrains => "jetbrains",
            Scheme::TexStudio => "texstudio",
            Scheme::Kile => "kile",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    /// The scheme of the preferences on `platform`: TeXCraft's own for one this version does not
    /// know, or has no keys for here.
    pub fn saved(id: &str, platform: Platform) -> Self {
        Self::from_id(id).filter(|s| s.available(platform)).unwrap_or(Scheme::TexCraft)
    }

    /// The scheme's name in the list: whose shortcuts it is compatible with.
    pub fn label(self) -> &'static str {
        match self {
            Scheme::TexCraft => tl!("TeXCraft's own"),
            Scheme::VsCode => tl!("Compatible with VS Code"),
            Scheme::JetBrains => tl!("Compatible with JetBrains IDEs"),
            Scheme::TexStudio => tl!("Compatible with TeXstudio"),
            Scheme::Kile => tl!("Compatible with Kile"),
        }
    }

    /// Whether the editor's shortcuts on `platform` are known.
    pub fn available(self, platform: Platform) -> bool {
        platform != Platform::Mac || !matches!(self, Scheme::TexStudio | Scheme::Kile)
    }

    /// What the scheme was written from.
    fn sources(self) -> &'static [&'static str] {
        match self {
            Scheme::TexCraft => &[],
            Scheme::VsCode => &[
                "https://code.visualstudio.com/docs/reference/default-keybindings",
                "https://github.com/James-Yu/LaTeX-Workshop/wiki/Compile",
                "https://github.com/James-Yu/LaTeX-Workshop/wiki/View",
                "https://github.com/James-Yu/LaTeX-Workshop/wiki/Snippets",
            ],
            Scheme::JetBrains => &[
                "https://www.jetbrains.com/help/idea/reference-keymap-win-default.html",
                "https://www.jetbrains.com/help/idea/reference-keymap-mac-default.html",
            ],
            Scheme::TexStudio => &["https://texstudio-org.github.io/"],
            Scheme::Kile => &["a default export made by the maintainer, 27 December 2026", "https://docs.kde.org/trunk_kf6/en/kile/kile/"],
        }
    }

    /// The commands the scheme gives shortcuts to on `platform`.
    pub fn keys(self, platform: Platform) -> impl Iterator<Item = (&'static str, Vec<Chord>)> {
        tables::entries(self).iter().filter_map(move |e| {
            let keys: Vec<Chord> = e.keys(platform).iter().filter_map(|k| Chord::parse(k).ok()).map(|c| c.effective(platform)).collect();
            (!keys.is_empty()).then_some((e.command, keys))
        })
    }

    pub fn covered(self, platform: Platform) -> usize {
        self.keys(platform).count()
    }
}

/// The user's own shortcuts: the commands of `defs` changed, and the chords they have.
fn own_chords(defs: &[CommandDef], overrides: &Overrides, platform: Platform) -> BTreeMap<String, Vec<Chord>> {
    let known: BTreeSet<String> = defs.iter().map(|d| d.command.key()).collect();
    let chord = |text: &String| Binding::parse(text).ok().and_then(|b| b.trigger.chord()).map(|c| c.effective(platform));
    overrides.iter().filter(|(key, _)| known.contains(*key)).map(|(key, texts)| (key.to_owned(), texts.iter().filter_map(chord).collect())).collect()
}

/// The catalog's defaults as `scheme` has them, for a user who changed `overrides`. TeXCraft's own
/// is the catalog as it is.
pub(crate) fn apply(defs: &mut [CommandDef], scheme: Scheme, platform: Platform, overrides: &Overrides) {
    if scheme == Scheme::TexCraft {
        return;
    }
    let own = own_chords(defs, overrides, platform);
    let given: BTreeMap<&str, Vec<Chord>> = scheme.keys(platform).filter(|(command, _)| !own.contains_key(*command)).collect();
    let taken: BTreeSet<Chord> = given.values().chain(own.values()).flatten().copied().collect();
    let owned: BTreeSet<Chord> = own.values().flatten().copied().collect();
    let chord = |b: &Binding| b.trigger.chord().map(|c| c.effective(platform));
    for def in defs {
        let key = def.command.key();
        if own.contains_key(&key) {
            continue;
        }
        let given = given.get(key.as_str()).into_iter().flatten().filter(|c| !owned.contains(c));
        let keys: Vec<Binding> = given.filter_map(|c| Binding::parse(&Trigger::single(*c).to_string()).ok()).collect();
        // Without a key of the scheme left for it, the command keeps TeXCraft's.
        if keys.is_empty() {
            def.defaults.retain(|b| !chord(b).is_some_and(|c| taken.contains(&c)));
        } else {
            def.defaults = keys;
        }
    }
}

/// A documented shortcut the scheme does not set.
#[derive(Debug, Clone)]
pub(crate) struct NotCovered {
    command: String,
    name: String,
    keys: String,
    why: Why,
}

/// A command whose shortcuts the user set, which no scheme changes.
#[derive(Debug, Clone)]
pub(crate) struct Own {
    command: String,
    name: String,
    keys: Vec<String>,
}

/// What choosing a scheme does, before it is done.
#[derive(Debug, Clone)]
pub(crate) struct Review {
    pub scheme: Scheme,
    changes: Vec<Change>,
    losses: Vec<Loss>,
    own: Vec<Own>,
    not_covered: Vec<NotCovered>,
    /// The commands the scheme has shortcuts for, and all there are.
    covered: usize,
    commands: usize,
    /// Of the shortcuts set, those a browser keeps for itself.
    browser: Vec<String>,
}

/// What `scheme` changes in `now`, whose shortcuts would be those of `next`.
pub(crate) fn review(scheme: Scheme, now: &Keymap, next: &Keymap) -> Review {
    let platform = next.platform();
    let shown = |keymap: &Keymap, command: &CommandRef| -> Vec<String> {
        keymap.bindings(command).iter().map(|b| b.trigger.effective(platform).display(platform)).collect()
    };
    let (mut changes, mut losses) = (Vec::new(), Vec::new());
    let mut browser = Vec::new();
    for def in next.catalog() {
        let command = &def.command;
        let (before, after) = (shown(now, command), shown(next, command));
        if before == after {
            continue;
        }
        let name = name_of(next, command);
        if after.iter().any(|k| !before.contains(k)) {
            let kept = next.bindings(command).into_iter().filter_map(|b| b.trigger.chord()).filter(|c| browser_keeps(c, platform));
            browser.extend(kept.map(|c| c.display(platform)));
            changes.push(Change { command: command.key(), name, from_file: Vec::new(), before, after, default_there: false });
            continue;
        }
        let gone = now.bindings(command).into_iter().filter(|b| !after.contains(&b.trigger.effective(platform).display(platform)));
        losses.extend(gone.map(|b| {
            let to = b.trigger.chord().and_then(|c| next.holder(&c.effective(platform))).map(|c| name_of(next, &c));
            Loss { name: name.clone(), command: command.key(), shortcut: b.trigger.effective(platform).display(platform), to: to.unwrap_or_default() }
        }));
    }
    let own_commands = own_chords(next.catalog(), next.overrides(), platform);
    let own = next
        .catalog()
        .iter()
        .filter(|d| own_commands.contains_key(&d.command.key()))
        .map(|d| Own { command: d.command.key(), name: name_of(next, &d.command), keys: shown(next, &d.command) })
        .collect();
    let missing =
        |command: &str, keys: String, why| NotCovered { command: command.to_owned(), name: name_of(next, &CommandRef::new(command)), keys, why };
    let mut not_covered: Vec<NotCovered> = tables::missing(scheme)
        .iter()
        .filter(|m| !m.keys(platform).is_empty())
        .map(|m| missing(m.command, m.keys(platform).to_owned(), m.why))
        .collect();
    for (command, keys) in scheme.keys(platform) {
        let held = shown(next, &CommandRef::new(command));
        not_covered.extend(keys.iter().map(|c| c.display(platform)).filter(|k| !held.contains(k)).map(|k| missing(command, k, Why::Yours)));
    }
    Review { scheme, changes, losses, own, not_covered, covered: scheme.covered(platform), commands: next.catalog().len(), browser }
}

/// Whether a browser may run its own command for `chord` whatever the page does: a new window or
/// tab, or closing one.
pub(crate) fn browser_keeps(chord: &Chord, platform: Platform) -> bool {
    let mods = chord.mods.effective(platform);
    matches!(chord.key, Key::N | Key::T | Key::W) && mods.cmd && !mods.alt && !mods.ctrl
}

impl App {
    /// The keymap with `scheme` in place of the one in use, and the user's own changes.
    pub(crate) fn with_scheme(&self, scheme: Scheme) -> Keymap {
        self.keys.with(scheme, self.keys.keymap.overrides().clone())
    }
}

/// Uses `scheme`; `shortcuts.undo` goes back to the one before.
fn choose(app: &mut App, scheme: Scheme) {
    shortcut_undo::change(app, scheme, app.keys.keymap.overrides().clone());
}

fn chosen(scheme: Scheme, review: &Review) -> String {
    let set = crate::i18n::trn(review.changes.len(), "{n} command has new shortcuts.", "{n} commands have new shortcuts.")
        .replace("{n}", &review.changes.len().to_string());
    format!("{} {set}", tf!("Shortcut scheme: {name}.", name = scheme.label()))
}

/// `shortcuts.scheme`: with `scheme`, uses it and answers what changed (`mode` `preview` only
/// answers); without, opens the dialog. `mode` `list` answers the schemes there are.
pub(crate) fn command(app: &mut App, params: &Value) -> Result<Value, String> {
    let text = |name: &str| match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.as_str())),
        Some(_) => Err(tf!("`{name}` must be {value}.", name = name, value = tl!("text"))),
    };
    let platform = app.keys.keymap.platform();
    let mode = text("mode")?;
    if mode.is_some_and(|m| !matches!(m, "choose" | "preview" | "list")) {
        return Err(tf!("`{name}` must be {value}.", name = "mode", value = "choose, preview, list"));
    }
    let Some(id) = text("scheme")? else {
        return match mode {
            None => {
                open(app, None);
                Ok(list(app))
            }
            Some("list") => Ok(list(app)),
            Some(_) => Err(tf!("`{name}` must be {value}.", name = "scheme", value = ids(platform))),
        };
    };
    let scheme = Scheme::from_id(id).ok_or_else(|| tf!("`{name}` must be {value}.", name = "scheme", value = ids(platform)))?;
    if !scheme.available(platform) {
        return Err(no_mac_keys().to_owned());
    }
    if mode == Some("list") {
        return Ok(list(app));
    }
    let review = review(scheme, &app.keys.keymap, &app.with_scheme(scheme));
    let chooses = mode != Some("preview");
    if chooses {
        choose(app, scheme);
        app.view.status = Some((chosen(scheme, &review), false));
    }
    let mut answer = answer(&review);
    answer["chosen"] = json!(chooses);
    Ok(answer)
}

pub(crate) fn no_mac_keys() -> &'static str {
    tl!("TeXstudio's and Kile's shortcuts on a Mac are not documented, so there are no schemes for them here.")
}

fn ids(platform: Platform) -> String {
    Scheme::ALL.into_iter().filter(|s| s.available(platform)).map(Scheme::id).collect::<Vec<_>>().join(", ")
}

fn list(app: &App) -> Value {
    let platform = app.keys.keymap.platform();
    let schemes = Scheme::ALL.into_iter().map(|s| {
        json!({
            "scheme": s.id(),
            "label": s.label(),
            "available": s.available(platform),
            "covered": s.covered(platform),
            "sources": s.sources(),
        })
    });
    json!({"current": app.keys.scheme().id(), "commands": app.keys.keymap.catalog().len(), "schemes": schemes.collect::<Vec<_>>()})
}

pub(crate) fn answer(review: &Review) -> Value {
    json!({
        "scheme": review.scheme.id(),
        "set": review.changes.iter().map(|c| json!({"command": c.command, "label": c.name, "before": c.before, "after": c.after})).collect::<Vec<_>>(),
        "lost": review.losses.iter().map(|l| json!({"command": l.command, "label": l.name, "shortcut": l.shortcut, "to": (!l.to.is_empty()).then_some(&l.to)})).collect::<Vec<_>>(),
        "your_own": review.own.iter().map(|o| json!({"command": o.command, "label": o.name, "shortcuts": o.keys})).collect::<Vec<_>>(),
        "not_covered": review.not_covered.iter().map(|n| json!({"command": n.command, "label": n.name, "keys": n.keys, "reason": n.why.name(), "explanation": n.why.text()})).collect::<Vec<_>>(),
        "covered": review.covered,
        "commands": review.commands,
        "browser_may_keep": review.browser,
    })
}

#[cfg(test)]
mod tests;
