//! Searches the PDF's text off the window's thread, page by page, for the PDF's find bar
//! ([`crate::pdf_find`]): the page in view first, then those after it, then those before. Each
//! page is read once for a PDF, as far as memory allows ([`KEPT_BYTES`]), so typing more of what to
//! find is quick. A new search takes the place of the one under way.
//!
//! The browser has one thread: there each frame reads a page, and the window keeps answering.

use std::collections::HashMap;
use std::sync::Arc;

use texcraft_engine::find::MAX_MATCHES;
use texcraft_engine::pdf_find::Finder;
use texcraft_preview::{Document, PageText};

/// The most the pages' texts take, in bytes; the pages of a book past it are read again at each
/// search. They are let go when the find bar closes.
const KEPT_BYTES: usize = 64 << 20;

/// Where a match is on its page: a box for each line it is on (left, top, right, bottom, in
/// points from the page's top left corner).
pub(crate) type Hit = Vec<[f32; 4]>;

/// What to find, in which PDF.
pub(crate) struct Request {
    /// Told apart from the searches before it by a number that goes up.
    pub id: u64,
    /// The PDF's, which goes up with each new one.
    pub generation: u64,
    pub doc: Arc<Document>,
    pub finder: Finder,
    /// The page to start at.
    pub from: usize,
}

/// What a page has, or that the search is over.
pub(crate) enum Reply {
    Page {
        id: u64,
        page: usize,
        hits: Vec<Hit>,
    },
    /// Every page was searched, or [`MAX_MATCHES`] found; `unread` pages could not be read.
    Done {
        id: u64,
        unread: usize,
    },
}

/// The search under way and the pages read.
#[derive(Default)]
struct Searcher {
    request: Option<Request>,
    /// How many pages of it are searched, how many matches may still be listed, and how many
    /// pages could not be read.
    searched: usize,
    room: usize,
    unread: usize,
    /// The pages read, of the PDF `generation`, and their size.
    pages: HashMap<usize, PageText>,
    generation: u64,
    size: usize,
}

impl Searcher {
    fn start(&mut self, request: Request) {
        if self.generation != request.generation {
            self.pages.clear();
            self.size = 0;
            self.generation = request.generation;
        }
        (self.searched, self.room, self.unread) = (0, MAX_MATCHES, 0);
        self.request = Some(request);
    }

    /// Searches the next page: what to say of it, if anything, and whether it had to be read.
    fn step(&mut self) -> (Option<Reply>, bool) {
        let Some(r) = &self.request else { return (None, false) };
        let (id, count) = (r.id, r.doc.page_count());
        if self.searched >= count || self.room == 0 {
            self.request = None;
            return (Some(Reply::Done { id, unread: self.unread }), false);
        }
        let page = (r.from.min(count - 1) + self.searched) % count;
        self.searched += 1;
        let read;
        let (text, was_read) = match self.pages.get(&page) {
            Some(text) => (text, false),
            None => match r.doc.page_text(page) {
                Ok(text) if self.size + text.size() <= KEPT_BYTES => {
                    self.size += text.size();
                    (&*self.pages.entry(page).or_insert(text), true)
                }
                Ok(text) => {
                    read = text;
                    (&read, true)
                }
                Err(e) => {
                    log::warn!("page {}: {e}", page + 1);
                    self.unread += 1;
                    return (None, true);
                }
            },
        };
        let hits: Vec<Hit> = r.finder.on_page(text, self.room).into_iter().map(|f| f.rects).collect();
        self.room -= hits.len();
        ((!hits.is_empty()).then_some(Reply::Page { id, page, hits }), was_read)
    }
}

/// The search on its thread; it ends when this is dropped.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Search {
    tx: std::sync::mpsc::Sender<Request>,
    rx: std::sync::mpsc::Receiver<Reply>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Search {
    pub fn new(ctx: &egui::Context) -> Option<Self> {
        use std::sync::mpsc::{TryRecvError, channel};
        let (tx, requests) = channel::<Request>();
        let (replies, rx) = channel();
        let ctx = ctx.clone();
        let run = move || {
            let mut searcher = Searcher::default();
            while let Ok(first) = requests.recv() {
                searcher.start(first);
                while searcher.request.is_some() {
                    // Only the newest search is wanted.
                    loop {
                        match requests.try_recv() {
                            Ok(newer) => searcher.start(newer),
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => return,
                        }
                    }
                    if let (Some(reply), _) = searcher.step() {
                        if replies.send(reply).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            }
        };
        std::thread::Builder::new().name("texcraft-pdf-text".to_owned()).spawn(run).ok()?;
        Some(Self { tx, rx })
    }

    /// Starts a search in place of the one under way; false when it cannot.
    pub fn start(&mut self, request: Request) -> bool {
        self.tx.send(request).is_ok()
    }

    /// What was found since last asked; false with it when the search ended by accident.
    pub fn poll(&mut self, _: &egui::Context) -> (Vec<Reply>, bool) {
        let mut replies = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(r) => replies.push(r),
                Err(e) => return (replies, e == std::sync::mpsc::TryRecvError::Empty),
            }
        }
    }
}

/// The search, a slice of it at each frame.
#[cfg(target_arch = "wasm32")]
pub(crate) struct Search(Searcher);

#[cfg(target_arch = "wasm32")]
impl Search {
    /// The pages searched in a frame when they were read before; one that must be read ends it.
    const PAGES_PER_FRAME: usize = 32;

    pub fn new(_: &egui::Context) -> Option<Self> {
        Some(Self(Searcher::default()))
    }

    pub fn start(&mut self, request: Request) -> bool {
        self.0.start(request);
        true
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> (Vec<Reply>, bool) {
        let mut replies = Vec::new();
        for _ in 0..Self::PAGES_PER_FRAME {
            let (reply, read) = self.0.step();
            replies.extend(reply);
            if read || self.0.request.is_none() {
                break;
            }
        }
        if self.0.request.is_some() {
            ctx.request_repaint();
        }
        (replies, true)
    }
}
