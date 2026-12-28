//! Integration tests for texcraft-video, on the videos `tests/fixtures/make.sh` makes: the grey of
//! a picture tells its time, and the sound is a tone from one second on.

mod broken;
mod playing;
mod sound;

use std::any::Any;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use texcraft_video::{Fill, Options, Phase, Player, Source, Speakers};

/// The pictures of the fixtures, and their number a second.
const PICTURES: f64 = 40.0;
const RATE: f64 = 20.0;
const FILES: [&str; 2] = ["grey.mp4", "grey.webm"];

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)
}

/// No sound device: these tests never make a sound.
struct Nowhere;

impl Speakers for Nowhere {
    fn rate(&self, rate: u32) -> u32 {
        rate
    }

    fn open(&self, _: u32, _: Fill) -> Result<Box<dyn Any>, String> {
        Err("no device".to_owned())
    }
}

fn open(name: &str, options: Options) -> Player {
    Player::open_to(Source::File(fixture(name)), options, Nowhere, || {})
}

/// Looks at `player` until `done`, for as long as a busy machine may need.
fn until(player: &Player, what: &str, mut done: impl FnMut(&Player) -> bool) {
    let begun = Instant::now();
    while !done(player) {
        assert!(begun.elapsed() < Duration::from_secs(60), "{what}: {:?}", player.status());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The time of the picture shown, in the file, by its grey (40 for the first, 4 more for each
/// next one, in video levels of 16 to 235).
fn shown(player: &Player) -> Option<f64> {
    let frame = player.frame()?;
    let middle = (frame.width * (frame.height / 2) + frame.width / 2) as usize * 4;
    let grey = f64::from(frame.rgba[middle]) * 219.0 / 255.0 + 16.0;
    Some(((grey - 40.0) / 4.0).round() / RATE)
}

fn phase(player: &Player) -> Phase {
    player.status().phase
}
