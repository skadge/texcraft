//! The speaker's notes of a presentation: which pages have them, and where they are.

use std::sync::Arc;

use texcraft_preview::Document;

use crate::notes_sample::{Notes, talk_pdf};
use crate::sample::{links_pdf, pdf};

fn open(bytes: Vec<u8>) -> Option<Document> {
    Document::open(Arc::new(bytes)).ok()
}

const PAGES: [(usize, Option<&str>); 3] = [(1, Some("Say hello")), (2, None), (2, Some("Last one"))];

#[test]
fn the_labels_tell_two_pages_on_one_and_the_pages_of_notes() {
    let of = |notes| {
        let doc = open(talk_pdf(&PAGES, notes)).unwrap();
        (doc.labels().doubled(doc.page_count()), doc.note_pages())
    };
    assert_eq!(of(Notes::Hidden), (false, vec![]));
    assert_eq!(of(Notes::Between), (false, vec![1, 4]));
    assert!(of(Notes::Right).0 && of(Notes::Left).0);
    // A very wide page with a label each is one page; so are those without labels.
    let wide = pdf(&[
        "<< /Type /Catalog /Pages 2 0 R /PageLabels << /Nums [0 << /S /D >>] >> >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 3000 300] >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R >>".to_owned(),
    ]);
    for doc in [open(wide).unwrap(), open(links_pdf()).unwrap()] {
        assert!(!doc.labels().doubled(doc.page_count()) && doc.note_pages().is_empty());
    }
}

/// `\includepdf` puts a page in without a label, as notes are: it is not one.
#[test]
fn a_page_of_another_pdf_is_not_taken_for_notes() {
    let page = |n: usize| format!("<< /Type /Page /Parent 2 0 R /Contents {n} 0 R >>");
    let content = |text: &str| format!("<< /Length {} >>\nstream\n{text}\nendstream", text.len() + 1);
    let doc = open(pdf(&[
        "<< /Type /Catalog /Pages 2 0 R /PageLabels << /Nums [0 << /P (1) >> 1 << /S /D >>] >> >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R 4 0 R 5 0 R] /Count 3 /MediaBox [0 0 320 180] >>".to_owned(),
        page(6),
        page(7),
        page(8),
        content("BT ET"),
        content("0 g BT ET"),
        content("q /Im1 Do Q"),
    ]))
    .unwrap();
    assert_eq!(doc.note_pages(), [1]);
}

#[test]
fn a_note_is_found_under_its_page_s_heading_and_a_page_without_one_has_none() {
    let doc = open(talk_pdf(&PAGES, Notes::Right)).unwrap();
    let half = [320.0, 0.0, 640.0, 180.0];
    let note = doc.note(0, half).unwrap().unwrap();
    assert_eq!(note.text, "Say hello");
    let [l, t, r, b] = note.area;
    // Its text starts at (340, 80) from the top: the area holds it, and not the heading.
    assert!(l > 320.0 && l <= 340.0 && r < 500.0 && t > 45.0 && t < 80.0 && b > 80.0 && b < 100.0, "{:?}", note.area);
    assert_eq!(doc.note(1, half).unwrap(), None);
    let image = doc.render_area(0, 2.0, note.area).unwrap();
    assert!((image.width as f32 - (r - l) * 2.0).abs() <= 1.0);
}
