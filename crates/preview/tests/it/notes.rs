//! The speaker's notes of a presentation: which pages have them, and where they are.

use std::sync::Arc;

use texcraft_preview::Document;

use crate::notes_sample::{Notes, talk_pdf};
use crate::sample::{links_pdf, pdf};

fn open(bytes: Vec<u8>) -> Document {
    Document::open(Arc::new(bytes)).unwrap()
}

const PAGES: [(usize, Option<&str>); 3] = [(1, Some("Say hello")), (2, None), (2, Some("Last one"))];

#[test]
fn the_labels_tell_two_pages_on_one_and_the_pages_of_notes() {
    let of = |notes| {
        let doc = open(talk_pdf(&PAGES, notes));
        let (labels, n) = (doc.labels(), doc.page_count());
        (labels.doubled(n), (0..n).filter(|i| labels.numbered(*i)).collect::<Vec<_>>())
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
    for doc in [open(wide), open(links_pdf())] {
        assert!(!doc.labels().doubled(doc.page_count()) && !doc.labels().numbered(0));
    }
}

#[test]
fn a_note_is_found_under_its_page_s_heading_and_a_page_without_one_has_none() {
    let doc = open(talk_pdf(&PAGES, Notes::Right));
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
