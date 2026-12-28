//! The PDF preview: the pages of the last PDF a build wrote, stacked on the canvas with a soft
//! shadow, drawn by texcraft-preview at the zoom and the screen's pixel density. Pages are drawn
//! off the window's thread (a page or so a frame in the browser), those in view first, then those
//! around them; until a page is drawn it shows as drawn before, or blank at its size. Each is drawn
//! again only when the zoom changes or a new PDF arrives. The scroll position is kept across builds.
//! Zoomed in far, only the parts of the pages in view are drawn at the screen's resolution
//! ([`tiles`]), and the scroll area holds a part of the document at a time ([`span`]).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use texcraft_preview::{Document, Glyph, Link, Target};

use crate::deck::{Deck, NotesIn};
use crate::prefs::Pages;
use crate::theme::Tokens;

mod link_preview;
mod span;
mod tiles;

use span::Goal;
use tiles::Tiles;

/// The zooms that can be chosen (1.0 is a page at its printed size).
pub(crate) const MIN_ZOOM: f32 = 0.25;
pub(crate) const MAX_ZOOM: f32 = 100.0;
/// The largest zoom that fitting a page to the pane gives: a small figure is not blown up further.
const MAX_FIT: f32 = 4.0;
const PAGE_GAP: f32 = 16.0;
/// Miniatures kept on either side of those in view; the others are let go.
const THUMBNAILS_KEPT: usize = 24;
/// The most the pages' drawings take (RGBA, in bytes), the nearest to view kept: a long PDF
/// scrolled through no longer keeps every page it showed, at screen resolution.
const PAGES_KEPT_BYTES: usize = 256 << 20;

/// The most each of the presenter view's drawings takes (RGBA, in bytes).
const PRESENTER_KEPT_BYTES: usize = 64 << 20;

/// Where a page is in a presentation: its slide and, of the slide's steps, which one (all from 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SlidePlace {
    pub slide: usize,
    pub slides: usize,
    pub step: usize,
    pub steps: usize,
}

/// How long the audience keeps seeing a slide when the next one is not drawn yet, in seconds.
const SLIDE_STAYS: f64 = 2.0;

/// A slide to draw: its page, and the side of it its notes take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct SlideKey {
    page: usize,
    notes: Option<texcraft_engine::Side>,
}

impl Key for SlideKey {
    fn page(self) -> usize {
        self.page
    }

    fn draw(self, doc: &Document, scale: f32) -> Result<texcraft_preview::Image, texcraft_preview::Error> {
        match (self.notes, doc.page_sizes().get(self.page)) {
            (Some(side), Some(size)) => doc.render_area(self.page, scale, crate::deck::half(*size, side, true)),
            _ => doc.render(self.page, scale),
        }
    }
}

/// Where a slide is drawn.
#[derive(Clone, Copy)]
struct Shown {
    slide: egui::Rect,
    /// The whole of its page, which has its notes too in some PDFs: what is placed on the page (a
    /// link, a video) is placed by it, and only seen within the slide.
    page: egui::Rect,
    zoom: f32,
}

/// A slide's paper at `page`, and its drawing once there is one.
pub(crate) fn paint_slide(ui: &egui::Ui, page: egui::Rect, texture: Option<&egui::TextureHandle>) {
    ui.painter().rect_filled(page, 0.0, egui::Color32::WHITE);
    if let Some(texture) = texture {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), page, uv, egui::Color32::WHITE);
    }
}

/// A running build, as the PDF pane shows it.
pub(crate) struct Building {
    /// What it does now ("Compiling page 2 of 26").
    pub now: String,
    /// The pass and why, and the time so far, dimmed under it.
    pub detail: String,
    /// How far through its pass, when the last pass's page count says.
    pub ratio: Option<f32>,
    /// The session's first build of the project: it says why it takes longer.
    pub first: bool,
    /// The pass whose draft PDF is shown, while the later passes run.
    pub draft: Option<u32>,
}

/// How the zoom is chosen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Fit {
    Width,
    Page,
    /// A fixed zoom (1.0 is a page at its printed size).
    Zoom(f32),
}

/// What a renderer draws: a page (its index), or a part of one ([`tiles::Tile`]).
pub(crate) trait Key: Copy + Eq + std::hash::Hash + std::fmt::Debug + Send + 'static {
    fn page(self) -> usize;
    fn draw(self, doc: &Document, scale: f32) -> Result<texcraft_preview::Image, texcraft_preview::Error>;
}

impl Key for usize {
    fn page(self) -> usize {
        self
    }

    fn draw(self, doc: &Document, scale: f32) -> Result<texcraft_preview::Image, texcraft_preview::Error> {
        doc.render(self, scale)
    }
}

/// A page to draw: the document's generation, the page, the scale, the document.
struct Request<K> {
    generation: u64,
    index: K,
    scale: f32,
    doc: Arc<Document>,
}

/// A page drawn, or why not; `None` when it was no longer wanted (scrolled away, another zoom,
/// a newer PDF) and was not drawn.
struct Drawn<K> {
    generation: u64,
    index: K,
    scale: f32,
    image: Option<Result<texcraft_preview::Image, String>>,
}

/// What the view shows now. The renderer draws only these pages, at this scale, of this PDF, in
/// this order (the pages in view first, then those around them); other requests are dropped.
struct Wanted<K = usize> {
    generation: u64,
    scale: f32,
    pages: Vec<K>,
}

/// A comment made on the PDF (issue #186), as the pages show it: a marker at its point, or at
/// its area's corner with the area framed.
pub(crate) struct PdfNote {
    pub id: texcraft_engine::review::Id,
    /// The page from 0, and the point or area in PDF points.
    pub place: texcraft_engine::PageRect,
    /// What it is, for screen readers and the tooltip: "Comment by Ada: …".
    pub name: String,
    /// Its author's colour, and the theme's text colour that reads on it.
    pub colour: egui::Color32,
    pub ink: egui::Color32,
    pub selected: bool,
}

/// What a request is for: the PDF's generation, the page, the scale.
trait Asked<K = usize> {
    fn asked(&self) -> (u64, K, f32);
}

impl<K: Key> Asked<K> for Request<K> {
    fn asked(&self) -> (u64, K, f32) {
        (self.generation, self.index, self.scale)
    }
}

impl<K: Key> Wanted<K> {
    fn new() -> Self {
        Self { generation: 0, scale: 0.0, pages: Vec::new() }
    }

    fn rank(&self, r: &impl Asked<K>) -> Option<usize> {
        let (generation, index, scale) = r.asked();
        if generation != self.generation || (scale - self.scale).abs() >= 0.01 {
            return None;
        }
        self.pages.iter().position(|p| *p == index)
    }
}

/// Takes from `queue` the request to draw next: the newest of each page, the first of those
/// `wanted` lists. The requests no longer wanted go to `dropped`.
fn next_request<K: Key, R: Asked<K>>(queue: &mut Vec<R>, wanted: &Mutex<Wanted<K>>, mut dropped: impl FnMut(R)) -> Option<R> {
    let Ok(wanted) = wanted.lock() else {
        return queue.pop();
    };
    let mut seen = std::collections::HashSet::new();
    let mut keep = Vec::with_capacity(queue.len());
    for r in std::mem::take(queue).into_iter().rev() {
        if seen.insert(r.asked().1) && wanted.rank(&r).is_some() {
            keep.push(r);
        } else {
            dropped(r);
        }
    }
    keep.sort_by_key(|r| std::cmp::Reverse(wanted.rank(r)));
    let next = keep.pop();
    *queue = keep;
    next
}

fn draw<K: Key>(r: &Request<K>) -> Drawn<K> {
    let image = r.index.draw(&r.doc, r.scale).map_err(|e| e.to_string());
    Drawn { generation: r.generation, index: r.index, scale: r.scale, image: Some(image) }
}

fn dropped<K: Key>(r: &Request<K>) -> Drawn<K> {
    Drawn { generation: r.generation, index: r.index, scale: r.scale, image: None }
}

/// How many pages the browser draws in a frame: it has one thread, so a long queue is drawn over
/// several frames and the window keeps answering.
#[cfg(target_arch = "wasm32")]
const PAGES_PER_FRAME: usize = 1;

/// Draws pages on a thread of its own, so a slow page (a full-page photograph) never holds the
/// window up. Before each page it takes the view's [`Wanted`]: the pages in view are drawn first,
/// and pages scrolled away, drawings at a zoom left behind and pages of an older PDF are dropped.
/// The browser build has no threads: there the queue is drawn on the window's thread, a page or
/// so a frame, when the view takes the pages.
struct Renderer<K> {
    tx: std::sync::mpsc::Sender<Request<K>>,
    #[cfg(not(target_arch = "wasm32"))]
    rx: std::sync::mpsc::Receiver<Drawn<K>>,
    wanted: Arc<Mutex<Wanted<K>>>,
    #[cfg(target_arch = "wasm32")]
    queue: (std::sync::mpsc::Receiver<Request<K>>, Vec<Request<K>>),
}

impl<K: Key> Renderer<K> {
    #[cfg(not(target_arch = "wasm32"))]
    fn start(ctx: &egui::Context) -> Option<Self> {
        let (tx, requests) = std::sync::mpsc::channel::<Request<K>>();
        let (done, rx) = std::sync::mpsc::channel();
        let wanted = Arc::new(Mutex::new(Wanted::new()));
        // The window drawn in, which may draw apart from the main one (a presentation's slides).
        let (ctx, window) = (ctx.clone(), ctx.viewport_id());
        let shared = wanted.clone();
        std::thread::Builder::new()
            .name("texcraft-pdf-pages".to_owned())
            .spawn(move || {
                let mut queue = Vec::new();
                while let Ok(first) = requests.recv() {
                    queue.push(first);
                    loop {
                        queue.extend(requests.try_iter());
                        let mut open = true;
                        let next = next_request(&mut queue, &shared, |r| open &= done.send(dropped(&r)).is_ok());
                        let Some(r) = next else { break };
                        open &= done.send(draw(&r)).is_ok();
                        ctx.request_repaint_of(egui::ViewportId::ROOT);
                        ctx.request_repaint_of(window);
                        if !open {
                            return;
                        }
                    }
                }
            })
            .ok()?;
        Some(Self { tx, rx, wanted })
    }

    #[cfg(target_arch = "wasm32")]
    fn start(_: &egui::Context) -> Option<Self> {
        let (tx, requests) = std::sync::mpsc::channel::<Request<K>>();
        Some(Self { tx, wanted: Arc::new(Mutex::new(Wanted::new())), queue: (requests, Vec::new()) })
    }

    /// The pages drawn since last asked.
    #[cfg(not(target_arch = "wasm32"))]
    fn drawn(&mut self, _: &egui::Context) -> Vec<Drawn<K>> {
        self.rx.try_iter().collect()
    }

    /// The pages drawn since last asked: in the browser, drawn now, a few at most.
    #[cfg(target_arch = "wasm32")]
    fn drawn(&mut self, ctx: &egui::Context) -> Vec<Drawn<K>> {
        let (requests, queue) = &mut self.queue;
        queue.extend(requests.try_iter());
        let mut out = Vec::new();
        for _ in 0..PAGES_PER_FRAME {
            let Some(r) = next_request(queue, &self.wanted, |r| out.push(dropped(&r))) else { break };
            out.push(draw(&r));
        }
        if !queue.is_empty() {
            ctx.request_repaint();
        }
        out
    }

    /// Tells the renderer what the view shows now.
    fn want(&self, generation: u64, scale: f32, pages: Vec<K>) {
        if let Ok(mut w) = self.wanted.lock() {
            *w = Wanted { generation, scale, pages };
        }
    }
}

