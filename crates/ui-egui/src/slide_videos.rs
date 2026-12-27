//! The videos of the slide presented (issue #246): found on its page by texcraft-preview, played
//! by texcraft-video, drawn in their place on the slide in both windows of a presentation.
//!
//! - **One player a video**, whichever windows draw it: the slides' window and the presenter's share
//!   this module's [`SlideVideos`], so a video is decoded once and heard once.
//! - **Until it plays** a video is the slide's own drawing there. A click on it, `P`, or its Play
//!   button plays or pauses it; the keys that change the slide always do.
//! - **Another slide** ends the videos. The next step of the same slide with the same video in the
//!   same place goes on playing it.
//! - **What does not play** is said in words to the presenter, and only marked on the slide the
//!   audience sees.
//! - **A PDF is not trusted:** a link that would start a program is never followed; its file is
//!   played if its contents are a video's, and it is looked for in the project only
//!   ([`texcraft_engine::Session::slide_file`]). Nothing is fetched.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use egui::{Color32, RichText, Sense, ViewportId, WidgetInfo, vec2};
use serde_json::{Value, json};
use texcraft_engine::{SlideFile, SlideFileProblem};
use texcraft_preview::{Document, Media, MediaFile, MediaOptions, Placed};
use texcraft_video::{Frame, Options, Phase, Player, Problem, Sound, Source};

use crate::theme::Tokens;
use crate::{App, icons, ui_cmd, widgets};

/// The most videos of one slide that play: each has its decoder, with its memory.
const MAX_VIDEOS: usize = 8;
/// How different the shapes of a video and of its place may be for it to be stretched to fill it:
/// more, and it keeps its shape, on black.
const NEARLY: f32 = 0.03;

/// The videos, as the windows of a presentation share them.
pub(crate) type Shared = Arc<Mutex<SlideVideos>>;

#[derive(Default)]
pub(crate) struct SlideVideos {
    /// The PDF's generation and the page they are on, and its slide when the slides are known.
    at: Option<(u64, usize)>,
    slide: Option<usize>,
    list: Vec<Video>,
    /// The presenter turned the sound off, for the whole presentation.
    muted: bool,
    /// The windows that drew them, to draw them again when something changes.
    windows: Arc<Mutex<Vec<ViewportId>>>,
}

struct Video {
    media: Media,
    /// Its player, or why it has none.
    player: Result<Player, String>,
    /// It was played: its pictures take the place of the slide's drawing.
    begun: bool,
    drawn: Option<(Arc<Frame>, egui::TextureHandle)>,
}

pub(crate) fn lock(videos: &Shared) -> MutexGuard<'_, SlideVideos> {
    videos.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What to tell a person about `problem`.
fn words(problem: &Problem) -> String {
    match problem {
        Problem::Missing => tl!("The file is not there. Its path starts from the main document's folder.").to_owned(),
        Problem::Unreadable(why) => tf!("The file could not be read: {why}", why = why),
        Problem::NotAVideo => tl!("The file is not a video.").to_owned(),
        Problem::Unsupported(what) => tf!("TeXCraft does not play {format} videos. MP4 with H.264, or WebM, plays.", format = what),
        Problem::Damaged(why) => tf!("The video is damaged: {why}", why = why),
        Problem::TooLarge(w, h) => tf!("The video's pictures are too large ({width} × {height}): 4096 × 2304 is the most.", width = w, height = h),
        Problem::InBrowser => tl!("Videos do not play in the browser yet; the desktop app plays them.").to_owned(),
        Problem::Internal(why) => why.clone(),
    }
}

impl Video {
    fn failure(&self) -> Option<String> {
        match &self.player {
            Err(why) => Some(why.clone()),
            Ok(p) => match p.status().phase {
                Phase::Failed(problem) => Some(words(&problem)),
                _ => None,
            },
        }
    }

    fn playing(&self) -> bool {
        self.player.as_ref().is_ok_and(|p| match p.status().phase {
            Phase::Playing => true,
            // It plays as soon as it can.
            Phase::Opening => self.begun,
            _ => false,
        })
    }

