//! retex's `--message-format=json` records (a JSON object per line of its standard output), read
//! into this crate's diagnostics, progress events and outcome. The browser build runs retex's
//! command line in a WebAssembly module and only has these, where the desktop build has the
//! library's own types.

use std::sync::Arc;

use serde_json::Value;

use crate::checks::CheckStatus;
use crate::{
    CheckSection, Diagnostic, DiagnosticFix, Event, Options, Outcome, Output, PdfxRule, Preflight, PrintCheck, ReportedCheck, Severity, Status,
};

/// One line of retex's output, read.
#[derive(Debug, Clone, PartialEq)]
pub enum Record {
    Diagnostic(Diagnostic),
    Event(Event),
    /// A pass ended and pass `n` follows, because these files changed: the PDF of the pass that
    /// ended is a draft worth showing.
    Pass {
        n: u32,
        reason: Option<String>,
    },
    Symbols(Value),
    /// The build is over: pages written.
    Finished {
        pages: u32,
    },
    /// A print check of the PDF/X.
    PrintCheck(PrintCheck),
    /// The PDF/X's rules and their problems.
    Pdfx(Vec<PdfxRule>),
    /// A check of the PDF/X or of the tagged PDF, and its result.
    Check(ReportedCheck),
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn number(v: &Value, key: &str) -> Option<u32> {
    v.get(key).and_then(Value::as_f64).filter(|n| *n >= 0.0).map(|n| n as u32)
}

fn texts(v: &Value, key: &str) -> Vec<String> {
    v.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

/// Where the browser build puts the project's files (crates/compile/src/web_engine.rs).
const PROJECT_ROOT: &str = "/project/";

/// The project path of a file retex names relative to the main document's folder (`../shared/x.tex`
/// too) or under the browser's project folder; other absolute paths (the TeX tree,
/// `/texlive/...`) and paths above the project have none.
pub(crate) fn project_file(file: &str, main_dir: Option<&str>) -> Option<String> {
    let joined = match (file.strip_prefix(PROJECT_ROOT), file.starts_with('/'), main_dir) {
        (Some(inside), _, _) => inside.to_owned(),
        (None, true, _) => return None,
        (None, false, Some(dir)) => format!("{dir}/{file}"),
        (None, false, None) => file.to_owned(),
    };
    let mut parts: Vec<&str> = Vec::new();
    for part in joined.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            p => parts.push(p),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn severity(v: &Value) -> Option<Severity> {
    Some(match v.get("severity")?.as_str()? {
        "error" => Severity::Error,
        "warning" => Severity::Warning,
        "note" => Severity::Note,
        _ => Severity::Hint,
    })
}

fn diagnostic(v: &Value, main_dir: Option<&str>) -> Option<Diagnostic> {
    let severity = severity(v)?;
    let fixes = v
        .get("fixes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(DiagnosticFix {
                column: number(f, "column")?,
                end_column: number(f, "end_column")?,
                replacement: f.get("replacement")?.as_str()?.to_owned(),
                title: text(f, "title"),
            })
        })
        .collect();
    Some(Diagnostic {
        severity,
        origin: text(v, "origin"),
        message: v.get("message")?.as_str()?.to_owned(),
        file: text(v, "file").and_then(|f| project_file(&f, main_dir)),
        line: number(v, "line"),
        column: number(v, "column"),
        end_column: number(v, "end_column"),
        help: texts(v, "help"),
        fixes,
        noticed: None,
        category: text(v, "category"),
    })
}

