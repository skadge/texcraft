use super::*;

#[test]
fn a_video_plays_in_time_to_its_last_picture_which_stays() {
    for name in FILES {
        let player = open(name, Options { play: true, ..Options::default() });
        let mut seen = Vec::new();
        until(&player, name, |p| {
            if let Some(at) = shown(p) {
                let now = p.status().position;
                assert!(at <= now + 1.0 / RATE, "{name}: the picture of {at} is early at {now}");
                if seen.last() != Some(&at) {
                    seen.push(at);
                }
            }
            phase(p) == Phase::Ended
        });
        assert!(seen.is_sorted(), "{name}: {seen:?}");
        assert!(seen.len() > 3, "{name}: {seen:?}");
        assert_eq!(shown(&player), Some((PICTURES - 1.0) / RATE), "{name}");
        assert_eq!(player.next_in(), None, "{name}: nothing more to wait for");
        // Played again, it starts over.
        player.set_playing(true);
        until(&player, name, |p| shown(p).is_some_and(|at| at < 1.0));
    }
}

#[test]
fn a_paused_video_shows_the_picture_it_is_moved_to() {
    for name in FILES {
        let player = open(name, Options::default());
        until(&player, name, |p| shown(p) == Some(0.0));
        assert_eq!(phase(&player), Phase::Paused);
        // Not on key pictures only, and backwards too.
        for picture in [27.0, 13.0, 39.0, 5.0] {
            let at = picture / RATE;
            player.seek(at + 0.01);
            until(&player, name, |p| shown(p) == Some(at));
            assert_eq!(phase(&player), Phase::Paused);
        }
    }
}

#[test]
fn only_the_part_asked_for_plays_and_repeats() {
    let part = Options { play: true, repeat: true, start: Some(0.65), stop: Some(0.95), ..Options::default() };
    for name in FILES {
        let player = open(name, part);
        let (mut last, mut again) = (0.0, 0);
        until(&player, name, |p| {
            if let Some(at) = shown(p) {
                assert!((0.6..0.95).contains(&at), "{name}: {at}");
                if at < last {
                    again += 1;
                }
                last = at;
            }
            again > 2
        });
        let status = player.status();
        assert_eq!(status.phase, Phase::Playing);
        assert!(status.length.is_some_and(|l| status.position <= l && l < 0.4), "{status:?}");
    }
}

#[test]
fn a_video_whose_pixels_are_not_square_keeps_its_shape() {
    let file = std::fs::read(fixture("silent.mp4")).unwrap();
    let at = file.windows(4).position(|w| w == b"pasp").unwrap() + 4;
    let aspect = |wide: u32, high: u32| {
        let mut file = file.clone();
        file[at..at + 4].copy_from_slice(&wide.to_be_bytes());
        file[at + 4..at + 8].copy_from_slice(&high.to_be_bytes());
        let source = Source::Load(Box::new(move || Some(file)));
        let player = Player::open_to(source, Options::default(), Nowhere, || {});
        until(&player, "the first picture", |p| p.frame().is_some());
        player.frame().unwrap().aspect
    };
    let square = aspect(1, 1);
    assert!((aspect(4, 3) / square - 4.0 / 3.0).abs() < 0.01, "wider pixels make a wider picture");
    assert!((aspect(0, 0) / square - 1.0).abs() < 0.01, "a shape that means nothing is passed over");
}
