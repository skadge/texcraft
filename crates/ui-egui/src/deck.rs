//! What of the PDF a presentation shows: its slides' pages, not those of its speaker's notes, and
//! of a page that has a slide and its notes side by side, the slide's half. A page counts as notes,
//! and is cut in two, only when the PDF's own labels say so ([`texcraft_preview::Labels`]): however
//! wide a slide is, it is shown whole.

use std::ops::Range;

use texcraft_engine::{Side, SourceNotes};
use texcraft_preview::Document;

/// Left, top, right, bottom, in points from the page's top left corner.
pub(crate) type Area = [f32; 4];

/// Where the notes are in the PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotesIn {
    /// Not in it, as far as it says.
    Nowhere,
    /// On that side of each slide.
    Beside(Side),
    /// On pages between the slides.
    Between,
}

#[derive(Debug)]
pub(crate) struct Deck {
    /// The slides' pages, in order.
    pages: Vec<usize>,
    /// Which of [`Self::pages`] are the steps of each slide; none when the slides are not known.
    slides: Vec<Range<usize>>,
    pub notes: NotesIn,
}

impl Default for Deck {
    fn default() -> Self {
        Deck { pages: Vec::new(), slides: Vec::new(), notes: NotesIn::Nowhere }
    }
}

/// The half of a page of `size` that the notes on `side` of it leave (`slide`), or theirs.
pub(crate) fn half(size: [f32; 2], side: Side, slide: bool) -> Area {
    let [w, h] = size;
    match (side, slide) {
        (Side::Right, true) | (Side::Left, false) => [0.0, 0.0, w / 2.0, h],
        (Side::Left, true) | (Side::Right, false) => [w / 2.0, 0.0, w, h],
        (Side::Bottom, true) | (Side::Top, false) => [0.0, 0.0, w, h / 2.0],
        (Side::Top, true) | (Side::Bottom, false) => [0.0, h / 2.0, w, h],
    }
}

/// The slides' pages of a PDF of `count` pages whose notes are on pages between them.
pub(crate) fn between(doc: &Document) -> Vec<usize> {
    let notes = doc.note_pages();
    (0..doc.page_count()).filter(|i| notes.binary_search(i).is_err()).collect()
}

impl Deck {
    /// The slides of `doc`, whose pages have `sizes`. `source` is what the presentation's sources
    /// say of its notes; `frames` the pages of each frame, as beamer listed them; `steps` the pages
    /// of each slide with several, when it did not and every one of them is known.
    pub fn read(doc: &Document, sizes: &[[f32; 2]], source: Option<SourceNotes>, frames: &[Range<usize>], steps: Option<&[Range<usize>]>) -> Self {
        let all = || (0..sizes.len()).collect();
        let (notes, pages): (_, Vec<usize>) = if doc.labels().doubled(sizes.len()) {
            // Without a word in the sources (the option is in a file of the system's), the side by
            // the page's shape, and beamer's own choice of the two.
            let wide = sizes.first().is_some_and(|[w, h]| *w > 1.5 * h);
            let side = source.and_then(|s| s.beside).unwrap_or(if wide { Side::Right } else { Side::Bottom });
            (NotesIn::Beside(side), all())
        } else if source.is_some_and(|s| s.between) {
            match between(doc) {
                pages if pages.is_empty() => (NotesIn::Nowhere, all()),
                pages if pages.len() == sizes.len() => (NotesIn::Nowhere, pages),
                pages => (NotesIn::Between, pages),
            }
        } else {
            (NotesIn::Nowhere, all())
        };
        let known = if frames.last().is_some_and(|f| f.end <= sizes.len()) { Some(frames) } else { steps };
        let slides = known.map(|known| slides(&pages, known)).unwrap_or_default();
        Deck { pages, slides, notes }
    }

    /// How many pages the presentation has.
    pub fn len(&self) -> usize {
        self.pages.len()
    }

