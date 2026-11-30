//! Every check of a print or accessible build and its result, grouped by what it is about: the
//! Pre-flight Checks dialog's list and `pdf.checks`'s answer.
//!
//! retex gives a print build the rules of the PDF/X standard each with its problems (none: met),
//! and the print checks' findings only (`Outputs::print_checks`); the list of its print checks is
//! [`PRINT_CHECKS`], retex's own (`retex_pdfx::check::Kind::ALL`, its titles checked against it
//! in the tests). An accessible build gives its findings only: [`ACCESSIBILITY_CHECKS`] are the
//! checks retex's manual lists (Accessible PDF), told apart by their messages. A finding no row
//! knows has a row of its own ("Other …"), so none is left out.

use crate::{Diagnostic, Outcome, Output, PdfX, Severity};

/// A check's result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Passed,
    /// Something to know, nothing to fix.
    Note,
    Warning,
    Failed,
    /// Not run: what it needs is missing (no PDF/X was written, the PDF is not tagged).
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
    /// `fonts`, `low-resolution`, `title`: retex's id for a print check.
    pub id: String,
    /// What it checks, in plain words.
    pub name: String,
    /// What passes, as retex words it ("images of 150 ppi or more").
    pub rule: String,
    pub status: CheckStatus,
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

/// A rule of the PDF/X standard as retex 2.8 titles it (`retex_pdfx::Rule::title`), for PDF/X-4
/// and PDF/X-1a: its id, its name in plain words, its category.
struct Rule {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    x4: &'static str,
    x1a: &'static str,
}

const RULES: &[Rule] = &[
    Rule {
        id: "file",
        name: "File structure",
        category: "structure",
        x4: "file: not encrypted, an /ID, PDF 1.6 at most",
        x1a: "file: not encrypted, an /ID, PDF 1.4 at most, no object streams",
    },
    Rule {
        id: "identification",
        name: "Identification as PDF/X",
        category: "structure",
        x4: "identification: PDF/X version, title, Trapped, XMP",
        x1a: "identification: PDF/X version, title, Trapped, XMP",
    },
    Rule {
        id: "output-intent",
        name: "Printing condition (output intent)",
        category: "structure",
        x4: "output intent with its ICC profile",
        x1a: "output intent with its ICC profile",
    },
    Rule {
        id: "page-boxes",
        name: "Page boxes",
        category: "page-boxes",
        x4: "page boxes: a TrimBox, inside the BleedBox and MediaBox",
        x1a: "page boxes: a TrimBox, inside the BleedBox and MediaBox",
    },
    Rule { id: "fonts", name: "Fonts embedded", category: "fonts", x4: "fonts embedded", x1a: "fonts embedded" },
    Rule {
        id: "colour",
        name: "Colour spaces",
        category: "colour",
        x4: "colour: device RGB has an ICC profile",
        x1a: "colour: CMYK, gray and spot colours only",
    },
    Rule { id: "transparency", name: "Transparency", category: "transparency", x4: "transparency (allowed)", x1a: "no transparency" },
    Rule {
        id: "images",
        name: "Image compression and depth",
        category: "colour",
        x4: "images: no LZW",
        x1a: "images: no JPEG 2000, no 16-bit, no LZW",
    },
    Rule {
        id: "layers",
        name: "Layers",
        category: "transparency",
        x4: "layers: each configuration named, no AS",
        x1a: "no layers (optional content)",
    },
    Rule {
        id: "interactive",
        name: "Interactive content",
        category: "interactive",
        x4: "no forms, actions, JavaScript or annotations on the page",
        x1a: "no forms, actions, JavaScript or annotations on the page",
    },
    Rule {
        id: "device-dependent",
        name: "PostScript and transfer functions",
        category: "interactive",
        x4: "no PostScript or transfer functions",
        x1a: "no PostScript or transfer functions",
    },
];

/// A print check of retex 2.8 (`retex_pdfx::check::Kind`, in `Kind::ALL`'s order): its id (the
/// `kind` of its findings), its name in plain words, its category, and its title with its limit
/// (`Kind::title`).
struct PrintKind {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    title: &'static str,
}