pub(crate) struct PdfView {
    source: Option<Arc<Vec<u8>>>,
    doc: Option<Arc<Document>>,
    /// Goes up with each new PDF: a drawing of an older one is shown until its page is drawn again.
    generation: u64,
    /// The pages as the view shows them.
    pages: Drawings,
    /// The parts of the pages in view, at the zooms their drawings are too coarse for.
    tiles: Tiles,
    /// The place a link leads to, shown while the pointer is over it.
    strips: link_preview::Strips,
    /// The pages as miniatures, for the thumbnails beside them.
    thumbs: Drawings,
    /// The pages as miniatures, for the formatted view's slide overview.
    overview: Drawings,
    sizes: Vec<[f32; 2]>,
    /// The paper's colour, which the drawn pages are multiplied by: white, or the dark theme's
    /// dimmed white ([`crate::theme::Tokens::page_dim`]). Slides in presentation stay white.
    pub(crate) paper: egui::Color32,
    error: Option<String>,
    fit: Fit,
    /// The last fit chosen (width or page), which the zoom's Fit button goes back to.
    last_fit: Fit,
    /// How the pages go (`view.pages.*`): one across, facing pairs, or as many as fit.
    pages_layout: Pages,
    /// The pages' miniatures beside them (`view.thumbnails`).
    thumbnails: bool,
    /// One page (or one spread) at a time, the current one's, rather than all of them (#163).
    page_at_a_time: bool,
    /// The pages across, last frame.
    columns: usize,
    /// The page the thumbnails last showed as the one in view, to follow it.
    thumbnail_page: Option<usize>,
    /// The zoom used for the last frame.
    zoom: f32,
    /// The current page, from 0: the first in view, or the one chosen (a thumbnail, Previous or
    /// Next Page, a click on it) while it stays in view. Framed in the accent when more than one
    /// page is in view, so the one chosen is seen among them (issue #57).
    pub page: usize,
    /// The current page was chosen, not scrolled to: it stays current while in view.
    chosen: bool,
    /// Scroll so that this page is at the top, next frame.
    scroll_to: Option<usize>,
    /// A page double-clicked or Ctrl+clicked: its index and the point, in PDF points from its
    /// top left corner. The preview pane takes it to the source.
    pub clicked: Option<(usize, f32, f32)>,
    /// A page clicked once (not dragged over, no Ctrl), or activated by the keyboard: its index,
    /// and the point clicked in PDF points (none from the keyboard). The preview pane shows a
    /// slide's frame for it.
    pub picked: Option<(usize, Option<(f32, f32)>)>,
    /// The pages in view in the last frame.
    in_view: Vec<usize>,
    /// Places marked on the pages (the caret's line, shown in the PDF) and when, to fade them.
    mark: Option<(Vec<texcraft_engine::PageRect>, f64)>,
    /// Scroll to this page and point (PDF points) next frame.
    reveal: Option<(usize, egui::Pos2)>,
    /// A link followed: scroll so that this page and height (PDF points) is at the top.
    jump: Option<(usize, f32)>,
    /// The links of the pages shown, read once a PDF.
    links: HashMap<usize, Arc<Vec<Link>>>,
    /// A link to the web followed, or refused: the preview pane says it in the status bar.
    pub followed: Option<Followed>,
    /// The glyphs of the pages text was selected on, read once a PDF.
    glyphs: HashMap<usize, Arc<Vec<Glyph>>>,
    /// The text selected by dragging over a page: the page, and the glyphs where the drag started
    /// and where it is.
    selection: Option<(usize, usize, usize)>,
    /// Text copied from the PDF this frame: the preview pane says it in the status bar.
    pub copied: Option<String>,
    /// Presentation mode: the page shown, the whole window for it.
    presenting: Option<usize>,
    /// The pages' scroll offset in the last frame, and the one from the top as it is exactly.
    offset: egui::Vec2,
    top: f64,
    /// The top of what the scroll area holds of the pages ([`span`]).
    origin: f64,
    /// Where the scroll bars of pages held in part were dragged to, for the next frame.
    dragged_to: Goal,
    /// The middle button was pressed over the pages and is held: the pointer drags them.
    panning: bool,
    /// A page had the keyboard last frame: the keys move through the pages (#164), and the
    /// keyboard follows to the current page when the one that had it leaves the view.
    keyboard: bool,
    /// The page that held the keyboard last: when it scrolls out of view, egui may still give it
    /// the focus though it is not drawn (#183).
    keyboard_page: Option<egui::Id>,
    /// When the presentation started (egui time), once drawn.
    presenting_since: Option<f64>,
    /// The videos of the slide presented, shared by the windows of a presentation, and the one
    /// clicked, for the presentation to play or pause.
    pub videos: crate::slide_videos::Shared,
    /// The laser pointer and the marker, shared likewise.
    pub tools: crate::slide_tools::Shared,
    pub video_clicked: Option<usize>,
    /// The comments made on the PDF, for the pages to show (set by the preview pane each frame).
    pub notes: Vec<PdfNote>,
    /// A comment's marker clicked: the preview pane selects its thread.
    pub note_clicked: Option<texcraft_engine::review::Id>,
    /// A place to comment on, asked for (the page's menu, an area dragged with Shift): the page
    /// from 0 and the point or area in PDF points. The preview pane opens a comment on it.
    pub comment_at: Option<texcraft_engine::PageRect>,
    /// Where the page's menu was opened with the pointer: the page and the point, in PDF points.
    menu_at: Option<(usize, egui::Pos2)>,
    /// An area being dragged out with Shift: the page, where the drag started and where it is,
    /// in PDF points.
    area: Option<(usize, egui::Pos2, egui::Pos2)>,
    /// The pages of each slide of a presentation that has several (its overlays' steps, issue
    /// #71): the pane shows its last page only, with a badge that unfolds the others.
    steps: Vec<std::ops::Range<usize>>,
    /// The steps are those of every slide, so a page tells its slide's number.
    steps_known: bool,
    /// The presenter view's drawings: of the page presented, and of the ones after it, smaller.
    desk: Drawings<SlideKey>,
    upcoming: Drawings<SlideKey>,
    /// The page presented in the audience's window, or in the only one.
    stage: Drawings<SlideKey>,
    /// The page last seen there, and since when it stays for one that is not drawn yet.
    staged: Option<(usize, Option<f64>)>,
    /// The slides as miniatures, for the presenter's overview.
    grid: Drawings<SlideKey>,
    /// Which pages are slides, and which part of them.
    deck: Arc<Deck>,
    /// The first pages of the slides whose steps are unfolded.
    unfolded: std::collections::HashSet<usize>,
    /// The find bar over the pages, while it is open (issue #231).
    pub find: Option<crate::pdf_find::PdfFind>,
    /// A match to bring into view: its page and its first box there, in PDF points.
    match_to_show: Option<(usize, [f32; 4])>,
    /// Give the keyboard to the current page: the find bar closed.
    take_keyboard: bool,
}

/// A link to outside the document, clicked.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Followed {
    /// Opened in the browser.
    Opened(String),
    /// Not opened: not a web or mail address (a file, a program, a script).
    Refused(String),
}

impl Default for PdfView {
    fn default() -> Self {
        Self {
            paper: egui::Color32::WHITE,
            source: None,
            doc: None,
            generation: 0,
            pages: Drawings::new("pdf-page"),
            tiles: Tiles::new(),
            strips: Drawings::new("pdf-link-preview"),
            thumbs: Drawings::new("pdf-thumbnail"),
            overview: Drawings::new("slide-overview"),
            sizes: Vec::new(),
            error: None,
            fit: Fit::Width,
            last_fit: Fit::Width,
            pages_layout: Pages::Single,
            thumbnails: false,
            page_at_a_time: false,
            columns: 1,
            thumbnail_page: None,
            zoom: 1.0,
            page: 0,
            chosen: false,
            scroll_to: None,
            clicked: None,
            picked: None,
            in_view: Vec::new(),
            mark: None,
            reveal: None,
            jump: None,
            links: HashMap::new(),
            followed: None,
            glyphs: HashMap::new(),
            selection: None,
            copied: None,
            presenting: None,
            presenting_since: None,
            videos: crate::slide_videos::Shared::default(),
            tools: crate::slide_tools::Shared::default(),
            video_clicked: None,
            steps: Vec::new(),
            steps_known: false,
            desk: Drawings::new("presenter-page"),
            upcoming: Drawings::new("presenter-next"),
            stage: Drawings::new("presented-page"),
            staged: None,
            grid: Drawings::new("presenter-overview"),
            deck: Arc::default(),
            notes: Vec::new(),
            note_clicked: None,
            comment_at: None,
            menu_at: None,
            area: None,
            unfolded: std::collections::HashSet::new(),
            find: None,
            match_to_show: None,
            take_keyboard: false,
            offset: egui::Vec2::ZERO,
            top: 0.0,
            origin: 0.0,
            dragged_to: Goal::default(),
            panning: false,
            keyboard: false,
            keyboard_page: None,
        }
    }
}

