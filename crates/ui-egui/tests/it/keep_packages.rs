//! Keep Packages with the Project (#273) in the window: at once the first time; asked first when the
//! project has packages already, since keeping them is meant to stop them from changing.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_engine::project::ProjectPath;
use texcraft_ui_egui::{App, ui_cmd};

/// A build that read the files of a TeX tree it is given.
struct Reads(Vec<PathBuf>);

impl Backend for Reads {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let mut o = Outcome::unavailable(job.id, "");
        o.status = Status::Built;
        let inputs = std::iter::once("/build/src/main.tex".to_owned()).chain(self.0.iter().map(|p| p.display().to_string()));
        let synctex: String = inputs.enumerate().map(|(i, p)| format!("Input:{}:{p}\n", i + 1)).collect();
        o.synctex = Some(Arc::new(synctex.into_bytes()));
        o
    }
}

const KEPT: &str = "packages/latex/lab/lab.sty";

fn kept(h: &Harness<'_, App>) -> Option<String> {
    let path = ProjectPath::new(KEPT).ok()?;
    h.state().session().project().text(&path).ok().map(str::to_owned)
}

fn keep(h: &mut Harness<'_, App>) -> Result<(), String> {
    h.state_mut().control("engine.execute", &json!({"command": "build.compile", "params": {"wait": true}}));
    ui_cmd::run(h.state_mut(), "build.keep_packages");
    h.run();
    Ok(())
}

fn tree() -> std::io::Result<(PathBuf, PathBuf)> {
    let dir = std::env::temp_dir().join(format!("texcraft-ui-keep-{}", std::process::id()));
    let style = dir.join("texmf-dist/tex/latex/lab/lab.sty");
    std::fs::create_dir_all(style.parent().unwrap_or(Path::new("/")))?;
    Ok((dir, style))
}

#[test]
fn packages_kept_already_are_replaced_only_when_asked_to() -> Result<(), Box<dyn std::error::Error>> {
    let (dir, style) = tree()?;
    std::fs::write(&style, "one")?;
    let s = Session::with_backend(Box::new(Reads(vec![style.clone()])));
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1200.0, 800.0))
        .build_ui_state(|ui, app: &mut App| app.frame(ui), crate::support::app(s));
    h.run();
    keep(&mut h)?;
    assert_eq!(kept(&h).as_deref(), Some("one"), "not kept at once the first time");

    std::fs::write(&style, "two")?;
    keep(&mut h)?;
    let add = h.get_by_label("Add New Ones");
    assert!(add.accesskit_node().is_focused(), "the keyboard is not on the answer that changes nothing kept");
    add.click();
    h.run();
    assert_eq!(kept(&h).as_deref(), Some("one"), "a kept package was replaced");

    keep(&mut h)?;
    h.get_by_label("Update All").click();
    h.run();
    assert_eq!(kept(&h).as_deref(), Some("two"), "the update did nothing");
    assert!(h.query_by_label("Update All").is_none(), "the question is still open");
    std::fs::remove_dir_all(dir)?;
    Ok(())
}
