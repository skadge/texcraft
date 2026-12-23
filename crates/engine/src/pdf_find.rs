//! Finding in the PDF's text (issue #231): what the PDF preview's find bar and the `pdf.find`
//! command share, so an agent finds what a person does. The matching is [`Query`]'s, over each
//! page's text as it reads ([`PageText`]); a match does not go from one page to the next.

use regex::Regex;
use texcraft_preview::{Found, PageText};

use crate::find::{MAX_MATCHES, Query, has_capital};

/// A query ready to be run on a PDF's pages.
#[derive(Debug, Clone)]
pub struct Finder(Regex);

impl Finder {
    /// `query`, or in words why it cannot be run (nothing to find, a regular expression that is
    /// not one). Text to find literally also matches the quotation marks TeX makes of `'` and `"`.
    pub fn new(query: &Query) -> Result<Self, String> {
        if query.regex || query.pattern.is_empty() {
            // The reason alone, on one line, not the parser's drawing of where it is.
            return query.compile().map(Self).map_err(|e| match e.rsplit_once("\nerror: ") {
                Some((_, reason)) => format!("That is not a valid regular expression: {reason}"),
                None => e,
            });
        }
        let escaped = crate::find::escape(&texcraft_preview::plain(&query.pattern));
        let pattern = escaped.replace('\'', "['\u{2018}\u{2019}]").replace('"', "[\"\u{201c}\u{201d}]");
        Query { pattern, regex: true, case: query.case || has_capital(&query.pattern, false), word: query.word }.compile().map(Self)
    }

    /// What it finds on a page, at most `room` matches; none empty.
    pub fn on_page(&self, page: &PageText, room: usize) -> Vec<Found> {
        let room = room.min(MAX_MATCHES);
        let mut found = page.find(|text| self.0.find_iter(text).map(|m| m.range()).filter(|r| !r.is_empty()).take(room).collect());
        found.truncate(room);
        found
    }
}