    /// Whether it goes on as `other`, on another page: the same file, in the same place.
    fn is(&self, other: &Media) -> bool {
        let near = self.media.rect.iter().zip(other.rect).all(|(a, b)| (a - b).abs() < 1.0);
        near && self.media.file == other.file && self.media.placed == other.placed && self.media.options == other.options
    }
}

/// Whether a link to `media` was meant as a video, when its file cannot tell.
fn meant_as_video(media: &Media) -> bool {
    let known = ["mp4", "m4v", "mov", "webm", "mkv", "avi", "mpg", "mpeg", "ogv", "wmv", "flv"];
    let extension = media.name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    media.placed != Placed::Launch || media.options != MediaOptions::default() || known.contains(&extension.as_str())
}

/// Where the pictures of `media` come from; `Err(None)` when it is no video, else why it is not
/// played.
fn source(app: &App, doc: &Arc<Document>, media: &Media) -> Result<Source, Option<String>> {
    let refused = |why: String| meant_as_video(media).then_some(why);
    match &media.file {
        MediaFile::Path(path) => {
            let file = app.session.slide_file(path).map_err(|problem| {
                refused(match problem {
                    SlideFileProblem::Missing => words(&Problem::Missing),
                    SlideFileProblem::Outside => tl!("The file is outside the project. Copy it into the project's folder.").to_owned(),
                    SlideFileProblem::Refused(why) => why,
                })
            })?;
            // A link can launch anything: what it leads to is a video only by its contents.
            if media.placed == Placed::Launch && !texcraft_video::is_video(&file.head(12)) {
                return Err(refused(words(&Problem::NotAVideo)));
            }
            Ok(match file {
                SlideFile::Disk(path) => Source::File(path),
                SlideFile::Memory(bytes) => Source::Load(Box::new(move || Some(bytes.to_vec()))),
            })
        }
        MediaFile::Embedded(file) => {
            let (doc, file) = (Arc::clone(doc), *file);
            Ok(Source::Load(Box::new(move || doc.embedded(file))))
        }
        MediaFile::Web(_) => Err(refused(tl!("The video is on the web, and TeXCraft fetches none. Put the file in the project.").to_owned())),
        MediaFile::NotEmbedded(_) => Err(refused(tl!("The video is not inside the PDF.").to_owned())),
    }
}

/// Before the slide is drawn: the videos of the page presented, those of another slide ended.
pub(crate) fn follow(app: &mut App, ctx: &egui::Context) {
    let shared = Arc::clone(&app.pdf.videos);
    let mut videos = lock(&shared);
    let shown = app.pdf.presenting().zip(app.pdf.document().map(|(d, g)| (Arc::clone(d), g)));
    let Some((page, (doc, generation))) = shown else {
        if videos.at.is_some() {
            tell_failures(app, &videos.list);
            *videos = SlideVideos::default();
        }
        return;
    };
    if videos.at == Some((generation, page)) {
        return;
    }
    let slide = app.pdf.slide_place(page).map(|p| p.slide);
    // Without the slides, a page next to the last one with the same video may be its next step.
    let same_slide = videos.at.is_some_and(|(_, old)| match (videos.slide, slide) {
        (Some(a), Some(b)) => a == b,
        _ => app.pdf.deck().position(old).abs_diff(app.pdf.deck().position(page)) <= 1,
    });
    let mut before = if same_slide { std::mem::take(&mut videos.list) } else { Vec::new() };
    tell_failures(app, &videos.list);
    videos.list.clear();
    (videos.at, videos.slide) = (Some((generation, page)), slide);
    let (windows, muted) = (Arc::clone(&videos.windows), videos.muted);
    let size = doc.page_sizes().get(page).copied().unwrap_or_default();
    let [left, top, right, bottom] = app.pdf.deck().slide_area(size);
    for media in doc.media(page) {
        // Not one in the notes beside the slide.
        let [l, t, r, b] = media.rect;
        if r <= left || l >= right || b <= top || t >= bottom {
            continue;
        }
        if let Some(i) = before.iter().position(|v| v.is(&media)) {
            let kept = before.swap_remove(i);
            videos.list.push(Video { media, ..kept });
            continue;
        }
        let source = match source(app, &doc, &media) {
            Err(None) => continue,
            Err(Some(why)) => Err(why),
            Ok(_) if videos.list.len() >= MAX_VIDEOS => Err(tf!("A slide plays {n} videos at most.", n = MAX_VIDEOS)),
            Ok(source) => Ok(source),
        };
        let player = source.map(|source| {
            let o = media.options;
            let options = Options { play: o.autostart, repeat: o.repeat, muted: o.muted || muted, start: o.start, stop: o.stop };
            let (ctx, windows) = (ctx.clone(), Arc::clone(&windows));
            Player::open(source, options, move || {
                for window in windows.lock().unwrap_or_else(PoisonError::into_inner).iter() {
                    ctx.request_repaint_of(*window);
                }
                ctx.request_repaint_of(ViewportId::ROOT);
            })
        });
        videos.list.push(Video { begun: media.options.autostart, media, player, drawn: None });
    }
    ctx.request_repaint();
}

