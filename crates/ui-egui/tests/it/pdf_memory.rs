//! A long PDF scrolled through: the pages' drawings far from view are let go, so that what the
//! preview takes stays bounded however many pages the document has.

use std::sync::Arc;

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use texcraft_compile::{Backend, Job, Outcome, Status};
use texcraft_engine::Session;
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{App, ui_cmd};

const PAGES: usize = 120;

/// A PDF of `pages` US Letter pages, each with a line of text (our own, written here).
pub(crate) fn long_pdf(pages: usize) -> Vec<u8> {
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} /MediaBox [0 0 612 792] >>",
            (0..pages).map(|i| format!("{} 0 R", 4 + 2 * i)).collect::<Vec<_>>().join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_owned(),
    ];
    for i in 0..pages {
        let text = format!("BT /F1 24 Tf 72 700 Td (Page {}) Tj ET", i + 1);
        objects.push(format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", 5 + 2 * i));
        objects.push(format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len() + 1));
    }
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.extend_from_slice(format!("{} 0 obj\n{body}\nendobj\n", i + 1).as_bytes());
    }
    let xref = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for o in offsets {
        pdf.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).as_bytes());
    pdf
}

struct Long;

impl Backend for Long {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        Outcome { status: Status::Built, pdf: Some(Arc::new(long_pdf(PAGES))), pages: PAGES as u32, ..Outcome::unavailable(job.id, "") }
    }
}

/// The page drawings the window holds: how many, and their bytes (RGBA).
fn page_drawings(h: &Harness<'_, App>) -> (usize, usize) {
    let manager = h.ctx.tex_manager();
    let manager = manager.read();
    let pages: Vec<usize> =
        manager.allocated().filter(|(_, meta)| meta.name.starts_with("pdf-page-")).map(|(_, meta)| meta.size.iter().product::<usize>() * 4).collect();
    (pages.len(), pages.iter().sum())
}

fn frames(h: &mut Harness<'_, App>, n: usize) {
    for _ in 0..n {
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn a_long_pdf_scrolled_through_keeps_only_the_drawings_near_view() {
    let prefs = Prefs { auto_compile: false, ..Prefs::default() };
    let app = App::with_prefs(Session::with_backend(Box::new(Long)), prefs);
    // Twice the pixels: a page drawn at the actual size takes 7.7 MB.
    let mut h = Harness::builder()
        .with_context_setup(texcraft_ui_egui::host::install_for_tests)
        .with_size(egui::vec2(1400.0, 900.0))
        .with_pixels_per_point(2.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    ui_cmd::run(h.state_mut(), "build.compile");
    let first = format!("Page 1 of {PAGES}");
    for _ in 0..400 {
        h.step();
        if h.query_by_label(&first).is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    ui_cmd::run(h.state_mut(), "view.actual_size");
    frames(&mut h, 10);
    h.get_by_label(&first).click();
    frames(&mut h, 4);
    let mut most = 0;
    let mut drawn = std::collections::BTreeSet::new();
    for _ in 0..PAGES {
        h.key_press(egui::Key::PageDown);
        frames(&mut h, 6);
        let (count, bytes) = page_drawings(&h);
        most = most.max(bytes);
        drawn.insert(count);
    }
    let one_page = 612 * 2 * 792 * 2 * 4;
    let last = format!("Page {PAGES} of {PAGES}");
    let (count, _) = page_drawings(&h);
    assert!(h.query_by_label(&last).is_some(), "not scrolled to the last page");
    assert!(*drawn.iter().max().unwrap_or(&0) > 20, "too few pages were drawn on the way for the test to say anything: {drawn:?}");
    assert!(count < PAGES / 2, "{count} of {PAGES} pages' drawings kept after scrolling through them all");
    // The budget, give or take the pages at the same distance from view.
    assert!(most <= (256 << 20) + 2 * one_page, "the drawings took {} MB", most >> 20);
}
