use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use texcraft_video::Sound;

use super::*;

/// What a device that plays in real time heard: for each block, the position it is heard at and
/// its loudest sample's place.
#[derive(Clone, Default)]
struct Heard {
    player: Arc<OnceLock<std::sync::Weak<Player>>>,
    /// The positions at which something was heard.
    loud: Arc<Mutex<Vec<f64>>>,
    blocks: Arc<Mutex<usize>>,
    rate: Option<u32>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Device(Arc<()>);

impl Speakers for Heard {
    fn rate(&self, rate: u32) -> u32 {
        self.rate.unwrap_or(rate)
    }

    fn open(&self, rate: u32, mut fill: Fill) -> Result<Box<dyn Any>, String> {
        const LATENCY: f64 = 0.06;
        let its = self.clone();
        let device = Device(Arc::new(()));
        let open = Arc::downgrade(&device.0);
        std::thread::spawn(move || {
            let (begun, mut given) = (Instant::now(), 0.0);
            let mut block = vec![[0.0; 2]; rate as usize / 100];
            while open.upgrade().is_some() {
                fill(&mut block, LATENCY);
                *lock(&its.blocks) += 1;
                let player = its.player.get().and_then(std::sync::Weak::upgrade);
                if let (Some(player), Some(at)) = (player, block.iter().position(|s| s[0].abs() > 0.05)) {
                    lock(&its.loud).push(player.status().position + LATENCY + at as f64 / f64::from(rate));
                }
                given += 0.01;
                std::thread::sleep(Duration::try_from_secs_f64(given - begun.elapsed().as_secs_f64()).unwrap_or_default());
            }
        });
        Ok(Box::new(device))
    }
}

fn open_heard(name: &str, options: Options, rate: Option<u32>) -> (Arc<Player>, Heard) {
    let heard = Heard { rate, ..Heard::default() };
    let player = Arc::new(Player::open_to(Source::File(fixture(name)), options, heard.clone(), || {}));
    let _ = heard.player.set(Arc::downgrade(&player));
    (player, heard)
}

#[test]
fn the_sound_is_heard_with_its_pictures_at_any_device_rate() {
    for (name, rate) in [("grey.mp4", None), ("grey.webm", None), ("grey.mp4", Some(44_100))] {
        let (player, heard) = open_heard(name, Options { play: true, ..Options::default() }, rate);
        until(&player, name, |p| phase(p) == Phase::Ended);
        let loud = lock(&heard.loud).clone();
        let first = *loud.first().unwrap_or_else(|| panic!("{name}: nothing heard"));
        assert!((first - 1.0).abs() < 0.12, "{name} at {rate:?}: the tone of 1 s is heard at {first}");
        assert!(loud.len() > 20, "{name} at {rate:?}: {loud:?}");
        assert_eq!(player.status().sound, Sound::On);
    }
}

#[test]
fn a_muted_video_opens_no_device_until_it_is_unmuted() {
    let (player, heard) = open_heard("grey.mp4", Options { play: true, muted: true, repeat: true, ..Options::default() }, None);
    until(&player, "plays", |p| p.status().position > 1.2);
    assert_eq!(*lock(&heard.blocks), 0);
    assert_eq!(player.status().sound, Sound::Muted);
    player.set_muted(false);
    until(&player, "unmuted", |_| !lock(&heard.loud).is_empty());
    // Heard where the tone is, not from where it was muted.
    let first = lock(&heard.loud)[0].rem_euclid(2.0);
    assert!((0.9..2.0).contains(&first), "{first}");
}

#[test]
fn a_video_plays_without_a_sound_device_and_says_so() {
    let player = open("grey.mp4", Options { play: true, ..Options::default() });
    until(&player, "plays", |p| phase(p) == Phase::Ended);
    assert_eq!(player.status().sound, Sound::Unavailable("no device".to_owned()));
}