/// Reads one line of retex's output; `None` for anything that is not a record this crate uses.
/// `main_dir`: the main document's folder in the project, which retex's relative names start
/// from.
pub fn parse(line: &str, main_dir: Option<&str>) -> Option<Record> {
    if !line.starts_with('{') {
        return None;
    }
    let v: Value = serde_json::from_str(line).ok()?;
    match v.get("type")?.as_str()? {
        "diagnostic" => diagnostic(&v, main_dir).map(Record::Diagnostic),
        "progress" => {
            if let Some(total) = number(&v, "fetching") {
                Some(Record::Event(Event::Fetching { done: number(&v, "fetched").unwrap_or(0), total }))
            } else if let Some(name) = text(&v, "file") {
                Some(Record::Event(Event::File { name }))
            } else if let Some(what) = text(&v, "note") {
                Some(Record::Event(Event::Step { what }))
            } else {
                Some(Record::Event(Event::Pages { shipped: number(&v, "pages")?, expected: number(&v, "expected") }))
            }
        }
        "pass" => {
            let names: Vec<String> = texts(&v, "reason").iter().map(|f| f.rsplit('/').next().unwrap_or(f).to_owned()).collect();
            let reason = (!names.is_empty()).then(|| format!("{} changed", names.join(", ")));
            Some(Record::Pass { n: number(&v, "pass")?, reason })
        }
        "package-download" => {
            let bytes = v.get("bytes").and_then(Value::as_f64).filter(|n| *n >= 0.0).unwrap_or(0.0) as u64;
            Some(Record::Event(Event::Package { name: text(&v, "package"), bytes }))
        }
        "symbols" => Some(Record::Symbols(v)),
        "finished" => Some(Record::Finished { pages: number(&v, "pages").unwrap_or(0) }),
        "print_check" => print_check(&v, main_dir).map(Record::PrintCheck),
        "pdfx" => Some(Record::Pdfx(
            v.get("rules")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|r| Some(PdfxRule { rule: text(r, "rule")?, problems: texts(r, "problems") }))
                .collect(),
        )),
        "check" => check(&v, main_dir).map(Record::Check),
        _ => None,
    }
}

/// A `check` record (retex 2.9's `checks.rs`): `section`, `check` (its id), `title`, `status`,
/// `reason`, `findings` (diagnostic objects).
fn check(v: &Value, main_dir: Option<&str>) -> Option<ReportedCheck> {
    let section = match v.get("section")?.as_str()? {
        "standard" => CheckSection::Standard,
        "print" => CheckSection::Print,
        "accessibility" => CheckSection::Accessibility,
        _ => return None,
    };
    let status = match v.get("status")?.as_str()? {
        "passed" => CheckStatus::Passed,
        "note" => CheckStatus::Note,
        "warning" => CheckStatus::Warning,
        "error" => CheckStatus::Failed,
        _ => CheckStatus::Unchecked,
    };
    let findings = v.get("findings").and_then(Value::as_array).into_iter().flatten().filter_map(|f| diagnostic(f, main_dir)).collect();
    Some(ReportedCheck { section, id: text(v, "check")?, title: text(v, "title").unwrap_or_default(), status, reason: text(v, "reason"), findings })
}

/// A `print_check` record (retex's `json.rs`): its page from 1, its area in points.
fn print_check(v: &Value, main_dir: Option<&str>) -> Option<PrintCheck> {
    let area = v.get("area");
    let f = |k: &str| area.and_then(|a| a.get(k)).and_then(Value::as_f64).unwrap_or(0.0) as f32;
    Some(PrintCheck {
        kind: text(v, "kind")?,
        title: text(v, "title").unwrap_or_default(),
        severity: severity(v).unwrap_or(Severity::Note),
        page: number(v, "page")?.saturating_sub(1),
        x: f("x"),
        y: f("y"),
        width: f("width"),
        height: f("height"),
        count: number(v, "count").unwrap_or(0),
        value: v.get("value").and_then(Value::as_f64).unwrap_or(0.0),
        limit: v.get("limit").and_then(Value::as_f64),
        detail: text(v, "detail"),
        file: text(v, "file").and_then(|f| project_file(&f, main_dir)),
        line: number(v, "line"),
        image: text(v, "image"),
    })
}

/// How many of a log's last lines the output shows in place of its path.
const LOG_LINES: usize = 30;

