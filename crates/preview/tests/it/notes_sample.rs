//! A talk with speaker's notes as beamer lays it out, made by hand (our own work), for the tests
//! here and the app's. Slides are 320 × 180 points, each filled with its own shade, the notes' pages
//! light grey under a darker heading of a quarter of their height, as beamer's own.

use super::sample::pdf;

/// Where the notes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notes {
    /// Not in the PDF.
    Hidden,
    /// On the far half of pages twice as wide.
    Right,
    Left,
    /// On pages of their own, after their slide's.
    Between,
}

/// A slide's page: the number of its frame, and its note.
pub type Page<'a> = (usize, Option<&'a str>);

/// The PDF of these pages; slide `i` has a link to `https://example.com/` and its number in the
/// middle, and the grey level `0.3 + 0.1 i`.
pub fn talk_pdf(pages: &[Page<'_>], notes: Notes) -> Vec<u8> {
    let slide =
        |i: usize, x: usize| format!("{} g {x} 0 320 180 re f 0 g BT /F1 12 Tf {} 90 Td (Slide {}) Tj ET ", 0.3 + 0.1 * i as f32, x + 140, i + 1);
    let note = |text: Option<&str>, x: usize| {
        let words = text.map(|t| format!("0 g BT /F1 12 Tf {} 100 Td ({t}) Tj ET", x + 20)).unwrap_or_default();
        format!("0.9 g {x} 0 320 180 re f 0.6 g {x} 135 320 45 re f 0 g BT /F1 12 Tf {} 150 Td (Heading) Tj ET {words} ", x + 40)
    };
    let own = |n: usize| format!("<< /P ({n}) >>");
    let plain = "<< /S /D >>".to_owned();
    let (mut contents, mut labels, mut links) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (frame, text)) in pages.iter().enumerate() {
        let at = if notes == Notes::Left { 320 } else { 0 };
        links.push(Some(at + 10));
        labels.push(own(*frame));
        match notes {
            Notes::Hidden => contents.push(slide(i, 0)),
            Notes::Right | Notes::Left => {
                contents.push(slide(i, at) + &note(*text, 320 - at));
                labels.push(plain.clone());
            }
            Notes::Between => {
                contents.push(slide(i, 0));
                if text.is_some() {
                    contents.push(note(*text, 0));
                    labels.push(plain.clone());
                    links.push(None);
                }
            }
        }
    }
    let width = if matches!(notes, Notes::Right | Notes::Left) { 640 } else { 320 };
    let kids: Vec<String> = (0..contents.len()).map(|i| format!("{} 0 R", 4 + 2 * i)).collect();
    let labels: Vec<String> = labels.iter().enumerate().map(|(i, l)| format!("{i} {l}")).collect();
    let mut objects = vec![
        format!("<< /Type /Catalog /Pages 2 0 R /PageLabels << /Nums [{}] >> >>", labels.join(" ")),
        format!("<< /Type /Pages /Kids [{}] /Count {} /MediaBox [0 0 {width} 180] >>", kids.join(" "), kids.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_owned(),
    ];
    for (i, content) in contents.iter().enumerate() {
        let link = links[i].map_or(String::new(), |x| {
            format!("<< /Type /Annot /Subtype /Link /Rect [{x} 10 {} 30] /A << /S /URI /URI (https://example.com/) >> >>", x + 60)
        });
        objects.push(format!("<< /Type /Page /Parent 2 0 R /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> /Annots [{link}] >>", 5 + 2 * i));
        objects.push(format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len() + 1));
    }
    pdf(&objects)
}
