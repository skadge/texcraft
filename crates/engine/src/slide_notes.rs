//! The speaker's notes of the presentation the PDF is of, for the presenter view: what its sources
//! say of them, its frames' pages, and a build of a second PDF with the notes. All of them are of
//! the sources the PDF was built from, whatever was typed since.

use std::ops::Range;

use texcraft_compile::slide_notes::{self, SourceNotes};
use texcraft_compile::{Export, Job, Outcome};

use crate::{Result, Session};

#[derive(Default)]
pub(crate) struct State {
    /// The presentation's builds under way: one runs, one may wait.
    started: Vec<Job>,
    built: Option<Built>,
}

/// The presentation the PDF is of.
struct Built {
    job: Job,
    notes: SourceNotes,
    frames: Vec<Range<usize>>,
}

/// Builds the second PDF; it blocks until done.
pub type NotesBuild = Box<dyn FnOnce() -> Result<Vec<u8>> + Send>;

impl State {
    pub(crate) fn starts(&mut self, job: &Job, presentation: bool) {
        if !presentation {
            return;
        }
        if self.started.len() > 1 {
            self.started.remove(0);
        }
        self.started.push(job.clone());
    }

    /// The build of `outcome` wrote the PDF shown now.
    pub(crate) fn built(&mut self, outcome: &Outcome) {
        let job = self.started.iter().position(|j| j.id == outcome.job).map(|i| self.started.remove(i));
        self.started.retain(|j| j.id > outcome.job);
        self.built = job.map(|job| {
            let frames = outcome.nav.as_deref().map(slide_notes::frames).unwrap_or_default();
            Built { notes: slide_notes::read(&job), job, frames }
        });
    }
}

impl Session {
    /// What the sources of the PDF say of the speaker's notes; none when it is no presentation.
    pub fn slide_notes(&self) -> Option<SourceNotes> {
        self.slides.built.as_ref().map(|b| b.notes)
    }

    /// The PDF's pages of each frame of the presentation, from 0; none when the build did not say.
    pub fn slide_frames(&self) -> &[Range<usize>] {
        self.slides.built.as_ref().map_or(&[], |b| &b.frames)
    }

    /// What builds a second PDF, the presentation's with its notes on pages between the slides, to
    /// be run off the window's thread. Nothing of it is written in the project's folder.
    pub fn notes_build(&self) -> Result<NotesBuild> {
        if self.roots.is_some() {
            // As build.compile: retex cannot yet confine the files a document reads (RFC-0015).
            return Err("Building is not available to agents yet: the engine cannot confine the files a document reads.".to_owned());
        }
        let built = self.slides.built.as_ref().ok_or("The PDF is not a presentation's.")?;
        let exporter = self.exporter().ok_or("This typesetting engine cannot build a second PDF for the notes.")?;
        let job = slide_notes::job(&built.job).ok_or("The main document has no \\begin{document}.")?;
        Ok(Box::new(move || crate::guard::catch_panic(|| exporter(&job, Export::Pdf, None, "")).and_then(|r| r).map(|e| e.data)))
    }
}