impl PdfView {
    /// Opens `pdf` if it is not the one shown; whether it did.
    pub fn sync(&mut self, pdf: Option<&Arc<Vec<u8>>>) -> bool {
        let same = match (pdf, &self.source) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            return false;
        }
        self.source = pdf.cloned();
        self.steps.clear();
        self.steps_known = false;
        // The pages drawn stay on screen until the new PDF's are drawn.
        self.generation += 1;
        self.pages.pending.clear();
        self.tiles.restart();
        self.strips.pending.clear();
        self.thumbs.pending.clear();
        self.overview.pending.clear();
        self.desk.pending.clear();
        self.upcoming.pending.clear();
        self.stage.pending.clear();
        self.grid.pending.clear();
        self.deck = Arc::default();
        self.links.clear();
        self.glyphs.clear();
        self.selection = None;
        self.error = None;
        self.doc = None;
        self.sizes.clear();
        if let Some(bytes) = pdf {
            match Document::open(bytes.clone()) {
                Ok(doc) => {
                    self.sizes = doc.page_sizes();
                    let count = self.sizes.len();
                    self.pages.textures.retain(|i, _| *i < count);
                    self.thumbs.textures.retain(|i, _| *i < count);
                    self.overview.textures.retain(|i, _| *i < count);
                    for drawn in [&mut self.desk, &mut self.upcoming, &mut self.stage, &mut self.grid] {
                        drawn.textures.retain(|i, _| i.page < count);
                    }
                    self.deck = Arc::new(Deck::read(&doc, &self.sizes, None, &[], None));
                    self.doc = Some(Arc::new(doc));
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        self.page = self.page.min(self.sizes.len().saturating_sub(1));
        if let Some(p) = &mut self.presenting {
            *p = (*p).min(self.sizes.len().saturating_sub(1));
        }
        true
    }

    /// The pages of each slide with several (from 0), as the document says them: a slide's steps
    /// show folded, under its last page. Pages outside the PDF are left out. `whole`: every slide
    /// with several pages is among them.
    pub fn set_steps(&mut self, steps: Vec<std::ops::Range<usize>>, whole: bool) {
        let count = self.sizes.len();
        self.steps_known = whole;
        self.steps = steps.into_iter().filter(|r| r.len() > 1 && r.end <= count).collect();
        let starts: Vec<usize> = self.steps.iter().map(|r| r.start).collect();
        self.unfolded.retain(|s| starts.contains(s));
        self.page = self.shown_page(self.page);
    }

    /// The slide with several pages that `page` is one of, and whether its steps are folded.
    fn steps_of(&self, page: usize) -> Option<(&std::ops::Range<usize>, bool)> {
        self.steps.iter().find(|r| r.contains(&page)).map(|r| (r, !self.unfolded.contains(&r.start)))
    }

    /// What of the PDF a presentation shows: `source` is what the document says of its notes,
    /// `frames` the pages of its frames. After [`Self::set_steps`], whose steps are the slides' when
    /// the build listed no frames.
    pub fn set_deck(&mut self, source: Option<texcraft_engine::SourceNotes>, frames: &[std::ops::Range<usize>]) {
        if let Some(doc) = &self.doc {
            let steps = self.steps_known.then_some(self.steps.as_slice());
            self.deck = Arc::new(Deck::read(doc, &self.sizes, source, frames, steps));
            self.presenting = self.presenting.map(|p| self.deck.page(self.deck.position(p)));
        }
    }

    pub fn deck(&self) -> &Arc<Deck> {
        &self.deck
    }

    /// Which slide page `page` is of, and which of its steps; `None` when the slides are not known
    /// (an article, a PDF of another engine).
    pub fn slide_place(&self, page: usize) -> Option<SlidePlace> {
        let slide = self.deck.slide(page)?;
        let steps = self.deck.slides().get(slide)?;
        let step = self.deck.position(page) - steps.start + 1;
        Some(SlidePlace { slide: slide + 1, slides: self.deck.slides().len(), step, steps: steps.len() })
    }

    /// Whether the pane shows page `page`: not a step folded under its slide's last page.
    fn is_shown(&self, page: usize) -> bool {
        self.steps_of(page).is_none_or(|(r, folded)| !folded || page + 1 == r.end)
    }

    /// The page the pane shows for page `page`: itself, or the last page of its folded slide.
    pub fn shown_page(&self, page: usize) -> usize {
        match self.steps_of(page) {
            Some((r, true)) => r.end - 1,
            _ => page,
        }
    }

    /// The page shown before (`by` < 0) or after the current one, skipping folded steps; the
    /// current one at either end.
    pub fn neighbour(&self, by: isize) -> usize {
        let mut page = self.page;
        loop {
            let Some(next) = page.checked_add_signed(by.signum()).filter(|p| *p < self.sizes.len()) else { return self.page };
            page = next;
            if by == 0 || self.is_shown(page) {
                return page;
            }
        }
    }

    /// Starts presenting from the first page in view.
    pub fn present(&mut self) {
        self.present_from(self.page);
    }

    /// Starts presenting from page `page` (from 0).
    pub fn present_from(&mut self, page: usize) {
        if self.doc.is_some() {
            self.presenting = Some(self.deck.page(self.deck.position(page)));
            self.presenting_since = None;
        }
    }

    /// The page presented, while in presentation mode.
    pub fn presenting(&self) -> Option<usize> {
        self.presenting
    }

    /// When the presentation started (egui time): `now` the first time it is asked.
    pub fn presented_since(&mut self, now: f64) -> f64 {
        *self.presenting_since.get_or_insert(now)
    }

    /// Presents the page `by` pages on (back when negative), within the document.
    pub fn present_step(&mut self, by: isize) {
        if let Some(p) = &mut self.presenting {
            *p = self.deck.page(self.deck.position(*p).saturating_add_signed(by));
        }
    }

    /// Presents page `page` (from 0) of the PDF, or the last slide when there are fewer.
    pub fn present_page(&mut self, page: usize) {
        if let Some(p) = &mut self.presenting {
            *p = self.deck.page(self.deck.position(page));
        }
    }

    /// Presents what `other` does, in a window of its own: the same page of the same PDF. Whether
    /// that changed.
    pub fn present_as(&mut self, other: &Self) -> bool {
        let same_pdf = self.generation == other.generation && self.doc.is_some() == other.doc.is_some();
        if !same_pdf {
            self.doc.clone_from(&other.doc);
            self.sizes.clone_from(&other.sizes);
            self.generation = other.generation;
            self.pages.pending.clear();
            self.stage.pending.clear();
            self.stage.textures.retain(|i, _| i.page < other.sizes.len());
            self.links.clear();
        }
        let same_deck = Arc::ptr_eq(&self.deck, &other.deck);
        self.deck = Arc::clone(&other.deck);
        self.videos = Arc::clone(&other.videos);
        self.tools = Arc::clone(&other.tools);
        let same_page = std::mem::replace(&mut self.presenting, other.presenting) == other.presenting;
        !same_pdf || !same_page || !same_deck
    }

    /// Leaves presentation mode, the page presented in view.
    pub fn present_end(&mut self) {
        if let Some(p) = self.presenting.take() {
            self.scroll_to = Some(p);
            self.page = p;
            self.desk = Drawings::new("presenter-page");
            self.upcoming = Drawings::new("presenter-next");
            self.stage = Drawings::new("presented-page");
            self.staged = None;
            self.grid = Drawings::new("presenter-overview");
            self.tools = Arc::default();
        }
    }

    /// Draws the page presented, as large as `ui` allows, on the presentation backdrop. Links
    /// work; a click elsewhere on the page goes to the next one.
    pub fn show_slide(&mut self, ui: &mut egui::Ui, t: &Tokens) {
        self.receive(ui.ctx());
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, t.presentation);
        let Some(p) = self.presenting else { return };
        let Some(shown) = self.fitted(p, rect, egui::Align2::CENTER_CENTER) else { return };
        let next = self.from(p);
        if let Some(doc) = self.doc.clone() {
            self.stage.request(ui.ctx(), &doc, self.generation, &next, ui.ctx().pixels_per_point() * shown.zoom);
            self.stage.keep_near(&[p, self.staged.map_or(p, |(last, _)| last)], PRESENTER_KEPT_BYTES);
        }
        let name =
            tl!("Page {n} of {count}").replace("{n}", &(self.deck.position(p) + 1).to_string()).replace("{count}", &self.deck.len().to_string());
        // Until it is drawn at this size, as the pane drew it.
        let whole = self.slide_key(p).notes.is_none();
        let drawn = self.stage.texture(self.slide_key(p)).or(self.pages.texture(p).filter(|_| whole));
        let now = ui.input(|i| i.time);
        // And until then the slide before it stays, for the audience not to see a blank one.
        if drawn.is_none()
            && let Some((last, since)) = self.staged.map(|(last, since)| (last, since.unwrap_or(now)))
            && last != p
            && now < since + SLIDE_STAYS
            && let Some(old) = self.stage.texture(self.slide_key(last))
            && let Some(place) = self.fitted(last, rect, egui::Align2::CENTER_CENTER)
        {
            paint_slide(ui, place.slide, Some(old));
            let r = ui.interact(shown.slide, ui.scope_id().with("pdf-slide"), egui::Sense::hover());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Document, true, &name));
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(since + SLIDE_STAYS - now));
            self.staged = Some((last, Some(since)));
            return;
        }
        paint_slide(ui, shown.slide, drawn);
        self.staged = Some((p, None));
        self.slide_input(ui, t, p, shown, &name, false);
    }

    /// The page presented in the presenter view, at the top left of `rect`: links work and a click
    /// goes on, as in the slides' own window. Where it was drawn.
    pub fn show_current(&mut self, ui: &mut egui::Ui, t: &Tokens, rect: egui::Rect) -> egui::Rect {
        self.receive(ui.ctx());
        let nothing = egui::Rect::from_min_size(rect.min, egui::Vec2::ZERO);
        let Some(p) = self.presenting else { return nothing };
        let Some(shown) = self.fitted(p, rect, egui::Align2::LEFT_TOP) else { return nothing };
        let scale = ui.ctx().pixels_per_point() * shown.zoom;
        if let Some(doc) = self.doc.clone() {
            self.desk.request(ui.ctx(), &doc, self.generation, &self.from(p), scale);
            self.desk.keep_near(&[p], PRESENTER_KEPT_BYTES);
        }
        paint_slide(ui, shown.slide, self.desk.texture(self.slide_key(p)));
        ui.painter().rect_stroke(shown.slide, 0.0, t.hairline(), egui::StrokeKind::Outside);
        let name = tf!("Current slide, page {n} of {count}", n = self.deck.position(p) + 1, count = self.deck.len());
        self.slide_input(ui, t, p, shown, &name, true);
        shown.slide
    }

    /// The page after the one presented, as large as `rect` allows, at its top; `title` is the
    /// heading over it. Where it was drawn.
    pub fn show_next(&mut self, ui: &mut egui::Ui, t: &Tokens, rect: egui::Rect, title: &str) -> egui::Rect {
        let nothing = egui::Rect::from_min_size(rect.min, egui::Vec2::ZERO);
        let Some(p) = self.presenting.map(|p| self.deck.page(self.deck.position(p) + 1)) else { return nothing };
        let Some(shown) = self.fitted(p, rect, egui::Align2::LEFT_TOP) else { return nothing };
        let scale = ui.ctx().pixels_per_point() * shown.zoom;
        if let Some(doc) = self.doc.clone() {
            self.upcoming.request(ui.ctx(), &doc, self.generation, &self.from(p), scale);
            self.upcoming.keep_near(&[p], PRESENTER_KEPT_BYTES);
        }
        paint_slide(ui, shown.slide, self.upcoming.texture(self.slide_key(p)));
        ui.painter().rect_stroke(shown.slide, 0.0, t.hairline(), egui::StrokeKind::Outside);
        let name = tf!("{title}, page {n} of {count}", title = title, n = self.deck.position(p) + 1, count = self.deck.len());
        let r = ui.interact(shown.slide, ui.scope_id().with("pdf-next-slide"), egui::Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
        shown.slide
    }

    fn slide_key(&self, page: usize) -> SlideKey {
        let notes = match self.deck.notes {
            NotesIn::Beside(side) => Some(side),
            _ => None,
        };
        SlideKey { page, notes }
    }

    /// Page `p` and the slide after it, to have it drawn when it comes.
    fn from(&self, p: usize) -> Vec<SlideKey> {
        let next = self.deck.page(self.deck.position(p) + 1);
        let mut pages = vec![self.slide_key(p)];
        pages.extend((next != p).then(|| self.slide_key(next)));
        pages
    }

    /// The size of page `p`'s slide, in points.
    pub fn slide_size(&self, p: usize) -> Option<egui::Vec2> {
        let [l, top, r, b] = self.deck.slide_area(*self.sizes.get(p)?);
        Some(egui::vec2(r - l, b - top))
    }

    /// The slide of page `p` as large as `rect` allows.
    fn fitted(&self, p: usize, rect: egui::Rect, align: egui::Align2) -> Option<Shown> {
        let [w, h] = *self.sizes.get(p)?;
        let [l, top, r, b] = self.deck.slide_area([w, h]);
        let size = egui::vec2(r - l, b - top);
        let zoom = (rect.width() / size.x).min(rect.height() / size.y).max(0.01);
        let slide = align.align_size_within_rect(size * zoom, rect);
        let page = egui::Rect::from_min_size(slide.min - egui::vec2(l, top) * zoom, egui::vec2(w, h) * zoom);
        Some(Shown { slide, page, zoom })
    }

    /// The slide `p` drawn at `shown`, for the pointer and screen readers; for the presenter, its
    /// videos have their controls.
    fn slide_input(&mut self, ui: &mut egui::Ui, t: &Tokens, p: usize, shown: Shown, name: &str, presenter: bool) {
        let r = ui.interact(shown.slide, ui.scope_id().with("pdf-slide"), egui::Sense::click());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Document, true, name));
        let clip = ui.clip_rect();
        ui.set_clip_rect(clip.intersect(shown.slide));
        let video = crate::slide_videos::lock(&self.videos).show(ui, t, p, (shown.page, shown.zoom), presenter);
        self.video_clicked = self.video_clicked.or(video);
        let link = self.page_links(ui, t, p, shown.page, shown.zoom);
        ui.set_clip_rect(clip);
        crate::slide_tools::lock(&self.tools).show(ui, t, self.deck.first_step(p), shown.slide);
        match link {
            Some((_, target)) => self.follow(ui.ctx(), target),
            None if r.clicked() => self.present_step(1),
            None => {}
        }
    }

    /// The slides of `pages` drawn small for the presenter's overview, at `scale` pixels per point:
    /// those drawn, by page. The others are asked for, in that order.
    pub(crate) fn slide_miniatures(&mut self, ctx: &egui::Context, pages: &[usize], scale: f32) -> HashMap<usize, egui::TextureHandle> {
        self.grid.receive(ctx, self.generation);
        let Some(doc) = self.doc.clone() else { return HashMap::new() };
        let keys: Vec<SlideKey> = pages.iter().map(|p| self.slide_key(*p)).collect();
        self.grid.request(ctx, &doc, self.generation, &keys, scale);
        self.grid.keep_near(pages.get(..1).unwrap_or_default(), PRESENTER_KEPT_BYTES);
        keys.iter().filter_map(|k| Some((k.page, self.grid.texture(*k)?.clone()))).collect()
    }

    pub fn has_pdf(&self) -> bool {
        self.doc.is_some()
    }

    pub fn page_count(&self) -> usize {
        self.sizes.len()
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    /// How far the pages are scrolled, right and down, in points.
    pub fn offset(&self) -> egui::Vec2 {
        self.offset
    }

    /// How the pages go.
    pub fn pages_layout(&self) -> Pages {
        self.pages_layout
    }

    pub fn set_pages_layout(&mut self, pages: Pages) {
        self.pages_layout = pages;
    }

    /// Shows one page (or one spread) at a time, or all of them one after the other.
    pub fn set_page_at_a_time(&mut self, on: bool) {
        self.page_at_a_time = on;
    }

    /// Whether the pages' miniatures are shown beside them.
    pub fn thumbnails(&self) -> bool {
        self.thumbnails
    }

    /// Pages `pages` (from 0) drawn small for the slide overview, at `scale` pixels per point of
    /// the page: those drawn, by page, an older drawing until the new one is ready; the others
    /// are asked for. The others drawn before are let go.
    pub(crate) fn miniatures(&mut self, ctx: &egui::Context, pages: &[usize], scale: f32) -> HashMap<usize, egui::TextureHandle> {
        self.overview.receive(ctx, self.generation);
        let Some(doc) = self.doc.clone() else { return HashMap::new() };
        let pages: Vec<usize> = pages.iter().copied().filter(|i| *i < self.sizes.len()).collect();
        self.overview.request(ctx, &doc, self.generation, &pages, scale);
        self.overview.textures.retain(|i, _| pages.contains(i));
        pages.iter().filter_map(|i| Some((*i, self.overview.texture(*i)?.clone()))).collect()
    }

    /// Shows or hides the miniatures; hidden, they are let go.
    pub fn set_thumbnails(&mut self, on: bool) {
        self.thumbnails = on;
        if !on {
            self.thumbs.textures.clear();
            self.thumbnail_page = None;
        }
    }

    /// The pages across, last frame.
    pub fn columns(&self) -> usize {
        self.columns
    }

    /// The fit the zoom's Fit button goes back to: the last of fit width and fit page chosen.
    pub fn last_fit(&self) -> Fit {
        self.last_fit
    }

    pub fn set_fit(&mut self, fit: Fit) {
        self.fit = match fit {
            Fit::Zoom(z) => Fit::Zoom(z.clamp(MIN_ZOOM, MAX_ZOOM)),
            other => {
                self.last_fit = other;
                other
            }
        };
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.set_fit(Fit::Zoom(self.zoom * factor));
    }

    /// Scrolls to `page` and makes it the current one.
    pub fn go_to_page(&mut self, page: usize) {
        if !self.sizes.is_empty() {
            let page = self.shown_page(page.min(self.sizes.len() - 1));
            self.scroll_to = Some(page);
            self.page = page;
            self.chosen = true;
        }
    }

    /// Makes `page` the current one, scrolling to it only when it is not in view: the page of the
    /// slide being edited, followed quietly.
    pub fn follow_page(&mut self, page: usize) {
        if page >= self.sizes.len() {
            return;
        }
        let page = self.shown_page(page);
        if !self.in_view.contains(&page) {
            self.scroll_to = Some(page);
        }
        self.page = page;
        self.chosen = true;
    }

    /// The PDF shown and its generation, which goes up with each new one.
    pub fn document(&self) -> Option<(&Arc<Document>, u64)> {
        self.doc.as_ref().map(|d| (d, self.generation))
    }

    /// The text selected on a page, when some is.
    pub fn selected_text(&self) -> Option<String> {
        let (page, from, to) = self.selection?;
        Some(texcraft_preview::text_between(self.glyphs.get(&page)?, from, to))
    }

    /// Makes `page` the current one and scrolls to `place` on it (left, top, right, bottom, in PDF
    /// points) when it is out of view; a step folded under its slide is unfolded.
    pub fn go_to_match(&mut self, page: usize, place: [f32; 4]) {
        if page >= self.sizes.len() {
            return;
        }
        if !self.is_shown(page)
            && let Some(start) = self.steps_of(page).map(|(r, _)| r.start)
        {
            self.unfolded.insert(start);
        }
        self.page = page;
        self.chosen = true;
        self.match_to_show = Some((page, place));
    }

    /// Gives the keyboard to the current page, once it is drawn.
    pub fn take_keyboard(&mut self) {
        self.take_keyboard = true;
    }

    /// Whether a page has the keyboard in the window `ctx` draws now.
    pub fn holds_focus(&self, ctx: &egui::Context) -> bool {
        self.keyboard && self.keyboard_page.is_some() && ctx.memory(egui::Memory::focused) == self.keyboard_page
    }

    /// Whether a page has the keyboard: Comment then comments on the PDF.
    pub fn has_keyboard(&self) -> bool {
        self.keyboard
    }

    /// The text selected on page `page`, if some is: the area around it, in PDF points.
    fn selection_area(&self, page: usize) -> Option<texcraft_engine::PageRect> {
        let (p, a, b) = self.selection.filter(|s| s.0 == page)?;
        let glyphs = self.glyphs.get(&p)?;
        let mut area: Option<egui::Rect> = None;
        for g in glyphs.iter().take(a.max(b) + 1).skip(a.min(b)) {
            let [l, top, r, bottom] = g.rect;
            let r = egui::Rect::from_min_max(egui::pos2(l, top), egui::pos2(r, bottom));
            area = Some(area.map_or(r, |o| o.union(r)));
        }
        area.map(|r| texcraft_engine::PageRect { page: p as u32, x: r.left().max(0.0), y: r.top().max(0.0), width: r.width(), height: r.height() })
    }

    /// The place a comment from the keyboard is on: the text selected on the current page, or
    /// the page's middle. `None` without a PDF.
    pub fn comment_place(&self) -> Option<texcraft_engine::PageRect> {
        let page = self.page;
        let [w, h] = *self.sizes.get(page)?;
        Some(self.selection_area(page).unwrap_or(texcraft_engine::PageRect { page: page as u32, x: w / 2.0, y: h / 2.0, width: 0.0, height: 0.0 }))
    }

    /// Marks `rects` (a source line's place) for a moment and scrolls to the first.
    pub fn show_place(&mut self, rects: Vec<texcraft_engine::PageRect>, now: f64) {
        if let Some(first) = rects.first() {
            self.reveal = Some((first.page as usize, egui::pos2(first.x, first.y)));
            self.mark = Some((rects, now));
        }
    }

    /// `building`: the running build's progress, when one runs.
    pub fn show(&mut self, ui: &mut egui::Ui, t: &Tokens, building: Option<&Building>) {
        self.receive(ui.ctx());
        let rect = ui.available_rect_before_wrap();
        ui.painter().rect_filled(rect, 0.0, t.canvas);
        // The first build: no PDF to show yet, so its progress takes the place.
        if let (None, Some(b)) = (&self.doc, building) {
            ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                ui.set_max_width((rect.width() - 48.0).clamp(200.0, 460.0));
                ui.add_space(rect.height() * 0.34);
                let (spin, _) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::hover());
                crate::widgets::spinner(ui, spin.center(), 11.0, t.accent);
                ui.add_space(t.unit * 3.0);
                ui.label(egui::RichText::new(tl!("Building the PDF")).font(t.strong()));
                ui.add_space(t.unit);
                // What it does now; under it, dimmed, the pass and why, and the time.
                ui.add(egui::Label::new(egui::RichText::new(&b.now).color(t.text)).truncate());
                if !b.detail.is_empty() {
                    ui.add(egui::Label::new(egui::RichText::new(&b.detail).font(t.small()).color(t.text_muted)).truncate());
                }
                if let Some(r) = b.ratio {
                    ui.add_space(t.unit * 3.0);
                    let (bar, _) = ui.allocate_exact_size(egui::vec2(220.0, 4.0), egui::Sense::hover());
                    ui.painter().rect_filled(bar, 2.0, t.separator);
                    ui.painter().rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2(bar.width() * r, bar.height())), 2.0, t.accent);
                }
                if b.first {
                    ui.add_space(t.unit * 4.0);
                    let note = tl!(
                        "The first build reads the packages and fonts the document uses, so it takes longer. The next ones only redo what changed."
                    );
                    ui.add(egui::Label::new(egui::RichText::new(note).font(t.small()).color(t.text_muted)).wrap().halign(egui::Align::Center));
                }
            });
            return;
        }
        if let Some(e) = &self.error {
            ui.colored_label(t.error, e.as_str());
            return;
        }
        if self.doc.is_none() {
            crate::widgets::pane_empty(ui, t, "file-text", tl!("No PDF yet"), tl!("Compile the project to see it here."));
            return;
        }
        let widest = self.sizes.iter().map(|s| s[0]).fold(1.0_f32, f32::max);
        let tallest = self.sizes.iter().map(|s| s[1]).fold(1.0_f32, f32::max);
        // Ctrl with the wheel (Cmd on a Mac), or a pinch, zooms around the pointer.
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p) && ui.ctx().layer_id_at(*p) == Some(ui.layer_id()));
        let pinch = if pointer.is_some() { ui.input(|i| i.zoom_delta()) } else { 1.0 };
        let before = (self.zoom, self.columns);
        let anchor = pointer.filter(|_| (pinch - 1.0).abs() > 1e-4 && before.0 > 0.0);
        if anchor.is_some() {
            self.set_fit(Fit::Zoom(before.0 * pinch));
        }
        // The fits make room for the pages across: two facing ones, which touch; three in the
        // overview (fewer when there are fewer).
        let pages_layout = self.pages_layout;
        let fit_width = match pages_layout {
            Pages::Single => (rect.width() - 2.0 * PAGE_GAP) / widest,
            Pages::Facing | Pages::FacingEvenRight => (rect.width() - 2.0 * PAGE_GAP) / (2.0 * widest),
            Pages::Overview => {
                let across = OVERVIEW_ACROSS.min(self.sizes.len()).max(1) as f32;
                (rect.width() - (across + 1.0) * PAGE_GAP) / (across * widest)
            }
        };
        self.zoom = match self.fit {
            Fit::Width => fit_width.clamp(MIN_ZOOM, MAX_FIT),
            Fit::Page => ((rect.height() - 2.0 * PAGE_GAP) / tallest).min(fit_width).clamp(MIN_ZOOM, MAX_FIT),
            Fit::Zoom(z) => z,
        };
        let zoom = self.zoom;
        self.columns = columns(rect.width(), widest * zoom, self.fit == Fit::Width, pages_layout, self.sizes.len());
        let pixels = ui.ctx().pixels_per_point() * zoom;
        let mut shown: Vec<bool> = (0..self.sizes.len()).map(|i| self.is_shown(i)).collect();
        // Every page's place, for going from row to row; the ones shown are those of the current
        // row alone when a page is shown at a time.
        let all = layout(&self.sizes, &shown, zoom, pages_layout, self.columns, rect.width());
        let all_shown = shown.clone();
        if self.page_at_a_time {
            // A page asked for (a link, the source, a thumbnail) becomes the current one first.
            let asked = self.scroll_to.or(self.reveal.map(|r| r.0)).or(self.jump.map(|j| j.0)).map(|p| self.shown_page(p));
            if let Some(page) = asked {
                self.page = page;
                self.chosen = true;
            }
            let row = all.places.get(self.page).map(|r| r.top());
            for (i, on) in shown.iter_mut().enumerate() {
                *on &= all.places.get(i).map(|r| r.top()) == row;
            }
        }
        // The row shown alone keeps the sides its pages have among them all (#239).
        let placed = all.only(&shown);
        let mut goal = std::mem::take(&mut self.dragged_to);
        // The pages as they were laid out last frame, when their zoom or columns changed.
        let zoomed = (zoom - before.0).abs() > f32::EPSILON;
        let old = (before.0 > 0.0 && (zoomed || before.1 != self.columns)).then(|| {
            let old = layout(&self.sizes, &all_shown, before.0, pages_layout, before.1, rect.width());
            old.only(&shown).from(self.origin)
        });
        if let Some(old) = &old {
            // A zoom chosen (a button, a key, the menu) from pages wider than the pane, or far in,
            // keeps what is in its middle, as one under the pointer does what is there. The first
            // steps in from a fit keep the top left.
            let wide = old.size.x > rect.width() + 1.0 || zoom > MAX_FIT;
            let middle = (wide && matches!(self.fit, Fit::Zoom(_))).then(|| rect.center());
            let point = anchor.or(middle).filter(|_| zoomed);
            if let Some(kept) = self.kept_place(old, &placed, zoom / before.0, point.map(|p| p - rect.min)) {
                goal = kept;
            }
        }
        // The middle button held down drags the pages, when they are larger than the pane.
        let (middle, pressed, moved) =
            ui.input(|i| (i.pointer.middle_down(), i.pointer.button_pressed(egui::PointerButton::Middle), i.pointer.delta()));
        if pressed && pointer.is_some() {
            self.panning = true;
        }
        self.panning &= middle;
        if self.panning {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            if moved != egui::Vec2::ZERO {
                goal = Goal { x: Some(self.offset.x - moved.x), y: Some(self.top - f64::from(moved.y)) };
            }
        }
        let wide = placed.size.x > rect.width() + 1.0;
        self.asked_place(&placed, zoom, rect.size(), &mut goal);
        if self.keyboard {
            self.keys(ui, t, &mut goal, &all, &all_shown, wide);
        }
        // What the scroll area holds of the pages, and where it starts.
        let height = placed.height;
        let view = f64::from(rect.height());
        let top = goal.y.unwrap_or(self.top).min(height - view).max(0.0);
        let origin = span::origin(self.origin, top, view, height);
        let in_part = height > span::SPAN;
        let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
        if goal.y.is_some() || origin != self.origin {
            area = area.vertical_scroll_offset((top - origin) as f32);
        }
        if let Some(x) = goal.x {
            area = area.horizontal_scroll_offset(x.max(0.0));
        }
        if in_part {
            area = area.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        }
        let Placed { places, size: total, folds, .. } = placed.from(origin);
        let now = ui.input(|i| i.time);
        const MARK_SECONDS: f64 = 1.8;
        if self.mark.as_ref().is_some_and(|(_, since)| now - since > MARK_SECONDS) {
            self.mark = None;
        }
        let mark = self.mark.clone();
        // Ctrl held: the modifiers' state, or the click's own (as the click event carries them).
        let command = ui.input(|i| {
            i.modifiers.command || i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { modifiers, .. } if modifiers.command))
        });
        let mut clicked = None;
        let mut picked = None;
        let mut follow = None;
        let mut toggled = None;
        let shadow = egui::Shadow { offset: [0, 2], blur: 10, spread: 0, color: t.shadow };
        let count = self.sizes.len();
        let had_keyboard = self.keyboard;
        let mut keyboard = false;
        let mut current_id = None;
        let shown = area.show_viewport(ui, |ui, viewport| {
            let (outer, _) = ui.allocate_exact_size(total, egui::Sense::hover());
            // The pages to draw: those in view, then those half a pane above and below it.
            let mut wanted: Vec<usize> = (0..places.len()).filter(|i| viewport.intersects(places[*i])).collect();
            let near = viewport.expand2(egui::vec2(0.0, viewport.height() / 2.0));
            wanted.extend((0..places.len()).filter(|i| near.intersects(places[*i]) && !viewport.intersects(places[*i])));
            let whole = self.request(ui.ctx(), &wanted, tiles::whole_page_scale(&self.sizes, pixels));
            if let Some(doc) = &self.doc {
                let view = tiles::View { doc, generation: self.generation, scale: pixels, whole, viewport };
                self.tiles.want(ui.ctx(), &view, wanted.iter().map(|i| (*i, self.sizes[*i], &places[*i])));
            }
            // The current page: the one chosen while it is in view, else the first in view.
            let visible: Vec<usize> = (0..places.len()).filter(|i| viewport.intersects(places[*i])).collect();
            self.in_view.clone_from(&visible);
            // One page at a time, the current page is the one shown, chosen even when it is not
            // laid out until the next frame.
            if !(self.page_at_a_time || self.chosen && visible.contains(&self.page)) {
                self.chosen = false;
                let first = visible.iter().copied().find(|i| places[*i].center().y > viewport.top());
                if let Some(i) = first.or_else(|| visible.first().copied()) {
                    self.page = i;
                }
            }
            let current = self.page;
            let framed = visible.len() > 1;
            let mut chose = None;
            // The shadows first, so that none falls on a facing page.
            for place in visible.iter().filter_map(|i| places.get(*i)) {
                ui.painter().add(shadow.as_shape(place.translate(outer.min.to_vec2()), 2));
            }
            for i in visible.iter().copied() {
                let Some(place) = places.get(i) else { continue };
                let page = place.translate(outer.min.to_vec2());
                ui.painter().rect_filled(page, 2, self.paper);
                // Until the page is drawn: as drawn before (another zoom, the last PDF), or blank.
                if let Some(texture) = self.pages.texture(i) {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(texture.id(), page, uv, self.paper);
                }
                self.tiles.paint(ui.painter(), i, page, zoom, self.paper);
                if let Some(find) = &self.find {
                    find.paint(ui, t, i, page, zoom);
                }
                // Double-click or Ctrl+click: the source of that point. A drag selects text.
                let r = ui.interact(page, ui.scope_id().with(("pdf-page", i)), egui::Sense::click_and_drag());
                // A click gives the pages the keyboard, for moving through them (#164).
                if r.clicked() {
                    r.request_focus();
                }
                if r.has_focus() {
                    keyboard = true;
                    self.keyboard_page = Some(r.id);
                    // The arrows are the pages' (they scroll), not egui's moves to the control in
                    // their direction, which took the keyboard from the pages (#183).
                    let keys = egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
                    ui.memory_mut(|m| m.set_focus_lock_filter(r.id, keys));
                }
                let name = tl!("Page {n} of {count}").replace("{n}", &(i + 1).to_string()).replace("{count}", &count.to_string());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Document, true, &name));
                // The current page is the selected one, for screen readers as for the eye.
                ui.ctx().accesskit_node_builder(r.id, |node| node.set_selected(i == current));
                if r.clicked() {
                    chose = Some(i);
                    if !command && !r.double_clicked() {
                        let point = r.interact_pointer_pos().map(|p| ((p.x - page.left()) / zoom, (p.y - page.top()) / zoom));
                        picked = Some((i, point));
                    }
                }
                if (r.double_clicked() || (r.clicked() && command))
                    && let Some(p) = r.interact_pointer_pos()
                {
                    clicked = Some((i, (p.x - page.left()) / zoom, (p.y - page.top()) / zoom));
                }
                if !self.area_drag(ui, t, i, page, zoom, &r) {
                    self.select(ui, t, i, page, zoom, &r);
                }
                self.page_menu(ui, i, page, zoom, &r);
                if let Some(start) = self.steps_badge(ui, t, i, page) {
                    toggled = Some(start);
                }
                match self.page_links(ui, t, i, page, zoom) {
                    Some((point, _)) if command => clicked = Some((i, point.x, point.y)),
                    Some((_, target)) => follow = Some(target),
                    None => {}
                }
                // The place shown from the source, fading.
                if let Some((rects, since)) = &mark {
                    let fade = (1.0 - ((now - since) / MARK_SECONDS) as f32).clamp(0.0, 1.0);
                    for m in rects.iter().filter(|m| self.shown_page(m.page as usize) == i) {
                        let r = egui::Rect::from_min_size(page.min + egui::vec2(m.x * zoom, m.y * zoom), egui::vec2(m.width * zoom, m.height * zoom))
                            .expand(2.0);
                        ui.painter().rect_filled(r, 2.0, t.search_match.gamma_multiply(fade));
                        ui.painter().rect_stroke(r, 2.0, egui::Stroke::new(1.5, t.accent.gamma_multiply(fade)), egui::StrokeKind::Outside);
                    }
                    ui.ctx().request_repaint();
                }
                self.page_notes(ui, t, i, page, zoom);
            }
            // The fold between facing pages, a thin dark line.
            for fold in folds.iter().filter(|f| viewport.intersects(**f)) {
                let fold = fold.translate(outer.min.to_vec2());
                ui.painter().vline(fold.center().x, fold.y_range(), egui::Stroke::new(1.0, t.page_fold));
            }
            // Among several pages in view, the current one framed in the accent (drawn last, over
            // its neighbours' shadows).
            if framed && let Some(place) = places.get(current) {
                let page = place.translate(outer.min.to_vec2());
                ui.painter().rect_stroke(page.expand(1.0), 3, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Outside);
            }
            if let Some(i) = chose {
                self.page = i;
                self.chosen = true;
            }
            current_id = visible.contains(&self.page).then(|| ui.scope_id().with(("pdf-page", self.page)));
        });
        let offset = shown.state.clamped_offset();
        self.origin = origin;
        self.top = origin + f64::from(offset.y);
        self.offset = egui::vec2(offset.x, self.top as f32);
        if in_part && let Some(goal) = span::bars(ui, rect, total.x, height, offset.x, self.top) {
            self.dragged_to = goal;
            ui.ctx().request_repaint();
        }
        // The page that had the keyboard left the view: the current one takes it, so the keys go
        // on moving through the pages.
        if had_keyboard
            && !keyboard
            && ui.memory(|m| m.focused().is_none_or(|f| Some(f) == self.keyboard_page))
            && let Some(id) = current_id
        {
            ui.memory_mut(|m| m.request_focus(id));
            keyboard = true;
        }
        keyboard |= self.give_keyboard(ui, current_id);
        self.keyboard = keyboard;
        if let Some(start) = toggled
            && !self.unfolded.remove(&start)
        {
            self.unfolded.insert(start);
        }
        if clicked.is_some() {
            self.clicked = clicked;
        }
        if picked.is_some() {
            self.picked = picked;
        }
        if let Some(target) = follow {
            self.follow(ui.ctx(), target);
        }
        if let Some(pass) = building.and_then(|b| b.draft) {
            draft_badge(ui, t, rect, pass);
        }
    }

    /// Where to scroll to so that the pages, `by` times as large as they were at `old`, stay where
    /// they are: at the point `at` of the pane, or without one, at its top.
    fn kept_place(&self, old: &Placed, new: &Placed, by: f32, at: Option<egui::Vec2>) -> Option<Goal> {
        let Some(at) = at else {
            // The pane resized, a fit chosen: the page at the top of the view stays there, as far
            // down it as it was (#176).
            let top = self.top + f64::from(PAGE_GAP);
            let page = (0..self.sizes.len()).rfind(|i| old.spot(*i).is_some_and(|o| o.top <= top))?;
            let (o, n) = (old.spot(page)?, new.spot(page)?);
            return Some(Goal { x: None, y: Some(n.top + (self.top - o.top) / f64::from(o.size.y.max(1.0)) * f64::from(n.size.y)) });
        };
        let content = egui::pos2(self.offset.x + at.x, (self.top - self.origin) as f32 + at.y);
        let page = old.places.iter().position(|r| r.contains(content));
        let page = page.or_else(|| old.places.iter().rposition(|r| r.is_positive() && r.top() <= content.y)).unwrap_or(0);
        let (o, n) = (old.spot(page)?, new.spot(page)?);
        let y = f64::from(at.y);
        Some(Goal { x: Some(n.x + (content.x - o.x) * by - at.x), y: Some(n.top + (self.top + y - o.top) * f64::from(by) - y) })
    }

    /// Where to scroll to for the page or the place asked for since the last frame, if one was: its
    /// row at the top, and its column in view when the rows are wider than the pane, `view` large.
    fn asked_place(&mut self, placed: &Placed, zoom: f32, view: egui::Vec2, goal: &mut Goal) {
        let wide = placed.size.x > view.x + 1.0;
        let go = |goal: &mut Goal, page: usize, y: f32| {
            let Some(place) = placed.spot(page) else { return };
            goal.y = Some(place.top + f64::from(y));
            if wide {
                goal.x = Some(place.x - PAGE_GAP);
            }
        };
        if let Some(page) = self.scroll_to.take().map(|p| self.shown_page(p)) {
            go(goal, page, -PAGE_GAP);
        }
        // A place shown from the source: a third of the way down the pane, and across it when it
        // is too far right to be in view with the page's left edge.
        if let Some((page, at)) = self.reveal.take().map(|(p, at)| (self.shown_page(p), at)) {
            go(goal, page, at.y * zoom - view.y / 3.0);
            let (third, x) = (view.x / 3.0, at.x * zoom + PAGE_GAP);
            if x > 2.0 * third {
                goal.x = goal.x.map(|left| left + x - third);
            }
        }
        if let Some((page, y)) = self.jump.take().map(|(p, y)| (self.shown_page(p), y)) {
            go(goal, page, y * zoom - PAGE_GAP);
        }
        self.bring_match(placed, zoom, view, goal);
    }

    /// Scrolls to the find bar's match to show, when it is out of view: a third of the way down the
    /// pane, `view` large, and across it only when it must.
    fn bring_match(&mut self, placed: &Placed, zoom: f32, view: egui::Vec2, goal: &mut Goal) {
        let Some((page, [l, top, r, b])) = self.match_to_show.take() else { return };
        let Some(place) = placed.spot(page) else { return };
        // How far into the pane to put it: a third, less when it would not all show there.
        let into = |pane: f32, size: f32| (pane / 3.0).min(pane - size * zoom - 2.0 * PAGE_GAP).max(PAGE_GAP);
        // Where it is from the top left of the pane, as that is about to scroll.
        let y = (place.top - goal.y.unwrap_or(self.top)) as f32;
        let x = place.x - goal.x.unwrap_or(self.offset.x);
        if y + top * zoom < PAGE_GAP || y + b * zoom > view.y - PAGE_GAP {
            goal.y = Some(place.top + f64::from(top * zoom - into(view.y, b - top)));
        }
        if x + l * zoom < PAGE_GAP || x + r * zoom > view.x - PAGE_GAP {
            let fits = place.x + r * zoom < view.x - PAGE_GAP;
            goal.x = Some(if fits { 0.0 } else { place.x + l * zoom - into(view.x, r - l) });
        }
    }

    /// Gives the keyboard to the current page, `id`, when it was asked for and the page is drawn;
    /// whether it did.
    fn give_keyboard(&mut self, ui: &egui::Ui, id: Option<egui::Id>) -> bool {
        let Some(id) = id.filter(|_| self.take_keyboard) else { return false };
        ui.memory_mut(|m| m.request_focus(id));
        (self.take_keyboard, self.keyboard_page) = (false, Some(id));
        true
    }

    /// With a page holding the keyboard (#164): Page Down and Page Up go to the next and previous
    /// page, or row of pages (a spread, a row of the overview); the arrows scroll, left and right
    /// when the pages are wider than the pane. `all` are the pages laid out, `shown` those not
    /// folded away; `wide`, whether they are wider than the pane.
    fn keys(&mut self, ui: &egui::Ui, t: &Tokens, goal: &mut Goal, all: &Placed, shown: &[bool], wide: bool) {
        let places = &all.places;
        let pressed = |key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key));
        let row_of = |page: usize| places.get(page).map(|r| r.top());
        let step = |from: usize, down: bool| -> Option<usize> {
            let here = row_of(from)?;
            let shown = |i: &usize| shown.get(*i).copied().unwrap_or(false);
            if down {
                (0..places.len()).filter(shown).find(|i| places[*i].top() > here + 0.5)
            } else {
                let above = (0..places.len()).filter(shown).filter(|i| places[*i].top() < here - 0.5).map(|i| places[i].top()).reduce(f32::max)?;
                (0..places.len()).filter(shown).find(|i| (places[*i].top() - above).abs() < 0.5)
            }
        };
        for (key, down) in [(egui::Key::PageDown, true), (egui::Key::PageUp, false)] {
            if pressed(key)
                && let Some(page) = step(self.page, down)
                && let Some(place) = all.spot(page)
            {
                self.page = page;
                self.chosen = true;
                // One row at a time: the next takes this one's place, from its top.
                goal.y = Some(if self.page_at_a_time { 0.0 } else { place.top - f64::from(PAGE_GAP) });
                if wide {
                    goal.x = Some(place.x - PAGE_GAP);
                }
            }
        }
        let line = 3.0 * t.unit * 4.0;
        let mut by = egui::Vec2::ZERO;
        for (key, d) in [(egui::Key::ArrowDown, egui::vec2(0.0, line)), (egui::Key::ArrowUp, egui::vec2(0.0, -line))] {
            if pressed(key) {
                by += d;
            }
        }
        if wide {
            for (key, d) in [(egui::Key::ArrowRight, egui::vec2(line, 0.0)), (egui::Key::ArrowLeft, egui::vec2(-line, 0.0))] {
                if pressed(key) {
                    by += d;
                }
            }
        }
        if by != egui::Vec2::ZERO {
            *goal = Goal { x: Some(self.offset.x + by.x), y: Some(self.top + f64::from(by.y)) };
        }
    }

    /// The badge of a slide with several steps, at the top right of page `i` (`page`, on screen):
    /// "3 steps" on its last page while they are folded, on its first while they are not. The
    /// slide's first page when it was clicked.
    fn steps_badge(&self, ui: &mut egui::Ui, t: &Tokens, i: usize, page: egui::Rect) -> Option<usize> {
        let (r, folded) = self.steps_of(i)?;
        if i != if folded { r.end - 1 } else { r.start } {
            return None;
        }
        let n = r.len();
        let text = tl!("{n} steps").replace("{n}", &n.to_string());
        let font = t.small();
        let galley = ui.painter().layout_no_wrap(text.clone(), font, t.text);
        let size = egui::vec2(galley.size().x + t.icon_size + 4.0 * t.unit, galley.size().y + 2.0 * t.unit);
        let at = egui::Rect::from_min_size(egui::pos2(page.right() - size.x - 2.0 * t.unit, page.top() + 2.0 * t.unit), size);
        let id = ui.scope_id().with(("pdf-steps", r.start));
        let b = ui.interact(at, id, egui::Sense::click());
        let name = if folded {
            tl!("{n} steps of this slide: show them").replace("{n}", &n.to_string())
        } else {
            tl!("{n} steps of this slide: show the last only").replace("{n}", &n.to_string())
        };
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        ui.ctx().accesskit_node_builder(b.id, |node| node.set_expanded(!folded));
        let fill = crate::widgets::state_fill(t, &b, t.surface);
        ui.painter().rect(at, at.height() / 2.0, fill, egui::Stroke::new(1.0, t.control_border), egui::StrokeKind::Inside);
        let icon = egui::Rect::from_min_size(at.min + egui::vec2(1.5 * t.unit, 0.0), egui::vec2(t.icon_size, at.height()));
        crate::icons::paint(ui, icon, if folded { "chevron-down" } else { "chevron-up" }, t.icon_size - 4.0, t.text_muted);
        ui.painter().galley(egui::pos2(icon.right() + t.unit, at.center().y - galley.size().y / 2.0), galley, t.text);
        crate::widgets::focus_ring(ui, t, &b, at, at.height() / 2.0);
        let b = b.on_hover_text(&name);
        b.clicked().then_some(r.start)
    }

    /// The pages' miniatures, one under the other in `ui`: the page in view framed in the accent
    /// and its number in bold, a click (or Enter) going to a page. They are drawn small, those
    /// in view only, as they scroll into view; those far from it are let go, so a long document
    /// keeps few of them. The list follows the page in view.
    pub fn show_thumbnails(&mut self, ui: &mut egui::Ui, t: &Tokens) {
        self.receive(ui.ctx());
        let Some(doc) = self.doc.clone() else { return };
        let count = self.sizes.len();
        let widest = self.sizes.iter().map(|s| s[0]).fold(1.0_f32, f32::max);
        let tallest = self.sizes.iter().map(|s| s[1]).fold(1.0_f32, f32::max);
        // Points on screen per point of the page.
        let small = t.thumbnail_width / widest;
        let label = t.small_size + 2.0 * t.unit;
        let row = tallest * small + label + 3.0 * t.unit;
        let current = self.page.min(count.saturating_sub(1));
        let mut area = egui::ScrollArea::vertical().id_salt("pdf-thumbnails").auto_shrink([false, false]);
        if self.thumbnail_page != Some(current) {
            self.thumbnail_page = Some(current);
            let view = ui.available_height();
            area = area.vertical_scroll_offset((current as f32 * row - (view - row) / 2.0).max(0.0));
        }
        let pixels = ui.ctx().pixels_per_point() * small;
        let generation = self.generation;
        let mut go = None;
        let region = egui::UiBuilder::new().accessibility_role(egui::accesskit::Role::List).accessibility_label(tl!("Page thumbnails"));
        ui.scope_builder(region, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            area.show_rows(ui, row, count, |ui, range| {
                let wanted: Vec<usize> = range.clone().collect();
                self.thumbs.request(ui.ctx(), &doc, generation, &wanted, pixels);
                for i in range.clone() {
                    let (cell, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row), egui::Sense::click());
                    let name = tl!("Page {n}").replace("{n}", &(i + 1).to_string());
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                    // The page in view is the list's selected one (not a pressed button).
                    ui.ctx().accesskit_node_builder(r.id, |node| node.set_selected(i == current));
                    let fill = crate::widgets::state_fill(t, &r, t.frame);
                    if fill != t.frame {
                        ui.painter().rect_filled(cell.shrink(t.unit), t.corner(), fill);
                    }
                    let size = egui::vec2(self.sizes[i][0], self.sizes[i][1]) * small;
                    let page = egui::Rect::from_min_size(egui::pos2(cell.center().x - size.x / 2.0, cell.top() + 2.0 * t.unit), size);
                    ui.painter().rect_filled(page, 1.0, self.paper);
                    if let Some(texture) = self.thumbs.texture(i) {
                        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        ui.painter().image(texture.id(), page, uv, self.paper);
                    }
                    // The page in view: framed, and its number in bold, so not by colour alone.
                    let (stroke, font, color) = if i == current {
                        (egui::Stroke::new(2.0, t.accent), egui::FontId::new(t.small_size, crate::fonts::semibold()), t.text)
                    } else {
                        (egui::Stroke::new(1.0, t.separator), t.small(), t.text_muted)
                    };
                    ui.painter().rect_stroke(page, 1.0, stroke, egui::StrokeKind::Outside);
                    let number = egui::pos2(cell.center().x, page.bottom() + t.unit + label / 2.0);
                    ui.painter().text(number, egui::Align2::CENTER_CENTER, (i + 1).to_string(), font, color);
                    crate::widgets::focus_ring(ui, t, &r, cell.shrink(t.unit), t.corner());
                    if r.gained_focus() {
                        r.scroll_to_me(None);
                    }
                    if r.on_hover_text(&name).clicked() {
                        go = Some(i);
                    }
                }
                // Let go of the miniatures far from view.
                let keep = range.start.saturating_sub(THUMBNAILS_KEPT)..range.end + THUMBNAILS_KEPT;
                self.thumbs.textures.retain(|i, _| keep.contains(i));
            });
        });
        if let Some(i) = go {
            self.go_to_page(i);
            // Followed already: the list stays where it was clicked.
            self.thumbnail_page = Some(i);
        }
    }

    /// Follows a link: to its page (presented, or scrolled to the top of the pane at the
    /// destination's height), or to the web after the safe-URL check.
    fn follow(&mut self, ctx: &egui::Context, target: Target) {
        match target {
            Target::Page { page, y } => {
                if self.presenting.is_some() {
                    self.present_page(page);
                } else {
                    self.jump = Some((page, y.unwrap_or(0.0)));
                }
                ctx.request_repaint();
            }
            Target::Uri(uri) if texcraft_preview::safe_url(&uri) => {
                ctx.open_url(egui::OpenUrl::new_tab(uri.trim()));
                self.followed = Some(Followed::Opened(uri));
            }
            Target::Uri(uri) => self.followed = Some(Followed::Refused(uri)),
        }
    }

    /// The links of page `i`, drawn at `page`: each a link for the pointer (a hand, its target
    /// as a tooltip, with the place itself for one in the document), the keyboard and screen
    /// readers. The link clicked, if one was: the point clicked (PDF points from the page's top
    /// left) and where it goes.
    fn page_links(&mut self, ui: &mut egui::Ui, t: &Tokens, i: usize, page: egui::Rect, zoom: f32) -> Option<(egui::Pos2, Target)> {
        let doc = self.doc.as_ref()?;
        let links = self.links.entry(i).or_insert_with(|| Arc::new(doc.links(i))).clone();
        let mut clicked = None;
        for (k, link) in links.iter().enumerate() {
            let [l, top, r, b] = link.rect;
            let area = egui::Rect::from_min_max(page.min + egui::vec2(l, top) * zoom, page.min + egui::vec2(r, b) * zoom);
            // A link in the notes beside the slide.
            if self.presenting.is_some() && !ui.clip_rect().intersects(area) {
                continue;
            }
            let label = link_label(&link.target);
            let response = ui.interact(area, ui.scope_id().with(("pdf-link", i, k)), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, &label));
            if response.has_focus() {
                ui.painter().rect_stroke(area.expand(2.0), 2.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Outside);
            }
            if response.clicked() {
                let at = response.interact_pointer_pos().unwrap_or(area.center());
                clicked = Some((((at - page.min) / zoom).to_pos2(), link.target.clone()));
            }
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            // Not over a talk's slides: a link there is clicked to go on, with an audience looking.
            let Target::Page { page: to, y } = link.target else {
                response.on_hover_text(label);
                continue;
            };
            if self.presenting.is_some() {
                response.on_hover_text(label);
                continue;
            }
            let focused = response.has_focus() && ui.clip_rect().intersects(area);
            let mut tooltip = egui::Tooltip::for_enabled(&response);
            if focused {
                tooltip.popup = tooltip.popup.open(true);
            }
            tooltip.width(f32::INFINITY).show(|ui| {
                ui.label(label);
                self.link_preview(ui, t, to, y.unwrap_or(0.0), zoom);
            });
        }
        clicked
    }

    /// Text selection on page `i`, drawn at `page`, through the page's response `r`: a drag
    /// selects from the glyph nearest where it started to the one nearest the pointer; a click or
    /// Escape clears it; Ctrl+C (Cmd+C) copies it while the page has the keyboard.
    fn select(&mut self, ui: &mut egui::Ui, t: &Tokens, i: usize, page: egui::Rect, zoom: f32, r: &egui::Response) {
        let at = |p: egui::Pos2| ((p - page.min) / zoom).to_pos2();
        // The middle button pans instead ([`PdfView::show`]).
        let primary = !ui.input(|i| i.pointer.middle_down());
        // A finger's drag scrolls the pages (#26); its long press selects from there, and moving
        // it, still down, extends the selection.
        let finger = crate::touch::scroll(ui, r);
        let pointer = ui.input(|input| input.pointer.latest_pos());
        if r.long_touched()
            && let Some(p) = pointer
        {
            let p = at(p);
            self.selection = self.page_glyphs(i).and_then(|g| texcraft_preview::glyph_at(&g, p.x, p.y)).map(|g| (i, g, g));
        } else if crate::touch::selecting(ui.ctx())
            && let Some((page_selected, _, head)) = &mut self.selection
            && *page_selected == i
            && let Some(p) = pointer
            && let Some(glyphs) = self.glyphs.get(&i)
        {
            let p = at(p);
            *head = texcraft_preview::glyph_at(glyphs, p.x, p.y).unwrap_or(*head);
        } else if finger {
            if r.clicked() {
                self.selection = None;
            }
        } else if r.drag_started()
            && primary
            && let Some(start) = ui.input(|input| input.pointer.press_origin())
        {
            let start = at(start);
            self.selection = self.page_glyphs(i).and_then(|g| texcraft_preview::glyph_at(&g, start.x, start.y)).map(|g| (i, g, g));
            r.request_focus();
        } else if r.dragged()
            && primary
            && let Some((page_selected, _, head)) = &mut self.selection
            && *page_selected == i
            && let Some(p) = r.interact_pointer_pos()
            && let Some(glyphs) = self.glyphs.get(&i)
        {
            let p = at(p);
            *head = texcraft_preview::glyph_at(glyphs, p.x, p.y).unwrap_or(*head);
        } else if r.clicked() && !r.double_clicked() {
            self.selection = None;
        }
        let Some((page_selected, anchor, head)) = self.selection.filter(|s| s.0 == i) else { return };
        let Some(glyphs) = self.glyphs.get(&page_selected).cloned() else { return };
        let (a, b) = (anchor.min(head), anchor.max(head));
        for g in glyphs.iter().take(b + 1).skip(a) {
            let [l, top, right, bottom] = g.rect;
            let area = egui::Rect::from_min_max(page.min + egui::vec2(l, top) * zoom, page.min + egui::vec2(right, bottom) * zoom);
            ui.painter().rect_filled(area, 0.0, t.selection);
        }
        if !r.has_focus() {
            return;
        }
        let (copy, escape) = ui.input(|input| {
            let copy = input.events.iter().any(|e| matches!(e, egui::Event::Copy)) || (input.modifiers.command && input.key_pressed(egui::Key::C));
            (copy, input.key_pressed(egui::Key::Escape))
        });
        if copy {
            let text = texcraft_preview::text_between(&glyphs, anchor, head);
            ui.ctx().copy_text(text.clone());
            self.copied = Some(text);
        }
        if escape {
            self.selection = None;
        }
    }

    /// Shift and a drag over page `i`, drawn at `page`, marks an area (a figure) to comment on;
    /// on release, the comment is asked for ([`PdfView::comment_at`]). Whether the drag is one.
    fn area_drag(&mut self, ui: &egui::Ui, t: &Tokens, i: usize, page: egui::Rect, zoom: f32, r: &egui::Response) -> bool {
        let at = |p: egui::Pos2| ((p - page.min) / zoom).to_pos2();
        if r.drag_started()
            && ui.input(|input| input.modifiers.shift && !input.pointer.middle_down())
            && let Some(start) = ui.input(|input| input.pointer.press_origin())
        {
            let start = at(start);
            self.area = Some((i, start, start));
            self.selection = None;
        }
        let Some((p, from, mut to)) = self.area.filter(|a| a.0 == i) else { return false };
        if let Some(pos) = r.interact_pointer_pos() {
            to = at(pos);
            self.area = Some((p, from, to));
        }
        let [w, h] = self.sizes.get(i).copied().unwrap_or([0.0, 0.0]);
        let area = egui::Rect::from_two_pos(from, to).intersect(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h)));
        let shown = egui::Rect::from_min_max(page.min + area.min.to_vec2() * zoom, page.min + area.max.to_vec2() * zoom);
        ui.painter().rect_filled(shown, 0.0, t.selection);
        ui.painter().rect_stroke(shown, 0.0, egui::Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
        if !r.dragged() {
            self.area = None;
            // Two points at least, on the page or, zoomed in, on the screen.
            if area.width().min(area.height()) * zoom.max(1.0) >= 2.0 {
                let (x, y, width, height) = (area.left(), area.top(), area.width(), area.height());
                self.comment_at = Some(texcraft_engine::PageRect { page: i as u32, x, y, width, height });
            }
        }
        true
    }

    /// Page `i`'s menu (right-click, Shift+F10 or the Menu key on a page with the keyboard): Add
    /// Comment Here, on the point clicked (from the keyboard, the page's middle), and with text
    /// selected on the page, a comment on it.
    fn page_menu(&mut self, ui: &mut egui::Ui, i: usize, page: egui::Rect, zoom: f32, r: &egui::Response) {
        if r.secondary_clicked() {
            self.menu_at = r.interact_pointer_pos().map(|p| (i, ((p - page.min) / zoom).to_pos2()));
        }
        if r.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Menu) || (input.modifiers.shift && input.key_pressed(egui::Key::F10))) {
            self.menu_at = None;
        }
        let point = self.menu_at.filter(|m| m.0 == i).map(|m| m.1);
        let selected = self.selection_area(i);
        let [w, h] = self.sizes.get(i).copied().unwrap_or([0.0, 0.0]);
        let mut chosen = None;
        crate::side::context_menu(ui, r, |ui| {
            if ui.button(tl!("Add Comment Here")).clicked() {
                let p = point.unwrap_or(egui::pos2(w / 2.0, h / 2.0));
                chosen = Some(texcraft_engine::PageRect { page: i as u32, x: p.x.max(0.0), y: p.y.max(0.0), width: 0.0, height: 0.0 });
                ui.close();
            }
            if let Some(area) = selected
                && ui.button(tl!("Comment on the Selected Text")).clicked()
            {
                chosen = Some(area);
                ui.close();
            }
        });
        if chosen.is_some() {
            self.comment_at = chosen;
        }
    }

    /// The comments made on page `i`, drawn at `page`: each a marker (a speech bubble on its
    /// author's colour) at its point or its area's corner, the area framed; a button for the
    /// pointer, the keyboard and screen readers, which selects its thread.
    fn page_notes(&mut self, ui: &mut egui::Ui, t: &Tokens, i: usize, page: egui::Rect, zoom: f32) {
        let mut clicked = None;
        for n in self.notes.iter().filter(|n| self.shown_page(n.place.page as usize) == i) {
            let p = n.place;
            let origin = page.min + egui::vec2(p.x, p.y) * zoom;
            if p.width > 0.0 && p.height > 0.0 {
                let area = egui::Rect::from_min_size(origin, egui::vec2(p.width, p.height) * zoom);
                ui.painter().rect_filled(area, 2.0, n.colour.gamma_multiply(if n.selected { 0.2 } else { 0.08 }));
                let width = if n.selected { 2.5 } else { 1.5 };
                ui.painter().rect_stroke(area, 2.0, egui::Stroke::new(width, n.colour), egui::StrokeKind::Outside);
            }
            let size = t.icon_size + 2.0 * t.unit;
            let marker = egui::Rect::from_center_size(origin, egui::vec2(size, size));
            let response = ui.interact(marker, ui.scope_id().with(("pdf-note", n.id)), egui::Sense::click());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &n.name));
            ui.painter().circle(marker.center(), size / 2.0, n.colour, egui::Stroke::new(1.5, t.page_mark));
            if n.selected {
                ui.painter().circle_stroke(marker.center(), size / 2.0 + 2.5, egui::Stroke::new(2.0, t.accent));
            }
            crate::icons::paint(ui, marker.shrink(t.unit), "message-square-text", t.icon_size - 2.0, n.ink);
            crate::widgets::focus_ring(ui, t, &response, marker, size / 2.0);
            if response.clicked() || (response.has_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter))) {
                clicked = Some(n.id);
            }
            let _ = response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(&n.name);
        }
        if clicked.is_some() {
            self.note_clicked = clicked;
        }
    }

    /// The glyphs of page `i`, read the first time they are asked for.
    fn page_glyphs(&mut self, i: usize) -> Option<Arc<Vec<Glyph>>> {
        if let Some(g) = self.glyphs.get(&i) {
            return Some(g.clone());
        }
        let glyphs = match self.doc.as_ref()?.glyphs(i) {
            Ok(g) => Arc::new(g),
            Err(e) => {
                log::warn!("page {}: {e}", i + 1);
                Arc::new(Vec::new())
            }
        };
        self.glyphs.insert(i, glyphs.clone());
        Some(glyphs)
    }

    /// Asks for `pages` (in that order) at `scale`, those not drawn at it yet; the renderer drops
    /// what it was asked before and is no longer wanted. The scale they are drawn at, less than
    /// `scale` when the GPU's textures cannot be that large.
    fn request(&mut self, ctx: &egui::Context, pages: &[usize], scale: f32) -> f32 {
        // No side of a page's texture over what the GPU takes (2048 in some browsers and CI's
        // software renderer): past that zoom the page is drawn at the largest scale that fits,
        // under its tiles.
        let max_side = ctx.input(|i| i.max_texture_side) as f32;
        let largest = self.sizes.iter().map(|s| s[0].max(s[1])).fold(0.0, f32::max);
        let scale = if largest > 0.0 { scale.min(max_side / largest) } else { scale };
        if let Some(doc) = self.doc.clone() {
            self.pages.request(ctx, &doc, self.generation, pages, scale);
        }
        self.pages.keep_near(pages, PAGES_KEPT_BYTES);
        scale
    }

    /// Takes the pages the renderers drew.
    fn receive(&mut self, ctx: &egui::Context) {
        self.pages.receive(ctx, self.generation);
        self.tiles.receive(ctx, self.generation);
        self.strips.receive(ctx, self.generation);
        self.thumbs.receive(ctx, self.generation);
        self.desk.receive(ctx, self.generation);
        self.upcoming.receive(ctx, self.generation);
        self.stage.receive(ctx, self.generation);
    }
}

