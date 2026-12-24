//! A page's text as it reads, for finding in it (issue #231).

use std::sync::Arc;

use texcraft_preview::{Document, Error, Found, PageText, plain};

use crate::sample::text_pdf;

/// As TeX sets it: "ffi" is one glyph, the accent is drawn over the e (and the i without its dot)
/// by moving back, and two words are hyphenated at the end of a line.
const PAGE: &str = "BT /F1 12 Tf 72 700 Td [(The) -333 (o\\001ce) -333 (caf) -111 (\\002) 444 (e) -333 (na) 27 (\\002) 306 (\\003f) -333 (exam-)] TJ \
     0 -14 Td [(ple) -333 (of) -333 (a) -333 (well-)] TJ 0 -14 Td [(known) -333 (word.)] TJ ET";

fn page(rotate: u32) -> Result<(PageText, [f32; 2]), Error> {
    let doc = Document::open(Arc::new(text_pdf(&[PAGE], rotate)))?;
    Ok((doc.page_text(0)?, doc.page_sizes()[0]))
}

fn find(page: &PageText, what: &str) -> Vec<Found> {
    let what = plain(what);
    page.find(|text| text.match_indices(&what).map(|(i, s)| i..i + s.len()).collect())
}

#[test]
fn ligatures_accents_and_hyphenated_words_are_found_as_they_read() {
    let (page, _) = page(0).unwrap();
    for what in ["office", "The office café", "naíf", "example", "example of a", "a well-known word.", "well-known", "wellknown"] {
        assert_eq!(find(&page, what).len(), 1, "{what} in {}", page.text());
    }
    // Typed as another program writes them: the ligature's own character, a letter and its accent.
    assert_eq!(find(&page, "o\u{fb03}ce  cafe\u{301}").len(), 1);
    // The hyphen of a line's end does not make two words of one.
    let words = page.find(|text| text.split(' ').map(|w| w.as_ptr() as usize - text.as_ptr() as usize).map(|at| at..at + 1).collect());
    assert_eq!(words.len(), 9, "{words:?}");
}

#[test]
fn a_match_is_boxed_on_each_of_its_lines() {
    let (page, _) = page(0).unwrap();
    let one = |what: &str| find(&page, what).remove(0).rects;
    let (office, example, whole) = (one("office"), one("example"), one("café naíf"));
    assert_eq!((office.len(), whole.len()), (1, 1), "a match on one line has one box");
    let [[left, top, right, bottom], second] = example[..] else { panic!("not a box a line: {example:?}") };
    assert!(second[1] > top && second[3] > bottom && second[0] < left, "the second line is not under the first: {example:?}");
    assert!(office[0][2] < whole[0][0] && whole[0][2] < left && right > left, "the boxes are not in the order of the words");
    // `ffi` is one glyph: finding an f shows it all, within the word.
    let f = find(&page, "f").remove(0).rects[0];
    assert!(f[0] > office[0][0] && f[2] < office[0][2]);
}

/// Text that goes up or down the page (a page turned, a table set sideways) reads the same, and its
/// boxes go along it.
#[test]
fn text_on_a_turned_page_is_found_where_it_is() {
    let (upright, _) = page(0).unwrap();
    for rotate in [90, 180, 270] {
        let (page, [width, height]) = page(rotate).unwrap();
        assert_eq!(page.text(), upright.text(), "turned by {rotate}");
        let found = find(&page, "example").remove(0);
        assert_eq!(found.rects.len(), 2, "turned by {rotate}: {found:?}");
        let office = find(&page, "office").remove(0).rects[0];
        let (w, h) = (office[2] - office[0], office[3] - office[1]);
        assert_eq!(w > h, rotate == 180, "turned by {rotate}, the box does not go along the word: {office:?}");
        assert!(office[0] > 0.0 && office[1] > 0.0 && office[2] < width && office[3] < height, "off the page: {office:?}");
    }
}