/// What did not play on the slide left, for the status bar once the presentation is over: with one
/// window nothing else says it in words.
fn tell_failures(app: &mut App, left: &[Video]) {
    if let Some(text) = left.iter().find_map(|v| v.failure().map(|why| format!("{}: {why}", v.media.name))) {
        app.view.status = Some((text, true));
    }
}

impl SlideVideos {
    /// Draws the videos of page `p`, itself drawn at `page`; the one clicked.
    pub fn show(&mut self, ui: &mut egui::Ui, t: &Tokens, p: usize, page: egui::Rect, zoom: f32) -> Option<usize> {
        if self.at.is_none_or(|(_, at)| at != p) || self.list.is_empty() {
            return None;
        }
        let window = ui.ctx().viewport_id();
        let mut windows = self.windows.lock().unwrap_or_else(PoisonError::into_inner);
        if !windows.contains(&window) {
            windows.push(window);
        }
        drop(windows);
        let mut clicked = None;
        for (i, video) in self.list.iter_mut().enumerate() {
            let [l, top, r, b] = video.media.rect;
            let place = egui::Rect::from_min_max(page.min + vec2(l, top) * zoom, page.min + vec2(r, b) * zoom);
            let id = ui.scope_id().with(("slide-video", i));
            let name = video.media.name.clone();
            if let Some(why) = video.failure() {
                let r = ui.interact(place, id, Sense::hover());
                r.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, tf!("Video {name}: {why}", name = name, why = why)));
                let side = t.icon_size + 2.0 * t.unit;
                let mark = egui::Rect::from_min_size(place.min + vec2(t.unit, t.unit), vec2(side, side));
                ui.painter().rect_filled(mark, t.corner(), t.raised);
                icons::paint(ui, mark, "circle-exclamation-point", t.icon_size, t.text_muted);
                continue;
            }
            video.paint(ui, place);
            let r = ui.interact(place, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let label = if video.playing() { tf!("Pause video {name}", name = name) } else { tf!("Play video {name}", name = name) };
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, &label));
            widgets::focus_ring(ui, t, &r, place, 0.0);
            if r.clicked() {
                clicked = Some(i);
            }
        }
        clicked
    }
}

impl Video {
    /// The picture due now, once it was played.
    fn paint(&mut self, ui: &egui::Ui, place: egui::Rect) {
        let Ok(player) = &self.player else { return };
        if !self.begun {
            return;
        }
        if let Some(wait) = player.next_in() {
            ui.ctx().request_repaint_after(wait);
        }
        let Some(frame) = player.frame() else { return };
        if self.drawn.as_ref().is_none_or(|(f, _)| !Arc::ptr_eq(f, &frame)) {
            let size = [frame.width as usize, frame.height as usize];
            let pixels: Vec<Color32> = frame.rgba.chunks_exact(4).map(|p| Color32::from_rgb(p[0], p[1], p[2])).collect();
            if pixels.len() != size[0] * size[1] {
                return;
            }
            let image = egui::ColorImage::new(size, pixels);
            let texture = match self.drawn.take() {
                Some((_, mut texture)) => {
                    texture.set(image, egui::TextureOptions::LINEAR);
                    texture
                }
                None => ui.ctx().load_texture("slide-video", image, egui::TextureOptions::LINEAR),
            };
            self.drawn = Some((frame, texture));
        }
        let Some((frame, texture)) = &self.drawn else { return };
        let at = fitted(place, frame.aspect);
        if at != place {
            ui.painter().rect_filled(place, 0.0, Color32::BLACK);
        }
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), at, uv, Color32::WHITE);
    }
}

