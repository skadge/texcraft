//! Zooming the PDF in far (#230): only the parts of the pages in view are drawn, sharp and in
//! place, and the pages do not jump however long the document is.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_preview::Document;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

use crate::pdf_memory::long_pdf;

/// The window's pixels per point, and the GPU's largest texture: that of some browsers.
const DENSITY: f32 = 2.0;
const LARGEST_TEXTURE: usize = 2048;

/// Builds a PDF given to it.
struct Given(Arc<Vec<u8>>, usize);

impl Backend for Given {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome { status: Status::Built, pdf: Some(self.0.clone()), pages: self.1 as u32, ..Outcome::unavailable(job.id, "") }
    }
}

type Textures = Arc<Mutex<HashMap<egui::TextureId, Arc<egui::ColorImage>>>>;

/// Keeps the textures the frames load, for reading the pages' pixels back.
struct Keep(Textures);

impl egui_kittest::TestRenderer for Keep {
    fn handle_delta(&mut self, delta: &mut egui::TexturesDelta) {
        let Ok(mut textures) = self.0.lock() else { return };
        for (id, deltas) in delta.set.iter() {
            for delta in deltas.iter().filter(|d| d.pos.is_none()) {
                let egui::ImageData::Color(image) = &delta.image;
                textures.insert(*id, image.clone());
            }
        }
        delta.clear();
    }
}

/// The app showing a PDF.
struct Shown {
    h: Harness<'static, App>,
    pages: usize,
    textures: Textures,
    /// The part of the window that shows the pages.
    pane: egui::Rect,
}

/// A drawing on the screen: its texture, its place, and the part of it that shows.
struct Drawing {
    texture: egui::TextureId,
    rect: egui::Rect,
    clip: egui::Rect,
}

impl Shown {
    fn new(pdf: Vec<u8>, pages: usize) -> Self {
        let prefs = Prefs { auto_compile: false, layout: "split".to_owned(), ..Prefs::default() };
        let app = App::with_prefs(Session::with_backend(Box::new(Given(Arc::new(pdf), pages))), prefs);
        let textures = Textures::default();
        let mut h = Harness::builder()
            .renderer(Keep(textures.clone()))
            .with_context_setup(texcraft_ui_egui::host::install_for_tests)
            .with_size(egui::vec2(1400.0, 900.0))
            .with_pixels_per_point(DENSITY)
            .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
        h.input_mut().max_texture_side = Some(LARGEST_TEXTURE);
        ui_cmd::run(h.state_mut(), "build.compile");
        let mut shown = Self { h, pages, textures, pane: egui::Rect::NOTHING };
        shown.until("the first page is drawn", |s| !s.drawings("pdf-page").is_empty());
        shown.pane = shown.drawings("pdf-page")[0].clip;
        shown
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.h.step();
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let mut tries = 0;
        self.h.step();
        while !done(self) {
            tries += 1;
            assert!(tries < 2000, "waited in vain until {what}");
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.h.step();
        }
    }

    fn zoom_to(&mut self, percent: u32) {
        ui_cmd::run_with(self.h.state_mut(), "view.zoom", &json!({"percent": percent}));
        self.frames(2);
    }

    fn preview(&mut self) -> serde_json::Value {
        self.h.state_mut().control("ui.inspect", &json!({}))["result"]["preview"].clone()
    }

    fn zoom(&mut self) -> f32 {
        self.preview()["zoom"].as_f64().unwrap_or_default() as f32
    }

    fn page(&self, n: usize) -> Option<egui::Rect> {
        self.h.query_by_label(&format!("Page {n} of {}", self.pages)).map(|p| p.rect())
    }

    /// The textures whose name starts with `name`: their sizes in pixels.
    fn held(&self, name: &str) -> Vec<[usize; 2]> {
        let manager = self.h.ctx.tex_manager();
        let manager = manager.read();
        manager.allocated().filter(|(_, meta)| meta.name.starts_with(name)).map(|(_, meta)| meta.size).collect()
    }

