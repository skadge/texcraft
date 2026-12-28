//! The speaker's notes of the slide presented, for the presenter view only: the audience's window
//! never draws them.
//!
//! - **Where they come from:** a second PDF, with the notes set to be read from afar, built off the
//!   window's thread from the sources the PDF was built from ([`texcraft_engine::Session::notes_build`]):
//!   beamer leaves a `\note` out of a document's own PDF unless it is told to show them. When it is,
//!   beside the slides or on pages between them ([`crate::deck`]), those are shown until the second
//!   PDF is there, or if it fails. The slides do not wait for it, and without any notes to show the
//!   presenter reads why.
//! - **What is shown** is the note as beamer typeset it, cut out of its page and enlarged: the text
//!   alone would lose a formula, a list's shape and a word in bold. Its text goes to screen readers.
//!   It is drawn light on dark, as the rest of the presenter view, unless it is mostly a picture.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use egui::{RichText, Sense, WidgetInfo, vec2};
use serde_json::{Value, json};
use texcraft_engine::{NOTE_GAP, NOTE_RULE, NOTE_WIDTH};
use texcraft_preview::{Document, Image, Note};

use crate::deck::{self, Area, Deck, NotesIn};
use crate::pdf_view::{Drawings, Key};
use crate::theme::Tokens;
use crate::{App, ui_cmd, widgets};

/// How far the notes' text is made larger or smaller, times its first size.
const SCALE: std::ops::RangeInclusive<f32> = 0.5..=4.0;
const STEP: f32 = 1.2;
/// The most a point of the notes takes of the window's, before the user's choice.
const LARGEST: f32 = 3.5;
/// How wide the text of a note is on a page of notes of beamer's own, of the page's width.
const TEXT_WIDTH: f32 = 0.88;
/// The most the drawings of notes take (RGBA, in bytes).
const KEPT_BYTES: usize = 32 << 20;

/// A part of a page of notes, to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct NoteKey {
    page: usize,
    /// Its [`Area`], as bits.
    area: [u32; 4],
}

impl Key for NoteKey {
    fn page(self) -> usize {
        self.page
    }

    fn draw(self, doc: &Document, scale: f32) -> Result<Image, texcraft_preview::Error> {
        let mut image = doc.render_area(self.page, scale, self.area.map(f32::from_bits))?;
        let (paper, ink) = (paper(), Tokens::dark().text);
        darken(&mut image.rgba, [paper.r(), paper.g(), paper.b()], [ink.r(), ink.g(), ink.b()]);
        Ok(image)
    }
}

/// What the notes are on.
fn paper() -> egui::Color32 {
    Tokens::dark().surface
}

/// Turns a note on white paper into one on `paper`: black becomes `ink`, and a colour stays that
/// colour, dark ones light. One that is mostly not white (a photograph) is left as it is.
fn darken(rgba: &mut [u8], paper: [u8; 3], ink: [u8; 3]) {
    let white = rgba.chunks_exact(4).filter(|p| p.iter().all(|c| *c > 235)).count();
    if white * 8 < rgba.len() {
        return;
    }
    for pixel in rgba.chunks_exact_mut(4) {
        let [r, g, b, _] = pixel else { continue };
        let turn = 255 - i32::from(*(&*r).max(g).max(b)) - i32::from(*(&*r).min(g).min(b));
        for ((c, paper), ink) in [r, g, b].into_iter().zip(paper).zip(ink) {
            let (light, paper, ink) = (i32::from(*c) + turn, i32::from(paper), i32::from(ink));
            *c = (paper + light * (ink - paper) / 255).clamp(0, 255) as u8;
        }
    }
}

/// A note, and how many points of its page the text would take for a full line.
#[derive(Clone)]
struct Seen {
    note: Note,
    line: f32,
}

/// The notes found so far, by their page; `None` for a page of notes without any.
#[derive(Default)]
struct Scan {
    pages: HashMap<usize, Option<Seen>>,
    done: bool,
}

/// A PDF with notes.
struct Pages {
    doc: Arc<Document>,
    generation: u64,
    /// The slides' pages in it, when it is the second PDF.
    own: Option<Vec<usize>>,
    scan: Arc<Mutex<Scan>>,
}

/// The second PDF.
#[derive(Default)]
enum Second {
    /// Not built: there are no notes, or no sources.
    #[default]
    Nothing,
    Building(Receiver<Result<Vec<u8>, String>>),
    Failed(String),
    Found(Pages),
}

pub(crate) struct SpeakerNotes {
    /// The PDF's generation they are of.
    of: Option<u64>,
    /// Those in the PDF presented.
    own: Option<Pages>,
    second: Second,
    drawings: Drawings<NoteKey>,
    /// How far to scroll them, in lines, next frame.
    scroll: f32,
}