/// Pages drawn by a renderer of their own, at one scale at a time: the view's pages, or their
/// miniatures beside them; or parts of them ([`tiles`]).
pub(crate) struct Drawings<K = usize> {
    /// What their textures are named after.
    name: &'static str,
    renderer: Option<Renderer<K>>,
    /// Pages asked of the renderer, at their scale, for this generation.
    pending: HashMap<K, f32>,
    /// Drawn pages: the pixel scale and generation each was drawn at, and its texture.
    textures: HashMap<K, (f32, u64, egui::TextureHandle)>,
}

impl<K: Key> Drawings<K> {
    pub(crate) fn new(name: &'static str) -> Self {
        Self { name, renderer: None, pending: HashMap::new(), textures: HashMap::new() }
    }

    /// Page `i` as last drawn, at whatever scale or generation.
    pub(crate) fn texture(&self, i: K) -> Option<&egui::TextureHandle> {
        self.textures.get(&i).map(|(_, _, t)| t)
    }

    /// Asks for `pages` (in that order) of `doc` at `scale`, those not drawn at it yet; the
    /// renderer drops what it was asked before and is no longer wanted.
    pub(crate) fn request(&mut self, ctx: &egui::Context, doc: &Arc<Document>, generation: u64, pages: &[K], scale: f32) {
        if self.renderer.is_none() {
            self.renderer = Renderer::start(ctx);
        }
        let fresh = |textures: &HashMap<K, (f32, u64, egui::TextureHandle)>, i: &K| {
            textures.get(i).is_some_and(|(drawn, g, _)| *g == generation && (drawn - scale).abs() < 0.01)
        };
        let Some(renderer) = &self.renderer else {
            // No thread to draw on: drawn here and now.
            for i in pages.iter().filter(|i| !fresh(&self.textures, i)).copied().collect::<Vec<_>>() {
                let image = i.draw(doc, scale).map_err(|e| e.to_string());
                self.take(ctx, generation, Drawn { generation, index: i, scale, image: Some(image) });
            }
            return;
        };
        renderer.want(generation, scale, pages.to_vec());
        for &i in pages {
            if fresh(&self.textures, &i) || self.pending.get(&i).is_some_and(|s| (s - scale).abs() < 0.01) {
                continue;
            }
            let request = Request { generation, index: i, scale, doc: doc.clone() };
            if renderer.tx.send(request).is_ok() {
                self.pending.insert(i, scale);
                // The browser draws the queue next frame.
                #[cfg(target_arch = "wasm32")]
                ctx.request_repaint();
            }
        }
    }

