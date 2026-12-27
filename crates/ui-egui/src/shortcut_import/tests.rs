use super::*;
use crate::keys::Keys;

fn keymap() -> Keymap {
    Keys::new(Overrides::default(), "", &[]).keymap
}

fn reviewed(text: &str, keymap: &Keymap) -> Review {
    let file = foreign_keys::read(text.as_bytes(), keymap.platform(), Some(Keyboard::Pc)).unwrap();
    review(&file, keymap, &BTreeSet::new())
}

fn bound(keymap: &Keymap, command: &str) -> Vec<String> {
    keymap.bindings(&CommandRef::new(command)).iter().map(|b| b.trigger.to_string()).collect()
}

/// The keymap after importing `text` into `before`.
fn imported(text: &str, before: &Keymap) -> Keymap {
    let mut after = before.clone();
    after.set_overrides(reviewed(text, before).overrides);
    after
}

/// A mapping to a command no shortcut can run would lose the user's shortcut without a word.
#[test]
fn every_command_mapped_to_can_have_a_shortcut_and_no_action_is_mapped_twice() {
    let keymap = keymap();
    for format in [Format::VsCode, Format::JetBrains, Format::TexStudio, Format::Kile] {
        let table = commands::table(format);
        for (i, (theirs, ours)) in table.iter().enumerate() {
            assert!(keymap.bindable(&CommandRef::new(*ours)).is_some(), "{theirs} goes to {ours}");
            assert!(table.iter().skip(i + 1).all(|(other, _)| other != theirs), "{theirs} is there twice");
        }
    }
}

#[test]
fn a_shortcut_goes_to_the_equivalent_command_and_leaves_the_one_that_had_it() {
    let before = keymap();
    let region = bound(&before, "view.next_region");
    assert!(region.contains(&"F6".to_owned()), "{region:?}");
    let text = r#"[{"key": "f6", "command": "latex-workshop.build"}, {"key": "ctrl+alt+shift+b", "command": "workbench.action.tasks.build"}]"#;
    let r = reviewed(text, &before);
    assert_eq!(r.changes.len(), 1, "two actions, one command: {:?}", r.changes);
    assert_eq!(r.changes[0].after.len(), 2);
    assert!(r.losses.iter().any(|l| l.command == "view.next_region" && l.to == r.changes[0].name), "{:?}", r.losses);
    let after = imported(text, &before);
    assert_eq!(bound(&after, "build.compile").len(), 2);
    assert!(!bound(&after, "view.next_region").contains(&"F6".to_owned()));
    // The same file again changes nothing.
    let again = reviewed(text, &after);
    assert!(again.changes.is_empty() && again.same == 2, "{again:?}");
}

#[test]
fn a_removed_shortcut_goes_only_where_the_command_has_it() {
    let before = keymap();
    let compile = bound(&before, "build.compile");
    let Some(first) = compile.first() else { panic!("Compile has no shortcut") };
    let text = format!(
        r#"[{{"key": "{}", "command": "-latex-workshop.build"}}, {{"key": "ctrl+alt+shift+9", "command": "-actions.find"}}]"#,
        first.replace("Cmd", "ctrl").to_lowercase()
    );
    let after = imported(&text, &before);
    assert!(!bound(&after, "build.compile").contains(first));
    assert_eq!(bound(&after, "build.compile").len(), compile.len() - 1);
    assert_eq!(bound(&after, "edit.find"), bound(&before, "edit.find"));
    let left = reviewed(&text, &before).left;
    assert!(matches!(left.as_slice(), [Left { reason: Reason::NotHeld, .. }]), "{left:?}");
}

#[test]
fn what_is_left_out_has_its_reason_and_changes_nothing() {
    let text = r#"[
        {"key": "ctrl+alt+1", "command": "some.extension"},
        {"key": "ctrl+k ctrl+b", "command": "latex-workshop.build"},
        {"key": "ctrl+alt+2", "command": "latex-workshop.build", "when": "editorTextFocus || inDebugMode"},
        {"key": "ctrl+alt+3", "command": "latex-workshop.build", "args": {"a": 1}},
        {"key": "b", "command": "latex-workshop.build"},
        {"key": "shift+enter", "command": "latex-workshop.build"},
        {"key": "win+b", "command": "latex-workshop.build"},
        {"key": "ctrl+l", "command": ""},
        {"key": "ctrl+l"}
    ]"#;
    let before = keymap();
    let r = reviewed(text, &before);
    let mut reasons: Vec<(usize, &str)> = r.left.iter().map(|l| (l.line, l.reason.name())).collect();
    reasons.sort_unstable();
    let expected = [
        (2, "no_command"),
        (3, "key_sequence"),
        (4, "condition"),
        (5, "arguments"),
        (6, "plain_key"),
        (7, "plain_key"),
        (8, "key_not_available"),
        (9, "switched_off"),
        (10, "unreadable"),
    ];
    assert_eq!(reasons, expected);
    assert!(r.changes.is_empty());
    assert_eq!(&r.overrides, before.overrides());
}

