//! The presenter view (issue #76): with two screens, a presentation's slides take one of them, for
//! the audience, and TeXCraft's window becomes the presenter's on the other: the current slide, the
//! next one (or the next step of the slide), the slide's number and the elapsed time.
//!
//! - **The screens** come from the shell each frame ([`App::set_screens`]): egui does not list them,
//!   and this crate does not depend on winit. A screen that mirrors another is not a second one.
//! - **Which is whose:** the slides go to a screen TeXCraft's window is not on; Swap Screens
//!   exchanges the two, and with three or more the slides' screen is chosen. Both windows are made
//!   full screen on a screen named to the system, which is also the one way to place a window on
//!   Wayland.
//! - **A screen unplugged** leaves one: the slides come back to TeXCraft's window, full screen. One
//!   plugged in takes the slides. The page and the time go on.
//! - **What the system did** is checked where it tells: a desktop may put a window elsewhere than
//!   asked, and then the presenter view says so.
//!
//! With one screen, in the browser, or with View › Presenter View off, a presentation takes the
//! whole window as it did ([`crate::preview::present`]).

use std::sync::{Arc, Mutex};
use std::time::Duration;

use egui::{Align, Layout, RichText, ViewportCommand, ViewportId, vec2};
use serde_json::{Value, json};

use crate::pdf_view::PdfView;
use crate::slide_grid::{self, Move};
use crate::slide_tools::{self, Tool};
use crate::theme::Tokens;
use crate::{App, preview, slide_videos, speaker_notes, ui_cmd, widgets};

/// How long a message about the screens stays, in seconds.
const NOTICE: f64 = 8.0;
/// How far Shift+Left and Shift+Right move in a video, in seconds.
const SEEK: i32 = 5;
/// How many lines Shift+Up and Shift+Down scroll the speaker's notes.
const LINES: i32 = 3;
/// How long the system has to place the windows before what it did is judged, in seconds.
const SETTLE: f64 = 2.0;
/// How long the screens must have stayed as they are before a presentation takes a second one just
/// plugged in: until then the desktop is still arranging them, and may put a window on the wrong one.
const ARRANGED: f64 = 1.0;

/// A screen, as the shell lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Its place in the list that `ViewportCommand::SetMonitor` sends an open window by (winit's
    /// `Window::available_monitors`).
    pub index: usize,
    /// Its place in the one that `ViewportBuilder::with_monitor` opens a window by (winit's
    /// `ActiveEventLoop::available_monitors`): not always the same on Wayland.
    pub opens_at: usize,
    /// The system's name for it (`HDMI-1`); may be empty.
    pub name: String,
    /// Its top left corner on the desktop, and its size, in pixels.
    pub position: [i32; 2],
    pub size: [u32; 2],
    /// TeXCraft's main window is on it.
    pub current: bool,
}

/// What tells a screen from the others while they come and go: its index does not.
type Key = (String, [i32; 2]);

impl Screen {
    fn key(&self) -> Key {
        (self.name.clone(), self.position)
    }

    /// Its number, name and size: "Screen 2 (HDMI-1, 1920 × 1080)".
    fn describe(&self, number: usize) -> String {
        let [w, h] = self.size;
        if self.name.is_empty() {
            tf!("Screen {n} ({width} × {height})", n = number, width = w, height = h)
        } else {
            tf!("Screen {n} ({name}, {width} × {height})", n = number, name = self.name, width = w, height = h)
        }
    }
}

/// The screens a presentation takes: the slides', and the presenter's.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Placed {
    slides: Key,
    presenter: Key,
}

/// The time since the presentation started, less the pauses, in egui's seconds.
#[derive(Debug, Default)]
struct Timer {
    /// Running since then, or paused (or not started).
    since: Option<f64>,
    /// What had passed before.
    before: f64,
    paused: bool,
}

impl Timer {
    fn elapsed(&self, now: f64) -> f64 {
        self.before + self.since.map_or(0.0, |s| (now - s).max(0.0))
    }

    fn pause(&mut self, now: f64, on: bool) {
        self.before = self.elapsed(now);
        self.since = (!on).then_some(now);
        self.paused = on;
    }

    fn reset(&mut self, now: f64) {
        self.before = 0.0;
        self.since = (!self.paused).then_some(now);
    }
}