    /// Takes the pages the renderer drew.
    pub(crate) fn receive(&mut self, ctx: &egui::Context, generation: u64) {
        let drawn: Vec<Drawn<K>> = self.renderer.as_mut().map(|r| r.drawn(ctx)).unwrap_or_default();
        for d in drawn {
            self.take(ctx, generation, d);
        }
    }

    fn take(&mut self, ctx: &egui::Context, generation: u64, d: Drawn<K>) {
        if d.generation != generation {
            return;
        }
        if self.pending.get(&d.index).is_some_and(|s| (s - d.scale).abs() < 0.01) {
            self.pending.remove(&d.index);
        }
        match d.image {
            // Dropped: asked again when it is in view.
            None => {}
            Some(Ok(image)) => {
                let color = egui::ColorImage::from_rgba_premultiplied([image.width as usize, image.height as usize], &image.rgba);
                let handle = ctx.load_texture(format!("{}-{:?}", self.name, d.index), color, egui::TextureOptions::LINEAR);
                self.textures.insert(d.index, (d.scale, d.generation, handle));
            }
            Some(Err(e)) => log::warn!("page {}: {e}", d.index.page() + 1),
        }
    }
}

impl<K: Key> Drawings<K> {
    /// Lets go of the drawings farthest from `wanted` (the pages in view and around it) past
    /// `budget` bytes; those wanted are kept whatever they take. A page let go is drawn again when
    /// it comes back into view.
    pub(crate) fn keep_near(&mut self, wanted: &[usize], budget: usize) {
        let bytes = |t: &egui::TextureHandle| t.size().iter().product::<usize>() * 4;
        if self.textures.values().map(|(_, _, t)| bytes(t)).sum::<usize>() <= budget {
            return;
        }
        let distance = |i: usize| wanted.iter().map(|w| w.abs_diff(i)).min().unwrap_or(usize::MAX);
        let mut by_distance: Vec<(usize, usize)> = self.textures.iter().map(|(i, (_, _, t))| (distance(i.page()), bytes(t))).collect();
        by_distance.sort_unstable();
        // The farthest distance kept: the pages up to it fit in the budget (those wanted always).
        let mut total = 0;
        let mut kept = 0;
        for (d, b) in by_distance {
            total += b;
            if d > 0 && total > budget {
                break;
            }
            kept = d;
        }
        self.textures.retain(|i, _| distance(i.page()) <= kept);
    }
}

