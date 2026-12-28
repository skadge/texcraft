//! The files here are written for these tests, from the formats' documentation.

use super::*;

fn file(text: &str, platform: Platform) -> File {
    read(text.as_bytes(), platform, None).unwrap()
}

/// Each row's action and its chord, or what else it does.
fn rows(f: &File) -> Vec<(String, String)> {
    let does = |d: &Does| match d {
        Does::Set(Ok(c)) => c.to_string(),
        Does::Remove(Ok(c)) => format!("not {c}"),
        Does::Set(Err(e)) | Does::Remove(Err(e)) => format!("{e:?}"),
        other => format!("{other:?}"),
    };
    f.rows.iter().map(|r| (r.action.clone(), does(&r.does))).collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect()
}

const VS_CODE: &str = r#"// My keys
[
    { "key": "ctrl+alt+b", "command": "a.build" }, // twice
    { "key": "f5", "command": "a.build", "when": "editorTextFocus" },
    /* the old one */
    { "key": "ctrl+shift+b", "command": "-a.build" },
    { "key": "ctrl+k ctrl+w", "command": "b" },
    { "key": "ctrl+[BracketLeft]", "command": "c", "args": { "to": 1 } },
    { "key": "ctrl+numpad_add", "command": "d" },
    { "key": "pausebreak", "command": "e" },
    { "key": "ctrl+l", "command": "" },
    { "command": "f" },
]
"#;

#[test]
fn a_list_with_comments_and_trailing_commas_gives_every_rule_with_its_line() {
    let f = file(VS_CODE, Platform::Linux);
    assert_eq!(f.format, Format::VsCode);
    let expected = [
        ("a.build", "Cmd+Alt+B"),
        ("a.build", "F5"),
        ("a.build", "not Cmd+Shift+B"),
        ("b", "Sequence"),
        ("c", "Cmd+["),
        ("d", "Cmd++"),
        ("e", "Key(\"pausebreak\")"),
        ("", "Disable"),
        ("f", "Unreadable"),
    ];
    assert_eq!(rows(&f), pairs(&expected));
    assert_eq!(f.rows.iter().map(|r| r.line).collect::<Vec<_>>(), [3, 4, 6, 7, 8, 9, 10, 11, 12]);
    assert_eq!(f.rows[1].when.as_deref(), Some("editorTextFocus"));
    assert!(f.rows[4].args && !f.rows[0].args);
}

#[test]
fn a_mac_file_keeps_its_two_modifiers_apart_only_where_there_are_two() {
    let text = r#"[{"key": "cmd+b", "command": "a"}, {"key": "ctrl+b", "command": "b"}, {"key": "ctrl+cmd+b", "command": "c"}]"#;
    let mac = file(text, Platform::Mac);
    assert!(mac.keyboard == Keyboard::Mac && mac.keyboard_known);
    assert_eq!(rows(&mac), pairs(&[("a", "Cmd+B"), ("b", "Ctrl+B"), ("c", "Cmd+Ctrl+B")]));
    let linux = file(text, Platform::Linux);
    assert_eq!(linux.keyboard, Keyboard::Mac, "the file says so, whatever the computer");
    assert!(matches!(linux.rows[2].does, Does::Set(Err(Unusable::Key(_)))), "one key cannot be both: {:?}", linux.rows[2]);
}

#[test]
fn ctrl_of_a_pc_is_command_on_a_mac_and_the_windows_key_is_nothing() {
    let text = r#"[{"key": "ctrl+b", "command": "a"}, {"key": "win+b", "command": "b"}]"#;
    let f = file(text, Platform::Mac);
    assert_eq!(f.keyboard, Keyboard::Pc);
    assert_eq!(rows(&f), pairs(&[("a", "Cmd+B"), ("b", "Key(\"Windows/Super\")")]));
    // Without a sign in the file it is this computer's, unless the user says otherwise.
    let plain = br#"[{"key": "ctrl+b", "command": "a"}]"#;
    let guessed = read(plain, Platform::Mac, None).unwrap();
    assert!(!guessed.keyboard_known);
    assert_eq!(rows(&guessed), pairs(&[("a", "Ctrl+B")]));
    assert_eq!(rows(&read(plain, Platform::Mac, Some(Keyboard::Pc)).unwrap()), pairs(&[("a", "Cmd+B")]));
}

