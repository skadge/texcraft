//! The browser's player, which plays nothing and says so.

use std::sync::Arc;
use std::time::Duration;

use crate::{Frame, Options, Phase, Problem, Sound, Source, Status};

pub struct Player;

impl Player {
    pub fn open(_: Source, _: Options, _: impl Fn() + Send + Sync + 'static) -> Self {
        Self
    }

    pub fn frame(&self) -> Option<Arc<Frame>> {
        None
    }

    pub fn next_in(&self) -> Option<Duration> {
        None
    }

    pub fn status(&self) -> Status {
        Status { phase: Phase::Failed(Problem::InBrowser), position: 0.0, length: None, sound: Sound::None, dropped: 0 }
    }

    pub fn set_playing(&self, _: bool) {}

    pub fn seek(&self, _: f64) {}

    pub fn set_muted(&self, _: bool) {}
}