/// The pages across that the overview's fits make room for (issue #131).
const OVERVIEW_ACROSS: usize = 3;

/// How many pages go across: one with Single Page, whatever the zoom (issue #62); two facing
/// ones, whatever the zoom (issue #131); in the overview, three at fit width and otherwise as many
/// as fit in `width` at their width `page`, more as the zoom goes down (issue #39), never more
/// than there are.
fn columns(width: f32, page: f32, fit_width: bool, pages: Pages, count: usize) -> usize {
    // A hair more, so that the fit's own zoom is not a column short through rounding.
    let fit = ((width - PAGE_GAP) / (page + PAGE_GAP) + 1e-3).floor().max(0.0) as usize;
    match pages {
        Pages::Single => 1,
        Pages::Facing | Pages::FacingEvenRight => 2,
        Pages::Overview if fit_width => OVERVIEW_ACROSS.min(count.max(1)),
        Pages::Overview => fit.max(2).min(count.max(1)),
    }
}

/// Where a page is among them all: from the left, and from the top, exactly however far down.
#[derive(Debug, Clone, Copy)]
struct Spot {
    x: f32,
    top: f64,
    size: egui::Vec2,
}

impl Spot {
    fn from(&self, origin: f64) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(self.x, (self.top - origin) as f32), self.size)
    }
}