/// `m:ss`, or `h:mm:ss` from an hour on.
pub(crate) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        h => format!("{h}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

#[derive(Default)]
pub(crate) struct Presenter {
    /// The distinct screens, in the system's order.
    screens: Vec<Screen>,
    /// While presenting on two screens: which is whose, and since when.
    placed: Option<Placed>,
    since: f64,
    /// The screens changed: since the last frame, and until when they are left to settle.
    changed: bool,
    arranged_at: f64,
    /// The slides' window was opened a second time, the first having ended on another screen.
    reopened: bool,
    /// While presenting in the desktop window: whether it was full screen before, and on which
    /// screen, to put it back as it was when the presentation ends (#170).
    before: Option<(bool, Option<Key>)>,
    /// The screen the main window was last made full screen on.
    asked: Option<Key>,
    /// The main window's time: each window counts its own.
    now: f64,
    timer: Timer,
    /// What happened to the screens, said for a moment.
    notice: Option<(String, f64)>,
    /// The slides' window is new: when it takes the keyboard, the presenter's takes it back.
    refocus: bool,
    /// What the slides' window draws, while there is one.
    stage: Option<SharedStage>,
    /// How many times the shell ran without the window being drawn since it last was.
    undrawn: u32,
    /// The slides' window is seen to be on another screen than asked.
    misplaced: bool,
    /// The overview of the slides, while it is open.
    pub grid: Option<slide_grid::Grid>,
}

impl Presenter {
    /// Whose screen each is, for what is connected now: the ones in use while they are there; else
    /// the presenter's is the one TeXCraft's window is on, and the slides go to the first other.
    /// `None` with fewer than two.
    fn place(&self) -> Option<Placed> {
        let there = |key: &Key| self.screens.iter().any(|s| s.key() == *key);
        let slides = self.placed.as_ref().map(|p| p.slides.clone()).filter(there);
        let presenter = self.placed.as_ref().map(|p| p.presenter.clone()).filter(there);
        let other_than = |key: &Option<Key>| self.screens.iter().map(Screen::key).find(|k| Some(k) != key.as_ref());
        let current = self.screens.iter().find(|s| s.current).map(Screen::key).filter(|k| Some(k) != slides.as_ref());
        let presenter = presenter.or(current).or_else(|| other_than(&slides))?;
        let slides = slides.or_else(|| other_than(&Some(presenter.clone())))?;
        Some(Placed { slides, presenter })
    }

    fn screen(&self, key: &Key) -> Option<(usize, &Screen)> {
        self.screens.iter().enumerate().find(|(_, s)| s.key() == *key).map(|(i, s)| (i + 1, s))
    }

    fn describe(&self, key: &Key) -> String {
        self.screen(key).map_or_else(String::new, |(n, s)| s.describe(n))
    }

    /// Whether the slides have a screen of their own.
    pub(crate) fn on_two_screens(&self) -> bool {
        self.placed.is_some()
    }

    /// The message about the screens, while it is shown.
    pub(crate) fn notice(&self) -> Option<&str> {
        self.notice.as_ref().filter(|(_, until)| self.now < *until).map(|(text, _)| text.as_str())
    }

    pub(crate) fn say(&mut self, text: String) {
        self.notice = Some((text, self.now + NOTICE));
    }

    /// A presentation starts, or starts again: its time too.
    pub(crate) fn start(&mut self) {
        self.timer = Timer { since: Some(self.now), ..Timer::default() };
    }

    /// Makes the main window full screen on `key`'s screen, if it was not last asked to be there.
    fn ask(&mut self, ctx: &egui::Context, key: &Key) {
        if self.asked.as_ref() == Some(key) {
            return;
        }
        let Some((_, screen)) = self.screen(key) else { return };
        let index = screen.index;
        // Out of the full screen first: window managers keep a full-screen window where it is.
        if self.asked.is_some() {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
        }
        ctx.send_viewport_cmd(ViewportCommand::SetMonitor(index));
        self.asked = Some(key.clone());
    }
}

/// The viewport of the slides on the screen `key`: another for each screen, since a window manager
/// need not move one that is full screen.
fn slides_viewport(key: &Key, reopened: bool) -> ViewportId {
    ViewportId::from_hash_of(("texcraft-slides", key, reopened))
}

impl App {
    /// The screens connected, from the shell, each frame; none where windows cannot be placed (the
    /// browser). Those that mirror one listed before (at the same place) are left out.
    pub fn set_screens(&mut self, screens: Vec<Screen>) {
        let mut distinct: Vec<Screen> = Vec::new();
        for s in screens.into_iter().filter(|s| s.size[0] > 0 && s.size[1] > 0) {
            match distinct.iter_mut().find(|d| d.position == s.position) {
                Some(d) => d.current |= s.current,
                None => distinct.push(s),
            }
        }
        let places = |screens: &[Screen]| screens.iter().map(Screen::key).collect::<Vec<_>>();
        self.presenter.changed |= places(&distinct) != places(&self.presenter.screens);
        self.presenter.screens = distinct;
    }

    /// The window of a presentation's slides, while they have one of their own (`ui.screenshot`
    /// takes it with `{"window": "slides"}`).
    pub fn slides_window(&self) -> Option<ViewportId> {
        self.pdf.presenting()?;
        self.presenter.placed.as_ref().map(|p| slides_viewport(&p.slides, self.presenter.reopened))
    }

    /// From the shell's logic, which runs also while the main window is covered and not drawn
    /// ([`Stage`]): the presentation goes on in the slides' window. When it ended there, or its
    /// screen is gone or was not where it went, and it covers the main window, it is put out of the
    /// way, and the main window, drawn again, does the rest.
    pub fn presentation_logic(&mut self, ctx: &egui::Context) {
        let Some(slides) = self.slides_window() else { return };
        exchange(self, ctx);
        slide_videos::follow(self, ctx);
        self.presenter.undrawn = self.presenter.undrawn.saturating_add(1);
        let elsewhere = self.presenter.stage.as_ref().is_some_and(|s| lock(s).on == Some(false));
        let over = self.pdf.presenting().is_none() || elsewhere || self.presenter.place() != self.presenter.placed;
        if over && self.presenter.undrawn > 1 {
            ctx.send_viewport_cmd_to(slides, ViewportCommand::Minimized(true));
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

/// Before the window is drawn: which screens a presentation takes, and the main window made full
/// screen for it, or put back as it was when it ended.
pub(crate) fn follow(app: &mut App, ctx: &egui::Context) {
    app.presenter.now = ctx.input(|i| i.time);
    app.presenter.undrawn = 0;
    exchange(app, ctx);
    slide_videos::follow(app, ctx);
    if app.pdf.presenting().is_none() {
        app.notes.ended();
    }
    if !app.presenter.on_two_screens() {
        app.presenter.grid = None;
        crate::host::claim_tab(ctx, false);
    }
    if !app.desktop_window {
        return;
    }
    let (full, wanted) = (ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)), app.prefs.presenter_view);
    let presenting = app.pdf.presenting().is_some();
    let p = &mut app.presenter;
    if !presenting {
        if let Some((was_full, screen)) = p.before.take() {
            if !was_full {
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
            } else if let Some(screen) = screen {
                p.ask(ctx, &screen);
            }
        }
        (p.placed, p.asked, p.notice, p.stage, p.misplaced, p.refocus) = (None, None, None, None, false, false);
        return;
    }
    let starts = p.before.is_none();
    if starts {
        let on = p.screens.iter().find(|s| s.current).map(Screen::key);
        p.before = Some((full, on.clone()));
        // Full screen already, on a screen that is known: there is nothing to ask.
        p.asked = on.filter(|_| full);
    }
    if std::mem::take(&mut p.changed) && !starts {
        p.arranged_at = p.now + ARRANGED;
    }
    let mut placed = if wanted { p.place() } else { None };
    if placed.is_some() && p.placed.is_none() && p.now < p.arranged_at {
        placed = None;
        ctx.request_repaint_after(Duration::from_secs_f64(ARRANGED));
    }
    if placed != p.placed {
        (p.since, p.misplaced, p.reopened) = (p.now, false, false);
        let new_slides = placed.as_ref().map(|n| &n.slides) != p.placed.as_ref().map(|o| &o.slides);
        p.refocus = placed.is_some() && new_slides;
        if !starts && new_slides {
            match &placed {
                Some(n) => {
                    let text = tf!("The slides are on {screen}.", screen = p.describe(&n.slides));
                    p.say(text);
                }
                None if p.screens.len() < 2 => p.say(tl!("The second screen is no longer connected: the slides are on this one.").to_owned()),
                None => {}
            }
        }
        p.placed = placed;
    }
    match p.placed.clone() {
        Some(placed) => p.ask(ctx, &placed.presenter),
        None if starts && !full => ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true)),
        // The screen the window was on is gone: full screen on one that is there.
        None => {
            if p.asked.as_ref().is_some_and(|k| p.screen(k).is_none())
                && let Some(key) = p.screens.first().map(Screen::key)
            {
                p.ask(ctx, &key);
            }
        }
    }
}

