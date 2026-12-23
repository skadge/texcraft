//! The PDF's find bar (issue #231), over the pages, laid out and worded as the source's
//! ([`crate::find_bar`]): the text to find with Match Case, Regular Expression and Whole Word,
//! Previous and Next, the count and the current match's page. Matches are marked on the pages, the
//! current one framed too.
//!
//! Matching is the engine's ([`texcraft_engine::pdf_find`]), as `pdf.find` uses it, over the text
//! as it reads; [`crate::pdf_search`] runs it off the window's thread. After a build the search
//! runs again and stays at its match, without scrolling. Enter or F3 goes to the next match,
//! Shift with them to the previous one; Escape closes the bar and gives the keyboard to the PDF.

use std::collections::BTreeMap;

use egui::{RichText, vec2};
use serde_json::{Value, json};
use texcraft_engine::find::{MAX_MATCHES, Query};
use texcraft_engine::pdf_find::Finder;

use crate::find_bar::{match_case_tip, toggle, toggle_with_tip};
use crate::pdf_search::{Hit, Reply, Request, Search};
use crate::pdf_view::PdfView;
use crate::theme::Tokens;
use crate::{App, widgets};

const FIND_ID: &str = "texcraft-pdf-find-field";

/// The match the bar was at when a new PDF came, to go on from it there.
#[derive(Clone, Copy)]
struct Kept {
    /// Its number among the matches, from 0, and how many there were.
    number: usize,
    total: usize,
    page: usize,
    /// The top left of its first box.
    at: [f32; 2],
}

#[derive(Default)]
pub(crate) struct PdfFind {
    query: Query,
    search: Option<Search>,
    /// What was last searched: the PDF's generation and the query.
    asked: Option<(u64, Query)>,
    /// The last search's number; the replies to those before it are dropped.
    id: u64,
    /// The matches found so far, by page.
    hits: BTreeMap<usize, Vec<Hit>>,
    total: usize,
    /// Every page was searched, or as many matches found as are listed.
    done: bool,
    /// Pages whose text could not be read.
    unread: usize,
    error: Option<String>,
    /// The current match: its page, and which one it is there.
    current: Option<(usize, usize)>,
    /// The page to find from as one types, and the one the bar last went to: the view elsewhere
    /// than there, the user moved.
    origin: usize,
    went: Option<usize>,
    /// Go to the first match once it is found.
    go_to_first: bool,
    kept: Option<Kept>,
    /// Give the keyboard to the field and select its text, next frame.
    focus: bool,
    /// The control of the bar that has the keyboard.
    focused: Option<egui::Id>,
    /// What screen readers were last told, and whether to say it aloud: not while a search goes
    /// on, nor when a build changes the count.
    said: String,
    quiet: bool,
}

impl PdfFind {
    /// What the bar shows, for `ui.inspect`.
    pub fn inspect(&self) -> Value {
        json!({
            "pattern": self.query.pattern, "regex": self.query.regex, "case": self.query.case, "word": self.query.word,
            "count": self.total, "current": self.number().map(|n| n + 1), "page": self.current.map(|c| c.0 + 1),
            "searching": !self.done, "error": self.error,
        })
    }

    /// The current match's number among those found, from 0.
    fn number(&self) -> Option<usize> {
        let (page, k) = self.current?;
        Some(self.hits.range(..page).map(|(_, hits)| hits.len()).sum::<usize>() + k)
    }

    /// Match `number`, from 0: its page, and which one it is there.
    fn nth(&self, mut number: usize) -> Option<(usize, usize)> {
        for (page, hits) in &self.hits {
            if number < hits.len() {
                return Some((*page, number));
            }
            number -= hits.len();
        }
        None
    }