/// Where the pages go: each page's place, the size of them all, and the folds between facing
/// pages (each a rectangle of no width, where the two touch), from an origin: the top, or for
/// pages too tall together the top of what the scroll area holds of them ([`span`]).
#[derive(Clone)]
struct Placed {
    places: Vec<egui::Rect>,
    size: egui::Vec2,
    folds: Vec<egui::Rect>,
    /// The same from the top of the pages, and how tall they are.
    spots: Vec<Option<Spot>>,
    fold_spots: Vec<Spot>,
    height: f64,
}

impl Placed {
    fn new(spots: Vec<Option<Spot>>, fold_spots: Vec<Spot>, width: f32, height: f64) -> Self {
        Placed { places: Vec::new(), size: egui::vec2(width, 0.0), folds: Vec::new(), spots, fold_spots, height }.from(0.0)
    }

    /// Page `i`'s place from the top of the pages; none when it is not shown.
    fn spot(&self, i: usize) -> Option<Spot> {
        self.spots.get(i).copied().flatten()
    }

    /// The same pages, their places counted from `origin`.
    fn from(mut self, origin: f64) -> Self {
        self.places = self.spots.iter().map(|s| s.map_or(egui::Rect::NOTHING, |s| s.from(origin))).collect();
        self.folds = self.fold_spots.iter().map(|f| f.from(origin)).collect();
        self.size.y = (self.height - origin).min(span::SPAN) as f32;
        self
    }

