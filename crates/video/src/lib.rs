//! Plays a video of a slide: [`Player`] takes a file (or bytes from inside a PDF) and gives the
//! picture due now, while its sound goes to the system's output. Nothing here draws or knows a
//! user interface, and no program is started and nothing fetched.
//!
//! - **Files:** MP4, MOV and M4V, WebM and Matroska, told by their contents and not their name
//!   ([`movie`]), through craft-libs' demuxers and decoders: H.264, HEVC, VP8, VP9 and AV1, with
//!   AAC, MP3, Opus, Vorbis or PCM sound.
//! - **Threads:** one decodes pictures ahead ([`pictures`]), one the sound ([`audio`]); the caller's
//!   never waits for either. Both keep a bounded number ahead ([`FRAMES_AHEAD`], [`SOUND_AHEAD`]),
//!   and a panic in them ends the video with a message.
//! - **Time:** the sound's, when it is heard, else the computer's clock ([`state`]). Pictures that
//!   come too late are dropped, so a slow computer shows fewer of them and stays in time.

// Files and PDFs are not to be trusted.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]
#![cfg(not(target_arch = "wasm32"))]

mod audio;
mod movie;
mod pictures;
mod sound;
mod state;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use movie::looks_like_a_video;
use state::Shared;
pub use state::{Phase, Sound, Status};

/// The pictures decoded ahead, and the seconds of sound.
pub const FRAMES_AHEAD: usize = 6;
pub const SOUND_AHEAD: f64 = 0.5;

/// Fills a block of stereo sound that is heard in so many seconds.
pub type Fill = Box<dyn FnMut(&mut [[f32; 2]], f64) + Send>;

/// Where sound goes: the system's output ([`Player::open`]), or a test's.
pub trait Speakers: Send {
    /// The rate to give the sound at, for a track at `rate` Hz.
    fn rate(&self, rate: u32) -> u32;
    /// Asks `fill` for sound at `rate` until what it returns is dropped; else why it cannot.
    fn open(&self, rate: u32, fill: Fill) -> Result<Box<dyn std::any::Any>, String>;
}

/// What to play.
pub enum Source {
    File(PathBuf),
    /// Bytes got on the player's thread (a file taken out of a PDF); `None` when they cannot be.
    Load(Box<dyn FnOnce() -> Option<Vec<u8>> + Send>),
}

/// How to play it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Options {
    /// Plays as soon as it is read.
    pub play: bool,
    pub repeat: bool,
    pub muted: bool,
    /// The part played, in seconds.
    pub start: Option<f64>,
    pub stop: Option<f64>,
}

/// Why a video does not play.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("the file is not there")]
    Missing,
    #[error("the file could not be read: {0}")]
    Unreadable(String),
    #[error("it is not a video")]
    NotAVideo,
    /// The container or the codec, by its name.
    #[error("{0} is not supported")]
    Unsupported(String),
    #[error("it is damaged: {0}")]
    Damaged(String),
    #[error("its pictures are too large ({0} × {1})")]
    TooLarge(u32, u32),
    #[error("{0}")]
    Internal(String),
}

/// A picture, opaque RGBA row by row.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// Width over height as shown: its pixels need not be square.
    pub aspect: f32,
}

/// A video being read, played or paused. Dropping it ends its threads and its sound.
pub struct Player {
    shared: Arc<Shared>,
}

impl Player {
    /// Reads `source` on a thread of its own. `wake` is called, from any thread, when something
    /// changed that a waiting interface should show.
    pub fn open(source: Source, options: Options, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::open_to(source, options, sound::System, wake)
    }

    /// [`Player::open`] with its sound to `speakers`.
    pub fn open_to(source: Source, options: Options, speakers: impl Speakers + 'static, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shared = Arc::new(Shared::new(options, Box::new(wake)));
        let its = Arc::clone(&shared);
        state::start("texcraft-video", &shared, move || {
            let movie = Arc::new(movie::Movie::open(source)?);
            if !its.opened(&movie) {
                return Ok(());
            }
            if movie.sound.is_some() {
                let (sounds, sounding) = (Arc::clone(&its), Arc::clone(&movie));
                state::start("texcraft-video-sound", &its, move || {
                    audio::run(&sounds, &sounding, &speakers);
                    Ok(())
                });
            }
            pictures::run(&its, &movie)
        });
        Self { shared }
    }

    /// The picture to show now: the last one due, also once paused or ended.
    pub fn frame(&self) -> Option<Arc<Frame>> {
        self.shared.frame(Instant::now())
    }

    /// When the next picture is due, while playing: when to ask for it.
    pub fn next_in(&self) -> Option<Duration> {
        self.shared.next_in(Instant::now())
    }

    pub fn status(&self) -> Status {
        self.shared.status(Instant::now())
    }

    /// Plays or pauses; one that ended plays again from its start.
    pub fn set_playing(&self, on: bool) {
        self.shared.set_playing(on, Instant::now());
    }

    /// Goes to `seconds` from the start of the part played, playing or paused as it was.
    pub fn seek(&self, seconds: f64) {
        self.shared.seek(seconds, Instant::now());
    }

    pub fn set_muted(&self, on: bool) {
        self.shared.set_muted(on);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.quit();
    }
}
