//! How far the browser's typesetting engine is in loading (#192): its worker started, retex's
//! module downloading (bytes received, of how many when known), compiled, the files of earlier
//! visits read back, then ready; or why it could not load. The editor shows it while it lasts,
//! and offers to reload the page when loading stalls ([`Loading::offer_reload`]).
//!
//! The worker says each step ([`crate::web_engine`], `{type: "engine", ...}`); this is the
//! editor's account of them, apart from the browser so that it is tested natively. Times are
//! seconds on any clock that only goes forward.

/// After this many seconds without the engine ready, a reload is offered, if loading has also
/// stalled ([`STALLED_SECS`]): a download that still moves is left to end.
pub const RELOAD_AFTER_SECS: f64 = 20.0;

/// Seconds without news from the loading engine (no bytes, no step) that count as stalled.
pub const STALLED_SECS: f64 = 10.0;

/// Where loading is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Load {
    /// Nothing has asked for the engine yet.
    Idle,
    /// Asked for; the worker has said nothing of the engine yet (it is starting).
    Starting,
    /// retex's module is downloading: the bytes received, of `total` when the size is known.
    Downloading { received: u64, total: Option<u64> },
    /// Downloaded: being compiled, then the files of earlier visits read back.
    Preparing,
    /// Loaded: builds can run.
    Ready,
    /// It could not load: why.
    Failed(String),
}

/// What the editor shows of loading at a moment ([`Loading::shown`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub load: Load,
    /// The share of the download that arrived, when its size is known.
    pub share: Option<f32>,
    /// Whether to offer reloading the page ([`Loading::offer_reload`]).
    pub offer_reload: bool,
}

/// The loading engine as the editor follows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Loading {
    load: Load,
    /// When the engine was asked for.
    asked: f64,
    /// When the worker last said something of loading.
    news: f64,
    /// The module's size, when the page knows it (the download may not say it: a compressed
    /// response gives the compressed size only).
    expected: Option<u64>,
}

impl Default for Loading {
    fn default() -> Loading {
        Loading { load: Load::Idle, asked: 0.0, news: 0.0, expected: None }
    }
}

impl Loading {
    /// Where loading is.
    pub fn load(&self) -> &Load {
        &self.load
    }

    /// The module is known to be `bytes` long, for a download that does not say its size.
    pub fn expect(&mut self, bytes: Option<u64>) {
        self.expected = bytes.filter(|b| *b > 0);
    }

    /// Something needs the engine at `now` (the warm-up or a build was sent): the wait starts,
    /// unless it already did or the engine is there.
    pub fn asked(&mut self, now: f64) {
        if self.load == Load::Idle {
            self.load = Load::Starting;
            self.asked = now;
            self.news = now;
        }
    }

    /// A new worker replaces the old one at `now`: the engine loads again in it.
    pub fn restarted(&mut self, now: f64) {
        *self = Loading { expected: self.expected, ..Loading::default() };
        self.asked(now);
    }

    /// `received` bytes of the module have arrived, of `total` when the download says it.
    pub fn downloading(&mut self, received: u64, total: Option<u64>, now: f64) {
        if self.finished() {
            return;
        }
        // News from a worker not known to be asked yet (a build sent before the warm-up).
        self.asked(now);
        let total = total.filter(|t| *t > 0).or(self.expected).filter(|t| *t >= received);
        self.load = Load::Downloading { received, total };
        self.news = now;
    }

    /// The module arrived and is being made ready (compiled, earlier files read back), or a step
    /// of that went on.
    pub fn preparing(&mut self, now: f64) {
        if self.finished() {
            return;
        }
        // News from a worker not known to be asked yet (a build sent before the warm-up).
        self.asked(now);
        self.load = Load::Preparing;
        self.news = now;
    }

    /// The engine is loaded.
    pub fn ready(&mut self) {
        self.load = Load::Ready;
    }

    /// The engine could not load: `why`.
    pub fn failed(&mut self, why: &str) {
        if self.load != Load::Ready {
            self.load = Load::Failed(why.to_owned());
        }
    }