/// What the keys of a presentation, a click or a link ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Next,
    Previous,
    First,
    Last,
    /// The page a link or a click leads to, from 0.
    Page(usize),
    /// Plays or pauses a video of the slide: the one clicked, from 0, or the one meant.
    Video(Option<usize>),
    /// Moves in it, by so many seconds.
    Seek(i32),
    Mute,
    /// The speaker's notes larger, or smaller.
    Notes(bool),
    /// Scrolls them, by so many lines.
    ScrollNotes(i32),
    /// Opens the overview, or closes it.
    Overview,
    /// Chooses another slide in it, or goes to the one chosen.
    Choose(Move),
    Chosen,
    /// Takes up the laser pointer or the marker, or puts it away.
    Pointer,
    Marker,
    /// The marker's colour, from 0, and its other width.
    Color(usize),
    Width,
    /// Takes back the last line drawn on the slide, or all of them.
    Undo,
    Clear,
    /// Puts away what is open, or leaves the presentation.
    Escape,
    End,
}

/// What the presentation's keys mean now, in both windows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Mode {
    /// There are two windows: Tab opens the overview.
    two_screens: bool,
    /// The overview is open: the keys are for it.
    overview: bool,
    /// The marker is in hand: it has keys of its own.
    marker: bool,
}

impl Mode {
    fn of(app: &App) -> Self {
        Mode {
            two_screens: app.presenter.on_two_screens(),
            overview: app.presenter.grid.is_some(),
            marker: slide_tools::lock(&app.pdf.tools).tool() == Tool::Marker,
        }
    }
}

impl Ask {
    fn run(self, app: &mut App) {
        match self {
            Self::Next => ui_cmd::run(app, "view.present.next"),
            Self::Previous => ui_cmd::run(app, "view.present.previous"),
            Self::First => app.pdf.present_page(0),
            Self::Last => app.pdf.present_page(usize::MAX),
            Self::Page(page) => app.pdf.present_page(page),
            Self::Overview => ui_cmd::run(app, "view.present.overview"),
            Self::Choose(to) => slide_grid::key(app, to),
            Self::Chosen => slide_grid::choose(app),
            Self::Escape if app.presenter.grid.is_some() => app.presenter.grid = None,
            Self::Pointer => ui_cmd::run(app, "view.present.pointer"),
            Self::Marker => ui_cmd::run(app, "view.present.marker"),
            Self::Color(n) => ui_cmd::run_with(app, "view.present.marker", &json!({"color": n + 1})),
            Self::Width => {
                let other = 1 - slide_tools::lock(&app.pdf.tools).width().min(1);
                ui_cmd::run_with(app, "view.present.marker", &json!({"width": other + 1}));
            }
            Self::Undo => ui_cmd::run(app, "view.present.undo_drawing"),
            Self::Clear => ui_cmd::run(app, "view.present.clear_drawing"),
            Self::Escape if slide_tools::put_away(app) => {}
            Self::Escape | Self::End => ui_cmd::run(app, "view.present.end"),
            // Their keys do nothing on a slide without a video.
            Self::Video(_) | Self::Seek(_) | Self::Mute if !slide_videos::any(app) => {}
            Self::Video(None) => ui_cmd::run(app, "view.present.video_play"),
            Self::Video(Some(i)) => ui_cmd::run_with(app, "view.present.video_play", &json!({"video": i + 1})),
            Self::Seek(by) => ui_cmd::run_with(app, "view.present.video_seek", &json!({"by": by})),
            Self::Mute => ui_cmd::run(app, "view.present.video_mute"),
            // Nor these without notes.
            Self::Notes(_) | Self::ScrollNotes(_) if !speaker_notes::any(app) => {}
            Self::Notes(true) => ui_cmd::run(app, "view.present.notes_larger"),
            Self::Notes(false) => ui_cmd::run(app, "view.present.notes_smaller"),
            Self::ScrollNotes(by) => ui_cmd::run_with(app, "view.present.notes_scroll", &json!({"by": by})),
        }
    }
}

/// Plays or pauses the video clicked on the slide in the main window.
pub(crate) fn video_clicked(app: &mut App) {
    if let Some(i) = app.pdf.video_clicked.take() {
        Ask::Video(Some(i)).run(app);
    }
}