/// retex's print checks, in its order.
const PRINT_CHECKS: &[PrintKind] = &[
    PrintKind { id: "low-resolution", name: "Image resolution", category: "images", title: "images of 150 ppi or more" },
    PrintKind { id: "moderate-resolution", name: "Image resolution for sharp print", category: "images", title: "images of 225 ppi or more" },
    PrintKind { id: "low-resolution-bitmap", name: "One-bit image resolution", category: "images", title: "one-bit images of 550 ppi or more" },
    PrintKind { id: "high-resolution", name: "Images not larger than needed", category: "images", title: "images of 1200 ppi at most" },
    PrintKind { id: "ink-coverage", name: "Total ink", category: "ink", title: "total ink 320% at most" },
    PrintKind {
        id: "rich-black-text",
        name: "Small black text in black ink alone",
        category: "text",
        title: "black text under 12 pt in black ink alone",
    },
    PrintKind { id: "small-white-text", name: "Small white text", category: "text", title: "white text of 8 pt or more" },
    PrintKind { id: "small-text-inks", name: "Small text in one ink", category: "text", title: "text under 8 pt in one ink" },
    PrintKind { id: "white-overprint", name: "White objects set to overprint", category: "overprint", title: "no white object set to overprint" },
    PrintKind { id: "black-text-knockout", name: "Small black text overprints", category: "overprint", title: "black text under 12 pt overprints" },
    PrintKind { id: "black-line-knockout", name: "Thin black lines overprint", category: "overprint", title: "black lines under 2 pt overprint" },
    PrintKind { id: "hairline", name: "Line widths", category: "lines", title: "lines of 0.25 pt or more" },
    PrintKind { id: "registration", name: "Registration colour", category: "ink", title: "no registration colour on the page" },
    PrintKind { id: "near-trim", name: "Safety margin", category: "trim", title: "content 3 mm or more inside the trim" },
    PrintKind { id: "no-bleed", name: "Bleed", category: "trim", title: "art at the edge reaches 3 mm of bleed" },
    PrintKind { id: "bitmap-font", name: "Outline fonts", category: "print-fonts", title: "no bitmap fonts" },
];

/// The categories of a print build, in the dialog's order: (section, id, name).
const PRINT_CATEGORIES: &[(&str, &str, &str)] = &[
    ("standard", "structure", "Identification and structure"),
    ("standard", "page-boxes", "Page boxes"),
    ("standard", "fonts", "Fonts"),
    ("standard", "colour", "Colour spaces and images"),
    ("standard", "transparency", "Transparency and layers"),
    ("standard", "interactive", "Interactive content"),
    ("standard", "other-rules", "Other rules of the standard"),
    ("print", "images", "Image resolution"),
    ("print", "ink", "Total ink and registration colour"),
    ("print", "text", "Small text"),
    ("print", "overprint", "Overprint"),
    ("print", "lines", "Thin lines"),
    ("print", "trim", "Safety margin and bleed"),
    ("print", "print-fonts", "Bitmap fonts"),
    ("print", "other-print", "Other print messages"),
];

/// An accessibility check of retex's (its manual's Accessible PDF): id, name, category, what
/// passes.
struct A11yCheck {
    id: &'static str,
    name: &'static str,
    category: &'static str,
    rule: &'static str,
    /// Checked only in a tagged PDF (retex looks no further in an untagged one).
    needs_tags: bool,
}

const ACCESSIBILITY_CHECKS: &[A11yCheck] = &[
    A11yCheck { id: "tagged", name: "Tagged structure", category: "document", rule: "the PDF is tagged", needs_tags: false },
    A11yCheck { id: "language", name: "Language", category: "document", rule: "the PDF has a language", needs_tags: true },
    A11yCheck { id: "title", name: "Title", category: "document", rule: "the PDF has a title", needs_tags: true },
    A11yCheck { id: "image-alt", name: "Images described", category: "alternative-text", rule: "images have alternative text", needs_tags: true },
    A11yCheck {
        id: "tikz-alt",
        name: "TikZ pictures described",
        category: "alternative-text",
        rule: "TikZ pictures have alternative text",
        needs_tags: true,
    },
    A11yCheck { id: "mathml", name: "Formulas in MathML", category: "formulas", rule: "formulas are tagged with MathML", needs_tags: true },
    A11yCheck { id: "other", name: "Other tagging messages", category: "formulas", rule: "LaTeX's tagging reports nothing else", needs_tags: false },
];

const ACCESSIBILITY_CATEGORIES: &[(&str, &str, &str)] = &[
    ("accessibility", "document", "Structure, title and language"),
    ("accessibility", "alternative-text", "Alternative text"),
    ("accessibility", "formulas", "Formulas and other tagging"),
];