    /// The drawings of the pages (whole ones and parts) in the last frame, those on top last.
    fn drawings(&self, name: &str) -> Vec<Drawing> {
        let manager = self.h.ctx.tex_manager();
        let manager = manager.read();
        let mut out = Vec::new();
        for shape in &self.h.output().shapes {
            if let egui::Shape::Mesh(mesh) = &shape.shape
                && manager.meta(mesh.texture_id).is_some_and(|m| m.name.starts_with(name))
            {
                out.push(Drawing { texture: mesh.texture_id, rect: mesh.calc_bounds(), clip: shape.clip_rect });
            }
        }
        out
    }

    /// Whether a part of a page covers point `at` of the screen, at the screen's own resolution.
    fn sharp_at(&self, at: egui::Pos2) -> bool {
        let Ok(textures) = self.textures.lock() else { return false };
        self.drawings("pdf-tile").iter().any(|d| {
            let size = textures.get(&d.texture).map_or(0, |t| t.size[0]) as f32;
            d.rect.contains(at) && (d.rect.width() * DENSITY - size).abs() < 0.5
        })
    }

    /// Waits until page `n` is drawn sharp all over the pane.
    fn until_sharp(&mut self, n: usize) {
        self.until("the pages in view are sharp", |s| {
            let Some(page) = s.page(n) else { return false };
            let seen = s.pane.intersect(page).shrink(1.0);
            seen.is_positive() && grid(seen, 12).iter().all(|p| s.sharp_at(*p))
        });
    }

    /// How dark the page is on the screen at `at`, from 0 (paper) to 255.
    fn ink(&self, at: egui::Pos2) -> u8 {
        let mut drawings = self.drawings("pdf-page");
        drawings.extend(self.drawings("pdf-tile"));
        let Some(d) = drawings.iter().rev().find(|d| d.rect.contains(at)) else { return 0 };
        let Ok(textures) = self.textures.lock() else { return 0 };
        let Some(image) = textures.get(&d.texture) else { return 0 };
        let of = |v: f32, size: usize| ((v * size as f32) as usize).min(size - 1);
        let in_it = (at - d.rect.min) / d.rect.size();
        255 - image[(of(in_it.x, image.size[0]), of(in_it.y, image.size[1]))].r()
    }

    /// Presses the vertical scroll bar at height `y` of the window, and lets go of it.
    fn drag_bar(&mut self, y: f32) {
        let at = egui::pos2(self.pane.right() - 4.0, y - 1.0);
        let button =
            |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        self.h.hover_at(at);
        self.frames(2);
        self.h.event(button(true));
        self.frames(3);
        self.h.event(button(false));
        self.frames(3);
    }

    fn wheel(&mut self, delta: f32, modifiers: egui::Modifiers) {
        let unit = egui::MouseWheelUnit::Point;
        let (phase, source) = (egui::TouchPhase::Move, egui::MouseWheelSource::Unknown);
        self.h.event(egui::Event::MouseWheel { unit, delta: egui::vec2(0.0, delta), phase, source, modifiers });
    }
}

/// `n` × `n` points over `rect`.
fn grid(rect: egui::Rect, n: usize) -> Vec<egui::Pos2> {
    let at = |i: usize| (i as f32 + 0.5) / n as f32;
    (0..n * n).map(|i| rect.min + egui::vec2(at(i % n), at(i / n)) * rect.size()).collect()
}