    /// Searches again when the PDF or the query changed, and takes what was found.
    fn update(&mut self, ctx: &egui::Context, pdf: &mut PdfView) {
        let Some((doc, generation)) = pdf.document() else { return };
        if self.asked.as_ref().is_none_or(|(g, q)| *g != generation || *q != self.query) {
            let rebuilt = self.asked.as_ref().is_some_and(|(g, q)| *g != generation && *q == self.query);
            if rebuilt {
                self.keep();
            } else {
                self.kept = None;
                self.go_to_first = true;
                if self.went != Some(pdf.page) {
                    self.origin = pdf.page;
                }
            }
            self.quiet = rebuilt;
            self.asked = Some((generation, self.query.clone()));
            self.id += 1;
            self.hits.clear();
            (self.total, self.unread, self.current, self.error) = (0, 0, None, None);
            // Nothing to find is not an error.
            let finder = (!self.query.pattern.is_empty()).then(|| Finder::new(&self.query));
            self.done = !matches!(finder, Some(Ok(_)));
            match finder {
                None => {}
                Some(Err(e)) => self.error = Some(e),
                Some(Ok(finder)) => {
                    let from = if rebuilt { pdf.page } else { self.origin };
                    let request = Request { id: self.id, generation, doc: doc.clone(), finder, from };
                    self.search = self.search.take().or_else(|| Search::new(ctx));
                    if !self.search.as_mut().is_some_and(|s| s.start(request)) {
                        self.failed();
                    }
                }
            }
        }
        let (replies, running) = self.search.as_mut().map_or((Vec::new(), true), |s| s.poll(ctx));
        for reply in replies {
            match reply {
                Reply::Page { id, page, hits } if id == self.id => {
                    self.total += hits.len();
                    let first = hits.first().and_then(|h| h.first()).copied();
                    self.hits.insert(page, hits);
                    // The pages come from the origin on: the first with a match has the first one.
                    if std::mem::take(&mut self.go_to_first)
                        && let Some(place) = first
                    {
                        self.go_to(pdf, (page, 0), place);
                    }
                }
                Reply::Done { id, unread } if id == self.id => {
                    (self.done, self.unread) = (true, unread);
                    if let Some(kept) = self.kept.take() {
                        self.current = self.again(&kept);
                    }
                }
                _ => {}
            }
        }
        if !running && !self.done {
            self.failed();
        }
    }

    /// The search ended by accident: said, and the next one starts afresh.
    fn failed(&mut self) {
        self.search = None;
        self.done = true;
        self.error = Some(tl!("The PDF's text could not be searched.").to_owned());
    }

    /// Remembers the current match, for the PDF that takes this one's place.
    fn keep(&mut self) {
        if let (Some((page, k)), Some(number)) = (self.current, self.number())
            && let Some([left, top, ..]) = self.hits.get(&page).and_then(|h| h.get(k)?.first())
        {
            self.kept = Some(Kept { number, total: self.total, page, at: [*left, *top] });
        }
    }

    /// The match to go on from in a new PDF: the same one when there are as many, however the
    /// pages moved; else the nearest on its page, or the first after it.
    fn again(&self, kept: &Kept) -> Option<(usize, usize)> {
        if self.total == kept.total {
            return self.nth(kept.number);
        }
        let away = |hit: &Hit| hit.first().map_or(f32::INFINITY, |b| (b[0] - kept.at[0]).hypot(b[1] - kept.at[1]));
        if let Some(hits) = self.hits.get(&kept.page) {
            return hits.iter().enumerate().min_by(|a, b| away(a.1).total_cmp(&away(b.1))).map(|(k, _)| (kept.page, k));
        }
        self.hits.range(kept.page..).next().or_else(|| self.hits.last_key_value()).map(|(page, _)| (*page, 0))
    }

    /// Goes to the next match, or the previous one, round the ends; from the page in view when
    /// none is current. Whether there is one.
    fn step(&mut self, pdf: &mut PdfView, forward: bool) -> bool {
        let to = match (self.number(), forward) {
            _ if self.total == 0 => None,
            (Some(n), true) => self.nth((n + 1) % self.total),
            (Some(n), false) => self.nth((n + self.total - 1) % self.total),
            (None, true) => self.hits.range(pdf.page..).next().or_else(|| self.hits.first_key_value()).map(|(page, _)| (*page, 0)),
            (None, false) => {
                let before = self.hits.range(..=pdf.page).next_back().or_else(|| self.hits.last_key_value());
                before.map(|(page, hits)| (*page, hits.len().saturating_sub(1)))
            }
        };
        let Some((page, k)) = to else { return false };
        let Some(place) = self.hits.get(&page).and_then(|h| h.get(k)?.first()).copied() else { return false };
        (self.kept, self.go_to_first, self.quiet) = (None, false, false);
        self.go_to(pdf, (page, k), place);
        true
    }

    fn go_to(&mut self, pdf: &mut PdfView, to: (usize, usize), place: [f32; 4]) {
        self.current = Some(to);
        pdf.go_to_match(to.0, place);
        self.went = Some(pdf.page);
    }