    /// The share of the download that arrived, from 0 to 1, when its size is known.
    pub fn share(&self) -> Option<f32> {
        match self.load {
            Load::Downloading { received, total: Some(total) } if total > 0 => Some((received as f64 / total as f64).clamp(0.0, 1.0) as f32),
            _ => None,
        }
    }

    /// Whether the engine is on its way: asked for, and neither loaded nor failed.
    pub fn loading(&self) -> bool {
        matches!(self.load, Load::Starting | Load::Downloading { .. } | Load::Preparing)
    }

    /// Whether to offer reloading the page at `now`: the engine could not load, or it has been
    /// loading for [`RELOAD_AFTER_SECS`] and nothing moved for [`STALLED_SECS`].
    pub fn offer_reload(&self, now: f64) -> bool {
        match self.load {
            Load::Failed(_) => true,
            _ if self.loading() => now - self.asked >= RELOAD_AFTER_SECS && now - self.news >= STALLED_SECS,
            _ => false,
        }
    }

    /// Loaded: later news (a later build's) changes nothing. After a failure, news is of a
    /// build trying again.
    fn finished(&self) -> bool {
        self.load == Load::Ready
    }

    /// What the editor shows of it at `now`.
    pub fn shown(&self, now: f64) -> Shown {
        Shown { load: self.load.clone(), share: self.share(), offer_reload: self.offer_reload(now) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stalled_load_offers_a_reload_and_a_moving_one_does_not() {
        let mut l = Loading::default();
        assert!(!l.offer_reload(1000.0), "nothing asked for the engine");
        l.asked(0.0);
        assert!(!l.offer_reload(RELOAD_AFTER_SECS / 2.0), "too soon");
        // The worker never says anything (its script did not load, or it hangs).
        assert!(l.offer_reload(RELOAD_AFTER_SECS + 1.0));
        // A download that keeps moving is left to end, however long it takes.
        let mut moving = Loading::default();
        moving.asked(0.0);
        let mut t = 0.0;
        while t < 3.0 * RELOAD_AFTER_SECS {
            moving.downloading(t as u64 * 1000, None, t);
            assert!(!moving.offer_reload(t + 1.0), "at {t} s");
            t += 2.0;
        }
        // Then it stops moving: offered once it has stalled.
        assert!(!moving.offer_reload(t + STALLED_SECS / 2.0));
        assert!(moving.offer_reload(t + STALLED_SECS + 1.0));
    }

    #[test]
    fn a_failure_offers_a_reload_at_once_and_a_loaded_engine_never() {
        let mut l = Loading::default();
        l.asked(0.0);
        l.failed("the download stopped");
        assert!(l.offer_reload(0.1));
        assert_eq!(l.load(), &Load::Failed("the download stopped".to_owned()));
        let mut ok = Loading::default();
        ok.asked(0.0);
        ok.preparing(1.0);
        ok.ready();
        assert!(!ok.offer_reload(1000.0));
        // A late failure (a later build's) does not undo the engine that loaded.
        ok.failed("later");
        assert_eq!(ok.load(), &Load::Ready);
    }

    #[test]
    fn the_download_s_share_comes_from_its_size_or_the_size_the_page_knows() {
        let mut l = Loading::default();
        l.asked(0.0);
        l.downloading(250, Some(1000), 1.0);
        assert!(l.share().is_some_and(|s| s > 0.2 && s < 0.3));
        // A compressed download says no size: the page's, when it has one.
        let mut compressed = Loading::default();
        compressed.downloading(500, None, 1.0);
        assert_eq!(compressed.share(), None, "indeterminate");
        compressed.expect(Some(2000));
        compressed.downloading(1000, None, 2.0);
        assert!(compressed.share().is_some_and(|s| s > 0.4 && s < 0.6));
        // A size smaller than what arrived is not the size.
        compressed.downloading(3000, Some(100), 3.0);
        assert_eq!(compressed.share(), None);
    }

    #[test]
    fn a_new_worker_starts_the_wait_again() {
        let mut l = Loading::default();
        l.asked(0.0);
        l.ready();
        l.restarted(100.0);
        assert!(l.loading());
        assert!(!l.offer_reload(100.0 + RELOAD_AFTER_SECS / 2.0));
        assert!(l.offer_reload(100.0 + RELOAD_AFTER_SECS + 1.0));
    }
}
