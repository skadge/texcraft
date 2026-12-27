//! The player: starts the threads, and passes on what the caller asks.

use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::state::{self, Shared};
use crate::{Frame, Options, Source, Speakers, Status, audio, movie, pictures, sound};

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