    fn count_text(&self) -> String {
        if let Some(e) = &self.error {
            return crate::i18n::msg(e);
        }
        let mut text = match (self.number(), self.total) {
            _ if self.query.pattern.is_empty() => return String::new(),
            (_, 0) if !self.done => return tl!("Searching…").to_owned(),
            (_, 0) => tl!("No results").to_owned(),
            (Some(i), n) => {
                let page = self.current.map_or(0, |c| c.0) + 1;
                let text = if n >= MAX_MATCHES { tl!("{i} of {n}+ · page {page}") } else { tl!("{i} of {n} · page {page}") };
                text.replace("{i}", &(i + 1).to_string()).replace("{n}", &n.to_string()).replace("{page}", &page.to_string())
            }
            (None, n) => crate::i18n::trn(n, "{n} result", "{n} results"),
        };
        if self.unread > 0 {
            text.push_str(" · ");
            text.push_str(&crate::i18n::trn(self.unread, "{n} page could not be read", "{n} pages could not be read"));
        }
        text
    }

    /// Marks the matches on page `i`, drawn at `page` with `zoom` points on screen to a PDF point:
    /// each line of a match filled, the current one's framed as well.
    pub fn paint(&self, ui: &egui::Ui, t: &Tokens, i: usize, page: egui::Rect, zoom: f32) {
        let clip = ui.clip_rect();
        for (k, hit) in self.hits.get(&i).into_iter().flatten().enumerate() {
            let current = self.current == Some((i, k));
            for [l, top, r, b] in hit {
                let area = egui::Rect::from_min_max(page.min + vec2(*l, *top) * zoom, page.min + vec2(*r, *b) * zoom);
                if !clip.intersects(area) {
                    continue;
                }
                ui.painter().rect_filled(area, 2.0, t.search_match);
                if current {
                    // No thicker than small text can take without its neighbours hidden.
                    let width = (0.1 * area.width().min(area.height())).clamp(1.0, 2.0);
                    ui.painter().rect_stroke(area, 2.0, egui::Stroke::new(width, t.page_mark), egui::StrokeKind::Outside);
                }
            }
        }
    }
}

/// Whether a page of the PDF or its find bar has the keyboard: Find is then the PDF's.
pub(crate) fn has_keyboard(app: &App) -> bool {
    let focused = app.ctx.memory(egui::Memory::focused);
    let in_bar = app.pdf.find.as_ref().is_some_and(|f| f.focused.is_some() && f.focused == focused);
    app.pdf.has_pdf() && (in_bar || app.pdf.holds_focus(&app.ctx))
}

/// Whether the PDF's find commands can run now, or why not.
pub(crate) fn enabled(app: &App, id: &str) -> Result<(), String> {
    if !app.pdf.has_pdf() && app.session.pdf().is_none() {
        return Err(tl!("There is no PDF to search yet: compile the project first.").to_owned());
    }
    if id != "view.find_in_pdf" && app.pdf.find.as_ref().is_none_or(|f| f.query.pattern.is_empty()) {
        return Err(tl!("Choose what to find first, with Find in the PDF.").to_owned());
    }
    Ok(())
}

/// Runs `view.find_in_pdf`, `.next` or `.previous`.
pub(crate) fn command(app: &mut App, id: &str, params: &Value) {
    if let Err(reason) = enabled(app, id) {
        app.view.status = Some((reason, true));
        return;
    }
    crate::preview::sync(app);
    crate::preview::reveal(app);
    app.view.logs = false;
    app.ctx.request_repaint();
    if id != "view.find_in_pdf" {
        let Some(mut find) = app.pdf.find.take() else { return };
        if !find.step(&mut app.pdf, id == "view.find_in_pdf.next") {
            app.view.status = Some((find.count_text(), true));
        }
        app.pdf.find = Some(find);
        return;
    }
    let mut find = app.pdf.find.take().unwrap_or_default();
    match params.get("pattern").and_then(Value::as_str) {
        Some(pattern) => {
            let flag = |name: &str| params.get(name).and_then(Value::as_bool).unwrap_or(false);
            find.query = Query { pattern: pattern.to_owned(), regex: flag("regex"), case: flag("case"), word: flag("word") };
        }
        // The text selected in the PDF, when it is on one line.
        None => {
            if let Some(text) = app.pdf.selected_text().filter(|s| !s.trim().is_empty() && !s.contains('\n')) {
                find.query.pattern = if find.query.regex { texcraft_engine::find::escape(&text) } else { text };
            }
        }
    }
    find.focus = true;
    app.pdf.find = Some(find);
}