/// retex's lines that send the reader to a log name a path of the engine's file system, which
/// in the browser is the worker's own and nobody can open (`retex: building the pdflatex format
/// failed; see /cache/pdflatex.log`). Returns `output` with each such line saying what it says
/// without the path, followed by the log's last lines as `read` gives them; `None` when there is
/// no such line.
pub fn with_logs(output: &str, read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<String> {
    const SEE: &str = "; see /";
    let mut found = false;
    let mut text = String::with_capacity(output.len());
    for line in output.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        let Some((head, path)) = bare.rsplit_once(SEE).filter(|(h, _)| h.starts_with("retex: ")) else {
            text.push_str(line);
            continue;
        };
        found = true;
        let log = read(&format!("/{}", path.trim())).map(|b| String::from_utf8_lossy(&b).into_owned()).filter(|l| !l.trim().is_empty());
        match log {
            Some(log) => {
                let lines: Vec<&str> = log.lines().collect();
                text.push_str(&format!("{head}; the end of its log:\n"));
                for l in &lines[lines.len().saturating_sub(LOG_LINES)..] {
                    text.push_str("    ");
                    text.push_str(l);
                    text.push('\n');
                }
            }
            None => text.push_str(&format!("{head} (it left no log)\n")),
        }
    }
    found.then_some(text)
}

/// The files a run of retex's command line wrote.
#[derive(Debug, Default)]
pub struct Written {
    pub pdf: Option<Vec<u8>>,
    pub synctex: Option<Vec<u8>>,
    /// A print build's PDF/X.
    pub pdfx: Option<Vec<u8>>,
}

