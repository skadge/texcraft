//! Copies that edit at once, receiving each other's updates late, in any order, twice, end with
//! the same texts; and the edits they report turn each mirror into the shared text.

use texcraft_buffer::{Change as Span, Transaction};
use texcraft_collab::{Change, Shared};

/// A small seeded generator, so a failure can be replayed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

const WORDS: &[&str] = &["a", "é", "\\section{", "}", " ", "\n", "naïve ", "日本", "x", "🙂"];

/// A random edit of `text`, in characters.
#[cfg(test)]
fn random_edit(rng: &mut Rng, text: &str) -> Transaction {
    let len = text.chars().count();
    let start = rng.below(len + 1);
    let end = (start + rng.below(4)).min(len);
    let insert: String = (0..rng.below(3)).map(|_| WORDS[rng.below(WORDS.len())]).collect();
    Transaction::new(vec![Span { start, end, text: insert }]).unwrap()
}

/// Applies `changes` to the texts a copy's editor would hold.
#[cfg(test)]
fn follow(editor: &mut std::collections::BTreeMap<String, String>, changes: &[Change]) {
    for c in changes {
        match c {
            Change::Edit { path, tx } => {
                let text = editor.get_mut(path).expect("an edit of a known file");
                let mut chars: Vec<char> = text.chars().collect();
                for s in tx.changes().iter().rev() {
                    chars.splice(s.start..s.end, s.text.chars());
                }
                *text = chars.into_iter().collect();
            }
            Change::Text { path, text } => {
                editor.insert(path.clone(), text.clone());
            }
            Change::Removed { path } => {
                editor.remove(path).expect("a file removed was there");
            }
            Change::Renamed { from, to } => {
                let text = editor.remove(from).expect("a file renamed was there");
                assert!(editor.insert(to.clone(), text).is_none(), "{to} was not free");
            }
            _ => {}
        }
    }
}

/// Three copies edit at once for `rounds`; `deliver` picks, from each copy's queue of updates in
/// flight, which one arrives next (by index), and whether it arrives twice.
#[cfg(test)]
fn run(seed: u64, mut deliver: impl FnMut(&mut Rng, &[(usize, Vec<u8>)]) -> (usize, bool), resync: bool) {
    let mut rng = Rng(seed);
    let mut first = Shared::new(1);
    let start = first.put_text("main.tex", "\\documentclass{article}\nHello, world.\n");
    let mut copies = [first, Shared::new(2), Shared::new(3)];
    let mut editors: Vec<std::collections::BTreeMap<String, String>> = vec![Default::default(); 3];
    editors[0].insert("main.tex".into(), copies[0].text("main.tex").unwrap().to_owned());
    for i in 1..3 {
        let changes = copies[i].apply(&start).unwrap();
        follow(&mut editors[i], &changes);
    }
    let mut flight: Vec<(usize, Vec<u8>)> = Vec::new();
    for _ in 0..400 {
        let who = rng.below(3);
        if rng.below(3) > 0 || flight.is_empty() {
            let tx = random_edit(&mut rng, copies[who].text("main.tex").unwrap());
            let update = copies[who].edit("main.tex", &tx).unwrap();
            follow(&mut editors[who], &[Change::Edit { path: "main.tex".into(), tx }]);
            for to in (0..3).filter(|t| *t != who) {
                flight.push((to, update.clone()));
            }
        } else {
            let (at, twice) = deliver(&mut rng, &flight);
            let (to, update) = if twice { flight[at].clone() } else { flight.remove(at) };
            let changes = copies[to].apply(&update).unwrap();
            follow(&mut editors[to], &changes);
        }
    }
    for (to, update) in flight {
        let changes = copies[to].apply(&update).unwrap();
        follow(&mut editors[to], &changes);
    }
    if resync {
        for (a, b) in [(0, 1), (1, 2), (0, 2), (1, 0), (2, 1), (2, 0)] {
            let update = copies[a].missing(&copies[b].state_vector()).unwrap();
            let changes = copies[b].apply(&update).unwrap();
            follow(&mut editors[b], &changes);
        }
    }
    let texts: Vec<_> = copies.iter().map(|c| c.text("main.tex").unwrap().to_owned()).collect();
    assert_eq!(texts[0], texts[1], "seed {seed}");
    assert_eq!(texts[1], texts[2], "seed {seed}");
    for i in 0..3 {
        assert_eq!(editors[i]["main.tex"], texts[i], "copy {i}'s editor, seed {seed}");
        assert!(!copies[i].waiting(), "copy {i} still waits for updates, seed {seed}");
    }
}

