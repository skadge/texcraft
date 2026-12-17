//! Going between the source and the PDF (docs/ROADMAP.md), through the SyncTeX data of the
//! last build that wrote some (`retex-synctex`).
//!
//! SyncTeX names a file as the document named it, relative to the main document's folder
//! (`sections/intro`, `sections/intro.tex`); the project names it from the project's root. This
//! module turns one into the other.

use retex_synctex::Synctex;
use texcraft_project::{Project, ProjectPath};

/// A rectangle of a PDF page, in PDF points from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct PageRect {
    /// From 0.
    pub page: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// The parsed data of a build.
pub(crate) struct Sync {
    data: Synctex,
}

/// The folder of the main document, as a prefix (`paper/`), empty at the project's root.
fn main_dir(project: &Project) -> String {
    project.main().and_then(|m| m.as_str().rsplit_once('/')).map(|(d, _)| format!("{d}/")).unwrap_or_default()
}

impl Sync {
    pub fn parse(data: &[u8]) -> Option<Self> {
        Synctex::parse(data).ok().map(|data| Self { data })
    }

    /// The project file and line (from 1) that made point (`x`, `y`) of `page` (from 0).
    pub fn source(&self, project: &Project, page: u32, x: f32, y: f32) -> Option<(ProjectPath, u32)> {
        let place = self.data.inverse(page, x, y)?;
        let name = place.file.trim_start_matches("./");
        let dir = main_dir(project);
        let candidates = [format!("{dir}{name}"), format!("{dir}{name}.tex"), name.to_owned(), format!("{name}.tex")];
        let path = candidates.iter().filter_map(|c| ProjectPath::new(c).ok()).find(|p| project.get(p).is_some())?;
        Some((path, place.line))
    }

    /// Where line `line` (from 1) of `path` is in the PDF.
    pub fn locate(&self, project: &Project, path: &ProjectPath, line: u32) -> Vec<PageRect> {
        let dir = main_dir(project);
        let name = path.as_str().strip_prefix(&dir).unwrap_or(path.as_str());
        let mut found = self.data.forward(name, line, None);
        if found.is_empty()
            && let Some(bare) = name.strip_suffix(".tex")
        {
            found = self.data.forward(bare, line, None);
        }
        bounding(found.into_iter().map(|(page, r)| PageRect { page, x: r.x, y: r.y, width: r.width, height: r.height }))
    }
}

/// One rectangle per page around all of `rects` on it, pages in the order they come (#171: a
/// line's boxes, words and glyph runs, marked one by one, looked scattered).
fn bounding(rects: impl IntoIterator<Item = PageRect>) -> Vec<PageRect> {
    let mut out: Vec<PageRect> = Vec::new();
    for r in rects {
        match out.iter_mut().find(|o| o.page == r.page) {
            Some(o) => {
                let (right, bottom) = ((o.x + o.width).max(r.x + r.width), (o.y + o.height).max(r.y + r.height));
                o.x = o.x.min(r.x);
                o.y = o.y.min(r.y);
                o.width = right - o.x;
                o.height = bottom - o.y;
            }
            None => out.push(r),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{PageRect, bounding};

    fn rect(page: u32, x: f32, y: f32, width: f32, height: f32) -> PageRect {
        PageRect { page, x, y, width, height }
    }

    #[test]
    fn a_lines_boxes_are_one_rectangle_per_page_holding_them_all() {
        let boxes = [rect(1, 100.0, 50.0, 20.0, 10.0), rect(0, 5.0, 5.0, 1.0, 1.0), rect(1, 80.0, 62.0, 30.0, 8.0), rect(1, 90.0, 40.0, 5.0, 5.0)];
        let marked = bounding(boxes);
        assert_eq!(marked.iter().map(|r| r.page).collect::<Vec<_>>(), [1, 0], "one per page, in the order found");
        let around = marked[0];
        for b in boxes.iter().filter(|b| b.page == 1) {
            assert!(
                around.x <= b.x && around.y <= b.y && around.x + around.width >= b.x + b.width && around.y + around.height >= b.y + b.height,
                "{b:?} is outside {around:?}"
            );
        }
    }
}
