//! The second PDF of a presentation, with its speaker's notes, built by retex with beamer.

use std::sync::Arc;

use texcraft_compile::slide_notes::{self, NOTE_WIDTH};
use texcraft_compile::{Backend, Export, Job};
use texcraft_preview::Document;
use texcraft_project::ProjectPath;

/// Whatever the document does with its notes, they are on pages after their slides, a long one drawn
/// smaller with the line under it, as wide as the text, that says so.
#[test]
fn the_second_pdf_has_each_note_after_its_slide_and_a_long_one_whole() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("texcraft-notes-{}", std::process::id()));
    let backend = texcraft_compile::retex_backend::Retex::new(Some(dir.clone()));
    let export = backend.exporter().ok_or("retex has no exporter")?;
    let long = "Many words to say here, one after the other. ".repeat(40);
    let source = format!(
        "\\documentclass{{beamer}}\n\\setbeameroption{{show notes on second screen=right}}\n\\begin{{document}}\n\
         \\begin{{frame}}One\\only<2>{{!}}\\note<2>{{Short}}\\end{{frame}}\n\\begin{{frame}}Two\\end{{frame}}\n\
         \\begin{{frame}}Three\\note{{{long} Finish}}\\end{{frame}}\n\\end{{document}}\n"
    );
    let main = ProjectPath::new("main.tex").map_err(|e| e.to_string())?;
    let job = Job {
        files: vec![(main.clone(), Arc::from(source.as_bytes()))],
        main,
        id: 1,
        options: Default::default(),
        project: None,
        packages: Default::default(),
        missing_packages: Default::default(),
        programs: false,
        folder: None,
    };
    let built = slide_notes::job(&job).ok_or("no job for the notes").map(|job| export(&job, Export::Pdf, None, ""));
    let _ = std::fs::remove_dir_all(&dir);
    let doc = Document::open(Arc::new(built??.data)).map_err(|e| e.to_string())?;
    // Slides on pages 0, 1, 3 and 4.
    assert_eq!((doc.page_count(), doc.note_pages()), (6, vec![2, 5]));
    let note = |page: usize| {
        let [w, h] = doc.page_sizes().get(page).copied().unwrap_or_default();
        doc.note(page, [0.0, 0.0, w, h]).map_err(|e| e.to_string())?.ok_or_else(|| format!("no note on page {page}"))
    };
    let (short, long) = (note(2)?, note(5)?);
    let width = |area: [f32; 4]| area[2] - area[0];
    assert!(short.text == "Short" && (width(short.area) - NOTE_WIDTH).abs() < 6.0, "{short:?}");
    assert!(long.text.ends_with("Finish") && width(long.area) < 0.9 * NOTE_WIDTH, "{long:?}");
    Ok(())
}