/// The keys of a presentation pressed in the window being drawn: the arrows, Space, Enter, Page Up
/// and Page Down, Home and End move through the pages; Escape leaves. P plays or pauses the slide's
/// videos, Shift+Left and Shift+Right move in them, M mutes them. + and - make the speaker's notes
/// larger and smaller, Shift+Up and Shift+Down scroll them. L is the laser
/// pointer and D the marker, with which 1 to 4 are its colours, W its width, U undoes and C clears.
///
/// With two screens Tab opens the overview, whose keys are its own until it closes; Shift+Tab goes
/// to the presenter's controls, from the last. A button or a link that has the keyboard keeps Space
/// and Enter, and there Tab and Shift+Tab move on as everywhere, out of them after the last.
fn pressed(ctx: &egui::Context, mode: Mode) -> Vec<Ask> {
    use egui::Key;
    if mode.overview {
        return overview_keys(ctx);
    }
    let on_control = ctx.memory(egui::Memory::focused).is_some();
    let mut asks = Vec::new();
    asks.extend(std::iter::repeat_n(Ask::Overview, crate::host::claimed_tabs(ctx)));
    ctx.input_mut(|i| {
        // Before the plain arrows, which take them with Shift too.
        for (key, by) in [(Key::ArrowLeft, -SEEK), (Key::ArrowRight, SEEK)] {
            if i.consume_key(egui::Modifiers::SHIFT, key) {
                asks.push(Ask::Seek(by));
            }
        }
        for (key, by) in [(Key::ArrowUp, -LINES), (Key::ArrowDown, LINES)] {
            if i.consume_key(egui::Modifiers::SHIFT, key) {
                asks.push(Ask::ScrollNotes(by));
            }
        }
        // + is a shifted key on some keyboards.
        if [Key::Plus, Key::Equals].iter().any(|k| i.consume_key(egui::Modifiers::SHIFT, *k) || i.consume_key(egui::Modifiers::NONE, *k)) {
            asks.push(Ask::Notes(true));
        }
        let mut any = |keys: &[Key], ask: Ask| {
            if keys.iter().filter(|k| i.consume_key(egui::Modifiers::NONE, **k)).count() > 0 {
                asks.push(ask);
            }
        };
        any(&[Key::ArrowRight, Key::ArrowDown, Key::PageDown], Ask::Next);
        if !on_control {
            any(&[Key::Space, Key::Enter], Ask::Next);
        }
        any(&[Key::ArrowLeft, Key::ArrowUp, Key::PageUp, Key::Backspace], Ask::Previous);
        any(&[Key::Home], Ask::First);
        any(&[Key::End], Ask::Last);
        any(&[Key::Escape], Ask::Escape);
        any(&[Key::P], Ask::Video(None));
        any(&[Key::M], Ask::Mute);
        any(&[Key::L], Ask::Pointer);
        any(&[Key::D], Ask::Marker);
        if mode.marker {
            for (n, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4].into_iter().enumerate() {
                any(&[key], Ask::Color(n));
            }
            any(&[Key::W], Ask::Width);
            any(&[Key::U], Ask::Undo);
            any(&[Key::C], Ask::Clear);
        }
        any(&[Key::Minus], Ask::Notes(false));
    });
    asks
}

/// The keys of the overview: the arrows, Page Up and Page Down, Home and End choose a slide, Enter
/// or Space goes to it, Tab and Escape close the overview.
fn overview_keys(ctx: &egui::Context) -> Vec<Ask> {
    use egui::Key;
    let keys = [
        (Key::ArrowLeft, Ask::Choose(Move::Left)),
        (Key::ArrowRight, Ask::Choose(Move::Right)),
        (Key::ArrowUp, Ask::Choose(Move::Up)),
        (Key::ArrowDown, Ask::Choose(Move::Down)),
        (Key::PageUp, Ask::Choose(Move::PageUp)),
        (Key::PageDown, Ask::Choose(Move::PageDown)),
        (Key::Home, Ask::Choose(Move::First)),
        (Key::End, Ask::Choose(Move::Last)),
        (Key::Enter, Ask::Chosen),
        (Key::Space, Ask::Chosen),
        (Key::Escape, Ask::Escape),
    ];
    let mut asks = vec![Ask::Overview; crate::host::claimed_tabs(ctx)];
    ctx.input_mut(|i| {
        for (key, ask) in keys {
            asks.extend(std::iter::repeat_n(ask, i.count_and_consume_key(egui::Modifiers::NONE, key)));
        }
    });
    asks
}

/// Once the window is drawn: whether Tab is the overview's key in it, to open it when no control has
/// the keyboard, and to close it.
fn claim_tab(ctx: &egui::Context, mode: Mode) {
    crate::host::claim_tab(ctx, mode.overview || (mode.two_screens && ctx.memory(|m| m.focused().is_none())));
}

/// Runs the presentation's keys pressed in the main window. An open list or dialog keeps them.
pub(crate) fn keys(app: &mut App, ctx: &egui::Context) {
    if app.view.dialog.is_some() || app.keys.dialog.is_some() || !craft_ui::runtime::overlay::open_popups(ctx).is_empty() {
        return;
    }
    for ask in pressed(ctx, Mode::of(app)) {
        ask.run(app);
    }
}

/// The presenter view in the main window, and the slides' window on the other screen.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    preview::sync(app);
    keys(app, ui.ctx());
    if app.pdf.presenting().is_none() {
        ui.ctx().request_repaint();
        return;
    }
    slide_videos::follow(app, ui.ctx());
    speaker_notes::follow(app, ui.ctx());
    slides_window(app, ui.ctx());
    let t = app.tokens;
    let margin = egui::Margin::same((3.0 * t.unit) as i8);
    egui::Panel::bottom("presenter-controls")
        .resizable(false)
        .frame(egui::Frame::new().fill(t.surface).inner_margin(margin))
        .show(ui, |ui| controls(app, ui));
    egui::CentralPanel::default().frame(egui::Frame::new().fill(t.frame).inner_margin(margin)).show(ui, |ui| {
        if app.presenter.grid.is_some() {
            slide_grid::show(app, ui);
        } else {
            slides(app, ui);
        }
    });
    claim_tab(ui.ctx(), Mode::of(app));
    // The time's next second; paused, a look at the screens now and then.
    let elapsed = app.presenter.timer.elapsed(app.presenter.now);
    let wait = if app.presenter.timer.paused { 1.0 } else { 1.0 - elapsed.fract() };
    ui.ctx().request_repaint_after(Duration::from_secs_f64(wait.max(0.02)));
}

/// What the slides' window and the main one share. The slides' window draws by itself, not within
/// the main one's frame: Wayland compositors ask a covered window for no frames (another program
/// full screen over the presenter view, another workspace, or the slides themselves after their
/// screen was unplugged), and the slides, and Escape in their window, must go on working then.
struct Stage {
    pdf: PdfView,
    tokens: Tokens,
    /// The screen the window was opened on: kept as it was then, since a builder that names another
    /// place in the list would send the window there.
    opened_at: usize,
    screen: Screen,
    screens: Vec<Screen>,
    /// What was asked in the slides' window, for the main one to run.
    asked: Vec<Ask>,
    focused: bool,
    mode: Mode,
    /// The changes to the tools it was drawn with ([`slide_tools::Tools::changes`]).
    changes: u64,
    /// Whether the window is on its screen ([`is_on`]); none until the system says, which it never
    /// does for a window opened behind another.
    on: Option<bool>,
}