/// Match Case, Regular Expression and Whole Word.
fn toggles(ui: &mut egui::Ui, t: &Tokens, query: &mut Query) {
    if toggle_with_tip(ui, t, "Aa", tl!("Match Case"), match_case_tip(), query.case) {
        query.case = !query.case;
    }
    if toggle(ui, t, ".*", tl!("Regular Expression"), query.regex) {
        query.regex = !query.regex;
    }
    if toggle(ui, t, "W", tl!("Whole Word"), query.word) {
        query.word = !query.word;
    }
}

/// The count and the current match's page, or the error, said to screen readers once a search ends.
fn count(ui: &mut egui::Ui, t: &Tokens, find: &mut PdfFind) {
    let shown = find.count_text();
    if find.done {
        find.said.clone_from(&shown);
    }
    let failed = find.error.is_some();
    let text = egui::Label::new(RichText::new(shown).font(t.small()).color(if failed { t.error } else { t.text_muted }));
    let label = ui.add(if failed { text.wrap() } else { text.truncate() });
    crate::status::announce(ui, &label, &find.said);
    if find.quiet {
        ui.ctx().accesskit_node_builder(label.id, |node| node.set_live(egui::accesskit::Live::Off));
    }
}

/// The bar, when it is open and there is a PDF, above its pages.
pub(crate) fn show(app: &mut App, ui: &mut egui::Ui) {
    if !app.pdf.has_pdf() {
        return;
    }
    let Some(mut find) = app.pdf.find.take() else { return };
    let t = app.tokens;
    let (enter, escape, shift) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape), i.modifiers.shift));
    let focused = ui.memory(egui::Memory::focused);
    // Escape takes the keyboard from the control that has it before the frame sees it.
    let mut close = escape && find.focused.is_some() && focused.is_none();
    let mut step = None;
    if find.focused.is_some() && find.focused == focused || app.pdf.holds_focus(ui.ctx()) {
        // Shift first: a key without it is also taken with it.
        for (mods, forward) in [(egui::Modifiers::SHIFT, false), (egui::Modifiers::NONE, true)] {
            if ui.input_mut(|i| i.consume_key(mods, egui::Key::F3)) {
                step = Some(forward);
            }
        }
    }
    // The field takes what the toggles, the buttons and the count leave; narrow, the toggles take
    // a row of their own.
    let visible = ui.available_width().min(ui.clip_rect().right() - ui.cursor().left());
    let narrow = visible < 520.0;
    let field_width = (visible - 20.0 - if narrow { 220.0 } else { 360.0 }).clamp(90.0, 360.0);
    let bar = egui::Frame::new().fill(t.raised).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.set_width(visible - 20.0);
        ui.spacing_mut().item_spacing = vec2(t.unit * 1.5, t.unit * 1.5);
        ui.horizontal(|ui| {
            let id = egui::Id::unique(FIND_ID);
            let output = egui::TextEdit::singleline(&mut find.query.pattern)
                .id(id)
                .hint_text(tl!("Find in the PDF"))
                .desired_width(field_width)
                .font(t.code_font())
                .show(ui);
            let r = output.response.response.clone();
            let _ = r.clone().accessible_name(tl!("Find in the PDF"));
            if std::mem::take(&mut find.focus) {
                r.request_focus();
                let end = egui::text::CCursor::new(find.query.pattern.chars().count());
                let mut state = output.state.clone();
                state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
                state.store(ui.ctx(), id);
            }
            if r.lost_focus() && enter {
                step = Some(!shift);
                r.request_focus();
            }
            if !narrow {
                toggles(ui, &t, &mut find.query);
            }
            find.update(ui.ctx(), &mut app.pdf);
            let any = find.total > 0;
            for (icon, name, forward) in [("chevron-up", tl!("Previous Match"), false), ("chevron-down", tl!("Next Match"), true)] {
                if widgets::icon_button(ui, &t, icon, name, any).clicked() {
                    step = Some(forward);
                }
            }
            close |= widgets::icon_button(ui, &t, "x", tl!("Close Find"), true).clicked();
            if let Some(forward) = step {
                find.step(&mut app.pdf, forward);
            }
            if find.error.is_none() {
                count(ui, &t, &mut find);
            }
        });
        if narrow {
            ui.horizontal(|ui| toggles(ui, &t, &mut find.query));
        }
        // Why it cannot be searched, in full.
        if find.error.is_some() {
            count(ui, &t, &mut find);
        }
    });
    widgets::hairline(ui, &t);
    let focused = ui.memory(egui::Memory::focused);
    find.focused = focused.filter(|id| ui.ctx().read_response(*id).is_some_and(|r| bar.response.rect.contains_rect(r.rect)));
    if close {
        app.pdf.take_keyboard();
    } else {
        app.pdf.find = Some(find);
    }
}