/// Which accessibility check a finding of origin `accessibility` is, by its message (retex's
/// `a11y.rs` and its rewritten tagging messages, `crate::origin`).
fn accessibility_check(message: &str) -> &'static str {
    if message.starts_with("the PDF is not tagged") || message.ends_with("does not support LaTeX's tagging yet") {
        "tagged"
    } else if message.starts_with("the PDF has no language") || message.starts_with("the PDF's language is taken to be") {
        "language"
    } else if message.starts_with("the PDF has no title") {
        "title"
    } else if message.contains("TikZ picture") && message.ends_with("has no alternative text") {
        "tikz-alt"
    } else if message.ends_with("has no alternative text") {
        "image-alt"
    } else if message.contains("without MathML") {
        "mathml"
    } else {
        "other"
    }
}

fn of_diagnostic(i: usize, d: &Diagnostic) -> Finding {
    Finding { message: d.message.clone(), help: d.help.clone(), file: d.file.clone(), line: d.line, page: None, area: None, diagnostic: Some(i) }
}

/// A check whose status follows its worst finding; passed without one.
fn check(id: &str, name: &str, rule: &str, findings: Vec<(Severity, Finding)>) -> Check {
    let status = findings.iter().map(|(s, _)| CheckStatus::of(*s)).max().unwrap_or(CheckStatus::Passed);
    Check { id: id.to_owned(), name: name.to_owned(), rule: rule.to_owned(), status, findings: findings.into_iter().map(|(_, f)| f).collect() }
}