const KEYMAP: &str = r#"<keymap version="1" name="Mine" parent="$default">
  <action id="A">
    <keyboard-shortcut first-keystroke="ctrl alt OPEN_BRACKET" />
    <keyboard-shortcut first-keystroke="shift F6" />
    <mouse-shortcut keystroke="ctrl button1" />
  </action>
  <action id="B" />
  <action id="C">
    <keyboard-shortcut first-keystroke="control K" second-keystroke="control C" />
  </action>
  <action id="D"><keyboard-shortcut first-keystroke="altGraph X" /></action>
</keymap>"#;

#[test]
fn a_keymap_gives_all_the_shortcuts_of_an_action_and_the_actions_left_without() {
    let f = file(KEYMAP, Platform::Linux);
    assert_eq!((f.format, f.name.as_deref(), f.parent.as_deref()), (Format::JetBrains, Some("Mine"), Some("$default")));
    let expected = [("A", "Cmd+Alt+["), ("A", "Shift+F6"), ("A", "Mouse"), ("B", "Clear"), ("C", "Sequence"), ("D", "Key(\"altGraph\")")];
    assert_eq!(rows(&f), pairs(&expected));
    assert_eq!(f.rows.iter().map(|r| r.line).collect::<Vec<_>>(), [2, 2, 2, 7, 8, 11]);
    let mac = KEYMAP.replace("$default", "Mac OS X 10.5+").replace("ctrl alt", "meta alt");
    let mac = file(&mac, Platform::Linux);
    assert_eq!(mac.keyboard, Keyboard::Mac);
    assert_eq!(rows(&mac)[0].1, "Cmd+Alt+[");
    // Based on another of the user's: the shortcuts tell, and the user can say otherwise.
    let own = r#"<keymap parent="Mine"><action id="A"><keyboard-shortcut first-keystroke="meta B"/></action></keymap>"#;
    let guessed = file(own, Platform::Linux);
    assert!(guessed.keyboard == Keyboard::Mac && !guessed.keyboard_known);
    assert_eq!(read(own.as_bytes(), Platform::Linux, Some(Keyboard::Pc)).unwrap().keyboard, Keyboard::Pc);
}

const INI: &str = "[General]\nversion=1\n\n[texmaker]\nkeysetting\\1\\id=main/a~0\nkeysetting\\1\\key=Ctrl+Shift+C\nkeysetting\\2\\id=main/a~1\nkeysetting\\2\\key=\"Ctrl+,\"\nkeysetting\\3\\id=main/b~0\nkeysetting\\3\\key=\nkeysetting\\4\\id=main/c~0\nkeysetting\\4\\key=\"Ctrl+K, L\"\nkeysetting\\5\\id=main/d~0\nkeysetting\\5\\key=Ctrl+\\\\\nkeysetting\\6\\id=main/e~0\nkeysetting\\6\\key=Meta+PgDown\nkeysetting\\7\\id=main/f~0\nkeysetting\\7\\key=Ctrl++\nkeysetting\\size=7\n";

#[test]
fn settings_give_the_current_and_the_additional_shortcut_of_an_action() {
    let f = file(INI, Platform::Linux);
    assert_eq!(f.format, Format::TexStudio);
    let expected = [
        ("main/a", "Cmd+Shift+C"),
        ("main/a", "Cmd+,"),
        ("main/b", "Clear"),
        ("main/c", "Sequence"),
        ("main/d", "Cmd+\\"),
        ("main/e", "Key(\"Windows/Super\")"),
        ("main/f", "Cmd++"),
    ];
    assert_eq!(rows(&f), pairs(&expected));
    // There, Ctrl is Command and Meta is Control.
    let mac = rows(&file(INI, Platform::Mac));
    assert_eq!((mac[0].1.as_str(), mac[5].1.as_str()), ("Cmd+Shift+C", "Ctrl+PageDown"));
}

/// Written for these tests.
const EXPORT: &str = "[Shortcuts]\nab=Ctrl+Shift+,\ncd=Ctrl+J; Ctrl+Esc\nef=Alt+U, Ctrl+B\ngh=Ctrl+Alt+E, +\nij=Ctrl+Alt++\nkl=Ctrl+Alt+-\nmn=none\ntag_\\x5b=PgDown\n\n[Other]\nop=F5\n";

#[test]
fn an_export_gives_alternatives_and_tells_a_comma_pressed_from_one_between_presses() {
    let f = file(EXPORT, Platform::Linux);
    assert_eq!(f.format, Format::Kile);
    let expected = [
        ("ab", "Cmd+Shift+,"),
        ("cd", "Cmd+J"),
        ("cd", "Cmd+Escape"),
        ("ef", "Sequence"),
        ("gh", "Sequence"),
        ("ij", "Cmd+Alt++"),
        ("kl", "Cmd+Alt+-"),
        ("mn", "Clear"),
        ("tag_[", "PageDown"),
    ];
    assert_eq!(rows(&f), pairs(&expected));
}

