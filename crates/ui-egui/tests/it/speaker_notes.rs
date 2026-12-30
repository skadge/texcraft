//! The speaker's notes of a presentation: on the presenter's screen, never on the audience's.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use texcraft_compile::{Backend, Event, Exported, Exporter, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, Screen};

use super::pdf_preview::sample;

#[path = "../../../preview/tests/it/notes_sample.rs"]
mod notes_sample;

pub(crate) use notes_sample::{Notes, Page, talk_pdf};

/// Three frames, the second with two steps; notes on the first and on the second's last step.
pub(crate) const PAGES: [Page<'_>; 4] = [(1, Some("Say hello")), (2, None), (2, Some("Mind the gap")), (3, None)];
const FRAMES: &str = "\\headcommand {\\beamer@framepages {1}{1}}\\headcommand {\\beamer@framepages {2}{3}}\\headcommand {\\beamer@framepages {4}{4}}";

/// Builds the talk with its notes in `pdf`; `second` is what an export gives.
struct Talk {
    pdf: Notes,
    second: Result<Vec<u8>, String>,
}

impl Backend for Talk {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        // Where the notes have pages of their own, the frames start later.
        let nav = if self.pdf == Notes::Between { FRAMES.replace("{2}{3}", "{3}{5}").replace("{4}{4}", "{6}{6}") } else { FRAMES.to_owned() };
        Outcome {
            status: Status::Built,
            pdf: Some(Arc::new(talk_pdf(&PAGES, self.pdf))),
            nav: Some(nav.into()),
            pages: 4,
            ..Outcome::unavailable(job.id, "")
        }
    }
    /// Built again, a pass writes a draft, and the next one takes longer than the test.
    fn compile_reporting(&mut self, job: &Job, report: &mut dyn FnMut(Event)) -> Outcome {
        if job.id > 1 {
            report(Event::Pass { n: 1, reason: None });
            report(Event::Draft { pass: 1, pdf: Arc::new(talk_pdf(&PAGES, self.pdf)) });
            std::thread::sleep(Duration::from_secs(5));
        }
        self.compile(job)
    }
    fn exporter(&self) -> Option<Exporter> {
        let second = self.second.clone();
        Some(Arc::new(move |job, _, _, _| {
            let main = job.files.iter().find(|(p, _)| *p == job.main).map(|(_, b)| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
            assert!(main.contains("show notes"), "the second PDF was not asked to show the notes");
            second.clone().map(|data| Exported { data, media: Vec::new() })
        }))
    }
}

pub(crate) fn settle(h: &mut Harness<'_, App>) {
    for _ in 0..4 {
        h.step();
    }
}

pub(crate) fn execute(h: &mut Harness<'_, App>, id: &str, params: &Value) -> bool {
    let ok = h.state_mut().control("engine.execute", &json!({"command": id, "params": params}))["ok"] == true;
    settle(h);
    ok
}

pub(crate) fn presentation(h: &mut Harness<'_, App>) -> Value {
    h.state_mut().control("ui.inspect", &json!({}))["result"]["presentation"].clone()
}

/// The talk, whose source has this in its preamble, presented on `screens` screens.
pub(crate) fn presented(preamble: &str, pdf: Notes, second: Result<Vec<u8>, String>, screens: usize) -> Harness<'static, App> {
    let source = format!("\\documentclass{{beamer}}\n{preamble}\n\\begin{{document}}\n\\note{{x}}\n\\end{{document}}\n");
    let mut s = Session::with_backend(Box::new(Talk { pdf, second }));
    assert!(s.execute("file.write", &json!({"path": "main.tex", "text": source})).is_ok());
    assert!(s.execute("file.set_main", &json!({"path": "main.tex"})).is_ok());
    assert!(s.execute("build.compile", &json!({"wait": true})).is_ok());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() }));
    h.step();
    h.state_mut().set_desktop_window(true);
    let screen =
        |i: usize| Screen { index: i, opens_at: i, name: format!("DP-{i}"), position: [i as i32 * 1920, 0], size: [1920, 1080], current: i == 0 };
    h.state_mut().set_screens((0..screens).map(screen).collect());
    assert!(execute(&mut h, "view.present_start", &json!({})));
    h
}