type SharedStage = Arc<Mutex<Stage>>;

fn lock(stage: &SharedStage) -> std::sync::MutexGuard<'_, Stage> {
    stage.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Stage {
    /// The slides' window: nothing in it but the slide. The presentation's keys work in it, and
    /// closing it leaves the presentation.
    fn draw(&mut self, ui: &mut egui::Ui, own_window: bool) {
        let ctx = ui.ctx().clone();
        if own_window {
            crate::host::give_back_window_keys(&ctx, false);
            self.asked.extend(pressed(&ctx, self.mode));
            self.on = is_on(&ctx, &self.screen, &self.screens);
        } else {
            self.on = Some(true);
        }
        let (t, before) = (self.tokens, self.pdf.presenting());
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.presentation)).show(ui, |ui| self.pdf.show_slide(ui, &t));
        if let Some(page) = self.pdf.presenting().filter(|p| Some(*p) != before) {
            self.asked.push(Ask::Page(page));
        }
        if let Some(i) = self.pdf.video_clicked.take() {
            self.asked.push(Ask::Video(Some(i)));
        }
        if own_window {
            claim_tab(&ctx, self.mode);
        }
        let (closed, focused) = ctx.input(|i| (i.viewport().close_requested(), i.viewport().focused == Some(true)));
        if closed {
            self.asked.push(Ask::End);
        }
        let focus_changed = std::mem::replace(&mut self.focused, own_window && focused) != self.focused;
        if focus_changed || !self.asked.is_empty() {
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }
}

/// Runs what was asked in the slides' window, and shows it the presentation as it is now.
fn exchange(app: &mut App, ctx: &egui::Context) {
    let Some(stage) = app.presenter.stage.clone() else { return };
    let asked = std::mem::take(&mut lock(&stage).asked);
    for ask in asked {
        ask.run(app);
    }
    let Some(id) = app.slides_window() else { return };
    let mut stage = lock(&stage);
    stage.mode = Mode::of(app);
    let changes = slide_tools::lock(&app.pdf.tools).changes;
    let changed = std::mem::replace(&mut stage.changes, changes) != changes;
    if stage.pdf.present_as(&app.pdf) || changed {
        ctx.request_repaint_of(id);
    }
}

/// Shows the slides' window, full screen on the audience's screen.
fn slides_window(app: &mut App, ctx: &egui::Context) {
    let Some(key) = app.presenter.placed.as_ref().map(|p| p.slides.clone()) else { return };
    let Some(screen) = app.presenter.screen(&key).map(|(_, s)| s.clone()) else { return };
    let (tokens, screens) = (app.tokens, app.presenter.screens.clone());
    // Another screen has another window, opened there.
    if app.presenter.stage.as_ref().is_some_and(|s| lock(s).screen.key() != key) {
        app.presenter.stage = None;
    }
    let stage = app.presenter.stage.get_or_insert_with(|| {
        let (pdf, opened_at) = (PdfView::default(), screen.opens_at);
        Arc::new(Mutex::new(Stage {
            pdf,
            tokens,
            opened_at,
            screen: screen.clone(),
            screens: Vec::new(),
            asked: Vec::new(),
            focused: false,
            mode: Mode::default(),
            changes: 0,
            on: None,
        }))
    });
    let stage = Arc::clone(stage);
    let opened_at = {
        let mut stage = lock(&stage);
        (stage.tokens, stage.screen, stage.screens) = (tokens, screen, screens);
        stage.opened_at
    };
    let builder = egui::ViewportBuilder::default()
        .with_title(tf!("{project}: Slides", project = app.project_name()))
        .with_app_id(crate::APP_ID)
        .with_decorations(false)
        .with_active(false)
        .with_monitor(opened_at);
    exchange(app, ctx);
    let drawn = Arc::clone(&stage);
    ctx.show_viewport_deferred(slides_viewport(&key, app.presenter.reopened), builder, move |ui, class| {
        let own_window = class == egui::ViewportClass::Deferred;
        if let Err(e) = texcraft_engine::guard::catch_panic(|| lock(&drawn).draw(ui, own_window)) {
            log::error!("the slides' window: {e}");
        }
    });
    let (focused, on) = {
        let stage = lock(&stage);
        (stage.focused, stage.on)
    };
    let p = &mut app.presenter;
    p.misplaced = on != Some(true) && p.now - p.since > SETTLE;
    if p.misplaced && !p.reopened {
        (p.reopened, p.misplaced, p.since, p.refocus, p.stage) = (true, false, p.now, true, None);
        ctx.request_repaint();
        return;
    }
    // The keyboard and a screen reader start on the presenter's controls.
    if p.refocus && focused {
        p.refocus = false;
        ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
    }
}

/// Whether the window being drawn is on `screen`, as far as the system tells: by its place, or on
/// Wayland, which tells none, by the size of the screen it is on: between screens of one size it is
/// taken to be. None when the system told neither.
fn is_on(ctx: &egui::Context, screen: &Screen, screens: &[Screen]) -> Option<bool> {
    let scale = ctx.pixels_per_point();
    let (outer, monitor) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().monitor_size));
    if let Some(outer) = outer {
        let at = outer.center().to_vec2() * scale;
        let min = vec2(screen.position[0] as f32, screen.position[1] as f32);
        let size = vec2(screen.size[0] as f32, screen.size[1] as f32);
        return Some(egui::Rect::from_min_size(min.to_pos2(), size).contains(at.to_pos2()));
    }
    let size = monitor? * scale;
    let same = |s: &Screen| (size.x - s.size[0] as f32).abs() < 2.0 && (size.y - s.size[1] as f32).abs() < 2.0;
    Some(same(screen) || !screens.iter().any(same))
}