#[test]
fn copies_editing_at_once_converge_through_the_host() {
    // The host passes messages on in the order it got them, so each copy receives everything in
    // that order: the oldest in flight arrives first, sometimes twice.
    for seed in [1u64, 7, 42, 1234, 99991] {
        run(seed, |rng, _| (0, rng.below(5) == 0), false);
    }
}

#[test]
fn updates_out_of_order_converge_after_a_sync() {
    // yrs holds an update whose predecessors are missing; after a sync step nothing is missing.
    for seed in [1u64, 7, 42, 1234, 99991] {
        run(seed, |rng, flight| (rng.below(flight.len()), rng.below(5) == 0), true);
    }
}

#[test]
fn a_new_copy_gets_everything_from_one_snapshot() {
    let mut host = Shared::new(2);
    host.put_text("main.tex", "\\input{intro}");
    host.put_text("intro.tex", "Intro");
    host.put_blob("plot.png", &[137, 80, 78, 71]);
    host.set_main("main.tex");
    let mut guest = Shared::new(2);
    let changes = guest.apply(&host.snapshot()).unwrap();
    assert_eq!(guest.texts(), host.texts());
    assert_eq!(guest.blob("plot.png"), host.blob("plot.png"));
    // The main document comes after the files, so that it names one that is there.
    let main = changes.iter().position(|c| *c == Change::Main { path: "main.tex".into() }).expect("the main document is said");
    let file = changes.iter().position(|c| matches!(c, Change::Text { path, .. } if path == "main.tex")).expect("the main file is sent");
    assert!(file < main);
    assert!(changes.iter().any(|c| matches!(c, Change::Blob { path, .. } if path == "plot.png")));
}

#[test]
fn sync_steps_bring_two_copies_together() {
    let mut a = Shared::new(1);
    let first = a.put_text("main.tex", "one");
    let mut b = Shared::new(2);
    b.apply(&first).unwrap();
    // Apart, both edit.
    a.edit("main.tex", &Transaction::insert(3, " two")).unwrap();
    b.edit("main.tex", &Transaction::insert(0, "zero ")).unwrap();
    let for_b = a.missing(&b.state_vector()).unwrap();
    let for_a = b.missing(&a.state_vector()).unwrap();
    b.apply(&for_b).unwrap();
    a.apply(&for_a).unwrap();
    assert_eq!(a.text("main.tex"), Some("zero one two"));
    assert_eq!(a.texts(), b.texts());
}

#[test]
fn a_sticky_position_follows_edits_before_it() {
    let mut a = Shared::new(1);
    let first = a.put_text("main.tex", "héllo world");
    let mut b = Shared::new(2);
    b.apply(&first).unwrap();
    // B's caret before "world".
    let caret = b.sticky("main.tex", 6).unwrap();
    let update = a.edit("main.tex", &Transaction::insert(0, "日本 ")).unwrap();
    b.apply(&update).unwrap();
    let at = b.resolve("main.tex", &caret).unwrap();
    assert_eq!(b.text("main.tex").unwrap().chars().skip(at).collect::<String>(), "world");
    // A, resolving B's caret in its own copy, finds the same place.
    assert_eq!(a.resolve("main.tex", &caret), Some(at));
}

