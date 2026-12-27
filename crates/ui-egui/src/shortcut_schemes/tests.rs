use super::*;

const PLATFORMS: [Platform; 3] = [Platform::Mac, Platform::Windows, Platform::Linux];

fn keymap(platform: Platform, scheme: Scheme, own: &[(&str, &[&str])]) -> Keymap {
    let mut overrides = Overrides::default();
    for (command, keys) in own {
        assert!(overrides.insert(*command, keys.iter().map(|k| (*k).to_owned()).collect()));
    }
    crate::keys::keymap(platform, &[], scheme, overrides)
}

fn bound(keymap: &Keymap, command: &str) -> Vec<Chord> {
    keymap.bindings(&command.into()).iter().filter_map(|b| b.trigger.chord()).map(|c| c.effective(keymap.platform())).collect()
}

fn schemes(platform: Platform) -> impl Iterator<Item = Scheme> {
    Scheme::ALL.into_iter().filter(move |s| s.available(platform))
}

/// A key or a command mistyped in a table would be dropped without a word, and one taken by the
/// system or needed to get around the window would lock somebody out.
#[test]
fn a_scheme_gives_each_of_its_keys_to_one_command_that_exists_and_takes_none_needed_to_get_around() {
    for platform in PLATFORMS {
        let own = keymap(platform, Scheme::TexCraft, &[]);
        let system = craft_keymap::reserved::system(platform);
        for scheme in schemes(platform).filter(|s| *s != Scheme::TexCraft) {
            let with = keymap(platform, scheme, &[]);
            assert!(with.conflicts().is_empty(), "{scheme:?} on {platform:?}: {:?}", with.conflicts());
            for entry in tables::entries(scheme) {
                assert!(own.bindable(&entry.command.into()).is_some(), "{}", entry.command);
                let keys = bound(&with, entry.command);
                if !entry.keys(platform).is_empty() {
                    assert_eq!(keys.len(), entry.keys(platform).len(), "{scheme:?} on {platform:?}: {}", entry.command);
                    assert!(keys.iter().all(|k| (k.mods.cmd || k.mods.ctrl || k.mods.alt || k.key.name().starts_with('F')) && !system.contains(k)));
                }
            }
            for missing in tables::missing(scheme) {
                assert!(own.bindable(&missing.command.into()).is_some(), "{}", missing.command);
            }
            for command in ["view.next_region", "view.previous_region", "view.menu_bar"] {
                assert_eq!(bound(&with, command), bound(&own, command), "{scheme:?} on {platform:?}");
            }
        }
    }
}

#[test]
fn the_users_own_shortcuts_stay_on_top_and_take_the_schemes_key() {
    let platform = Platform::Linux;
    // Ctrl+G is Go to Line's in the VS Code scheme, and Ctrl+/ Toggle Line Comment's.
    let mine: &[(&str, &[&str])] = &[("view.fit_width", &["Cmd+G"]), ("edit.toggle_line_comment", &["Cmd+Alt+Shift+9"])];
    let now = keymap(platform, Scheme::TexCraft, mine);
    let next = keymap(platform, Scheme::VsCode, mine);
    assert_eq!(now.overrides(), next.overrides());
    for (command, _) in mine {
        assert_eq!(bound(&now, command), bound(&next, command));
    }
    assert!(next.conflicts().is_empty(), "{:?}", next.conflicts());
    assert_eq!(bound(&next, "edit.goto_line"), bound(&now, "edit.goto_line"), "left without a shortcut");
    let review = review(Scheme::VsCode, &now, &next);
    assert_eq!(review.own.len(), mine.len());
    let mut kept: Vec<&str> = review.not_covered.iter().filter(|n| n.why == Why::Yours).map(|n| n.command.as_str()).collect();
    kept.sort_unstable();
    assert_eq!(kept, ["edit.goto_line", "edit.toggle_line_comment"]);
}

#[test]
fn the_review_says_every_shortcut_gained_and_lost() {
    for platform in PLATFORMS {
        for from in schemes(platform) {
            for to in schemes(platform) {
                let (now, next) = (keymap(platform, from, &[]), keymap(platform, to, &[]));
                let review = review(to, &now, &next);
                for def in next.catalog() {
                    let id = def.command.key();
                    let (before, after) = (bound(&now, &id), bound(&next, &id));
                    let said = review.changes.iter().any(|c| c.command == id) || review.losses.iter().any(|l| l.command == id);
                    let same = before == after;
                    assert_ne!(said, same, "{id}: {from:?} to {to:?} on {platform:?}");
                }
            }
        }
    }
}

#[test]
fn a_scheme_this_version_does_not_know_is_texcrafts_own() {
    for id in ["", "another-editor", "texcraft"] {
        assert_eq!(Scheme::saved(id, Platform::Linux), Scheme::TexCraft);
    }
    assert_eq!(Scheme::saved("vscode", Platform::Linux), Scheme::VsCode);
}