impl Default for SpeakerNotes {
    fn default() -> Self {
        Self { of: None, own: None, second: Second::Nothing, drawings: Drawings::new("speaker-notes"), scroll: 0.0 }
    }
}

impl SpeakerNotes {
    /// The notes to show, as far as they are there.
    fn pages(&self) -> Option<&Pages> {
        if let Second::Found(pages) = &self.second { Some(pages) } else { self.own.as_ref() }
    }

    /// The presentation ended: a second PDF that failed is tried again for the next one.
    pub fn ended(&mut self) {
        if matches!(self.second, Second::Failed(_)) {
            self.of = None;
        }
    }
}

fn lock(scan: &Mutex<Scan>) -> std::sync::MutexGuard<'_, Scan> {
    scan.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The note on page `page` of the second PDF, without the line under it, which tells how much
/// smaller than the others it was drawn to fit.
fn of_own_page(mut note: Note) -> Option<Seen> {
    let [l, t, r, b] = note.area;
    // The area keeps a little paper around the ink.
    let scale = ((r - l - 4.0) / NOTE_WIDTH).clamp(0.01, 1.0);
    note.area[3] = b - 2.0 - (NOTE_RULE + NOTE_GAP / 2.0) * scale;
    (note.area[3] - t > (NOTE_GAP + 2.0) * scale).then_some(Seen { note, line: NOTE_WIDTH * scale })
}