    /// Which of them page `page` of the PDF is; a page of notes, the slide's before it.
    pub fn position(&self, page: usize) -> usize {
        self.pages.partition_point(|p| *p <= page).saturating_sub(1)
    }

    /// The PDF's page at `position`, or the last.
    pub fn page(&self, position: usize) -> usize {
        self.pages.get(position).or(self.pages.last()).copied().unwrap_or(0)
    }

    /// The slides, each as the positions of its steps; none when they are not known.
    pub fn slides(&self) -> &[Range<usize>] {
        &self.slides
    }

    /// The slide page `page` is of, from 0, when the slides are known.
    pub fn slide(&self, page: usize) -> Option<usize> {
        let at = self.position(page);
        self.slides.iter().position(|s| s.contains(&at))
    }

    /// The page of the first step of page `page`'s slide; the page itself when the slides are not known.
    pub fn first_step(&self, page: usize) -> usize {
        let at = self.position(page);
        self.page(self.slides.iter().find(|s| s.contains(&at)).map_or(at, |s| s.start))
    }

    /// The part of page `page` that its slide takes, of a page of `size`.
    pub fn slide_area(&self, size: [f32; 2]) -> Area {
        match self.notes {
            NotesIn::Beside(side) => half(size, side, true),
            _ => [0.0, 0.0, size[0], size[1]],
        }
    }

    /// The pages of the PDF, of `count`, with the notes of page `page`: itself, those after it, or none.
    pub fn note_pages(&self, page: usize, count: usize) -> Vec<usize> {
        match self.notes {
            NotesIn::Nowhere => Vec::new(),
            NotesIn::Beside(_) => vec![page],
            NotesIn::Between => notes_after(&self.pages, self.position(page), count),
        }
    }
}

/// The pages of notes of the slide at `position`, of a PDF of `count` pages whose slides are on
/// `pages`: those up to the next slide, and for the first slide those before it too.
pub(crate) fn notes_after(pages: &[usize], position: usize, count: usize) -> Vec<usize> {
    let Some(page) = pages.get(position) else { return Vec::new() };
    let before = if position == 0 { 0..*page } else { 0..0 };
    before.chain(page + 1..pages.get(position + 1).copied().unwrap_or(count)).collect()
}

/// The positions in `pages` of each slide: of those `known`, by the PDF's pages, and of each page
/// in none of them.
fn slides(pages: &[usize], known: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    while let Some(page) = pages.get(at) {
        let end = known.iter().find(|r| r.contains(page)).map_or(at + 1, |r| at + pages[at..].iter().take_while(|p| r.contains(p)).count());
        out.push(at..end);
        at = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slides_are_the_frames_and_every_page_outside_them() {
        // Notes on pages 1 and 4; a page of another PDF, 5, in no frame.
        let deck = Deck { pages: vec![0, 2, 3, 5, 6], slides: slides(&[0, 2, 3, 5, 6], &[0..1, 2..5, 6..7]), notes: NotesIn::Between };
        assert_eq!(deck.slides(), [0..1, 1..3, 3..4, 4..5]);
        assert_eq!((deck.position(4), deck.slide(4)), (2, Some(1)), "notes are of the slide before them");
        assert_eq!((deck.note_pages(0, 8), deck.note_pages(2, 8), deck.note_pages(3, 8), deck.note_pages(6, 8)), (vec![1], vec![], vec![4], vec![7]));
        assert_eq!(deck.page(99), 6);
        assert_eq!(notes_after(&[1, 3], 0, 4), [0, 2], "a note before the first slide is lost");
    }

    #[test]
    fn the_two_halves_of_a_page_are_all_of_it() {
        for side in [Side::Left, Side::Right, Side::Top, Side::Bottom] {
            let area = |[l, t, r, b]: Area| (r - l) * (b - t);
            let (a, b) = (half([800.0, 300.0], side, true), half([800.0, 300.0], side, false));
            assert!(a != b && area(a) == area(b) && area(a) + area(b) == 800.0 * 300.0);
        }
    }
}