/// The outcome of a run of retex's command line with `options`, from its whole output and the
/// files it wrote.
pub fn outcome(job: u64, output: &str, main_dir: Option<&str>, options: &Options, written: Written, seconds: f64) -> Outcome {
    let Written { pdf, synctex, pdfx } = written;
    let mut diagnostics = Vec::new();
    let mut symbols = None;
    let mut pages = 0;
    let mut log = String::new();
    let mut checks = Vec::new();
    let mut rules = Vec::new();
    let mut reported = Vec::new();
    for line in output.lines() {
        match parse(line, main_dir) {
            Some(Record::Diagnostic(d)) => diagnostics.push(d),
            Some(Record::Symbols(v)) => symbols = Some(v),
            Some(Record::Finished { pages: n }) => pages = n,
            Some(Record::PrintCheck(c)) => checks.push(c),
            Some(Record::Pdfx(r)) => rules = r,
            Some(Record::Check(c)) => reported.push(c),
            Some(_) => {}
            None => {
                log.push_str(line);
                log.push('\n');
            }
        }
    }
    let pdf = pdf.filter(|p| !p.is_empty());
    Outcome {
        job,
        status: if pdf.is_some() { Status::Built } else { Status::Failed },
        pdf: pdf.map(Arc::new),
        diagnostics,
        log,
        seconds,
        pages,
        symbols,
        synctex: synctex.map(Arc::new),
        aux: None,
        nav: None,
        output: options.output,
        preflight: (options.output == Output::Print).then(|| Preflight {
            standard: options.pdfx,
            pdfx: pdfx.filter(|p| !p.is_empty()).map(Arc::new),
            checks,
            rules,
        }),
        checks: reported,
        // The browser's engine follows its package server, not the desktop's setting.
        missing: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Records as retex 2.4.1 writes them (its json.rs and progress.rs).
    const RUN: &str = r#"This is retex
{"type":"progress","pass":1,"pages":0,"file":"/texlive/texmf-dist/tex/latex/base/article.cls"}
{"type":"progress","pass":1,"pages":1,"expected":2}
{"type":"pass","pass":2,"reason":[".retex/doc-6924a2cb/doc.aux"]}
{"type":"diagnostic","severity":"warning","category":"references","message":"undefined reference `x`","origin":null,"file":"./doc.tex","line":3,"column":12,"end_column":13,"source":"Hello","notes":[],"help":["did you mean `a`?"],"fixes":[{"column":12,"end_column":13,"replacement":"a","title":"Use a"}]}
{"type":"diagnostic","severity":"error","message":"File `nope.sty' not found","origin":"LaTeX","file":"/texlive/texmf-dist/tex/latex/base/latex.ltx","line":10,"notes":[],"help":[],"fixes":[]}
{"type":"symbols","files":[]}
{"type":"finished","status":"errors","pages":2,"seconds":0.3}
"#;

    fn pdf(bytes: &[u8]) -> Written {
        Written { pdf: Some(bytes.to_vec()), ..Written::default() }
    }

    #[test]
    fn a_run_s_records_become_its_outcome() {
        let o = outcome(7, RUN, Some("paper"), &Options::default(), pdf(b"%PDF"), 1.0);
        assert_eq!(o.status, Status::Built);
        assert_eq!((o.errors(), o.warnings(), o.pages), (1, 1, 2));
        let w = &o.diagnostics[0];
        assert_eq!(w.file.as_deref(), Some("paper/doc.tex"), "relative to the main document's folder");
        assert_eq!((w.line, w.column, w.end_column), (Some(3), Some(12), Some(13)));
        assert_eq!(w.fixes[0].replacement, "a");
        assert_eq!((w.category.as_deref(), o.diagnostics[1].category.as_deref()), (Some("references"), None));
        assert_eq!(o.diagnostics[1].file, None, "a file of the TeX tree is not in the project");
        assert!(o.symbols.is_some());
        assert!(o.log.contains("This is retex") && !o.log.contains("\"type\""), "the log keeps the text, not the records");
    }

    // A print build's records, as retex 2.9.0 writes them (`-output-format=pdf,pdf-x4`): two of
    // its checks among the others.
    const PRINT: &str = r#"{"type":"pdfx","file":"doc.pdf-x4.pdf","variant":"PDF/X-4","rules":[{"rule":"fonts embedded","problems":[]},{"rule":"output intent with its ICC profile","problems":["no output intent"]}],"checked":true}
{"type":"print_check","kind":"low-resolution","title":"images of 150 ppi or more","severity":"warning","page":2,"area":{"x":148.71,"y":135.87,"width":226.96,"height":226.96},"count":1,"value":5.076,"limit":150,"detail":null,"file":"./doc.tex","line":6,"image":"low.png"}
{"type":"diagnostic","severity":"warning","message":"page 2: image low.png prints at 5 ppi, below 150 ppi","origin":"print","file":"doc.tex","line":6,"column":null,"end_column":null,"source":null,"notes":[],"help":["use a larger image"],"fixes":[]}
{"type":"diagnostic","severity":"warning","message":"image `low.png` has no alternative text","origin":"accessibility","file":"doc.tex","line":6,"column":null,"end_column":null,"source":null,"notes":[],"help":[],"fixes":[]}
{"type":"check","section":"standard","check":"output-intent","title":"output intent with its ICC profile","status":"error","reason":null,"findings":[{"type":"diagnostic","severity":"error","message":"not a PDF/X-4: no output intent","origin":"PDF/X","file":"doc.pdf-x4.pdf","line":null,"column":null,"end_column":null,"source":null,"notes":[],"help":[],"fixes":[]}]}
{"type":"check","section":"print","check":"low-resolution","title":"images of 150 ppi or more","status":"warning","reason":null,"findings":[{"type":"diagnostic","severity":"warning","message":"page 2: image low.png prints at 5 ppi, below 150 ppi","origin":"print","file":"doc.tex","line":6,"column":null,"end_column":null,"source":null,"notes":[],"help":["use a larger image"],"fixes":[]}]}
{"type":"check","section":"print","check":"hairline","title":"lines of 0.25 pt or more","status":"passed","reason":null,"findings":[]}
{"type":"finished","status":"ok","output":"doc.pdf","pages":2,"also_output":"doc.pdf-x4.pdf","seconds":0.5}
"#;

    #[test]
    fn a_print_run_s_checks_are_placed_on_the_page_and_in_the_source() {
        let options = Options { output: Output::Print, ..Options::default() };
        let written = Written { pdfx: Some(b"%PDF-x".to_vec()), ..pdf(b"%PDF") };
        let o = outcome(1, PRINT, Some("paper"), &options, written, 0.0);
        let preflight = o.preflight.as_ref().expect("a print build has its preflight");
        let check = &preflight.checks[0];
        assert_eq!((check.page, check.file.as_deref(), check.line), (1, Some("paper/doc.tex"), Some(6)), "pages from 0, files in the project");
        assert_eq!(preflight.rules[1].problems, ["no output intent"]);
        assert_eq!(o.place_on_page(&o.diagnostics[0]), Some(check));
        assert_eq!(o.print_problems(), Some(1));
        assert!(o.place_on_page(&o.diagnostics[1]).is_none());
        // The checks' list, as the dialog shows it: retex's statuses, the finding placed.
        let list = crate::checks::checks(&o).expect("a print build has checks");
        let all: Vec<_> = list.categories.iter().flat_map(|c| &c.checks).collect();
        let low = all.iter().find(|c| c.id == "low-resolution").expect("the image check");
        let f = &low.findings[0];
        assert_eq!((low.status, f.file.as_deref(), f.line, f.page), (CheckStatus::Warning, Some("paper/doc.tex"), Some(6), Some(2)));
        assert_eq!(f.diagnostic, Some(0), "the finding is not the build's message");
        let intent = all.iter().find(|c| c.id == "output-intent").expect("the output intent rule");
        assert_eq!((intent.status, intent.findings[0].file.as_ref()), (CheckStatus::Failed, None), "a rule's finding is in the PDF/X");
        assert!(all.iter().any(|c| c.id == "hairline" && c.status == CheckStatus::Passed));
        assert!(list.conversion.is_empty(), "a rule's finding is also the conversion's: {:?}", list.conversion);
        let screen = outcome(1, PRINT, None, &Options::default(), pdf(b"%PDF"), 0.0);
        assert!(screen.preflight.is_none(), "a screen build has no preflight");
    }

    #[test]
    fn a_check_that_did_not_run_says_why() {
        let run = r#"{"type":"check","section":"accessibility","check":"tagged","title":"the PDF is tagged","status":"error","reason":null,"findings":[{"type":"diagnostic","severity":"error","message":"the PDF is not tagged","origin":"accessibility","file":null,"line":null,"notes":[],"help":[],"fixes":[]}]}
{"type":"check","section":"accessibility","check":"title","title":"the PDF has a title","status":"not-run","reason":"the PDF is not tagged","findings":[]}
"#;
        let options = Options { output: Output::Accessible, ..Options::default() };
        let list = crate::checks::checks(&outcome(1, run, None, &options, pdf(b"%PDF"), 0.0)).expect("an accessible build has checks");
        let all: Vec<_> = list.categories.iter().flat_map(|c| &c.checks).collect();
        let title = all.iter().find(|c| c.id == "title").expect("the title check");
        assert_eq!((title.status, title.reason.as_deref()), (CheckStatus::Unchecked, Some("the PDF is not tagged")));
        assert_eq!((list.counts.unchecked, list.counts.failed, list.counts.passed), (1, 1, 0));
    }

    #[test]
    fn a_print_message_without_a_line_is_placed_by_its_pages() {
        let options = Options { output: Output::Print, ..Options::default() };
        let line = |page: u32, message: &str| {
            format!(
                "{{\"type\":\"print_check\",\"kind\":\"no-bleed\",\"page\":{page},\"area\":{{\"x\":1,\"y\":1,\"width\":1,\"height\":1}}}}\n{{\"type\":\"diagnostic\",\"severity\":\"warning\",\"message\":\"{message}\",\"origin\":\"print\"}}\n"
            )
        };
        for (page, message, placed) in [(3, "pages 2–4: art stops short", true), (5, "pages 2, 5 and 7: art", true), (6, "pages 2–4: art", false)]
        {
            let o = outcome(1, &line(page, message), None, &options, pdf(b"%PDF"), 0.0);
            assert_eq!(o.place_on_page(&o.diagnostics[0]).is_some(), placed, "{message} on page {page}");
        }
        // A print build that wrote no PDF/X has that problem too.
        assert_eq!(outcome(1, "", None, &options, pdf(b"%PDF"), 0.0).print_problems(), Some(1));
    }

    #[test]
    fn files_outside_the_main_folder_keep_their_project_path() {
        assert_eq!(project_file("../shared/macros.tex", Some("paper")).as_deref(), Some("shared/macros.tex"));
        assert_eq!(project_file("./doc.tex", Some("paper")).as_deref(), Some("paper/doc.tex"));
        assert_eq!(project_file("/project/shared/macros.tex", Some("paper")).as_deref(), Some("shared/macros.tex"));
        assert_eq!(project_file("../../outside.tex", Some("paper")), None, "above the project");
        assert_eq!(project_file("/texlive/texmf-dist/tex/latex/base/article.cls", None), None);
    }

    #[test]
    fn no_pdf_is_a_failed_build() {
        assert_eq!(outcome(1, RUN, None, &Options::default(), Written::default(), 0.0).status, Status::Failed);
        assert_eq!(outcome(1, RUN, None, &Options::default(), pdf(b""), 0.0).status, Status::Failed);
    }

    #[test]
    fn a_package_download_is_progress_and_not_the_log() {
        let run = "{\"type\":\"package-download\",\"package\":\"epigraph\",\"year\":2026,\"bytes\":4321,\"file\":\"epigraph.sty\",\"repository\":\"/tlnet/20261126\"}\n{\"type\":\"package-download\",\"package\":null,\"year\":2026,\"bytes\":0,\"file\":\"texlive.tlpdb\",\"repository\":\"/tlnet/20261126\"}";
        let events: Vec<_> = run.lines().filter_map(|l| parse(l, None)).collect();
        assert_eq!(events[0], Record::Event(Event::Package { name: Some("epigraph".into()), bytes: 4321 }));
        assert_eq!(events[1], Record::Event(Event::Package { name: None, bytes: 0 }), "the database has no package name");
        assert!(outcome(1, run, None, &Options::default(), pdf(b"%PDF"), 0.0).log.is_empty());
    }

    #[test]
    fn progress_says_what_is_read_then_the_pages() {
        let events: Vec<_> = RUN.lines().filter_map(|l| parse(l, None)).collect();
        assert!(matches!(&events[0], Record::Event(Event::File { name }) if name.ends_with("article.cls")));
        assert_eq!(events[1], Record::Event(Event::Pages { shipped: 1, expected: Some(2) }));
        assert_eq!(events[2], Record::Pass { n: 2, reason: Some("doc.aux changed".into()) });
    }

    #[test]
    fn a_log_s_end_is_shown_instead_of_its_path() {
        let log: String = (1..=40).map(|i| format!("log line {i}\n")).collect();
        let output = "This is retex\nretex: building the pdflatex format failed; see /cache/pdflatex.log\n{\"type\":\"finished\"}\n";
        let read = |p: &str| (p == "/cache/pdflatex.log").then(|| log.clone().into_bytes());
        let text = with_logs(output, read).expect("the line is found");
        assert!(!text.contains("/cache/pdflatex.log"), "no path the user cannot open: {text}");
        assert!(text.contains("log line 40") && !text.contains("log line 1\n"), "the log's end, not all of it: {text}");
        assert!(text.starts_with("This is retex\n") && text.ends_with("{\"type\":\"finished\"}\n"), "the other lines kept: {text}");
        let gone = with_logs(output, |_| None).expect("the line is found");
        assert!(!gone.contains("/cache/") && gone.contains("pdflatex format failed"));
        assert_eq!(with_logs("retex: format built in 1.0 s\nretex: x; see the manual\n", read), None);
    }
}