/// Looks for the note of each of `pages` of `doc` on a thread of its own, in that order. It stops
/// when nothing waits for them anymore.
fn look(ctx: &egui::Context, doc: Arc<Document>, pages: Vec<(usize, Area)>, own: bool) -> Arc<Mutex<Scan>> {
    let scan = Arc::new(Mutex::new(Scan::default()));
    let (found, ctx): (Weak<Mutex<Scan>>, _) = (Arc::downgrade(&scan), ctx.clone());
    let spawned = std::thread::Builder::new().name("texcraft-notes".to_owned()).spawn(move || {
        for (page, area) in pages {
            let note = texcraft_engine::guard::catch_panic(|| doc.note(page, area).ok().flatten()).ok().flatten();
            let seen = match note {
                Some(note) if own => of_own_page(note),
                note => note.map(|note| Seen { note, line: (area[2] - area[0]) * TEXT_WIDTH }),
            };
            let Some(scan) = found.upgrade() else { return };
            lock(&scan).pages.insert(page, seen);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
        if let Some(scan) = found.upgrade() {
            lock(&scan).done = true;
        }
    });
    if let Err(e) = spawned {
        log::warn!("the speaker's notes are not looked for: {e}");
        lock(&scan).done = true;
    }
    scan
}

impl Pages {
    /// The pages with the notes of the slide on page `page` of the presentation's PDF.
    fn of(&self, deck: &Deck, page: usize) -> Vec<usize> {
        match &self.own {
            Some(slides) => deck::notes_after(slides, deck.position(page), self.doc.page_count()),
            None => deck.note_pages(page, self.doc.page_count()),
        }
    }

    /// Those notes, as far as they were found.
    fn notes(&self, deck: &Deck, page: usize) -> Vec<(usize, Seen)> {
        let scan = lock(&self.scan);
        self.of(deck, page).into_iter().filter_map(|p| Some((p, scan.pages.get(&p)?.clone()?))).collect()
    }

    /// `doc`'s notes, the ones of page `now` of the presentation's PDF looked for first.
    fn find(ctx: &egui::Context, doc: Arc<Document>, generation: u64, own: Option<Vec<usize>>, deck: &Deck, now: usize) -> Self {
        let pages = Pages { doc, generation, own, scan: Arc::default() };
        let sizes = pages.doc.page_sizes();
        let area = |page: usize| {
            let size = *sizes.get(page)?;
            Some((
                page,
                match deck.notes {
                    NotesIn::Beside(side) if pages.own.is_none() => deck::half(size, side, false),
                    _ => [0.0, 0.0, size[0], size[1]],
                },
            ))
        };
        let (at, count) = (deck.position(now), deck.len());
        let order = (at..count).chain(0..at).flat_map(|i| pages.of(deck, deck.page(i))).filter_map(area).collect();
        let scan = look(ctx, Arc::clone(&pages.doc), order, pages.own.is_some());
        Pages { scan, ..pages }
    }
}

/// Before the presenter view is drawn: the notes of the PDF presented, looked for or built once.
pub(crate) fn follow(app: &mut App, ctx: &egui::Context) {
    let Some((page, (doc, generation))) = app.pdf.presenting().zip(app.pdf.document().map(|(d, g)| (Arc::clone(d), g))) else { return };
    let deck = Arc::clone(app.pdf.deck());
    if app.notes.of != Some(generation) {
        let own = (deck.notes != NotesIn::Nowhere).then(|| Pages::find(ctx, doc, generation, None, &deck, page));
        let written = app.view.draft.is_none() && app.session.slide_notes().is_some_and(|n| n.written);
        let second = if written { build(app, ctx) } else { Second::Nothing };
        app.notes = SpeakerNotes { of: Some(generation), own, second, ..SpeakerNotes::default() };
    }
    let Second::Building(built) = &app.notes.second else { return };
    let built = match built.try_recv() {
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => Err(tl!("The build stopped unexpectedly.").to_owned()),
        Ok(built) => built,
    };
    let opened = built.and_then(|bytes| Document::open(Arc::new(bytes)).map_err(|e| e.to_string())).and_then(|doc| {
        let slides = deck::between(&doc);
        if slides.len() == deck.len() {
            Ok(Pages::find(ctx, Arc::new(doc), generation, Some(slides), &deck, page))
        } else {
            Err(tl!("With them, the document has other slides.").to_owned())
        }
    });
    if opened.is_ok() {
        app.notes.drawings = Drawings::new("speaker-notes");
    }
    app.notes.second = opened.map_or_else(Second::Failed, Second::Found);
}

/// Builds the second PDF, on a thread of its own.
fn build(app: &App, ctx: &egui::Context) -> Second {
    let build = match app.session.notes_build() {
        Ok(build) => build,
        Err(why) => return Second::Failed(crate::i18n::msg(&why)),
    };
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("texcraft-notes-build".to_owned()).spawn(move || {
        let _ = tx.send(build());
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    });
    match spawned {
        Ok(_) => Second::Building(rx),
        Err(e) => Second::Failed(e.to_string()),
    }
}

/// Whether the presenter view keeps room for notes: the presentation has some, or may.
pub(crate) fn any(app: &App) -> bool {
    match app.notes.pages() {
        None => !matches!(app.notes.second, Second::Nothing),
        Some(pages) => {
            let scan = lock(&pages.scan);
            !scan.done || scan.pages.values().any(Option::is_some)
        }
    }
}

/// The notes of the slide presented, in the room left in `ui`; nothing when it has none.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    let t = app.tokens;
    let Some(page) = app.pdf.presenting() else { return };
    let deck = Arc::clone(app.pdf.deck());
    let Some(pages) = app.notes.pages() else {
        let (text, color) = match &app.notes.second {
            Second::Building(_) => (tl!("Preparing the notes…").to_owned(), t.text_muted),
            Second::Failed(why) => (tf!("The notes are not shown. {why}", why = why), t.warning),
            _ => return,
        };
        let said = ui.label(RichText::new(&text).font(t.body()).color(color));
        crate::status::announce(ui, &said, &text);
        return;
    };
    let notes = pages.notes(&deck, page);
    if notes.is_empty() {
        app.notes.scroll = 0.0;
        return;
    }
    let mut run = None;
    ui.horizontal(|ui| {
        let t = t.enlarged();
        ui.set_min_height(t.toolbar_height - 2.0 * t.unit);
        ui.label(RichText::new(tl!("Notes")).font(t.strong()).color(t.text));
        let scale = app.prefs.notes_scale;
        for (icon, text, key, id, on) in [
            ("minus", tl!("Smaller Notes"), "-", "view.present.notes_smaller", scale > *SCALE.start()),
            ("plus", tl!("Larger Notes"), "+", "view.present.notes_larger", scale < *SCALE.end()),
        ] {
            if widgets::icon_button_tip(ui, &t, icon, (text, &format!("{text} ({key})")), on).clicked() {
                run = Some(id);
            }
        }
    });
    let room = ui.available_width() - ui.spacing().scroll.bar_width - 2.0 * t.unit;
    let (doc, generation) = (Arc::clone(&pages.doc), pages.generation);
    let pixels = ui.ctx().pixels_per_point();
    let most = ui.input(|i| i.max_texture_side) as f32;
    // A note's part of its page, and the window's points a point of it takes.
    let shown: Vec<(NoteKey, egui::Vec2, f32, String)> = notes
        .into_iter()
        .map(|(page, seen)| {
            let [l, top, r, b] = seen.note.area;
            let zoom = (room / seen.line).min(LARGEST * NOTE_WIDTH / seen.line.min(NOTE_WIDTH)) * app.prefs.notes_scale;
            (NoteKey { page, area: seen.note.area.map(f32::to_bits) }, vec2(r - l, b - top) * zoom, zoom, seen.note.text)
        })
        .collect();
    let drawings = &mut app.notes.drawings;
    drawings.receive(ui.ctx(), generation);
    // One scale for all of a slide's: the largest asked.
    let largest = shown.iter().map(|(_, size, _, _)| size.x.max(size.y) * pixels).fold(1.0, f32::max);
    let scale = shown.iter().map(|(_, _, zoom, _)| *zoom).fold(0.1, f32::max) * pixels * (most / largest).min(1.0);
    let keys: Vec<NoteKey> = shown.iter().map(|(key, ..)| *key).collect();
    drawings.request(ui.ctx(), &doc, generation, &keys, scale);
    drawings.keep_near(&keys.iter().map(|k| k.page).collect::<Vec<_>>(), KEPT_BYTES);
    let scroll = std::mem::take(&mut app.notes.scroll);
    let drawings = &app.notes.drawings;
    let area = egui::ScrollArea::both().id_salt(("speaker-notes", page)).auto_shrink([false, true]);
    area.show(ui, |ui| {
        if scroll != 0.0 {
            ui.scroll_with_delta(vec2(0.0, -scroll * t.reading_size * t.reading_leading * 2.0));
        }
        for (key, size, _, text) in &shown {
            let (rect, r) = ui.allocate_exact_size(*size, Sense::hover());
            let name = if text.is_empty() { tl!("Notes: a picture").to_owned() } else { tf!("Notes: {text}", text = text) };
            r.widget_info(|| WidgetInfo::labeled(egui::Role::Image, true, &name));
            ui.painter().rect_filled(rect, 0.0, paper());
            if let Some(texture) = drawings.texture(*key) {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().image(texture.id(), rect, uv, egui::Color32::WHITE);
            }
            ui.add_space(2.0 * t.unit);
        }
    });
    if let Some(id) = run {
        ui_cmd::run(app, id);
    }
}