/// Where in `place` a video `aspect` times as wide as high goes.
fn fitted(place: egui::Rect, aspect: f32) -> egui::Rect {
    if !(aspect.is_finite() && aspect > 0.0) || (aspect / place.aspect_ratio() - 1.0).abs() <= NEARLY {
        return place;
    }
    let size =
        if aspect > place.aspect_ratio() { vec2(place.width(), place.width() / aspect) } else { vec2(place.height() * aspect, place.height()) };
    egui::Rect::from_center_size(place.center(), size)
}

/// Whether the slide presented has a video.
pub(crate) fn any(app: &App) -> bool {
    !lock(&app.pdf.videos).list.is_empty()
}

/// A row for each video of the slide in the presenter view: what it is, Play or Pause, its time
/// and where it is, its sound, or why it does not play.
pub(crate) fn rows(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let shared = Arc::clone(&app.pdf.videos);
    let mut run: Option<(&str, Value)> = None;
    let videos = lock(&shared);
    for (i, video) in videos.list.iter().enumerate() {
        let (n, name) = (i + 1, video.media.name.as_str());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0 * t.unit, 2.0 * t.unit);
            if let Some(why) = video.failure() {
                let text = tf!("Video {name}: {why}", name = name, why = why);
                let said = ui.label(RichText::new(&text).font(t.body()).color(t.warning));
                crate::status::announce(ui, &said, &text);
                return;
            }
            let Ok(player) = &video.player else { return };
            let status = player.status();
            let on = video.playing();
            let (icon, text) = if on { (None, tl!("Pause Video")) } else { (Some("play"), tl!("Play Video")) };
            if widgets::framed_button(ui, &t, icon, text, &format!("{text} (P): {name}"), true).clicked() {
                run = Some(("view.present.video_play", json!({"video": n, "on": !on})));
            }
            if let Some(length) = status.length.filter(|_| !video.media.options.no_progress) {
                let mut at = status.position;
                ui.spacing_mut().slider_width = t.settings_field_width;
                let slider = ui.add(egui::Slider::new(&mut at, 0.0..=length).show_value(false).trailing_fill(true));
                slider.widget_info(|| WidgetInfo::slider(true, at, tf!("Position in {name}, in seconds", name = name)));
                if slider.changed() {
                    run = Some(("view.present.video_seek", json!({"video": n, "seconds": at})));
                }
                let time = format!("{} / {}", crate::presenter::clock(at), crate::presenter::clock(length));
                ui.label(RichText::new(time).font(t.body()).color(t.text));
            }
            match &status.sound {
                Sound::Unavailable(why) => {
                    ui.label(RichText::new(tf!("No sound: {why}", why = why)).font(t.body()).color(t.warning));
                }
                Sound::On | Sound::Muted if !video.media.options.muted => {
                    let text = if videos.muted { tl!("Unmute") } else { tl!("Mute") };
                    if widgets::framed_button(ui, &t, None, text, &format!("{text} (M)"), true).clicked() {
                        run = Some(("view.present.video_mute", json!({"on": !videos.muted})));
                    }
                }
                _ => {}
            }
            let state = match status.phase {
                _ if !video.begun => tf!("{name}: not played yet", name = name),
                Phase::Opening => tf!("{name}: opening", name = name),
                Phase::Playing => tf!("{name}: playing", name = name),
                Phase::Ended => tf!("{name}: ended", name = name),
                Phase::Paused | Phase::Failed(_) => tf!("{name}: paused", name = name),
            };
            let said = ui.label(RichText::new(&state).font(t.body()).color(t.text_muted));
            crate::status::announce(ui, &said, &state);
        });
        ui.add_space(2.0 * t.unit);
        if video.playing() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    drop(videos);
    if let Some((id, params)) = run {
        ui_cmd::run_with(app, id, &params);
        ui.ctx().request_repaint();
    }
}