/// Every place in a text with accents, wide characters and emoji, whatever edits made it, is
/// found again where it was, on the copy that says it and on another one.
#[test]
fn a_sticky_position_is_where_it_was_put_in_any_text() {
    for seed in 1..40 {
        let mut rng = Rng(seed);
        let mut a = Shared::new(1);
        let mut b = Shared::new(2);
        b.apply(&a.put_text("main.tex", "déjà vu, 日本 🙂 naïve")).unwrap();
        for _ in 0..12 {
            let tx = random_edit(&mut rng, a.text("main.tex").unwrap());
            b.apply(&a.edit("main.tex", &tx).unwrap()).unwrap();
            let tx = random_edit(&mut rng, b.text("main.tex").unwrap());
            a.apply(&b.edit("main.tex", &tx).unwrap()).unwrap();
        }
        let text = a.text("main.tex").unwrap().to_owned();
        assert_eq!(b.text("main.tex"), Some(text.as_str()));
        for at in 0..text.chars().count() {
            let caret = a.sticky("main.tex", at).unwrap();
            assert_eq!((a.resolve("main.tex", &caret), b.resolve("main.tex", &caret)), (Some(at), Some(at)), "seed {seed}, in {text:?}");
        }
    }
}

#[test]
fn removing_a_file_reaches_the_others() {
    let mut a = Shared::new(1);
    let mut b = Shared::new(2);
    b.apply(&a.put_text("old.tex", "x")).unwrap();
    let changes = b.apply(&a.remove("old.tex")).unwrap();
    assert_eq!(changes, vec![Change::Removed { path: "old.tex".into() }]);
    assert!(b.text("old.tex").is_none());
}

#[test]
fn copies_with_ids_past_32_bits_still_meet() {
    // yrs cannot place another copy's edits when its id has more than 32 bits; ids are cut to 32.
    let mut host = Shared::new(2398662040231017);
    host.put_text("intro.tex", "Live editing, together.\n");
    let mut guest = Shared::new(6420962057917846);
    let empty = guest.state_vector();
    guest.apply(&host.missing(&empty).unwrap()).unwrap();
    let u1 = host.edit("intro.tex", &Transaction::insert(24, "a0 ")).unwrap();
    let u2 = guest.edit("intro.tex", &Transaction::insert(0, "b0 ")).unwrap();
    guest.apply(&u1).unwrap();
    host.apply(&u2).unwrap();
    assert!(!host.waiting());
    assert_eq!(host.text("intro.tex"), Some("b0 Live editing, together.\na0 "));
    assert_eq!(host.text("intro.tex"), guest.text("intro.tex"));
}

/// Review threads: two replies made at once are both kept, and a thread's passage follows text
/// typed elsewhere at the same time.
#[test]
fn threads_keep_both_replies_and_their_passage_follows_concurrent_typing() {
    use std::collections::BTreeMap;
    let mut a = Shared::new(1);
    let mut b = Shared::new(2);
    let text = "Hello there, world.";
    b.apply(&a.put_text("main.tex", text)).unwrap();
    let start = text.find("world").unwrap();
    let parts = |list: &[(&str, &str)]| list.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect::<BTreeMap<_, _>>();
    let made = a.thread_set("t1", &parts(&[("head", "open"), ("m:1", "first")]), Some(("main.tex", start, start + 5))).unwrap();
    b.apply(&made).unwrap();
    // At once: Ada replies, Bob replies and types before the passage.
    let ua = a.thread_set("t1", &parts(&[("head", "open"), ("m:1", "first"), ("m:2", "Ada's")]), None).unwrap();
    let ub1 = b.thread_set("t1", &parts(&[("head", "open"), ("m:1", "first"), ("m:3", "Bob's")]), None).unwrap();
    let ub2 = b.edit("main.tex", &Transaction::new(vec![Span { start: 0, end: 0, text: "Oh. ".into() }]).unwrap()).unwrap();
    let got = a.apply(&ub1).unwrap();
    assert!(got.contains(&Change::Thread { id: "t1".into() }), "{got:?}");
    a.apply(&ub2).unwrap();
    b.apply(&ua).unwrap();
    let (ta, tb) = (a.thread("t1").unwrap(), b.thread("t1").unwrap());
    assert_eq!(ta, tb);
    assert!(ta.parts.contains_key("m:2") && ta.parts.contains_key("m:3"), "a reply was lost: {ta:?}");
    for s in [&a, &b] {
        let (_, at) = s.thread("t1").unwrap().anchor.unwrap();
        let (s0, e0) = at.unwrap();
        let chars: String = s.text("main.tex").unwrap().chars().skip(s0).take(e0 - s0).collect();
        assert_eq!(chars, "world");
    }
    // Removed on one copy, gone on the other.
    let gone = a.thread_remove("t1").unwrap();
    assert!(b.apply(&gone).unwrap().contains(&Change::Thread { id: "t1".into() }));
    assert!(b.thread("t1").is_none() && b.thread_ids().is_empty());
}

