//! Plays a video of a slide: [`Player`] takes a file (or bytes from inside a PDF) and gives the
//! picture due now, while its sound goes to the system's output. Nothing here draws or knows a
//! user interface, and no program is started and nothing fetched.
//!
//! - **Files:** MP4, MOV and M4V, WebM and Matroska, told by their contents and not their name
//!   ([`movie`]), through craft-libs' demuxers and decoders: H.264, HEVC (with its feature, off in TeXCraft), VP8, VP9 and AV1, with
//!   AAC, MP3, Opus, Vorbis or PCM sound.
//! - **Threads:** one decodes pictures ahead ([`pictures`]), one the sound ([`audio`]); the caller's
//!   never waits for either. Both keep a bounded number ahead ([`FRAMES_AHEAD`], [`SOUND_AHEAD`]),
//!   and a panic in them ends the video with a message.
//! - **Time:** the sound's, when it is heard, else the computer's clock ([`state`]). Pictures that
//!   come too late are dropped, so a slow computer shows fewer of them and stays in time.
//!
//! In the browser nothing plays yet: [`Player`] is one that says so.

// Files and PDFs are not to be trusted.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable))]

mod kind;

#[cfg(target_arch = "wasm32")]
mod browser;

#[cfg(not(target_arch = "wasm32"))]
mod audio;
#[cfg(not(target_arch = "wasm32"))]
mod movie;
#[cfg(not(target_arch = "wasm32"))]
mod pictures;
#[cfg(not(target_arch = "wasm32"))]
mod player;
#[cfg(not(target_arch = "wasm32"))]
mod sound;
#[cfg(not(target_arch = "wasm32"))]
mod state;

use std::path::PathBuf;

#[cfg(target_arch = "wasm32")]
pub use browser::Player;
pub use kind::is_video;
#[cfg(not(target_arch = "wasm32"))]
pub use player::Player;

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
    /// This build plays none.
    #[error("videos do not play in the browser")]
    InBrowser,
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

/// Where a video is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// Its file is being read, or its first picture decoded.
    Opening,
    Playing,
    Paused,
    /// Played to its end; its last picture stays.
    Ended,
    Failed(Problem),
}

/// What is heard of a video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// It has none, or that is not known yet.
    None,
    On,
    Muted,
    /// It has sound that cannot be decoded or has no device to go to; the pictures play.
    Unavailable(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub phase: Phase,
    /// Seconds into the part played.
    pub position: f64,
    /// The length of the part played, once the file is read.
    pub length: Option<f64>,
    pub sound: Sound,
    /// Pictures left out because the computer was too slow.
    pub dropped: u64,
}