/// The current slide with the speaker's notes under it, and the next slide beside them; in a tall
/// window the slide has its width, and the notes and the next slide are side by side under it.
fn slides(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let Some(page) = app.pdf.presenting() else { return };
    let (all, gap) = (ui.available_rect_before_wrap(), 4.0 * t.unit);
    let notes = speaker_notes::any(app);
    let wide = all.width() > all.height();
    let column = |rect: egui::Rect| egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min));
    let heading = |ui: &mut egui::Ui, text: &str| ui.label(RichText::new(text).font(t.strong()).color(t.text_muted));
    let split = |rect: egui::Rect, part: f32| {
        let x = rect.left() + (rect.width() - gap) * part;
        (rect.with_max_x(x), rect.with_min_x(x + gap))
    };

    let (main, side) = if wide { split(all, 0.66) } else { (all, all) };
    // The notes keep some of the height, whatever the slide's shape.
    let part = match (wide, notes) {
        (true, false) => 1.0,
        (true, true) => 0.74,
        (false, _) => 0.55,
    };
    let drawn = ui.scope_builder(column(main.with_max_y(main.top() + main.height() * part)), |ui| {
        heading(ui, tl!("Current slide"));
        let room = ui.available_rect_before_wrap();
        app.pdf.show_current(ui, &t, room)
    });
    video_clicked(app);
    slide_videos::run_asked(app, ui.ctx());
    let under = main.with_min_y((drawn.inner.bottom() + gap).min(main.bottom()));
    let (under, side) = match (wide, notes) {
        (true, _) => (under, side),
        (false, true) => split(under, 0.6),
        (false, false) => (under, under),
    };
    if notes {
        ui.scope_builder(column(under), |ui| speaker_notes::show(app, ui));
    }
    ui.scope_builder(column(side), |ui| {
        let deck = app.pdf.deck();
        let last = deck.position(page) + 1 >= deck.len();
        let step = app.pdf.slide_place(page).is_some_and(|p| p.step < p.steps);
        let title = if step { tl!("Next step") } else { tl!("Next slide") };
        heading(ui, title);
        if last {
            ui.add_space(2.0 * t.unit);
            ui.label(RichText::new(tl!("This is the last slide.")).font(t.title()).color(t.text));
        } else {
            // The marker's controls come under it, so that nothing moves when it is taken up.
            let mut room = ui.available_rect_before_wrap();
            room.max.y = (room.max.y - t.presenter_button_height - gap).max(room.min.y + 1.0);
            let next = app.pdf.show_next(ui, &t, room, title);
            ui.advance_cursor_after_rect(next);
        }
        if slide_tools::lock(&app.pdf.tools).tool() == Tool::Marker {
            ui.add_space(gap);
            marker_controls(app, ui);
        }
    });
}

/// The elapsed time, and the slide's number beside it, to be read at a glance.
fn time_and_place(app: &App, ui: &mut egui::Ui, page: usize) {
    let t = app.tokens;
    let large = |size: f32| egui::FontId::new(size, crate::fonts::semibold());
    let paused = app.presenter.timer.paused;
    let time = clock(app.presenter.timer.elapsed(app.presenter.now));
    let color = if paused { t.text_muted } else { t.text };
    ui.label(RichText::new(&time).font(large(t.presenter_time_size)).color(color)).on_hover_text(tl!("Elapsed time"));
    if paused {
        ui.label(RichText::new(tl!("Paused")).font(t.title()).color(t.warning));
    }
    ui.add_space(4.0 * t.unit);
    let text = place_text(app, page);
    let number = ui.label(RichText::new(&text).font(large(t.presenter_place_size)).color(t.text));
    crate::status::announce(ui, &number, &text);
}

/// "Slide 3 of 12, step 2 of 4"; its page when the PDF's slides are not known.
fn place_text(app: &App, page: usize) -> String {
    match app.pdf.slide_place(page) {
        Some(p) if p.steps > 1 => {
            tf!("Slide {n} of {count}, step {step} of {steps}", n = p.slide, count = p.slides, step = p.step, steps = p.steps)
        }
        Some(p) => tf!("Slide {n} of {count}", n = p.slide, count = p.slides),
        None => tf!("Page {n} of {count}", n = app.pdf.deck().position(page) + 1, count = app.pdf.deck().len()),
    }
}

/// The controls under the slides, each running its command, and what is to be said of the screens.
fn controls(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let misplaced = app.presenter.misplaced.then(|| {
        let place = app.presenter.placed.as_ref().map(|p| app.presenter.describe(&p.slides)).unwrap_or_default();
        tf!("The desktop did not put the slides on {screen}. Move their window there, or choose Swap Screens.", screen = place)
    });
    let warns = misplaced.is_some();
    if let Some(text) = misplaced.or_else(|| app.presenter.notice().map(str::to_owned)) {
        let color = if warns { t.warning } else { t.text };
        let said = ui.label(RichText::new(&text).font(t.body()).color(color));
        crate::status::announce(ui, &said, &text);
        ui.add_space(2.0 * t.unit);
    }
    slide_videos::problems(app, ui);
    let tool = slide_tools::lock(&app.pdf.tools).tool();
    let mut run: Option<(&str, Value)> = None;
    // With three screens or more, which one has the slides.
    if app.presenter.screens.len() > 2
        && let Some(placed) = &app.presenter.placed
    {
        let choices: Vec<(usize, String)> = app.presenter.screens.iter().enumerate().map(|(i, s)| (i + 1, s.describe(i + 1))).collect();
        let now = app.presenter.screen(&placed.slides).map_or(0, |(n, _)| n);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tl!("Slides on")).font(t.body()).color(t.text));
            if let (_, Some(n)) = widgets::select(ui, "slides-screen", tl!("Slides on"), t.settings_field_width, &now, None, &choices) {
                run = Some(("view.present.swap_screens", json!({"slides": n})));
            }
        });
        ui.add_space(2.0 * t.unit);
    }
    let presented = app.pdf.presenting().unwrap_or_default();
    let (page, count) = (app.pdf.deck().position(presented), app.pdf.deck().len());
    let overview = if app.presenter.grid.is_some() { tl!("Close Overview") } else { tl!("Overview") };
    let timer = if app.presenter.timer.paused { ("play", tl!("Resume Timer")) } else { ("pause", tl!("Pause Timer")) };
    // Its icon, its text, its command, whether it can run, and whether it is on.
    let groups = [
        vec![
            ("chevron-left", tl!("Previous"), "view.present.previous", page > 0, None),
            ("chevron-right", tl!("Next"), "view.present.next", page + 1 < count, None),
        ],
        vec![
            ("layout-grid", overview, "view.present.overview", true, None),
            ("circle-dot", tl!("Laser Pointer"), "view.present.pointer", true, Some(tool == Tool::Pointer)),
            ("pencil", tl!("Marker"), "view.present.marker", true, Some(tool == Tool::Marker)),
        ],
        vec![(timer.0, timer.1, "view.present.pause_timer", true, None), ("rotate-ccw", tl!("Reset Timer"), "view.present.reset_timer", true, None)],
        vec![("arrow-left-right", tl!("Swap Screens"), "view.present.swap_screens", true, None), ("x", tl!("Leave"), "view.present.end", true, None)],
    ];
    let (between, apart) = (2.0 * t.unit, 6.0 * t.unit);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(between, between);
        ui.set_min_height(t.presenter_button_height);
        time_and_place(app, ui, presented);
        // At the right end when they fit beside the time, else under it.
        let widths: f32 = groups.iter().flatten().map(|b| widgets::large_button_width(ui, &t, b.1) + between).sum();
        let all = widths - between + (groups.len() - 1) as f32 * (apart - between) + 1.0;
        let left = ui.available_size_before_wrap().x;
        if left >= all {
            ui.add_space(left - all);
        } else {
            ui.end_row();
        }
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                ui.add_space(apart - between);
            }
            for (icon, text, id, enabled, on) in group {
                let key = match *id {
                    "view.present.overview" => Some("Tab".to_owned()),
                    "view.present.pointer" => Some("L".to_owned()),
                    "view.present.marker" => Some("D".to_owned()),
                    id => app.keys.shortcut_text(id),
                };
                let full = if *id == "view.present.end" { tl!("Leave Presentation") } else { text };
                let name = key.map_or_else(|| full.to_owned(), |k| format!("{full} ({k})"));
                if widgets::large_button(ui, &t, icon, (text, &name), *enabled, *on).clicked() {
                    run = Some((id, json!({})));
                }
            }
        }
    });
    if let Some((id, params)) = run {
        ui_cmd::run_with(app, id, &params);
        ui.ctx().request_repaint();
    }
}

