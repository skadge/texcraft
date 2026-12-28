//! Issue #246: videos on slides, played in a presentation. The fixture has no sound: these tests
//! never open a sound device.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, Screen, ui_cmd};

use super::pdf_preview::sample::pdf;

#[path = "../../../preview/tests/it/media_sample.rs"]
mod media_sample;

use media_sample::{launch, media_objects, movie, rich_media};

const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../video/tests/fixtures/silent.mp4");

struct Slides(Arc<Vec<u8>>);

impl Backend for Slides {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome { status: Status::Built, pdf: Some(Arc::clone(&self.0)), pages: 3, ..Outcome::unavailable(job.id, "") }
    }
}

struct Talk {
    h: Harness<'static, App>,
    dir: PathBuf,
}

impl Drop for Talk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Presents a PDF with these annotations on its pages, from its first, on `screens` screens, in a
/// project with `clip.mp4` and a script.
fn talk(name: &str, pages: &[&[String]], screens: usize) -> Talk {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(std::fs::create_dir_all(&dir).is_ok());
    assert!(std::fs::write(dir.join("main.tex"), "\\documentclass{beamer}\\begin{document}\\end{document}").is_ok());
    let clip = std::fs::read(Path::new(CLIP)).unwrap_or_default();
    assert!(std::fs::write(dir.join("clip.mp4"), &clip).is_ok() && std::fs::write(dir.join("run.sh"), "#!/bin/sh\n").is_ok());
    let slides: Vec<usize> = (1..=pages.len()).collect();
    let mut s = Session::with_backend(Box::new(Slides(Arc::new(pdf(&media_objects(pages, &slides, &clip))))));
    assert!(s.execute("project.open", &json!({"path": dir})).is_ok());
    assert!(s.execute("build.compile", &json!({"wait": true})).is_ok());
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), App::with_prefs(s, Prefs { auto_compile: false, ..Prefs::default() }));
    h.step();
    h.state_mut().set_desktop_window(true);
    let screen =
        |i: usize| Screen { index: i, opens_at: i, name: format!("DP-{i}"), position: [i as i32 * 1920, 0], size: [1920, 1080], current: i == 0 };
    h.state_mut().set_screens((0..screens).map(screen).collect());
    ui_cmd::run(h.state_mut(), "view.present_start");
    let mut talk = Talk { h, dir };
    talk.steps(4);
    talk
}

