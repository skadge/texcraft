//! The speaker's notes of a beamer presentation in its PDF: which pages hold them, told by the
//! page labels (ISO 32000-1 §12.4.2), and where a note is on its page.
//!
//! beamer labels each slide with its frame's number, as a prefix alone; a page of notes gets none
//! of its own, so it has hyperref's plain decimal number. With the notes on a second screen, two
//! pages are put on one, each with its label: the labels go on for twice as many pages as there
//! are, which no page is wide enough to tell.

use craft_pdf::syntax::Pdf;
use craft_pdf::syntax::object::{Array, Dict, Object};

use crate::{Document, Error, PageText};

/// How deep the labels' number tree is followed, and how many labels are read.
const MAX_DEPTH: usize = 16;
const MAX_LABELS: usize = 100_000;

/// The part of its page the heading of beamer's own page of notes takes.
const HEADING: f32 = 0.25;
/// How different a colour's parts must be from the paper's for a pixel to be ink.
const INK: u8 = 24;
/// Points of paper kept around a note.
const MARGIN: f32 = 2.0;

/// How a PDF labels its pages, as far as notes go.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Labels {
    /// From each of these pages (from 0) on, whether the label is a plain decimal number.
    ranges: Vec<(usize, bool)>,
}

impl Labels {
    /// Whether two pages were put on each of the PDF's `pages`: their labels are there.
    pub fn doubled(&self, pages: usize) -> bool {
        pages > 0 && self.ranges.last().is_some_and(|(first, _)| *first >= pages)
    }

    /// Whether page `index` has a plain number for a label, in a PDF whose other pages have
    /// labels of their own: a page of notes, when the document shows them between its slides.
    pub fn numbered(&self, index: usize) -> bool {
        let at = self.ranges.partition_point(|(first, _)| *first <= index);
        at.checked_sub(1).is_some_and(|i| self.ranges[i].1) && self.ranges.iter().any(|(_, numbered)| !numbered)
    }
}

pub(crate) fn labels(pdf: &Pdf) -> Labels {
    let mut ranges = Vec::new();
    if let Some(tree) = pdf.xref().get::<Dict<'_>>(pdf.xref().root_id()).and_then(|c| c.get::<Dict<'_>>(b"PageLabels")) {
        read(&tree, 0, &mut ranges);
    }
    ranges.sort_unstable();
    ranges.dedup_by_key(|(first, _)| *first);
    Labels { ranges }
}

fn read(node: &Dict<'_>, depth: usize, out: &mut Vec<(usize, bool)>) {
    if depth > MAX_DEPTH || out.len() >= MAX_LABELS {
        return;
    }
    if let Some(nums) = node.get::<Array<'_>>(b"Nums") {
        let mut items = nums.iter::<Object<'_>>();
        while let (Some(key), Some(label)) = (items.next(), items.next()) {
            if out.len() >= MAX_LABELS {
                return;
            }
            let (Object::Number(first), Object::Dict(label)) = (key, label) else { continue };
            let Ok(first) = usize::try_from(first.as_i64()) else { continue };
            let decimal = label.get::<craft_pdf::syntax::object::Name<'_>>(b"S").is_some_and(|s| s.as_ref() == b"D");
            out.push((first, decimal && !label.contains_key(b"P")));
        }
    }
    for kid in node.get::<Array<'_>>(b"Kids").iter().flat_map(Array::iter::<Dict<'_>>).take(MAX_LABELS) {
        read(&kid, depth + 1, out);
    }
}

/// A note on its page.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// The part of the page that has it: left, top, right, bottom, in points from the page's top
    /// left corner.
    pub area: [f32; 4],
    /// Its text, as it reads.
    pub text: String,
}

pub(crate) fn note(doc: &Document, index: usize, area: [f32; 4]) -> Result<Option<Note>, Error> {
    let [left, top, ..] = area;
    let image = doc.render_area(index, 1.0, area)?;
    let (w, h) = (image.width as usize, image.height as usize);
    let pixel = |x: usize, y: usize| -> [u8; 3] { image.rgba.get((y * w + x) * 4..).and_then(|p| p.first_chunk()).copied().unwrap_or([255; 3]) };
    let apart = |a: [u8; 3], b: [u8; 3], by: u8| a.iter().zip(b).any(|(a, b)| a.abs_diff(b) > by);
    if w < 4 || h < 8 {
        return Ok(None);
    }
    // beamer's own page of notes has a heading, of another colour than the paper: seen down the
    // left edge, where nothing is written.
    let fold = (h as f32 * HEADING).round() as usize;
    let one_colour = |from: usize, to: usize| (from..to).all(|y| !apart(pixel(1, y), pixel(1, from), 2));
    let headed = one_colour(1, fold - 1) && one_colour(fold + 1, h - 1) && apart(pixel(1, fold / 2), pixel(1, h - 2), 4);
    let first = if headed { fold + 1 } else { 0 };
    let paper = pixel(1, h - 2);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    // The edge pixels may be half the neighbour's.
    for y in first + 1..h - 1 {
        for x in (1..w - 1).filter(|x| apart(pixel(*x, y), paper, INK)) {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
    }
    if x0 >= x1 {
        return Ok(None);
    }
    let area = [
        left + (x0 as f32 - MARGIN).max(0.0),
        top + (y0 as f32 - MARGIN).max(first as f32),
        left + (x1 as f32 + MARGIN).min(w as f32),
        top + (y1 as f32 + MARGIN).min(h as f32),
    ];
    let inside = |r: &[f32; 4]| {
        let (x, y) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        x >= area[0] && x <= area[2] && y >= area[1] && y <= area[3]
    };
    let glyphs: Vec<crate::Glyph> = doc.glyphs(index)?.into_iter().filter(|g| inside(&g.rect)).collect();
    Ok(Some(Note { area, text: PageText::new(&glyphs).text().trim().to_owned() }))
}