/// Two copies with one file, `ch.tex`.
#[cfg(test)]
fn two() -> (Shared, Shared) {
    let (mut a, mut b) = (Shared::new(1), Shared::new(2));
    b.apply(&a.put_text("ch.tex", "One two.")).unwrap();
    (a, b)
}

/// Each copy gets what the other did meanwhile.
#[cfg(test)]
fn meet(a: &mut Shared, b: &mut Shared) {
    let (for_a, for_b) = (b.missing(&a.state_vector()).unwrap(), a.missing(&b.state_vector()).unwrap());
    a.apply(&for_a).unwrap();
    b.apply(&for_b).unwrap();
    assert_eq!((a.texts(), a.lost(), a.doubled(), a.main()), (b.texts(), b.lost(), b.doubled(), b.main()));
    assert_eq!(a.digest(&Default::default()), b.digest(&Default::default()));
}

#[test]
fn what_is_typed_in_a_file_while_it_is_renamed_goes_with_it() {
    let (mut a, mut b) = two();
    b.apply(&a.set_main("ch.tex")).unwrap();
    let renamed = a.rename("ch.tex", "new.tex").unwrap();
    b.edit("ch.tex", &Transaction::insert(8, " Three.")).unwrap();
    assert_eq!(b.apply(&renamed).unwrap(), vec![Change::Renamed { from: "ch.tex".into(), to: "new.tex".into() }]);
    meet(&mut a, &mut b);
    assert_eq!(a.texts().into_iter().collect::<Vec<_>>(), [("new.tex", "One two. Three.")]);
    assert_eq!(a.main(), Some("new.tex"), "the main document is no longer the renamed file");
}

/// A rename that arrives before an update it follows: the file stays as it was until that comes,
/// rather than being gone for a moment (its tab would close).
#[test]
fn a_rename_that_arrives_early_does_not_take_the_file_away() {
    let (mut a, mut b) = two();
    let first = a.edit("ch.tex", &Transaction::insert(0, "Zero. ")).unwrap();
    let renamed = a.rename("ch.tex", "new.tex").unwrap();
    assert_eq!(b.apply(&renamed).unwrap(), vec![]);
    assert_eq!(b.text("ch.tex"), Some("One two."));
    // Nor when the copy is opened again meanwhile.
    let mut again = Shared::new(3);
    again.apply(&b.snapshot()).unwrap();
    assert_eq!(again.text("ch.tex"), Some("One two."));
    b.apply(&first).unwrap();
    assert_eq!(b.texts(), a.texts());
}

#[test]
fn a_file_deleted_while_someone_types_in_it_is_gone_and_can_be_had_back_once() {
    let (mut a, mut b) = two();
    a.remove("ch.tex");
    b.edit("ch.tex", &Transaction::insert(8, " Three.")).unwrap();
    meet(&mut a, &mut b);
    assert!(a.texts().is_empty(), "deleting did not win: {:?}", a.texts());
    let lost = a.lost()[0].clone();
    assert_eq!((lost.path.as_str(), lost.text.as_str()), ("ch.tex", "One two. Three."));
    // Both have it back at once: one file, not two.
    a.restore(&lost.id).unwrap();
    b.restore(&lost.id).unwrap();
    meet(&mut a, &mut b);
    assert_eq!(a.texts().into_iter().collect::<Vec<_>>(), [("ch.tex", "One two. Three.")]);
    // Deleted by someone who saw all of it, there is nothing to have back.
    a.remove("ch.tex");
    meet(&mut a, &mut b);
    assert!(a.texts().is_empty() && a.lost().is_empty());
}