/// Steps until `done`, which background work brings about.
pub(crate) fn until(h: &mut Harness<'_, App>, done: impl Fn(&mut Harness<'_, App>) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        h.step();
        if done(h) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn has(h: &Harness<'_, App>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

const BESIDE: &str = "\\setbeameroption{show notes on second screen=right}";

#[test]
fn a_page_with_a_slide_and_its_notes_shows_the_audience_the_slide_only() {
    for (notes, preamble) in [(Notes::Right, BESIDE), (Notes::Left, "\\setbeameroption{show notes on second screen=left}")] {
        // One window: the audience's.
        let mut h = presented(preamble, notes, Err(String::new()), 1);
        h.key_press(Key::End);
        let drawn = |h: &mut Harness<'_, App>| {
            let textures = h.ctx.tex_manager();
            let shapes: Vec<f32> = textures
                .read()
                .allocated()
                .filter(|(_, t)| t.name.starts_with("presented-page"))
                .map(|(_, t)| t.size[0] as f32 / t.size[1] as f32)
                .collect();
            assert!(shapes.iter().all(|s| (s - 320.0 / 180.0).abs() < 0.01), "{notes:?}: more than the slide was drawn: {shapes:?}");
            !shapes.is_empty()
        };
        assert!(until(&mut h, drawn), "{notes:?}: the slides were not drawn");
        let slide = h.get_by_label("Page 4 of 4").rect();
        assert!((slide.width() / slide.height() - 320.0 / 180.0).abs() < 0.01, "{slide:?}");
        // The link, on the slide's left, is where it is drawn. Links are read apart from the picture.
        assert!(until(&mut h, |h| has(h, "Link to https://example.com/")), "{notes:?}: the slide's link was not read");
        let link = h.get_by_label("Link to https://example.com/").rect();
        assert!(slide.contains_rect(link) && link.left() < slide.left() + slide.width() * 0.1, "{link:?} in {slide:?}");
    }
}

#[test]
fn notes_beside_or_between_the_slides_are_shown_to_the_presenter_and_not_counted() {
    for (notes, preamble) in [(Notes::Right, BESIDE), (Notes::Between, "\\setbeameroption{show notes}")] {
        let mut h = presented(preamble, notes, Err(String::new()), 2);
        assert!(until(&mut h, |h| has(h, "Notes: Say hello")), "{notes:?}: {}", presentation(&mut h));
        assert!(has(&h, "Current slide, page 1 of 4") && has(&h, "Next slide, page 2 of 4") && has(&h, "Slide 1 of 3"));
        h.key_press(Key::ArrowRight);
        settle(&mut h);
        // A step without a note: no box, and nothing of the slide's before it.
        assert!(has(&h, "Slide 2 of 3, step 1 of 2") && h.query_by_label_contains("Notes: ").is_none());
        h.key_press(Key::ArrowRight);
        assert!(until(&mut h, |h| has(h, "Notes: Mind the gap")), "{notes:?}");
        h.key_press(Key::ArrowRight);
        h.key_press(Key::ArrowRight);
        settle(&mut h);
        assert!(has(&h, "This is the last slide.") && has(&h, "Slide 3 of 3"));
        h.key_press(Key::ArrowLeft);
        settle(&mut h);
        assert!(has(&h, "Slide 2 of 3, step 2 of 2"), "{notes:?}: going back stopped on notes");
    }
}

/// A slide jumped to is not drawn yet: the audience keeps the one before it, not a blank page.
#[test]
fn the_audience_sees_no_blank_slide_while_the_next_one_is_drawn() {
    let mut h = presented("", Notes::Hidden, Err(String::new()), 2);
    let on_screen = |h: &Harness<'_, App>| {
        fn textures(shape: &egui::Shape, out: &mut Vec<egui::TextureId>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| textures(s, out)),
                egui::Shape::Rect(r) => out.extend(r.brush.as_ref().map(|b| b.fill_texture_id)),
                shape => out.push(shape.texture_id()),
            }
        }
        let mut shown = Vec::new();
        h.output().shapes.iter().for_each(|s| textures(&s.shape, &mut shown));
        let manager = h.ctx.tex_manager();
        let manager = manager.read();
        shown.iter().any(|id| manager.meta(*id).is_some_and(|m| m.name.starts_with("presented-page")))
    };
    assert!(until(&mut h, |h| on_screen(h)), "the first slide was not drawn");
    // The key alone: `key_press` runs a frame for its release too, by which the page may be drawn.
    let end = egui::Event::Key { key: Key::End, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    h.input_mut().events.push(end);
    // A frame is a quarter of a second here, and the slide before stays for two seconds at most.
    for _ in 0..7 {
        h.step();
        assert!(has(&h, "Page 4 of 4") && on_screen(&h), "a blank slide");
    }
}