/// Why the notes' commands cannot run now, if they cannot.
pub(crate) fn enabled(app: &App) -> Result<(), String> {
    if app.pdf.presenting().is_none() || !app.presenter.on_two_screens() {
        return Err(tl!("The notes are in the presenter view, which a presentation has on two screens.").to_owned());
    }
    if any(app) { Ok(()) } else { Err(tl!("The presentation has no notes.").to_owned()) }
}

/// `view.present.notes_larger`, `view.present.notes_smaller`, and `view.present.notes_scroll`
/// (`{"by": 3}`: so many lines down, up when negative).
pub(crate) fn command(app: &mut App, id: &str, params: &Value) {
    if let Err(why) = enabled(app) {
        app.view.status = Some((why, true));
        return;
    }
    if id == "view.present.notes_scroll" {
        app.notes.scroll += params.get("by").and_then(Value::as_f64).unwrap_or(1.0).clamp(-1000.0, 1000.0) as f32;
        return;
    }
    let by = if id == "view.present.notes_larger" { STEP } else { 1.0 / STEP };
    app.prefs.notes_scale = (app.prefs.notes_scale * by).clamp(*SCALE.start(), *SCALE.end());
    app.prefs_changed = true;
}

/// For `ui.inspect`: whether there are notes, and the slide's.
pub(crate) fn inspect(app: &App) -> Value {
    let n = &app.notes;
    let state = match (&n.second, &n.own) {
        (Second::Building(_), _) => "preparing",
        (Second::Failed(_), None) => "failed",
        (Second::Nothing, None) => "none",
        _ => "ready",
    };
    let problem = if let Second::Failed(why) = &n.second { Some(why) } else { None };
    let text = n.pages().zip(app.pdf.presenting()).and_then(|(pages, page)| {
        let notes = pages.notes(app.pdf.deck(), page);
        (!notes.is_empty()).then(|| notes.into_iter().map(|(_, s)| s.note.text).collect::<Vec<_>>().join("\n"))
    });
    json!({"state": state, "problem": problem, "text": text, "scale": app.prefs.notes_scale})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_light_on_dark_and_keeps_its_colours_and_a_photograph_is_left_alone() {
        let (paper, ink) = ([30, 32, 36], [230, 232, 236]);
        let (white, black, blue) = ([255; 4], [0, 0, 0, 255], [0, 0, 160, 255]);
        let mut note = [[white; 6].as_flattened(), &black, &blue].concat();
        darken(&mut note, paper, ink);
        let at = |i: usize| [note[4 * i], note[4 * i + 1], note[4 * i + 2]];
        assert_eq!((at(0), at(6)), (paper, ink));
        let [r, g, b] = at(7);
        assert!(b > r + 50 && r > paper[0] && g > paper[1], "{:?}", at(7));
        let photograph = [[90, 120, 60, 255]; 8].concat();
        let mut same = photograph.clone();
        darken(&mut same, paper, ink);
        assert_eq!(same, photograph);
    }
}