/// Why the video commands cannot run now, if they cannot.
pub(crate) fn enabled(app: &App) -> Result<(), String> {
    if app.pdf.presenting().is_none() {
        return Err(tl!("No presentation is running: start one with Present the PDF.").to_owned());
    }
    if any(app) { Ok(()) } else { Err(tl!("The slide has no video.").to_owned()) }
}

/// `view.present.video_play` (`{on}`, or switched), `view.present.video_seek` (`{seconds}` from the
/// start of the part played, or `{by}` from where it is) and `view.present.video_mute` (`{on}`, or
/// switched: every video of the presentation). `{video}` is its number on the slide, from 1;
/// without it all of the slide's are meant: they pause when one plays, and play when none does.
pub(crate) fn command(app: &mut App, id: &str, params: &Value) {
    let shared = Arc::clone(&app.pdf.videos);
    let done = enabled(app).and_then(|()| run(&mut lock(&shared), id, params));
    if let Err(why) = done {
        app.view.status = Some((why, true));
    }
}

fn run(videos: &mut SlideVideos, id: &str, params: &Value) -> Result<(), String> {
    let on = params.get("on").and_then(Value::as_bool);
    if id == "view.present.video_mute" {
        videos.muted = on.unwrap_or(!videos.muted);
        for v in &videos.list {
            if let Ok(p) = &v.player {
                p.set_muted(videos.muted || v.media.options.muted);
            }
        }
        return Ok(());
    }
    let meant = match params.get("video") {
        None => 0..videos.list.len(),
        Some(n) => {
            let n = n.as_u64().and_then(|n| usize::try_from(n).ok()?.checked_sub(1)).filter(|n| *n < videos.list.len());
            let i = n.ok_or_else(|| tf!("Give the video as a number from 1 to {count}.", count = videos.list.len()))?;
            i..i + 1
        }
    };
    let list = videos.list.get_mut(meant).unwrap_or_default();
    // One that does not play does not keep the others from it.
    if let Some(why) = list.iter().map(|v| v.failure().map(|why| format!("{}: {why}", v.media.name))).collect::<Option<Vec<_>>>() {
        return Err(why.into_iter().next().unwrap_or_else(|| tl!("The slide has no video.").to_owned()));
    }
    let number = |key: &str| params.get(key).and_then(Value::as_f64);
    if id == "view.present.video_seek" && number("seconds").or(number("by")).is_none() {
        return Err(tl!("Give the time to go to, in seconds.").to_owned());
    }
    let on = on.unwrap_or(!list.iter().any(Video::playing));
    for video in list.iter_mut().filter(|v| v.failure().is_none()) {
        let Ok(player) = &video.player else { continue };
        if id == "view.present.video_play" {
            player.set_playing(on);
            video.begun |= on;
        } else if let Some(to) = number("seconds").or_else(|| number("by").map(|by| player.status().position + by)) {
            player.seek(to.max(0.0));
            // Its picture there is shown, though it was not played yet.
            video.begun = true;
        }
    }
    Ok(())
}

/// For `ui.inspect`: the slide's videos.
pub(crate) fn inspect(app: &App) -> Value {
    let videos = lock(&app.pdf.videos);
    let one = |(i, v): (usize, &Video)| {
        let status = v.player.as_ref().ok().map(Player::status);
        let state = match status.as_ref().map(|s| &s.phase) {
            None | Some(Phase::Failed(_)) => "failed",
            Some(_) if !v.begun => "not_played",
            Some(Phase::Opening) => "opening",
            Some(Phase::Playing) => "playing",
            Some(Phase::Paused) => "paused",
            Some(Phase::Ended) => "ended",
        };
        let sound = status.as_ref().map(|s| match &s.sound {
            Sound::None => "none".to_owned(),
            Sound::On => "on".to_owned(),
            Sound::Muted => "muted".to_owned(),
            Sound::Unavailable(why) => why.clone(),
        });
        json!({
            "video": i + 1,
            "name": v.media.name,
            "state": state,
            "problem": v.failure(),
            "position": status.as_ref().map(|s| s.position),
            "length": status.as_ref().and_then(|s| s.length),
            "sound": sound,
            "dropped": status.as_ref().map(|s| s.dropped),
            "repeats": v.media.options.repeat,
        })
    };
    videos.list.iter().enumerate().map(one).collect()
}