#[test]
fn a_chord_the_system_keeps_is_left_out() {
    let keymap = keymap();
    let Some(chord) = craft_keymap::reserved::system(keymap.platform()).into_iter().find(|c| !c.mods.ctrl) else { panic!("none reserved") };
    let row = Row { action: "latex-workshop.build".to_owned(), keys: String::new(), line: 1, does: Does::Set(Ok(chord)), when: None, args: false };
    let reserved = craft_keymap::reserved::system(keymap.platform());
    assert_eq!(usable(Format::VsCode, &row, &reserved, keymap.platform()), Err(Reason::Reserved));
}

#[test]
fn of_two_lines_with_one_shortcut_the_later_has_it_and_the_other_is_said() {
    let text = r#"[{"key": "ctrl+alt+9", "command": "latex-workshop.build"}, {"key": "ctrl+alt+9", "command": "latex-workshop.clean"}]"#;
    let before = keymap();
    let r = reviewed(text, &before);
    assert!(matches!(r.changes.as_slice(), [c] if c.command == "build.clean"), "{:?}", r.changes);
    assert!(matches!(r.left.as_slice(), [Left { line: 1, reason: Reason::Taken(_), .. }]), "{:?}", r.left);
    // The one of an action's two shortcuts that is taken is the one named.
    let two = r#"<keymap><action id="Find"><keyboard-shortcut first-keystroke="ctrl alt 8"/><keyboard-shortcut first-keystroke="ctrl alt 9"/></action><action id="Stop"><keyboard-shortcut first-keystroke="ctrl alt 9"/></action></keymap>"#;
    assert_eq!(reviewed(two, &before).left.iter().map(|l| l.keys.as_str()).collect::<Vec<_>>(), ["ctrl alt 9"]);
    // Left out by the user, the later gives way to the earlier.
    let file = foreign_keys::read(text.as_bytes(), before.platform(), Some(Keyboard::Pc)).unwrap();
    let without = review(&file, &before, &BTreeSet::from(["build.clean".to_owned()]));
    assert!(matches!(without.changes.as_slice(), [c] if c.command == "build.compile"), "{:?}", without.changes);
}

#[test]
fn an_action_without_a_shortcut_left_keeps_texcrafts() {
    let before = keymap();
    let r = reviewed(r#"<keymap name="a" parent="$default"><action id="Find"/></keymap>"#, &before);
    assert!(matches!(r.left.as_slice(), [Left { reason: Reason::Cleared, .. }]), "{:?}", r.left);
    assert_eq!(&r.overrides, before.overrides());
}

#[test]
fn a_condition_that_only_says_the_text_or_latex_is_none() {
    assert!(harmless("editorTextFocus && !editorReadonly"));
    assert!(harmless("editorTextFocus && editorLangId == 'latex'"));
    for when in ["editorLangId == markdown", "editorTextFocus || panelFocus", "!editorTextFocus", "suggestWidgetVisible && textInputFocus", "&&"] {
        assert!(!harmless(when), "{when}");
    }
}

/// An export lists every command: what was not changed is marked, and a shortcut taken away there
/// goes here too where it is the same.
#[test]
fn an_export_marks_the_editors_defaults_and_takes_away_what_was_taken_away_there() {
    let before = keymap();
    let scheme = crate::keys::keymap(before.platform(), &[], Scheme::Kile, Overrides::default());
    let key = |command: &str| bound(&scheme, command).remove(0).replace("Cmd", "Ctrl");
    let text =
        format!("[Shortcuts]\nhelp_contents=none\nCleanAll=none\nNextError=none\ntag_textbf={}\ntag_textit=Ctrl+Alt+Shift+9\n", key("edit.bold"));
    let r = reviewed(&text, &before);
    let default = |command: &str| r.changes.iter().find(|c| c.command == command).map(|c| c.default_there);
    assert_eq!((default("edit.bold"), default("edit.italic")), (Some(true), Some(false)));
    assert!(r.left.is_empty(), "{:?}", r.left);
    let after = imported(&text, &before);
    assert!(!bound(&before, "help.guide").is_empty() && bound(&after, "help.guide").is_empty());
    // On the editor's own scheme, only what was changed there.
    let mut changed: Vec<String> = reviewed(&text, &scheme).changes.into_iter().map(|c| c.command).collect();
    changed.sort_unstable();
    assert_eq!(changed, ["edit.italic", "help.guide"]);
}