/// The marker's own controls: its colours, its width, and what it drew on the slide taken back.
fn marker_controls(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens.enlarged();
    let (color, width, (drawn, undo)) = {
        let tools = slide_tools::lock(&app.pdf.tools);
        (tools.color(), tools.width(), tools.drawn(slide_tools::sheet(app)))
    };
    let mut run = None;
    let names: Vec<String> = slide_tools::color_names().iter().enumerate().map(|(i, name)| format!("{name} ({})", i + 1)).collect();
    let colors: Vec<widgets::Swatch<'_>> =
        names.iter().zip(t.markers).map(|(name, color)| widgets::Swatch { name, color: Some(color), caption: None, disabled: None }).collect();
    if let Some(i) = widgets::swatches(ui, &t, "marker-color", &colors, color, 0) {
        run = Some(("view.present.marker", json!({"color": i + 1})));
    }
    ui.add_space(t.unit);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0 * t.unit, 2.0 * t.unit);
        let widths = slide_tools::width_names().map(|name| (name, None));
        if let Some(i) = widgets::segmented(ui, &t, "marker-width", &widths, width) {
            run = Some(("view.present.marker", json!({"width": i + 1})));
        }
        for (icon, text, key, id, enabled) in [
            ("undo-2", tl!("Undo Drawing"), "U", "view.present.undo_drawing", undo),
            ("eraser", tl!("Clear Slide"), "C", "view.present.clear_drawing", drawn),
        ] {
            if widgets::framed_button(ui, &t, Some(icon), text, &format!("{text} ({key})"), enabled).clicked() {
                run = Some((id, json!({})));
            }
        }
    });
    if let Some((id, params)) = run {
        ui_cmd::run_with(app, id, &params);
        ui.ctx().request_repaint();
    }
}

/// Why command `id` cannot run now, if it cannot.
pub(crate) fn enabled(app: &App, id: &str) -> Result<(), String> {
    if id == "view.presenter_view" {
        return if cfg!(target_arch = "wasm32") {
            Err(tl!(
                "In the browser the slides stay in the page: a web page cannot open a second window of the app. The desktop app has a presenter view."
            )
            .to_owned())
        } else {
            Ok(())
        };
    }
    if app.pdf.presenting().is_none() {
        return Err(tl!("No presentation is running: start one with Present the PDF.").to_owned());
    }
    if id == "view.present.overview" && !app.presenter.on_two_screens() {
        return Err(
            tl!("The overview is in the presenter view, which a presentation has on two screens: on one, the audience would see it.").to_owned()
        );
    }
    if id == "view.present.swap_screens" && !app.presenter.on_two_screens() {
        let why = match app.presenter.screens.len() {
            0 | 1 => tl!("There is one screen: the slides take it. Connect a second one to have the presenter view."),
            _ => tl!("The presenter view is off: turn it on in the View menu."),
        };
        return Err(why.to_owned());
    }
    Ok(())
}

