use texcraft_video::Problem;

use super::*;

fn play(bytes: Vec<u8>) -> Player {
    Player::open_to(Source::Load(Box::new(move || Some(bytes))), Options { play: true, ..Options::default() }, Nowhere, || {})
}

/// What becomes of it: a problem, or none when it plays.
fn outcome(player: &Player) -> Option<Problem> {
    until(player, "a broken file", |p| matches!(phase(p), Phase::Ended | Phase::Failed(_)) || p.status().position > 0.5);
    match phase(player) {
        Phase::Failed(problem) => Some(problem),
        _ => None,
    }
}

#[test]
fn what_does_not_play_says_why() {
    let missing = open("none.mp4", Options::default());
    until(&missing, "missing", |p| phase(p) == Phase::Failed(Problem::Missing));
    assert_eq!(outcome(&play(b"#!/bin/sh\necho no video\n".to_vec())), Some(Problem::NotAVideo));
    assert_eq!(outcome(&play(Vec::new())), Some(Problem::NotAVideo));
    assert!(matches!(outcome(&play(b"RIFF\0\0\0\0AVI LIST".to_vec())), Some(Problem::Unsupported(what)) if what == "AVI"));
}

/// Damaged files of either kind: cut short, and with bytes changed all over. Some still play; none
/// may hang, or stop on an error of ours.
#[test]
fn damaged_files_play_or_fail_in_words() {
    for name in FILES {
        let whole = std::fs::read(fixture(name)).unwrap();
        let cut = (1..8).map(|i| whole[..whole.len() * i / 8].to_vec());
        let changed = (0..60).map(|seed: usize| {
            let mut bytes = whole.clone();
            for k in 0..4 {
                let at = (seed * 7919 + k * 104_729) % bytes.len();
                bytes[at] = bytes[at].wrapping_add((seed * 37 + k * 91) as u8 | 1);
            }
            bytes
        });
        let files: Vec<Vec<u8>> = cut.chain(changed).collect();
        for some in files.chunks(12) {
            let players: Vec<Player> = some.iter().map(|bytes| play(bytes.clone())).collect();
            for player in &players {
                let outcome = outcome(player);
                assert!(!matches!(outcome, Some(Problem::Internal(_))), "{name}: {outcome:?}");
            }
        }
    }
}
