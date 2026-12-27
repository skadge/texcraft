//! What the caller, the decoding threads and the sound device share: the clock, the pictures and
//! the sound waiting for their time, and what goes wrong.
//!
//! Positions are seconds on a line that starts at 0 with the part played and goes on through its
//! repeats, so a repeat needs no seek: what comes next is already waiting.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::movie::Movie;
use crate::{FRAMES_AHEAD, Frame, Options, Problem, SOUND_AHEAD};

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

/// How far the sound may be from the clock before it jumps to it; closer, the clock follows it.
const APART: f64 = 0.04;
/// How long a clock waits for a sound device that was opened and asks for nothing.
const PATIENCE: Duration = Duration::from_secs(1);
/// The sound needed before the clock starts.
const SOUND_READY: f64 = 0.1;

pub struct State {
    pub options: Options,
    /// The part played, in the file's seconds; none until it is read.
    pub part: Option<(f64, f64)>,
    playing: bool,
    ended: bool,
    /// The position at `since`, or now when the clock stands.
    base: f64,
    since: Option<Instant>,
    /// When everything was ready for the clock but the sound device's first request.
    ready: Option<Instant>,
    /// Counts the seeks: what was decoded for an earlier one is thrown away.
    pub epoch: u64,
    frames: VecDeque<(f64, Arc<Frame>)>,
    shown: Option<Arc<Frame>>,
    /// The first picture since a seek is shown at once.
    fresh: bool,
    pub frames_done: bool,
    /// Stereo sound from position `sound_at` on.
    sound: VecDeque<[f32; 2]>,
    sound_at: f64,
    sound_rate: f64,
    pub sound_done: bool,
    /// The file has sound the threads can decode.
    has_sound: bool,
    pub no_sound: Option<String>,
    problem: Option<Problem>,
    dropped: u64,
    pub quit: bool,
}

pub struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

/// Runs `work` on a thread; its error, or a panic, ends the video with a message.
pub fn start(name: &str, shared: &Arc<Shared>, work: impl FnOnce() -> Result<(), Problem> + Send + 'static) {
    let its = Arc::clone(shared);
    let thread = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
        let outcome = catch_unwind(AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err(Problem::Internal("the video player stopped on an internal error".to_owned())));
        if let Err(problem) = outcome {
            its.fail(problem);
        }
    });
    if let Err(e) = thread {
        shared.fail(Problem::Internal(e.to_string()));
    }
}

impl State {
    pub fn position(&self, now: Instant) -> f64 {
        self.base + self.since.map_or(0.0, |s| now.saturating_duration_since(s).as_secs_f64())
    }

    pub fn length(&self) -> Option<f64> {
        self.part.map(|(a, b)| b - a)
    }

    /// The position the threads decode from after a seek.
    pub fn from(&self) -> f64 {
        self.base
    }

    /// Whether a sound device is wanted now.
    pub fn wants_device(&self) -> bool {
        self.playing && !self.options.muted && self.has_sound && self.problem.is_none()
    }

    pub fn sound_full(&self) -> bool {
        self.sound.len() as f64 >= SOUND_AHEAD * self.sound_rate.max(1.0)
    }

    fn stop_clock(&mut self, now: Instant) {
        self.base = self.position(now).max(0.0);
        self.since = None;
        self.ready = None;
    }

    /// Starts the clock when there is something to play, and stops it at the end.
    fn tick(&mut self, now: Instant) {
        let Some(length) = self.length() else { return };
        if self.playing && self.since.is_none() {
            let pictures = self.frames_done || self.frames.len() >= FRAMES_AHEAD / 2;
            let sound = !self.has_sound || self.sound_done || self.sound.len() as f64 >= SOUND_READY * self.sound_rate;
            if pictures && sound {
                let since = *self.ready.get_or_insert(now);
                // With a device, its first request starts the clock (see `fill`).
                let device = self.wants_device() && self.no_sound.is_none();
                if !device || now.saturating_duration_since(since) > PATIENCE {
                    self.since = Some(now);
                }
            }
        }
        if !self.options.repeat && self.playing && self.position(now) >= length {
            self.playing = false;
            self.ended = true;
            self.base = length;
            self.since = None;
            self.ready = None;
        }
        let at = self.position(now);
        while self.frames.front().is_some_and(|(t, _)| self.fresh || *t <= at + 1e-3) {
            self.shown = self.frames.pop_front().map(|(_, f)| f);
            self.fresh = false;
        }
        // Sound nobody asked for in time.
        while self.sound_rate > 0.0 && self.sound_at < at - SOUND_READY && self.sound.pop_front().is_some() {
            self.sound_at += 1.0 / self.sound_rate;
        }
    }