/// Whatever the zoom, up to 10000 %, what the pane shows is drawn at the screen's resolution, in
/// textures the GPU takes, whose memory does not follow the zoom.
#[test]
fn zoomed_in_far_the_view_is_sharp_and_the_memory_bounded() {
    let mut s = Shown::new(crate::pdf_preview::sample::links_pdf(), 2);
    let mut taken = Vec::new();
    for percent in [800, 2500, 10000] {
        s.zoom_to(percent);
        s.until_sharp(1);
        // The margin around the view too.
        s.frames(40);
        assert!((s.zoom() * 100.0 - percent as f32).abs() < 1.0, "the zoom is {}", s.zoom());
        let (tiles, pages) = (s.held("pdf-tile"), s.held("pdf-page"));
        assert!(tiles.iter().chain(&pages).all(|size| size.iter().all(|side| *side <= LARGEST_TEXTURE)), "{tiles:?} {pages:?}");
        taken.push(tiles.iter().chain(&pages).map(|size| size[0] * size[1]).sum::<usize>());
    }
    let pane = s.pane.size() * DENSITY;
    let page_at_800 = 612.0 * 792.0 * (8.0 * DENSITY).powi(2);
    // At most the pane and as much around it, a tile's side more, and the two pages drawn whole.
    let bound = (2.0 * pane.x + 2048.0) * (2.0 * pane.y + 2048.0) + 16e6;
    assert!(taken.iter().all(|t| (*t as f32) < bound), "{taken:?} pixels, for at most {bound}");
    assert!((taken[2] as f32) < page_at_800, "more than a whole page at the smallest of these zooms: {taken:?}");

    // Back at a zoom whose pages are drawn whole, no part is kept.
    ui_cmd::run(s.h.state_mut(), "view.fit_page");
    s.frames(3);
    assert!(s.held("pdf-tile").is_empty(), "parts of the pages are kept at a zoom that needs none");
}

/// What the screen shows at each point is what the page has there, and the links are there too.
#[test]
fn zoomed_in_far_the_text_and_the_links_are_in_their_places() {
    let pdf = crate::pdf_preview::sample::links_pdf();
    let doc = Document::open(Arc::new(pdf.clone())).unwrap();
    let mut s = Shown::new(pdf, 2);
    // "Hello world" is on the baseline 92 points down; the link's place is asked for afterwards.
    s.zoom_to(100);
    let page = s.page(1).unwrap();
    let word = page.min + egui::vec2(85.0, 88.0);
    s.h.hover_at(word);
    s.h.step();
    while s.zoom() < 40.0 {
        s.wheel(60.0, egui::Modifiers::COMMAND);
        s.h.step();
    }
    s.frames(20);
    s.until_sharp(1);
    let (zoom, page) = (s.zoom(), s.page(1).unwrap());
    // Pixels of the page at the screen's scale, read a part at a time.
    let scale = zoom * DENSITY;
    let seen = s.pane.intersect(page).shrink(4.0);
    let from = ((seen.min - page.min) * DENSITY).floor();
    let size = (seen.size() * DENSITY).floor();
    let expected = doc.render_part(0, scale, [from.x as u32, from.y as u32], [size.x as u32, size.y as u32]).unwrap();
    let points = grid(seen, 40);
    let (mut inked, mut wrong) = (0, 0);
    for p in &points {
        let at = ((*p - seen.min) * DENSITY).floor();
        let here = 255 - expected.rgba[((at.y as u32 * expected.width + at.x as u32) * 4) as usize];
        inked += usize::from(here > 128);
        wrong += usize::from(here.abs_diff(s.ink(*p)) > 128);
    }
    assert!(inked > points.len() / 50, "no letter in view to compare: {inked} points of {}", points.len());
    // Give or take a pixel at the letters' edges.
    assert!(wrong * 50 < points.len(), "{wrong} points of {} are not what the page has there", points.len());

    // The link to the second page, brought into view, is where the PDF has it.
    let link = |s: &Shown| s.h.query_all_by_label("Link to page 2").next().map(|l| l.rect());
    s.zoom_to(2500);
    let (zoom, page) = (s.zoom(), s.page(1).unwrap());
    let link = link(&s).expect("the link is gone");
    let place = egui::Rect::from_min_size(page.min + egui::vec2(72.0, 172.0) * zoom, egui::vec2(128.0, 20.0) * zoom);
    assert!((link.min - place.min).length() < 1.0 && (link.max - place.max).length() < 1.0, "{link:?} for {place:?}");
}