    /// The rows of the pages `shown` alone, moved up to the top, each page on the side it has
    /// among them all: laying out a row's pages by themselves would pair them anew. The others
    /// have no place. `shown` holds whole rows, one after the other.
    fn only(&self, shown: &[bool]) -> Placed {
        let kept = |i: usize| self.spot(i).filter(|_| shown.get(i).copied().unwrap_or(true));
        let rows = (0..self.spots.len()).filter_map(kept);
        let (top, bottom) = rows.fold((f64::MAX, f64::MIN), |(t, b), s| (t.min(s.top), b.max(s.top + f64::from(s.size.y))));
        if top > bottom {
            return Placed::new(vec![None; self.spots.len()], Vec::new(), self.size.x, f64::from(PAGE_GAP));
        }
        let up = |s: Spot| Spot { top: s.top - top + f64::from(PAGE_GAP), ..s };
        let spots = (0..self.spots.len()).map(|i| kept(i).map(up)).collect();
        let folds = self.fold_spots.iter().filter(|f| (top..=bottom).contains(&f.top)).map(|f| up(*f)).collect();
        Placed::new(spots, folds, self.size.x, bottom - top + 2.0 * f64::from(PAGE_GAP))
    }
}

/// Where each page is at `zoom`, from the top left of the pages, in a pane `width` wide. The rows
/// are centred in the pane, and a row is as tall as its tallest page. Facing pages go in pairs
/// that touch at the fold, top-aligned, each against it whatever its width; the others go
/// `columns` to a row, each page centred in its column.
/// The pages not `shown` (steps folded under their slide's last page) have no place: an empty
/// rectangle, in view nowhere.
fn layout(sizes: &[[f32; 2]], shown: &[bool], zoom: f32, pages: Pages, columns: usize, width: f32) -> Placed {
    let order: Vec<usize> = (0..sizes.len()).filter(|i| shown.get(*i).copied().unwrap_or(true)).collect();
    if pages.facing() {
        return facing(sizes, &order, zoom, pages == Pages::Facing, width);
    }
    let columns = columns.max(1);
    let column = sizes.iter().map(|s| s[0]).fold(0.0_f32, f32::max) * zoom;
    let row_width = columns as f32 * column + (columns as f32 - 1.0) * PAGE_GAP;
    let total_width = (row_width + 2.0 * PAGE_GAP).max(width);
    let left = (total_width - row_width) / 2.0;
    let mut places = vec![None; sizes.len()];
    let mut y = f64::from(PAGE_GAP);
    for row in order.chunks(columns) {
        let height = row.iter().map(|i| sizes[*i][1]).fold(0.0_f32, f32::max) * zoom;
        for (c, i) in row.iter().enumerate() {
            let s = sizes[*i];
            let x = left + c as f32 * (column + PAGE_GAP) + (column - s[0] * zoom) / 2.0;
            places[*i] = Some(Spot { x, top: y, size: egui::vec2(s[0], s[1]) * zoom });
        }
        y += f64::from(height + PAGE_GAP);
    }
    Placed::new(places, Vec::new(), total_width, y)
}

/// [`layout`] for facing pages, `order` the pages shown: in pairs left and right of the fold,
/// the first page alone on the right when `first_alone` (as in a printed book).
fn facing(sizes: &[[f32; 2]], order: &[usize], zoom: f32, first_alone: bool, width: f32) -> Placed {
    let column = sizes.iter().map(|s| s[0]).fold(0.0_f32, f32::max) * zoom;
    let total_width = (2.0 * column + 2.0 * PAGE_GAP).max(width);
    let fold = total_width / 2.0;
    let mut places = vec![None; sizes.len()];
    let mut folds = Vec::new();
    // Each row: its left page and its right one.
    let mut rows: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    let rest = match (first_alone, order.split_first()) {
        (true, Some((first, rest))) => {
            rows.push((None, Some(*first)));
            rest
        }
        _ => order,
    };
    rows.extend(rest.chunks(2).map(|pair| (pair.first().copied(), pair.get(1).copied())));
    let size = |i: usize| egui::vec2(sizes[i][0], sizes[i][1]) * zoom;
    let mut y = f64::from(PAGE_GAP);
    for (left, right) in rows {
        if let Some(i) = left {
            places[i] = Some(Spot { x: fold - size(i).x, top: y, size: size(i) });
        }
        if let Some(i) = right {
            places[i] = Some(Spot { x: fold, top: y, size: size(i) });
        }
        let height = |p: Option<usize>| p.map_or(0.0, |i| size(i).y);
        if let (Some(l), Some(r)) = (left, right) {
            // Where the two touch: the shorter page's height.
            folds.push(Spot { x: fold, top: y, size: egui::vec2(0.0, size(l).y.min(size(r).y)) });
        }
        y += f64::from(height(left).max(height(right)) + PAGE_GAP);
    }
    Placed::new(places, folds, total_width, y)
}

/// What a link says: where it goes.
fn link_label(target: &Target) -> String {
    match target {
        Target::Page { page, .. } => tl!("Link to page {n}").replace("{n}", &(page + 1).to_string()),
        Target::Uri(uri) => tl!("Link to {address}").replace("{address}", uri.trim()),
    }
}

/// Marks the PDF shown as the running build's draft, in the pane's top right corner: the PDF of an
/// earlier pass, whose references may not be resolved until the build ends.
fn draft_badge(ui: &mut egui::Ui, t: &Tokens, pane: egui::Rect, pass: u32) {
    let text = tl!("Draft · pass {n}").replace("{n}", &pass.to_string());
    let strip = egui::Rect::from_min_max(pane.min, egui::pos2(pane.right(), pane.top() + t.unit * 12.0)).shrink(t.unit * 3.0);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(strip).layout(egui::Layout::right_to_left(egui::Align::Min)));
    egui::Frame::new()
        .fill(t.raised)
        .stroke(egui::Stroke::new(1.0, t.control_border))
        .corner_radius(t.corner())
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(&mut child, |ui| {
            let label = ui.add(egui::Label::new(egui::RichText::new(&text).font(t.small()).color(t.text)).sense(egui::Sense::hover()));
            crate::status::announce(ui, &label, &text);
            label.on_hover_text(tl!("The PDF of an earlier pass, shown while the build goes on: its references may not be resolved yet."));
        });
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::{Asked, Pages, Wanted, layout, next_request};

    impl Asked for (u64, usize, f32) {
        fn asked(&self) -> (u64, usize, f32) {
            *self
        }
    }

    #[test]
    fn the_pages_in_view_are_drawn_first_and_the_others_dropped() {
        // In view: pages 7 then 8, at scale 2, of the PDF of generation 3.
        let wanted = Mutex::new(Wanted { generation: 3, scale: 2.0, pages: vec![7, 8] });
        let mut queue = vec![
            (3, 8, 2.0),
            (2, 7, 2.0), // an older PDF
            (3, 1, 2.0), // scrolled away
            (3, 7, 1.0), // another zoom
            (3, 7, 2.0),
        ];
        let mut dropped = Vec::new();
        let first = next_request(&mut queue, &wanted, |r| dropped.push(r));
        assert_eq!(first, Some((3, 7, 2.0)), "the first page in view is not drawn first");
        assert_eq!(next_request(&mut queue, &wanted, |r| dropped.push(r)), Some((3, 8, 2.0)));
        assert_eq!(next_request(&mut queue, &wanted, |r| dropped.push(r)), None);
        assert_eq!(dropped.len(), 3, "requests no longer wanted were kept: {dropped:?}");
    }

    /// Issue #131: facing pages of different sizes touch at the fold, top-aligned, the narrower
    /// against it; a page alone in its row has no fold.
    #[test]
    fn facing_pages_of_different_sizes_are_top_aligned_against_the_fold() {
        let sizes = [[400.0, 600.0], [300.0, 500.0], [400.0, 600.0], [400.0, 600.0]];
        let placed = layout(&sizes, &[true; 4], 1.0, Pages::Facing, 2, 1000.0);
        let [one, two, three, four] = [0, 1, 2, 3].map(|i| placed.places[i]);
        assert!((two.right() - three.left()).abs() < 0.01 && (two.top() - three.top()).abs() < 0.01, "{two:?} {three:?}");
        assert!(four.top() > three.bottom() && one.bottom() < two.top(), "the rows overlap");
        assert_eq!(placed.folds.len(), 1, "a fold where pages do not face: {:?}", placed.folds);
        let fold = placed.folds[0];
        assert!((fold.left() - three.left()).abs() < 0.01 && fold.bottom() <= two.bottom() + 0.01, "the fold is not where they touch: {fold:?}");
        // The overview and Single Page have no fold.
        assert!(layout(&sizes, &[true; 4], 1.0, Pages::Overview, 3, 1000.0).folds.is_empty());
    }

    /// Issue #239: a spread shown alone keeps its pages' sides, and slides whose steps are folded
    /// still pair with the next slide shown, whatever their page numbers.
    #[test]
    fn a_spread_shown_alone_keeps_its_sides_with_and_without_folded_steps() {
        let sizes = [[400.0, 600.0]; 8];
        let folded = [true, false, false, true, false, true, false, true];
        for (all_shown, pages, pair) in [
            ([true; 8], Pages::Facing, [1, 2]),
            ([true; 8], Pages::FacingEvenRight, [2, 3]),
            (folded, Pages::Facing, [3, 5]),
            (folded, Pages::FacingEvenRight, [5, 7]),
        ] {
            let all = layout(&sizes, &all_shown, 1.0, pages, 2, 1000.0);
            let alone = all.only(&std::array::from_fn::<_, 8, _>(|i| pair.contains(&i)));
            let [left, right] = pair.map(|i| alone.places[i]);
            assert!((left.top() - right.top()).abs() < 0.01 && (left.right() - right.left()).abs() < 0.01, "{pages:?}: {left:?} {right:?}");
            assert_eq!(alone.folds.len(), 1, "{pages:?}: no fold between the two pages, or another row's");
            assert!(left.top() < all.places[pair[0]].top() && alone.size.y < all.size.y, "{pages:?}: the spread is not at the top");
            assert_eq!(alone.places.iter().filter(|r| r.is_positive()).count(), 2, "{pages:?}: another page has a place");
        }
    }
}
