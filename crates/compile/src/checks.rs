//! Every check of a print or accessible build and its result, grouped by what it is about: the
//! Pre-flight Checks dialog's list and `pdf.checks`'s answer.
//!
//! The checks and their results are retex's ([`Outcome::checks`], from retex 2.9's
//! `Outputs::checks` or its `check` records): the rules of the PDF/X standard, the print checks,
//! the accessibility checks, each with its stable id, its status (passed, note, warning, error or
//! not run with the reason) and its findings. retex groups them in three sections only; TeXCraft
//! groups each section's checks by what they are about, by their ids, and names
//! them in plain words. A check of a later retex this list does not know goes under its
//! section's "Other" category with retex's title, and a print or accessibility message that no
//! check claims has a row of its own, so none is left out.

use crate::{CheckSection, Diagnostic, Outcome, Output, ReportedCheck, Severity};

/// A check's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Passed,
    /// Something to know, nothing to fix.
    Note,
    Warning,
    Failed,
    /// Not run: what it needs is missing (the PDF/X could not be read, the PDF is not tagged);
    /// [`Check::reason`] says why.
    Unchecked,
}

impl CheckStatus {
    fn of(severity: Severity) -> CheckStatus {
        match severity {
            Severity::Error => CheckStatus::Failed,
            Severity::Warning => CheckStatus::Warning,
            Severity::Note | Severity::Hint => CheckStatus::Note,
        }
    }

    /// Whether it has something to fix.
    pub fn is_problem(self) -> bool {
        matches!(self, CheckStatus::Warning | CheckStatus::Failed)
    }
}

/// What a check found, at its place when known.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finding {
    pub message: String,
    /// How to fix it, when retex says.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub help: Vec<String>,
    /// The project file and line, from 1.
    pub file: Option<String>,
    pub line: Option<u32>,
    /// The page, from 1.
    pub page: Option<u32>,
    /// The worst object's box on the page, in PDF points from its top left corner: x, y, width,
    /// height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<[f32; 4]>,
    /// The build message it is, its index in the build's messages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<usize>,
}

/// One check and its result.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Check {
    /// retex's stable id: `fonts`, `low-resolution`, `image-alt-text`.
    pub id: String,
    /// What it checks, in plain words.
    pub name: String,
    /// What passes, as retex words it ("images of 150 ppi or more").
    pub rule: String,
    pub status: CheckStatus,
    /// Why it did not run, as retex says ("the PDF is not tagged").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub findings: Vec<Finding>,
}

/// The checks about one thing.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Category {
    pub id: &'static str,
    /// `standard` (the PDF/X standard's rules), `print` (the print checks, after GWG 2022) or
    /// `accessibility` (PDF/UA).
    pub section: &'static str,
    pub name: &'static str,
    pub checks: Vec<Check>,
}

impl Category {
    pub fn count(&self, status: CheckStatus) -> usize {
        self.checks.iter().filter(|c| c.status == status).count()
    }

    /// Whether a check of it has something to fix.
    pub fn has_problems(&self) -> bool {
        self.checks.iter().any(|c| c.status.is_problem())
    }
}

/// How many checks ended how.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Counts {
    pub checks: usize,
    pub passed: usize,
    pub notes: usize,
    pub warnings: usize,
    pub failed: usize,
    pub unchecked: usize,
}

/// Every check of a build.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Checks {
    /// The kind of build: `print` or `accessible`.
    pub output: Output,
    /// The standard checked against: `PDF/X-4`, `PDF/X-1a`, `PDF/UA-2`.
    pub standard: &'static str,
    /// Whether the file checked was written (a print build's PDF/X; an accessible build's PDF).
    pub written: bool,
    pub counts: Counts,
    pub categories: Vec<Category>,
    /// What the PDF/X conversion said (what it changed, why it failed): not checks.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conversion: Vec<Finding>,
}

/// The categories of each section, in the dialog's order: (section, id, name).
const CATEGORIES: &[(CheckSection, &str, &str)] = &[
    (CheckSection::Standard, "structure", "Identification and structure"),
    (CheckSection::Standard, "page-boxes", "Page boxes"),
    (CheckSection::Standard, "fonts", "Fonts"),
    (CheckSection::Standard, "colour", "Colour spaces and images"),
    (CheckSection::Standard, "transparency", "Transparency and layers"),
    (CheckSection::Standard, "interactive", "Interactive content"),
    (CheckSection::Standard, "other-rules", "Other rules of the standard"),
    (CheckSection::Print, "images", "Image resolution"),
    (CheckSection::Print, "ink", "Total ink and registration colour"),
    (CheckSection::Print, "text", "Small text"),
    (CheckSection::Print, "overprint", "Overprint"),
    (CheckSection::Print, "lines", "Thin lines"),
    (CheckSection::Print, "trim", "Safety margin and bleed"),
    (CheckSection::Print, "print-fonts", "Bitmap fonts"),
    (CheckSection::Print, "other-print", "Other print checks"),
    (CheckSection::Accessibility, "document", "Structure, title and language"),
    (CheckSection::Accessibility, "alternative-text", "Alternative text"),
    (CheckSection::Accessibility, "formulas", "Formulas and other tagging"),
    (CheckSection::Accessibility, "other-accessibility", "Other accessibility checks"),
];