impl Talk {
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            self.h.step();
        }
    }

    fn videos(&mut self) -> Vec<Value> {
        let v = self.h.state_mut().control("ui.inspect", &json!({}));
        v["result"]["presentation"]["videos"].as_array().cloned().unwrap_or_default()
    }

    /// Steps until the first video is `state`, and gives it.
    fn until(&mut self, state: &str) -> Value {
        let begun = Instant::now();
        loop {
            self.h.step();
            let videos = self.videos();
            if let Some(v) = videos.first().filter(|v| v["state"] == state) {
                return v.clone();
            }
            assert!(begun.elapsed() < Duration::from_secs(60), "no video is {state}: {videos:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn execute(&mut self, id: &str, params: &Value) -> Value {
        self.h.state_mut().control("engine.execute", &json!({"command": id, "params": params}))
    }
}

/// A looping video that starts by itself, in each of the three ways: they play in both windows,
/// and the page they are on is left with the usual keys.
#[test]
fn videos_start_with_their_slide_go_on_through_its_steps_and_end_with_it() {
    let both = [movie("clip.mp4", "/Mode /Repeat", true), rich_media("source=clip.mp4&autoPlay=true&loop=true")];
    let linked = [launch("run:clip.mp4?autostart&loop")];
    let mut t = talk("three-ways", &[&both, &both, &linked], 2);
    t.until("playing");
    // The presenter has a control over each, and the audience none.
    let slide = t.h.get_by_label("Current slide, page 1 of 3").rect();
    let sliders: Vec<egui::Rect> = t.h.get_all_by_role(egui::accesskit::Role::Slider).map(|s| s.rect()).collect();
    assert!(sliders.len() == 2 && sliders.iter().all(|s| slide.contains_rect(*s)), "{sliders:?} in {slide:?}");
    let begun = Instant::now();
    while !t.videos().iter().all(|v| v["position"].as_f64() > Some(0.4)) {
        assert!(begun.elapsed() < Duration::from_secs(60), "{:?}", t.videos());
        t.steps(1);
    }
    // The next page has the same two: they are as they were left, not started again.
    for n in [1, 2] {
        assert_eq!(t.execute("view.present.video_play", &json!({"video": n, "on": false}))["ok"], true);
    }
    // P is for all of the slide's videos: it plays both, and pauses both when one plays.
    for state in ["playing", "paused"] {
        t.h.key_press(Key::P);
        t.until(state);
        assert!(t.videos().iter().all(|v| v["state"] == state), "{state}: {:?}", t.videos());
        assert_eq!(t.execute("view.present.video_play", &json!({"video": 2, "on": false}))["ok"], true);
        t.steps(1);
    }
    let before = t.videos();
    t.h.key_press(Key::ArrowRight);
    t.steps(2);
    assert!(t.h.query_by_label("Current slide, page 2 of 3").is_some());
    assert!(before.len() == 2 && before.iter().all(|v| v["state"] == "paused"), "{before:?}");
    assert_eq!(t.videos(), before);
    // The one after has another, alone.
    t.h.key_press(Key::PageDown);
    t.until("playing");
    assert_eq!(t.videos().len(), 1);
    t.h.key_press(Key::Escape);
    t.steps(4);
    assert!(t.videos().is_empty() && t.h.state().slides_window().is_none());
}

#[test]
fn a_click_a_key_and_a_command_play_and_pause_without_changing_the_slide() {
    let mut t = talk("click", &[&[movie("clip.mp4", "", false)], &[]], 1);
    let waiting = t.until("not_played");
    assert!(waiting["problem"].is_null(), "{waiting}");
    t.h.get_by_label("Play video clip.mp4").click();
    t.until("playing");
    t.h.key_press(Key::P);
    t.until("paused");
    // Moved while paused: it stays so, there.
    t.h.key_press_modifiers(Modifiers::SHIFT, Key::ArrowLeft);
    t.steps(2);
    assert_eq!(t.videos()[0]["position"], 0.0);
    assert_eq!(t.execute("view.present.video_seek", &json!({"seconds": 1.5}))["ok"], true);
    let moved = t.until("paused");
    assert_eq!(moved["position"], 1.5);
    assert_eq!(t.execute("view.present.video_play", &json!({"on": true, "video": 1}))["ok"], true);
    t.until("ended");
    assert_eq!(t.execute("view.present.video_play", &json!({"video": 2}))["ok"], false, "a video that is not there");
    // None of this went to another slide; the slide keys do, and there is nothing to play there.
    assert!(t.h.query_by_label("Page 1 of 2").is_some());
    t.h.key_press(Key::ArrowRight);
    t.steps(3);
    assert!(t.h.query_by_label("Page 2 of 2").is_some());
    assert_eq!(t.execute("view.present.video_play", &json!({}))["ok"], false);
}

#[test]
fn what_does_not_play_is_said_to_the_presenter_and_no_program_is_started() {
    let links = [
        movie("none.mp4", "", true),
        launch("run:run.sh?autostart"),
        movie("../clip.mp4", "", true),
        movie("https://example.com/a.mp4", "", true),
        rich_media("source=gone.mp4"),
        // A link to a program, and one to a document: not videos, and not links either.
        launch("run.sh"),
        launch("notes.pdf"),
    ];
    let mut t = talk("problems", &[&links], 2);
    t.until("failed");
    let videos = t.videos();
    let problems: Vec<&str> = videos.iter().filter_map(|v| v["problem"].as_str()).collect();
    let says = ["not there", "not a video", "outside the project", "fetches none", "not inside the PDF"];
    assert_eq!((videos.len(), problems.len()), (says.len(), says.len()), "{videos:?}");
    for (problem, word) in problems.iter().zip(says) {
        assert!(problem.contains(word), "{problem}");
    }
    // In words in the presenter's window, and on the slide for a screen reader.
    assert!(t.h.query_all_by_label_contains("Video none.mp4: The file is not there").count() >= 2);
}