    fn restart(&mut self, at: f64) {
        self.base = at;
        self.since = None;
        self.ready = None;
        self.ended = false;
        self.epoch += 1;
        self.frames.clear();
        self.frames_done = false;
        self.fresh = true;
        self.sound.clear();
        self.sound_at = at;
        self.sound_done = false;
    }
}

impl Shared {
    pub fn new(options: Options, wake: Box<dyn Fn() + Send + Sync>) -> Self {
        let state = State {
            options,
            part: None,
            playing: options.play,
            ended: false,
            base: 0.0,
            since: None,
            ready: None,
            epoch: 0,
            frames: VecDeque::new(),
            shown: None,
            fresh: true,
            frames_done: false,
            sound: VecDeque::new(),
            sound_at: 0.0,
            sound_rate: 0.0,
            sound_done: false,
            has_sound: false,
            no_sound: None,
            problem: None,
            dropped: 0,
            quit: false,
        };
        Self { state: Mutex::new(state), changed: Condvar::new(), wake }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The file is read: its part to play is known. `false` when nobody waits for it any more.
    pub fn opened(&self, movie: &Movie) -> bool {
        let mut s = self.lock();
        let end = s.options.stop.filter(|b| *b > 0.0).map_or(movie.end, |b| b.min(movie.end));
        let start = s.options.start.filter(|a| *a > 0.0 && *a < end).unwrap_or(0.0);
        let length = (end - start).max(0.001);
        s.part = Some((start, start + length));
        s.base = s.base.clamp(0.0, length);
        s.sound_at = s.base;
        s.has_sound = movie.sound.is_some();
        let quit = s.quit;
        drop(s);
        (self.wake)();
        !quit
    }

    pub fn fail(&self, problem: Problem) {
        log::warn!("a video does not play: {problem}");
        let mut s = self.lock();
        s.stop_clock(Instant::now());
        s.playing = false;
        s.problem.get_or_insert(problem);
        s.quit = true;
        drop(s);
        self.changed.notify_all();
        (self.wake)();
    }

    pub fn quit(&self) {
        self.lock().quit = true;
        self.changed.notify_all();
    }

    /// The sound cannot be heard; the pictures go on without it.
    pub fn without_sound(&self, why: String, decodes: bool) {
        log::warn!("a video plays without its sound: {why}");
        let mut s = self.lock();
        s.no_sound = Some(why);
        s.has_sound &= decodes;
        drop(s);
        (self.wake)();
    }

    /// Waits until `ready` gives something, looking again at least every `every`; `None` when the
    /// player is gone.
    pub fn wait<T>(&self, every: Duration, mut ready: impl FnMut(&mut State) -> Option<T>) -> Option<T> {
        let mut s = self.lock();
        loop {
            if s.quit {
                return None;
            }
            s.tick(Instant::now());
            if let Some(t) = ready(&mut s) {
                return Some(t);
            }
            s = self.changed.wait_timeout(s, every).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Whether there is room for another picture; the epoch must still be `epoch`.
    pub fn room_for_frame(&self, epoch: u64) -> Option<bool> {
        self.wait(Duration::from_millis(100), |s| if s.epoch != epoch { Some(false) } else { (s.frames.len() < FRAMES_AHEAD).then_some(true) })
    }

    pub fn push_frame(&self, epoch: u64, at: f64, frame: Frame) {
        let mut s = self.lock();
        if s.epoch != epoch {
            return;
        }
        let waited = s.frames.is_empty();
        s.frames.push_back((at, Arc::new(frame)));
        s.tick(Instant::now());
        drop(s);
        if waited {
            (self.wake)();
        }
    }

    pub fn frames_done(&self, epoch: u64) {
        let mut s = self.lock();
        if s.epoch == epoch {
            s.frames_done = true;
        }
        drop(s);
        self.changed.notify_all();
        (self.wake)();
    }

    pub fn drop_frame(&self) {
        self.lock().dropped += 1;
    }

    /// Adds sound at `rate`, after what is there already.
    pub fn push_sound(&self, epoch: u64, rate: u32, samples: &[[f32; 2]]) {
        let mut s = self.lock();
        if s.epoch == epoch {
            s.sound_rate = f64::from(rate);
            s.sound.extend(samples);
        }
    }

    /// The device asks for `out` (stereo), which is heard `latency` seconds from now.
    pub fn fill(&self, out: &mut [[f32; 2]], latency: f64) {
        out.fill([0.0; 2]);
        let now = Instant::now();
        let mut s = self.lock();
        s.tick(now);
        if !s.playing || s.sound_rate <= 0.0 || s.sound.is_empty() {
            return;
        }
        if s.since.is_none() {
            if s.ready.is_none() {
                return;
            }
            // The clock starts with the sound: its first sample is heard `latency` from now.
            s.base = s.sound_at - latency;
            s.since = Some(now);
        }
        let apart = s.sound_at - latency - s.position(now);
        let mut skip = 0;
        if apart.abs() <= APART {
            // Two clocks never run alike: this one follows the device's, too slowly to be seen.
            s.base += apart * 0.05;
        } else if apart > 0.0 {
            skip = (apart * s.sound_rate) as usize;
        } else {
            let late = ((-apart * s.sound_rate) as usize).min(s.sound.len());
            s.sound.drain(..late);
            s.sound_at += late as f64 / s.sound_rate;
        }
        let wanted = out.get_mut(skip..).unwrap_or_default();
        let n = wanted.len().min(s.sound.len());
        let muted = s.options.muted;
        for (to, from) in wanted.iter_mut().zip(s.sound.drain(..n)) {
            if !muted {
                *to = from;
            }
        }
        s.sound_at += n as f64 / s.sound_rate;
        drop(s);
        self.changed.notify_all();
    }

    pub fn frame(&self, now: Instant) -> Option<Arc<Frame>> {
        let mut s = self.lock();
        s.tick(now);
        let shown = s.shown.clone();
        drop(s);
        self.changed.notify_all();
        shown
    }

    pub fn next_in(&self, now: Instant) -> Option<Duration> {
        let mut s = self.lock();
        s.tick(now);
        if !s.playing || s.problem.is_some() {
            return None;
        }
        let soon = Duration::from_millis(20);
        // The clock has not started, or the pictures are late: look again soon.
        if s.since.is_none() {
            return Some(soon);
        }
        let at = s.position(now);
        let next = s.frames.front().map(|(t, _)| *t).or_else(|| s.length().filter(|_| s.frames_done));
        Some(next.and_then(|t| Duration::try_from_secs_f64(t - at).ok()).unwrap_or(soon).min(Duration::from_millis(250)))
    }

    pub fn status(&self, now: Instant) -> Status {
        let mut s = self.lock();
        s.tick(now);
        let length = s.length();
        let at = s.position(now).max(0.0);
        let phase = if let Some(p) = &s.problem {
            Phase::Failed(p.clone())
        } else if s.shown.is_none() {
            Phase::Opening
        } else if s.ended {
            Phase::Ended
        } else if s.playing {
            Phase::Playing
        } else {
            Phase::Paused
        };
        let sound = match (&s.no_sound, s.has_sound) {
            (Some(why), _) => Sound::Unavailable(why.clone()),
            (None, false) => Sound::None,
            (None, true) if s.options.muted => Sound::Muted,
            (None, true) => Sound::On,
        };
        let position = match length {
            Some(l) if s.options.repeat => at.rem_euclid(l),
            Some(l) => at.min(l),
            None => at,
        };
        Status { phase, position, length, sound, dropped: s.dropped }
    }

    pub fn set_playing(&self, on: bool, now: Instant) {
        let mut s = self.lock();
        s.tick(now);
        if on && s.ended {
            s.restart(0.0);
        }
        if !on {
            s.stop_clock(now);
        }
        s.playing = on;
        drop(s);
        self.changed.notify_all();
        (self.wake)();
    }

    pub fn seek(&self, seconds: f64, now: Instant) {
        let mut s = self.lock();
        s.tick(now);
        let seconds = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
        // Just before the end, so that there is a picture to show.
        let at = s.length().map_or(seconds, |l| seconds.min((l - 0.05).max(0.0)));
        s.restart(at);
        drop(s);
        self.changed.notify_all();
        (self.wake)();
    }

    pub fn set_muted(&self, on: bool) {
        self.lock().options.muted = on;
        self.changed.notify_all();
        (self.wake)();
    }
}