/// A PDF with its notes shows them at once, and the ones set for the presenter once they are built.
#[test]
fn notes_of_the_pdf_give_way_to_the_second_one_s() {
    let mut pages = PAGES;
    pages[0].1 = Some("Say it larger");
    let mut h = presented(BESIDE, Notes::Right, Ok(talk_pdf(&pages, Notes::Between)), 2);
    assert!(until(&mut h, |h| has(h, "Notes: Say it larger")), "{}", presentation(&mut h));
    h.key_press(Key::ArrowRight);
    h.key_press(Key::ArrowRight);
    assert!(until(&mut h, |h| has(h, "Notes: Mind the gap") && has(h, "Slide 2 of 3, step 2 of 2")));
}

/// The draft of a build that runs during the talk is shown too.
#[test]
fn a_draft_shows_the_audience_no_notes_either() {
    for (notes, preamble) in [(Notes::Between, "\\setbeameroption{show notes}"), (Notes::Left, "\\setbeameroption{show notes on second screen=left}")]
    {
        let mut h = presented(preamble, notes, Err(String::new()), 1);
        assert!(execute(&mut h, "build.compile", &json!({})));
        let drafted = |h: &mut Harness<'_, App>| {
            h.state_mut().control("engine.execute", &json!({"command": "build.result", "params": {}}))["result"]["draft"]["pass"] == 1
        };
        assert!(until(&mut h, drafted), "{notes:?}: no draft");
        settle(&mut h);
        assert_eq!(presentation(&mut h)["pages"], 4, "{notes:?}");
        let [slide, link] = ["Page 1 of 4", "Link to https://example.com/"].map(|l| h.get_by_label(l).rect());
        assert!(slide.contains_rect(link) && slide.width() < 2.0 * slide.height(), "{notes:?}: {link:?} in {slide:?}");
    }
}

#[test]
fn numbered_pages_are_slides_unless_the_talk_shows_notes_between_them() {
    let mut h = presented("", Notes::Between, Err("no".to_owned()), 1);
    assert_eq!(presentation(&mut h)["pages"], 6, "pages of the talk were taken for notes");
}

#[test]
fn notes_left_out_of_the_pdf_come_from_a_second_one_and_can_be_enlarged() {
    let mut h = presented("", Notes::Hidden, Ok(talk_pdf(&PAGES, Notes::Between)), 2);
    assert!(has(&h, "Current slide, page 1 of 4"), "the slides wait for the notes");
    assert!(until(&mut h, |h| h.query_by_label_contains("Notes: ").is_some()), "{}", presentation(&mut h));
    let [slide, note] = ["Current slide, page 1 of 4", "Notes: "].map(|l| h.get_by_label_contains(l).rect());
    assert!(note.top() >= slide.bottom() && note.left() < slide.right(), "{note:?} is not under {slide:?}");
    let height = |h: &Harness<'_, App>| h.get_by_label_contains("Notes: ").rect().height();
    let first = height(&h);
    h.key_press(Key::Plus);
    settle(&mut h);
    let larger = height(&h);
    h.key_press(Key::Minus);
    h.key_press(Key::Minus);
    settle(&mut h);
    assert!(larger > first && height(&h) < first);
    assert!(h.state_mut().take_changed_prefs().is_some_and(|p| p.notes_scale < 1.0), "the size is not kept");
    // They are scrolled without turning the slide.
    h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    settle(&mut h);
    assert_eq!(presentation(&mut h)["page"], 1);
}

#[test]
fn notes_that_cannot_be_had_say_why_and_the_talk_goes_on() {
    let other = talk_pdf(&PAGES[..2], Notes::Between);
    for (second, why) in
        [(Err("the disk is full".to_owned()), "the disk is full"), (Ok(b"no PDF".to_vec()), "The notes"), (Ok(other), "other slides")]
    {
        let mut h = presented("", Notes::Hidden, second, 2);
        assert!(until(&mut h, |h| h.query_by_label_contains(why).is_some()), "{why}: {}", presentation(&mut h));
        h.key_press(Key::ArrowRight);
        settle(&mut h);
        assert!(has(&h, "Current slide, page 2 of 4"));
    }
}