/// On the last page of a long document, zooming with the wheel to the largest zoom keeps what is
/// under the pointer there, and scrolling moves the pages by as much as asked: `f32` positions
/// from the top of the document would step by several points there.
#[test]
fn far_down_a_long_document_the_pages_do_not_jump() {
    const PAGES: usize = 700;
    let mut s = Shown::new(long_pdf(PAGES), PAGES);
    s.zoom_to(100);
    let half = s.pane.center().y;
    s.drag_bar(half);
    let bottom = s.pane.bottom();
    s.drag_bar(bottom);
    s.h.remove_cursor();
    s.frames(3);
    let page = s.page(PAGES).unwrap();
    let pointer = page.min + egui::vec2(100.0, 90.0);
    let under = |s: &mut Shown| {
        let (page, zoom) = (s.page(PAGES).expect("the page left the view"), s.zoom());
        ((pointer - page.min) / zoom, zoom)
    };
    s.h.hover_at(pointer);
    s.h.step();
    let (mut before, _) = under(&mut s);
    while s.zoom() < 99.9 {
        s.wheel(40.0, egui::Modifiers::COMMAND);
        s.h.step();
        let (now, zoom) = under(&mut s);
        let moved = (now - before).length() * zoom;
        assert!(moved < 1.5, "what is under the pointer moved by {moved} points at {} %", zoom * 100.0);
        before = now;
    }
    s.frames(30);
    s.until_sharp(PAGES);
    let top = s.page(PAGES).unwrap().top();
    let mut last = top;
    for _ in 0..20 {
        s.wheel(3.0, egui::Modifiers::NONE);
        s.h.step();
        let now = s.page(PAGES).unwrap().top();
        assert!(now >= last && now - last < 6.0, "a small turn of the wheel moved the page by {}", now - last);
        last = now;
    }
    s.frames(30);
    let moved = s.page(PAGES).unwrap().top() - top;
    assert!((moved - 60.0).abs() < 3.0, "the wheel's 60 points moved the page by {moved}");
}

/// The pages of a long document at a large zoom are gone to, and their scroll bar is that of
/// the whole document, though the scroll area holds a part of them.
#[test]
fn the_keys_and_the_scroll_bar_reach_the_whole_of_a_long_document() {
    const PAGES: usize = 700;
    let mut s = Shown::new(long_pdf(PAGES), PAGES);
    s.zoom_to(100);
    s.h.get_by_label("Page 1 of 700").click();
    s.zoom_to(5000);
    let current = |s: &mut Shown| s.preview()["page"].as_u64().unwrap_or_default() as usize;
    for n in 2..=30 {
        s.h.key_press(egui::Key::PageDown);
        s.frames(2);
        assert_eq!(current(&mut s), n, "Page Down did not go to page {n}");
        let top = s.page(n).unwrap().top() - s.pane.top();
        assert!((0.0..40.0).contains(&top), "page {n}'s top is {top} points down the pane");
    }
    let pane = s.pane;
    s.drag_bar(pane.center().y);
    let middle = current(&mut s);
    assert!((PAGES * 2 / 5..PAGES * 3 / 5).contains(&middle), "the middle of the bar is page {middle} of {PAGES}");
    s.drag_bar(pane.bottom());
    assert_eq!(current(&mut s), PAGES, "the end of the bar is not the last page");
    let bottom = s.page(PAGES).unwrap().bottom();
    assert!(bottom <= pane.bottom() && bottom > pane.bottom() - 60.0, "the last page's bottom is not at the pane's: {bottom}, {pane:?}");
}

/// Zooming with a key or the menu, with nothing under the pointer, keeps the middle of the pane.
#[test]
fn zooming_with_the_keyboard_keeps_the_middle_of_the_view() {
    let mut s = Shown::new(crate::pdf_preview::sample::links_pdf(), 2);
    s.zoom_to(400);
    let middle = |s: &mut Shown| {
        let zoom = s.zoom();
        (s.pane.center() - s.page(1).unwrap().min) / zoom
    };
    let before = middle(&mut s);
    for _ in 0..10 {
        ui_cmd::run(s.h.state_mut(), "view.zoom_in");
        s.frames(2);
    }
    let (after, zoom) = (middle(&mut s), s.zoom());
    assert!(zoom > 20.0, "ten steps only came to {zoom}");
    assert!((after - before).length() < 1.0, "the middle of the view went from {before:?} to {after:?}");
}