#[test]
fn a_file_of_something_else_is_refused_and_a_broken_one_said_to_be() {
    let refused = |text: &str| read(text.as_bytes(), Platform::Linux, None).unwrap_err();
    for other in [
        "",
        "hello",
        "{\"editor.fontSize\": 12}",
        "[1, 2]",
        "<html></html>",
        "<?xml version=\"1.0\"?>",
        "[General]\nfont=12\n",
        "[Shortcuts]\nfile_new=Ctrl+N\n",
    ] {
        assert_eq!(refused(other), ReadError::Unknown, "{other}");
    }
    assert!(matches!(refused("[{\"key\": "), ReadError::Malformed(Format::VsCode, _)));
    assert!(matches!(refused("<keymap name=\"a\"><action id=\"b\">"), ReadError::Malformed(Format::JetBrains, _)));
    assert_eq!(read(&[0xff, 0xfe, 0], Platform::Linux, None), Err(ReadError::NotText));
    assert_eq!(read(&vec![b' '; MAX_BYTES + 1], Platform::Linux, None), Err(ReadError::TooLarge));
    // An untouched list, as the editor makes it.
    assert_eq!(file("// Place your key bindings here\n[\n]", Platform::Linux).rows, []);
}

#[test]
fn hostile_files_are_read_or_refused_and_never_panic() {
    let bomb = "<!DOCTYPE k [<!ENTITY a \"aaaaaaaa\"><!ENTITY b \"&a;&a;&a;\">]><keymap name=\"&b;\"></keymap>";
    let mut texts = vec![
        bomb.to_owned(),
        "[".repeat(200_000),
        "<keymap>".repeat(50_000),
        format!("[{{\"key\": \"{}\", \"command\": \"é\"}}]", "ctrl+".repeat(100_000)),
        format!("[{{\"key\": \"[\", \"command\": \"{}\"}}, {{\"key\": \"[]\", \"command\": \"-\"}}, {{\"key\": \"+\", \"command\": \"x\"}}]", "é".repeat(5_000)),
        "[{\"key\": 3, \"command\": [], \"when\": {}}, null, 4, {\"key\": \"numpadé\", \"command\": \"a\"}]".to_owned(),
        "[], \"other\": [{\"key\": \"a\", \"command\": \"b\"}]".to_owned(),
        "keysetting\\1\\key=\"\nkeysetting\\1\\id=\\\nkeysetting\\99999999999\\id=a\nkeysetting\\2\\id=\"\\xffffffffff\"\nkeysetting\\2\\key=+\nkeysetting\\3\\id=~\nkeysetting\\3\\key=,\n".to_owned(),
        "<keymap><action><keyboard-shortcut first-keystroke=\" \"/></action><action id=\"é\"><keyboard-shortcut/></action></keymap>".to_owned(),
    ];
    // Every beginning of a good file, and it with each character spoilt.
    for good in [VS_CODE, KEYMAP, INI, EXPORT] {
        texts.extend((0..good.len()).map(|end| good[..end].to_owned()));
        texts.extend((0..good.len()).map(|at| format!("{}\u{0}\\\"é{}", &good[..at], &good[at + 1..])));
    }
    for text in &texts {
        for platform in [Platform::Mac, Platform::Linux] {
            if let Ok(f) = read(text.as_bytes(), platform, None) {
                assert!(f.rows.iter().all(|r| r.action.chars().count() <= MAX_TEXT + 1 && r.keys.chars().count() <= MAX_TEXT + 1));
            }
        }
    }
    assert!(read(bomb.as_bytes(), Platform::Linux, None).is_err());
}

#[test]
fn rows_past_the_limit_are_counted() {
    let many = MAX_ROWS + 5;
    let list = format!("[{}]", "{\"key\": \"f5\", \"command\": \"a\"},".repeat(many));
    let keymap = format!("<keymap>{}</keymap>", "<action id=\"a\"/>".repeat(many));
    let ini: String = (0..many).map(|i| format!("keysetting\\{i}\\id=a~0\nkeysetting\\{i}\\key=F5\n")).collect();
    let export = format!("[Shortcuts]\n{}", "tag_a=F5\n".repeat(many));
    for text in [list, keymap, ini, export] {
        let f = file(&text, Platform::Linux);
        assert_eq!((f.rows.len(), f.truncated), (MAX_ROWS, 5), "{:?}", f.format);
    }
}