/// `view.presenter_view` (`{on}`, or switched), `view.present.pause_timer` (the same),
/// `view.present.reset_timer`, and `view.present.swap_screens` (`{slides}`: the number of the screen
/// to put them on, from 1; without it the two screens in use are exchanged).
pub(crate) fn command(app: &mut App, id: &str, params: &Value) {
    if let Err(why) = enabled(app, id) {
        app.view.status = Some((why, true));
        return;
    }
    let on = params.get("on").and_then(Value::as_bool);
    let now = app.presenter.now;
    match id {
        "view.presenter_view" => {
            app.prefs.presenter_view = on.unwrap_or(!app.prefs.presenter_view);
            app.prefs_changed = true;
            let said = match (app.prefs.presenter_view, app.presenter.screens.len() > 1) {
                (true, true) => tl!("Presenter view on: a presentation's slides go to the other screen."),
                (true, false) => {
                    tl!("Presenter view on, but there is one screen: a presentation takes it, and uses a second one once it is connected.")
                }
                (false, _) => tl!("Presenter view off: a presentation takes this screen only."),
            };
            app.view.status = Some((said.to_owned(), false));
        }
        "view.present.pause_timer" => {
            let on = on.unwrap_or(!app.presenter.timer.paused);
            app.presenter.timer.pause(now, on);
        }
        "view.present.reset_timer" => app.presenter.timer.reset(now),
        "view.present.pointer" => slide_tools::command(app, params),
        "view.present.marker" | "view.present.draw" | "view.present.undo_drawing" | "view.present.clear_drawing" => {
            slide_tools::marker_command(app, id, params);
        }
        "view.present.overview" | "view.present.go_to" => slide_grid::command(app, id, params),
        "view.present.swap_screens" => {
            let p = &mut app.presenter;
            let Some(placed) = p.placed.clone() else { return };
            let slides = match params.get("slides") {
                None => placed.presenter.clone(),
                Some(n) => match n.as_u64().and_then(|n| p.screens.get(usize::try_from(n).ok()?.checked_sub(1)?)) {
                    Some(s) => s.key(),
                    None => {
                        let why = tf!("Give the slides' screen as a number from 1 to {count}.", count = p.screens.len());
                        app.view.status = Some((why, true));
                        return;
                    }
                },
            };
            if slides == placed.slides {
                return;
            }
            // The presenter gives up their screen for the slides' old one; a third stays theirs.
            let presenter = if slides == placed.presenter { placed.slides } else { placed.presenter };
            let text = tf!("The slides are on {screen}.", screen = p.describe(&slides));
            p.placed = Some(Placed { slides, presenter });
            (p.since, p.misplaced, p.reopened, p.refocus) = (now, false, false, true);
            p.say(text);
        }
        _ => log::warn!("unknown presentation command {id}"),
    }
}

/// For `ui.inspect`: the presentation running, or null.
pub(crate) fn inspect(app: &App) -> Value {
    let Some(page) = app.pdf.presenting() else { return Value::Null };
    let p = &app.presenter;
    let is = |s: &Screen, which: fn(&Placed) -> &Key| p.placed.as_ref().is_some_and(|placed| *which(placed) == s.key());
    let screens: Vec<Value> = p
        .screens
        .iter()
        .map(|s| json!({"name": s.name, "size": s.size, "slides": is(s, |p| &p.slides), "presenter": is(s, |p| &p.presenter)}))
        .collect();
    json!({
        "page": app.pdf.deck().position(page) + 1,
        "pages": app.pdf.deck().len(),
        "pdf_page": page + 1,
        "place": place_text(app, page),
        "presenter_view": p.on_two_screens(),
        "elapsed_seconds": p.timer.elapsed(p.now) as u64,
        "paused": p.timer.paused,
        "screens": screens,
        "misplaced": p.misplaced,
        "notice": p.notice(),
        "videos": slide_videos::inspect(app),
        "notes": speaker_notes::inspect(app),
        "overview": slide_grid::inspect(app),
        "tools": slide_tools::inspect(app),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(index: usize, name: &str, x: i32, current: bool) -> Screen {
        Screen { index, opens_at: index, name: name.to_owned(), position: [x, 0], size: [1920, 1080], current }
    }

    /// The names of the slides' and the presenter's screens.
    fn who(p: &mut Presenter) -> Option<(String, String)> {
        p.placed = p.place();
        p.placed.as_ref().map(|p| (p.slides.0.clone(), p.presenter.0.clone()))
    }

    fn pair(slides: &str, presenter: &str) -> Option<(String, String)> {
        Some((slides.to_owned(), presenter.to_owned()))
    }

    #[test]
    fn the_slides_go_to_the_screen_the_window_is_not_on_and_stay_there() {
        let mut p = Presenter { screens: vec![screen(0, "A", 0, false), screen(1, "B", 1920, true)], ..Presenter::default() };
        assert_eq!(who(&mut p), pair("A", "B"));
        // The window is seen on the other screen for a moment, as it is moved: nothing changes.
        p.screens = vec![screen(0, "A", 0, true), screen(1, "B", 1920, false)];
        assert_eq!(who(&mut p), pair("A", "B"));
        // A desktop that does not say where the window is: still one screen each.
        let mut p = Presenter { screens: vec![screen(0, "A", 0, false), screen(1, "B", 1920, false)], ..Presenter::default() };
        assert_eq!(who(&mut p), pair("B", "A"));
    }

    #[test]
    fn a_screen_unplugged_leaves_the_slides_on_one_that_is_there() {
        let three = vec![screen(0, "A", 0, true), screen(1, "B", 1920, false), screen(2, "C", 3840, false)];
        let mut p = Presenter { screens: three, ..Presenter::default() };
        assert_eq!(who(&mut p), pair("B", "A"));
        // The slides' screen goes: they move to the third, whose index changed.
        p.screens = vec![screen(0, "A", 0, true), screen(1, "C", 3840, false)];
        assert_eq!(who(&mut p), pair("C", "A"));
        // The presenter's goes, and the window lands on the slides' screen: that one is theirs.
        p.screens = vec![screen(0, "C", 3840, true), screen(1, "D", 0, false)];
        assert_eq!(who(&mut p), pair("C", "D"));
        // One left: no presenter view.
        p.screens = vec![screen(0, "C", 3840, true)];
        assert_eq!(who(&mut p), None);
    }

    #[test]
    fn the_timer_leaves_out_its_pauses() {
        let mut t = Timer { since: Some(10.0), ..Timer::default() };
        t.pause(25.0, true);
        assert_eq!(clock(t.elapsed(100.0)), "0:15");
        t.pause(100.0, false);
        assert_eq!(clock(t.elapsed(3700.0)), "1:00:15");
        t.pause(3700.0, true);
        t.reset(3700.0);
        assert_eq!(clock(t.elapsed(3800.0)), "0:00", "a paused timer went on after its reset");
    }

    #[test]
    fn the_presenter_views_texts_are_readable() {
        {
            let t = Tokens::dark();
            for (text, on) in [
                (t.text, t.frame),
                (t.text_muted, t.frame),
                (t.warning, t.frame),
                (t.text, t.surface),
                (t.text_muted, t.surface),
                (t.warning, t.surface),
            ] {
                assert!(crate::theme::contrast(text, on) >= 4.5, "{text:?} on {on:?}");
            }
        }
    }
}