#[test]
fn two_files_given_one_name_at_once_are_both_kept_and_keep_their_names() {
    let (mut a, mut b) = two();
    a.put_text("n.tex", "Ada's");
    b.put_text("n.tex", "Bob's");
    meet(&mut a, &mut b);
    let mut texts: Vec<&str> = ["n.tex", "n-2.tex"].iter().map(|p| a.text(p).expect("a file is missing")).collect();
    let second = texts[1].to_owned();
    texts.sort_unstable();
    assert_eq!(texts, ["Ada's", "Bob's"]);
    assert_eq!(a.doubled(), [("n.tex".to_owned(), "n-2.tex".to_owned())]);
    // The first goes away: the second does not take its name.
    a.remove("n.tex");
    meet(&mut a, &mut b);
    assert_eq!(b.text("n-2.tex"), Some(second.as_str()));
    assert!(b.text("n.tex").is_none());
}

/// Files renamed, over one another too, deleted, made and typed in on three copies that hear of it
/// late: all end with the same files, and the changes said take each editor there.
#[test]
fn files_renamed_deleted_and_made_at_once_end_the_same_everywhere() {
    const NAMES: &[&str] = &["a.tex", "b.tex", "c.tex", "sub/a.tex"];
    for seed in 1..300 {
        let mut rng = Rng(seed);
        let mut copies = [Shared::new(1), Shared::new(2), Shared::new(3)];
        let mut editors: Vec<std::collections::BTreeMap<String, String>> = vec![Default::default(); 3];
        for step in 0..60 {
            let who = rng.below(3);
            let there: Vec<String> = copies[who].texts().keys().map(|p| (*p).to_owned()).collect();
            let name = NAMES[rng.below(NAMES.len())];
            match (rng.below(6), there.get(rng.below(there.len()))) {
                (0, _) if !there.iter().any(|p| p == name) => {
                    copies[who].put_text(name, &format!("made{step}"));
                }
                (1, Some(from)) if from != name => {
                    copies[who].rename(from, name).unwrap();
                }
                (2, Some(path)) => {
                    copies[who].remove(path);
                }
                (3, Some(path)) => {
                    copies[who].edit(path, &Transaction::insert(0, &format!("t{step} "))).unwrap();
                }
                (4, _) => {
                    if let Some(id) = copies[who].lost().first().map(|l| l.id.clone()) {
                        copies[who].restore(&id).unwrap();
                    }
                }
                _ => {
                    let from = (who + 1 + rng.below(2)) % 3;
                    let update = copies[from].missing(&copies[who].state_vector()).unwrap();
                    let changes = copies[who].apply(&update).unwrap();
                    follow(&mut editors[who], &changes);
                    let texts: Vec<_> = editors[who].iter().map(|(p, t)| (p.as_str(), t.as_str())).collect();
                    assert_eq!(texts, copies[who].texts().into_iter().collect::<Vec<_>>(), "copy {who}'s editor, seed {seed}");
                }
            }
            // This copy's own doing is in its editor already.
            editors[who] = copies[who].texts().into_iter().map(|(p, t)| (p.to_owned(), t.to_owned())).collect::<std::collections::BTreeMap<_, _>>();
        }
        for (to, from) in [(0, 1), (0, 2), (1, 0), (2, 0)] {
            let update = copies[from].missing(&copies[to].state_vector()).unwrap();
            let changes = copies[to].apply(&update).unwrap();
            follow(&mut editors[to], &changes);
        }
        for i in 0..3 {
            let texts: std::collections::BTreeMap<String, String> =
                copies[i].texts().into_iter().map(|(p, t)| (p.to_owned(), t.to_owned())).collect();
            assert_eq!(editors[i], texts, "copy {i}'s editor, seed {seed}");
            assert_eq!((copies[i].texts(), copies[i].lost()), (copies[0].texts(), copies[0].lost()), "copy {i}, seed {seed}");
        }
    }
}
