//! The PDF a build wrote, as pixels for the preview pane. Rendering goes through craft-pdf's
//! bounded rasteriser (premultiplied RGBA8, at most `craft_pdf::raster::MAX_SIDE` pixels a side),
//! which builds for wasm32 too, so the desktop and the web preview are drawn by the same code.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::sync::Arc;

use craft_pdf::raster::{self, Options, RenderCache};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the PDF could not be read: {0}")]
    Open(String),
    #[error("the PDF has no page {0}")]
    NoSuchPage(usize),
    #[error("the page could not be drawn: {0}")]
    Render(String),
    #[error("the image could not be read: {0}")]
    Image(String),
}

pub mod figure;
mod links;
mod media;
mod notes;
mod reading;
mod text;

/// Whether a link's URI may be opened: web and mail addresses only (craft-pdf's check).
pub use craft_pdf::safe_url;
pub use links::{Link, Target};
pub use media::{EmbeddedFile, Media, MediaFile, MediaOptions, Placed};
pub use notes::{Labels, Note};
pub use reading::{Found, PageText, plain};
pub use text::{Glyph, glyph_at, text_between};

/// A page drawn at some scale.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA8, row by row.
    pub rgba: Vec<u8>,
}

/// An opened PDF.
pub struct Document {
    pdf: craft_pdf::syntax::Pdf,
}

impl Document {
    pub fn open(bytes: Arc<Vec<u8>>) -> Result<Self, Error> {
        craft_pdf::open(bytes, None).map(|pdf| Self { pdf }).map_err(|e| Error::Open(format!("{e:?}")))
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    /// Page sizes in PDF points (1/72 in), as displayed (after rotation).
    pub fn page_sizes(&self) -> Vec<[f32; 2]> {
        self.pdf
            .pages()
            .iter()
            .map(|p| {
                let (w, h) = p.render_dimensions();
                [w, h]
            })
            .collect()
    }

    /// The links of page `index` (from 0): where each is on the page, where it goes.
    pub fn links(&self, index: usize) -> Vec<Link> {
        links::links(&self.pdf, index)
    }

    /// The videos page `index` (from 0) places, and its links that launch a file.
    pub fn media(&self, index: usize) -> Vec<Media> {
        media::media(&self.pdf, index)
    }

    /// The contents of a file inside the PDF.
    pub fn embedded(&self, file: EmbeddedFile) -> Option<Vec<u8>> {
        media::embedded(&self.pdf, file)
    }

    /// The glyphs of page `index` (from 0), in the order drawn, for selecting its text.
    pub fn glyphs(&self, index: usize) -> Result<Vec<Glyph>, Error> {
        text::glyphs(&self.pdf, index).map_err(Error::Render)
    }

    /// The text of page `index` (from 0) as it reads, for finding in it.
    pub fn page_text(&self, index: usize) -> Result<PageText, Error> {
        self.glyphs(index).map(|g| PageText::new(&g))
    }

    /// Page `index` (from 0) at `scale` device pixels per point, on white.
    pub fn render(&self, index: usize, scale: f32) -> Result<Image, Error> {
        let pages = self.pdf.pages();
        let page = pages.get(index).ok_or(Error::NoSuchPage(index))?;
        let options = Options { scale: [scale, scale], background: [255, 255, 255, 255], ..Options::default() };
        let raster = raster::render(page, &RenderCache::new(), &Default::default(), &options).map_err(|e| Error::Render(e.to_string()))?;
        Ok(Image { width: raster.width, height: raster.height, rgba: raster.bytes().to_vec() })
    }

    /// A part of page `index` at `scale` device pixels per point, on white: `size` pixels from
    /// `offset`, in pixels of the whole page at that scale. Only the part is allocated, so the
    /// scale may be any; its pixels are those the whole page has there.
    pub fn render_part(&self, index: usize, scale: f32, offset: [u32; 2], size: [u32; 2]) -> Result<Image, Error> {
        let pages = self.pdf.pages();
        let page = pages.get(index).ok_or(Error::NoSuchPage(index))?;
        let options = Options {
            scale: [scale, scale],
            size: Some(size),
            offset: offset.map(|o| o as f32),
            background: [255, 255, 255, 255],
            ..Options::default()
        };
        let raster = raster::render(page, &RenderCache::new(), &Default::default(), &options).map_err(|e| Error::Render(e.to_string()))?;
        Ok(Image { width: raster.width, height: raster.height, rgba: raster.bytes().to_vec() })
    }

    /// The part `area` of page `index` (left, top, right, bottom, in points from its top left corner)
    /// at `scale`, on white.
    pub fn render_area(&self, index: usize, scale: f32, area: [f32; 4]) -> Result<Image, Error> {
        let pages = self.pdf.pages();
        let page = pages.get(index).ok_or(Error::NoSuchPage(index))?;
        let [l, t, r, b] = area.map(|v| v * scale);
        let side = |from: f32, to: f32| (to - from).round().max(1.0) as u32;
        let options = Options {
            scale: [scale, scale],
            size: Some([side(l, r), side(t, b)]),
            offset: [l, t],
            background: [255, 255, 255, 255],
            ..Options::default()
        };
        let raster = raster::render(page, &RenderCache::new(), &Default::default(), &options).map_err(|e| Error::Render(e.to_string()))?;
        Ok(Image { width: raster.width, height: raster.height, rgba: raster.bytes().to_vec() })
    }

    /// How the PDF labels its pages.
    pub fn labels(&self) -> Labels {
        notes::labels(&self.pdf)
    }

    /// The pages of speaker's notes between the slides of a presentation that shows them there. One
    /// that writes no text itself is a page of another PDF put in whole, which is labelled as they
    /// are: a slide.
    pub fn note_pages(&self) -> Vec<usize> {
        let (labels, pages) = (self.labels(), self.pdf.pages());
        let writes = |page: &craft_pdf::syntax::page::Page<'_>| page.page_stream().is_some_and(|s| s.windows(2).any(|w| w == b"BT"));
        pages.iter().enumerate().filter(|(i, page)| labels.numbered(*i) && writes(page)).map(|(i, _)| i).collect()
    }

    /// The speaker's note in the part `area` of page `index`, a page or half a page of notes; `None`
    /// when there is none.
    pub fn note(&self, index: usize, area: [f32; 4]) -> Result<Option<Note>, Error> {
        notes::note(self, index, area)
    }

    /// Page `index` at `scale` as ink: white, its alpha how much the page is covered (a
    /// premultiplied mask to draw in the colour of the text around it, on any background). The
    /// page's own colours are lost.
    pub fn render_ink(&self, index: usize, scale: f32) -> Result<Image, Error> {
        let pages = self.pdf.pages();
        let page = pages.get(index).ok_or(Error::NoSuchPage(index))?;
        let options = Options { scale: [scale, scale], background: [0, 0, 0, 0], ..Options::default() };
        let raster = raster::render(page, &RenderCache::new(), &Default::default(), &options).map_err(|e| Error::Render(e.to_string()))?;
        let mut rgba = raster.bytes().to_vec();
        for px in rgba.chunks_exact_mut(4) {
            let a = px[3];
            px.copy_from_slice(&[a, a, a, a]);
        }
        Ok(Image { width: raster.width, height: raster.height, rgba })
    }
}