/// A check's category and its name in plain words, by retex's id (its manual's lists of the
/// PDF/X rules, print checks and accessibility checks); `None` for an id this list does not know.
fn known(section: CheckSection, id: &str) -> Option<(&'static str, &'static str)> {
    use CheckSection::*;
    Some(match (section, id) {
        (Standard, "file") => ("structure", "File structure"),
        (Standard, "identification") => ("structure", "Identification as PDF/X"),
        (Standard, "output-intent") => ("structure", "Printing condition (output intent)"),
        (Standard, "page-boxes") => ("page-boxes", "Page boxes"),
        (Standard, "fonts") => ("fonts", "Fonts embedded"),
        (Standard, "colour") => ("colour", "Colour spaces"),
        (Standard, "images") => ("colour", "Image compression and depth"),
        (Standard, "transparency") => ("transparency", "Transparency"),
        (Standard, "layers") => ("transparency", "Layers"),
        (Standard, "interactive") => ("interactive", "Interactive content"),
        (Standard, "device-dependent") => ("interactive", "PostScript and transfer functions"),
        (Print, "low-resolution") => ("images", "Image resolution"),
        (Print, "moderate-resolution") => ("images", "Image resolution for sharp print"),
        (Print, "low-resolution-bitmap") => ("images", "One-bit image resolution"),
        (Print, "high-resolution") => ("images", "Images not larger than needed"),
        (Print, "ink-coverage") => ("ink", "Total ink"),
        (Print, "registration") => ("ink", "Registration colour"),
        (Print, "rich-black-text") => ("text", "Small black text in black ink alone"),
        (Print, "small-white-text") => ("text", "Small white text"),
        (Print, "small-text-inks") => ("text", "Small text in one ink"),
        (Print, "white-overprint") => ("overprint", "White objects set to overprint"),
        (Print, "black-text-knockout") => ("overprint", "Small black text overprints"),
        (Print, "black-line-knockout") => ("overprint", "Thin black lines overprint"),
        (Print, "hairline") => ("lines", "Line widths"),
        (Print, "near-trim") => ("trim", "Safety margin"),
        (Print, "no-bleed") => ("trim", "Bleed"),
        (Print, "bitmap-font") => ("print-fonts", "Outline fonts"),
        (Accessibility, "tagged") => ("document", "Tagged structure"),
        (Accessibility, "language") => ("document", "Language"),
        (Accessibility, "title") => ("document", "Title"),
        (Accessibility, "image-alt-text") => ("alternative-text", "Images described"),
        (Accessibility, "tikz-alt-text") => ("alternative-text", "TikZ pictures described"),
        (Accessibility, "mathml") => ("formulas", "Formulas in MathML"),
        (Accessibility, "tagging") => ("formulas", "Other tagging messages"),
        _ => return None,
    })
}

/// The category of a check of `section` this list does not know.
fn other(section: CheckSection) -> &'static str {
    match section {
        CheckSection::Standard => "other-rules",
        CheckSection::Print => "other-print",
        CheckSection::Accessibility => "other-accessibility",
    }
}

/// The build message a finding is, by its index: the first not yet taken that says the same at
/// the same place, or else the same anywhere (a message TeXCraft placed where its environment
/// started).
fn linked(outcome: &Outcome, f: &Diagnostic, taken: &mut Vec<usize>) -> Option<usize> {
    let free = |i: &usize| !taken.contains(i);
    let same = |d: &Diagnostic| d.severity == f.severity && d.message == f.message;
    let all = || outcome.diagnostics.iter().enumerate().filter(|(i, d)| free(i) && same(d));
    let i = all().find(|(_, d)| d.file == f.file && d.line == f.line).or_else(|| all().next()).map(|(i, _)| i)?;
    taken.push(i);
    Some(i)
}

fn finding(i: Option<usize>, d: &Diagnostic) -> Finding {
    Finding { message: d.message.clone(), help: d.help.clone(), file: d.file.clone(), line: d.line, page: None, area: None, diagnostic: i }
}