fn categories(table: &[(&'static str, &'static str, &'static str)], mut checks: Vec<(&'static str, Check)>) -> Vec<Category> {
    table
        .iter()
        .filter_map(|&(section, id, name)| {
            let mine: Vec<Check> = checks.extract_if(.., |(c, _)| *c == id).map(|(_, c)| c).collect();
            (!mine.is_empty()).then_some(Category { id, section, name, checks: mine })
        })
        .collect()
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
/// accessibility findings.
pub fn checks(outcome: &Outcome) -> Option<Checks> {
    match (&outcome.preflight, outcome.output) {
        (Some(_), _) => Some(print(outcome)),
        (None, Output::Accessible) => Some(accessible(outcome)),
        (None, _) if outcome.accessibility().next().is_some() => Some(accessible(outcome)),
        (None, _) => None,
    }
}

fn print(outcome: &Outcome) -> Checks {
    let Some(preflight) = &outcome.preflight else { return accessible(outcome) };
    let variant = preflight.standard;
    let written = preflight.pdfx.is_some();
    let mut out: Vec<(&'static str, Check)> = Vec::new();
    // The standard's rules: met, or broken by their problems; none at all when retex could not
    // read the PDF/X (or wrote none).
    for r in RULES {
        let title = if variant == PdfX::X1a { r.x1a } else { r.x4 };
        let found = preflight.rules.iter().find(|x| x.rule == title || x.rule == r.x4 || x.rule == r.x1a);
        let c = match found {
            Some(found) => check(
                r.id,
                r.name,
                &found.rule,
                found.problems.iter().map(|p| (Severity::Error, Finding { message: p.clone(), ..empty() })).collect(),
            ),
            None => {
                Check { id: r.id.to_owned(), name: r.name.to_owned(), rule: title.to_owned(), status: CheckStatus::Unchecked, findings: Vec::new() }
            }
        };
        out.push((r.category, c));
    }
    for extra in preflight.rules.iter().filter(|x| !RULES.iter().any(|r| x.rule == r.x4 || x.rule == r.x1a)) {
        let problems = extra.problems.iter().map(|p| (Severity::Error, Finding { message: p.clone(), ..empty() })).collect();
        out.push(("other-rules", check(&extra.rule, &extra.rule, &extra.rule, problems)));
    }
    // The print checks: each message of origin `print` under the check that placed it, then the
    // places no message names.
    let mut by_kind: Vec<(String, Vec<(Severity, Finding)>)> = Vec::new();
    let mut add = |kind: &str, f: (Severity, Finding)| match by_kind.iter_mut().find(|(k, _)| k == kind) {
        Some((_, list)) => list.push(f),
        None => by_kind.push((kind.to_owned(), vec![f])),
    };
    // The checks a message placed, by their index.
    let mut placed = Vec::new();
    let mut unplaced = Vec::new();
    for (i, d) in outcome.diagnostics.iter().enumerate().filter(|(_, d)| d.origin.as_deref() == Some(crate::PRINT)) {
        let mut f = of_diagnostic(i, d);
        match outcome.place_on_page(d) {
            Some(c) => {
                placed.extend(preflight.checks.iter().position(|x| std::ptr::eq(x, c)));
                f.page = Some(c.page + 1);
                f.area = Some([c.x, c.y, c.width, c.height]);
                add(&c.kind, (d.severity, f));
            }
            None => unplaced.push((d.severity, f)),
        }
    }
    for (_, c) in preflight.checks.iter().enumerate().filter(|(i, _)| !placed.contains(i)) {
        let message = match &c.detail {
            Some(detail) => format!("{}: {detail}", c.title),
            None => c.title.clone(),
        };
        let f = Finding { message, file: c.file.clone(), line: c.line, page: Some(c.page + 1), area: Some([c.x, c.y, c.width, c.height]), ..empty() };
        add(&c.kind, (c.severity, f));
    }
    for k in PRINT_CHECKS {
        let findings = by_kind.iter().position(|(id, _)| id == k.id).map(|i| by_kind.remove(i).1).unwrap_or_default();
        let title = preflight.checks.iter().find(|c| c.kind == k.id).map_or(k.title, |c| c.title.as_str());
        let mut c = check(k.id, k.name, title, findings);
        if !written {
            c.status = CheckStatus::Unchecked;
        }
        out.push((k.category, c));
    }
    // A check of a later retex this list does not know yet, under its own title.
    for (kind, findings) in by_kind {
        let title = preflight.checks.iter().find(|c| c.kind == kind).map_or(kind.clone(), |c| c.title.clone());
        out.push(("other-print", check(&kind, &title, &title, findings)));
    }
    if !unplaced.is_empty() {
        out.push(("other-print", check("other", "Other print messages", "the print checks report nothing else", unplaced)));
    }
    let conversion =
        outcome.diagnostics.iter().enumerate().filter(|(_, d)| d.origin.as_deref() == Some(crate::PDFX)).map(|(i, d)| of_diagnostic(i, d)).collect();
    let categories = categories(PRINT_CATEGORIES, out);
    Checks { output: Output::Print, standard: variant.name(), written, counts: counts(&categories), categories, conversion }
}

fn accessible(outcome: &Outcome) -> Checks {
    let mut found: Vec<(&str, (Severity, Finding))> = Vec::new();
    for (i, d) in outcome.diagnostics.iter().enumerate().filter(|(_, d)| d.is_accessibility()) {
        found.push((accessibility_check(&d.message), (d.severity, of_diagnostic(i, d))));
    }
    let written = outcome.pdf.is_some();
    let untagged = found.iter().any(|(id, (s, _))| *id == "tagged" && *s >= Severity::Warning);
    let out = ACCESSIBILITY_CHECKS
        .iter()
        .map(|a| {
            let mine: Vec<(Severity, Finding)> = found.extract_if(.., |(id, _)| *id == a.id).map(|(_, f)| f).collect();
            let mut c = check(a.id, a.name, a.rule, mine);
            if !written || (untagged && a.needs_tags && c.findings.is_empty()) {
                c.status = CheckStatus::Unchecked;
            }
            (a.category, c)
        })
        .collect();
    let categories = categories(ACCESSIBILITY_CATEGORIES, out);
    Checks { output: Output::Accessible, standard: "PDF/UA-2", written, counts: counts(&categories), categories, conversion: Vec::new() }
}

fn empty() -> Finding {
    Finding { message: String::new(), help: Vec::new(), file: None, line: None, page: None, area: None, diagnostic: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lists are retex's: a release that renames or adds a check shows here, before a user
    /// sees a check listed twice (once as "Other").
    #[cfg(all(not(target_arch = "wasm32"), feature = "retex"))]
    #[test]
    fn the_lists_of_rules_and_print_checks_are_retexs() {
        use retex_pdfx::check::Kind;
        use retex_pdfx::{Rule as R, Variant};
        let titles: Vec<String> = Kind::ALL.iter().map(|k| k.title()).collect();
        let ours: Vec<&str> = PRINT_CHECKS.iter().map(|k| k.title).collect();
        assert_eq!(titles, ours, "retex's print checks changed");
        for (variant, ours) in [(Variant::X4, RULES.iter().map(|r| r.x4).collect::<Vec<_>>()), (Variant::X1a, RULES.iter().map(|r| r.x1a).collect())]
        {
            let theirs: Vec<&str> = R::ALL.iter().map(|r| r.title(variant)).collect();
            assert_eq!(theirs, ours, "retex's rules of {variant:?} changed");
        }
    }
}