/// The findings of a check retex reports: each linked to its build message, a print check's
/// placed on the page by its print checks (with those no message names after them).
fn findings(outcome: &Outcome, c: &ReportedCheck, taken: &mut Vec<usize>) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut placed = Vec::new();
    let pages: Vec<&crate::PrintCheck> = match (&outcome.preflight, c.section) {
        (Some(p), CheckSection::Print) => p.checks.iter().filter(|p| p.kind == c.id).collect(),
        _ => Vec::new(),
    };
    for f in &c.findings {
        let i = linked(outcome, f, taken);
        // The build's own message, as TeXCraft placed it; the finding's file when it has none.
        let d = i.and_then(|i| outcome.diagnostics.get(i)).unwrap_or(f);
        let mut found = finding(i, d);
        // A rule of the standard is broken in the PDF/X, not at a place in the project.
        if c.section == CheckSection::Standard {
            found.file = None;
        }
        if let Some(p) = crate::place_among(d, &pages) {
            placed.push(std::ptr::from_ref(p));
            found.page = Some(p.page + 1);
            found.area = Some([p.x, p.y, p.width, p.height]);
        }
        out.push(found);
    }
    for p in pages.into_iter().filter(|p| !placed.contains(&std::ptr::from_ref(*p))) {
        let message = match &p.detail {
            Some(detail) => format!("{}: {detail}", p.title),
            None => p.title.clone(),
        };
        let (page, area) = (Some(p.page + 1), Some([p.x, p.y, p.width, p.height]));
        out.push(Finding { message, help: Vec::new(), file: p.file.clone(), line: p.line, page, area, diagnostic: None });
    }
    out
}

fn counts(categories: &[Category]) -> Counts {
    let all = || categories.iter().flat_map(|c| &c.checks);
    let n = |s: CheckStatus| all().filter(|c| c.status == s).count();
    Counts {
        checks: all().count(),
        passed: n(CheckStatus::Passed),
        notes: n(CheckStatus::Note),
        warnings: n(CheckStatus::Warning),
        failed: n(CheckStatus::Failed),
        unchecked: n(CheckStatus::Unchecked),
    }
}

/// The checks of `outcome`: `None` for a build for the screen (it is not checked) with no
/// accessibility checks.
pub fn checks(outcome: &Outcome) -> Option<Checks> {
    let accessible = outcome.checks.iter().any(|c| c.section == CheckSection::Accessibility) || outcome.accessibility().next().is_some();
    let standard = match (&outcome.preflight, outcome.output) {
        (Some(p), _) => p.standard.name(),
        (None, Output::Accessible) => "PDF/UA-2",
        (None, _) if accessible => "PDF/UA-2",
        (None, _) => return None,
    };
    let print = outcome.preflight.is_some();
    let mut taken = Vec::new();
    let mut out: Vec<(CheckSection, &'static str, Check)> = Vec::new();
    for c in &outcome.checks {
        let (category, name) = known(c.section, &c.id).unwrap_or_else(|| (other(c.section), ""));
        let name = if name.is_empty() { c.title.clone() } else { name.to_owned() };
        let findings = findings(outcome, c, &mut taken);
        let check = Check { id: c.id.clone(), name, rule: c.title.clone(), status: c.status, reason: c.reason.clone(), findings };
        out.push((c.section, category, check));
    }
    // The print and accessibility messages no check claims: a row of their own.
    let left = |section: CheckSection, keep: &dyn Fn(&Diagnostic) -> bool| -> Option<(CheckSection, &'static str, Check)> {
        let mine: Vec<(Severity, Finding)> = outcome
            .diagnostics
            .iter()
            .enumerate()
            .filter(|(i, d)| !taken.contains(i) && keep(d))
            .map(|(i, d)| (d.severity, finding(Some(i), d)))
            .collect();
        let status = mine.iter().map(|(s, _)| CheckStatus::of(*s)).max()?;
        let (id, name, rule) = match section {
            CheckSection::Print => ("other", "Other print messages", "the print checks report nothing else"),
            _ => ("other-messages", "Other accessibility messages", "the accessibility checks report nothing else"),
        };
        let findings = mine.into_iter().map(|(_, f)| f).collect();
        Some((section, other(section), Check { id: id.to_owned(), name: name.to_owned(), rule: rule.to_owned(), status, reason: None, findings }))
    };
    if print {
        out.extend(left(CheckSection::Print, &|d| d.origin.as_deref() == Some(crate::PRINT)));
    }
    if accessible {
        out.extend(left(CheckSection::Accessibility, &|d| d.is_accessibility()));
    }
    // What the PDF/X conversion said that no rule claims: not checks.
    let conversion = outcome
        .diagnostics
        .iter()
        .enumerate()
        .filter(|(i, d)| !taken.contains(i) && d.origin.as_deref() == Some(crate::PDFX))
        .map(|(i, d)| finding(Some(i), d))
        .collect();
    let categories: Vec<Category> = CATEGORIES
        .iter()
        .filter_map(|&(section, id, name)| {
            let mine: Vec<Check> = out.extract_if(.., |(s, c, _)| *s == section && *c == id).map(|(_, _, c)| c).collect();
            let section = match section {
                CheckSection::Standard => "standard",
                CheckSection::Print => "print",
                CheckSection::Accessibility => "accessibility",
            };
            (!mine.is_empty()).then_some(Category { id, section, name, checks: mine })
        })
        .collect();
    let written = match &outcome.preflight {
        Some(p) => p.pdfx.is_some(),
        None => outcome.pdf.is_some(),
    };
    let output = if print { Output::Print } else { Output::Accessible };
    Some(Checks { output, standard, written, counts: counts(&categories), categories, conversion })
}
