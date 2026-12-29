//! `pdf.checks`: every check of the last print or accessible build, by category.

use std::sync::Arc;

use serde_json::{Value, json};
use texcraft_compile::checks::CheckStatus;
use texcraft_compile::{Backend, CheckSection, Diagnostic, Job, Outcome, Output, PdfxRule, Preflight, PrintCheck, ReportedCheck, Severity, Status};
use texcraft_engine::Session;

fn diagnostic(severity: Severity, message: &str, origin: &str, line: Option<u32>) -> Diagnostic {
    Diagnostic {
        severity,
        message: message.to_owned(),
        origin: Some(origin.to_owned()),
        file: Some("main.tex".to_owned()),
        line,
        column: None,
        end_column: None,
        help: vec!["use a larger image".to_owned()],
        fixes: Vec::new(),
        noticed: None,
        category: None,
    }
}

/// A check as retex reports it.
fn reported(section: CheckSection, id: &str, status: CheckStatus, findings: Vec<Diagnostic>) -> ReportedCheck {
    let reason = (status == CheckStatus::Unchecked).then(|| "the print checks could not read the file".to_owned());
    ReportedCheck { section, id: id.to_owned(), title: format!("the {id} check"), status, reason, findings }
}

/// A print build whose output intent is missing and whose image is too small, with its print
/// checks run or not (retex could not read its PDF/X); an accessible build without a title and
/// with an image without alternative text.
struct Checked {
    pdfx: bool,
}

impl Backend for Checked {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let base =
            Outcome { status: Status::Built, pdf: Some(Arc::new(b"%PDF".to_vec())), output: job.options.output, ..Outcome::unavailable(job.id, "") };
        match job.options.output {
            Output::Screen => base,
            Output::Accessible => {
                let title =
                    diagnostic(Severity::Error, "the PDF has no title (PDF/UA requires one): readers show the file name", "accessibility", None);
                let image = diagnostic(Severity::Warning, "image `low.png` has no alternative text", "accessibility", Some(6));
                let a11y = CheckSection::Accessibility;
                Outcome {
                    diagnostics: vec![title.clone(), image.clone()],
                    checks: vec![
                        reported(a11y, "tagged", CheckStatus::Passed, Vec::new()),
                        reported(a11y, "language", CheckStatus::Passed, Vec::new()),
                        reported(a11y, "title", CheckStatus::Failed, vec![title]),
                        reported(a11y, "image-alt-text", CheckStatus::Warning, vec![image]),
                    ],
                    ..base
                }
            }
            Output::Print => {
                let check = PrintCheck {
                    kind: "low-resolution".to_owned(),
                    title: "images of 150 ppi or more".to_owned(),
                    severity: Severity::Warning,
                    page: 0,
                    x: 10.0,
                    y: 10.0,
                    width: 100.0,
                    height: 100.0,
                    count: 1,
                    value: 5.0,
                    limit: Some(150.0),
                    detail: None,
                    file: Some("main.tex".to_owned()),
                    line: Some(6),
                    image: Some("low.png".to_owned()),
                };
                let rule =
                    |rule: &str, problems: &[&str]| PdfxRule { rule: rule.to_owned(), problems: problems.iter().map(|p| (*p).to_owned()).collect() };
                let low = diagnostic(Severity::Warning, "page 1: image low.png prints at 5 ppi, below 150 ppi", "print", Some(6));
                let mut intent = diagnostic(Severity::Error, "not a PDF/X-4: no output intent", "PDF/X", None);
                intent.file = Some("main-print.pdf".to_owned());
                let (standard, print) = (CheckSection::Standard, CheckSection::Print);
                let ran = |status: CheckStatus| if self.pdfx { status } else { CheckStatus::Unchecked };
                let checks = vec![
                    reported(standard, "fonts", CheckStatus::Passed, Vec::new()),
                    reported(standard, "output-intent", CheckStatus::Failed, vec![intent]),
                    reported(print, "low-resolution", ran(CheckStatus::Warning), if self.pdfx { vec![low.clone()] } else { Vec::new() }),
                    reported(print, "hairline", ran(CheckStatus::Passed), Vec::new()),
                    reported(print, "a-later-check", ran(CheckStatus::Passed), Vec::new()),
                ];
                Outcome {
                    diagnostics: if self.pdfx { vec![low] } else { Vec::new() },
                    checks,
                    preflight: Some(Preflight {
                        standard: job.options.pdfx,
                        pdfx: Some(Arc::new(b"%PDF-X".to_vec())),
                        checks: if self.pdfx { vec![check] } else { Vec::new() },
                        rules: vec![rule("fonts embedded", &[]), rule("output intent with its ICC profile", &["no output intent"])],
                    }),
                    ..base
                }
            }
        }
    }
}

fn built(pdfx: bool, output: &str) -> Result<Value, String> {
    let mut s = Session::with_backend(Box::new(Checked { pdfx }));
    s.execute("file.write", &json!({"path": "main.tex", "text": "\\documentclass{article}"}))?;
    s.execute("build.options", &json!({"output": output}))?;
    s.execute("build.compile", &json!({"wait": true}))?;
    s.execute("pdf.checks", &json!({}))
}

/// Check `id` of the answer.
fn check<'a>(v: &'a Value, id: &str) -> Option<&'a Value> {
    v["categories"].as_array()?.iter().flat_map(|c| c["checks"].as_array().into_iter().flatten()).find(|c| c["id"] == id)
}

fn all(v: &Value) -> Vec<&Value> {
    v["categories"].as_array().into_iter().flatten().flat_map(|c| c["checks"].as_array().into_iter().flatten()).collect()
}

#[test]
fn a_print_builds_checks_say_what_passed_what_failed_and_where() -> Result<(), String> {
    let v = built(true, "print")?;
    assert_eq!(v["status"], "checked", "{v}");
    assert_eq!(v["standard"], "PDF/X-4");
    assert_eq!(check(&v, "fonts").map(|c| &c["status"]), Some(&json!("passed")), "a rule met is not passed");
    let intent = check(&v, "output-intent").ok_or("no output intent rule")?;
    assert_eq!(intent["status"].as_str(), Some("failed"));
    assert!(intent["findings"][0]["file"].is_null(), "a rule's finding points at a project file: {intent}");
    let low = check(&v, "low-resolution").ok_or("no image resolution check")?;
    let f = &low["findings"][0];
    assert_eq!((low["status"].as_str(), f["line"].as_u64(), f["page"].as_u64()), (Some("warning"), Some(6), Some(1)), "{low}");
    assert!(f["help"][0].is_string(), "the finding says nothing about how to fix it");
    // A print check that found nothing passed; one TeXCraft does not know yet is listed under its
    // section with retex's title; every check is counted once.
    assert_eq!(check(&v, "hairline").map(|c| &c["status"]), Some(&json!("passed")));
    let later = v["categories"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["checks"].as_array().is_some_and(|k| k.iter().any(|k| k["id"] == "a-later-check")));
    assert_eq!(later.map(|c| (&c["section"], &c["id"])), Some((&json!("print"), &json!("other-print"))));
    assert_eq!(check(&v, "a-later-check").map(|c| &c["name"]), Some(&json!("the a-later-check check")));
    let checks = all(&v);
    assert_eq!(v["counts"]["checks"].as_u64(), Some(checks.len() as u64));
    let passed = checks.iter().filter(|c| c["status"] == "passed").count();
    assert_eq!(v["counts"]["passed"].as_u64(), Some(passed as u64));
    Ok(())
}

#[test]
fn print_checks_that_could_not_run_say_so_and_why() -> Result<(), String> {
    let v = built(false, "print")?;
    let hairline = check(&v, "hairline").ok_or("no hairline check")?;
    assert_eq!(hairline["status"], "unchecked", "a check that could not run passed");
    assert_eq!(hairline["reason"], "the print checks could not read the file");
    assert_eq!(v["counts"]["passed"].as_u64(), Some(1), "only the rule retex met passes: {}", v["counts"]);
    assert_eq!(v["counts"]["unchecked"].as_u64(), Some(3));
    Ok(())
}

#[test]
fn an_accessible_builds_checks_and_a_screen_build_without_any() -> Result<(), String> {
    let v = built(true, "accessible")?;
    assert_eq!(v["standard"], "PDF/UA-2");
    assert_eq!(check(&v, "title").map(|c| &c["status"]), Some(&json!("failed")));
    assert_eq!(check(&v, "image-alt-text").map(|c| &c["findings"][0]["line"]), Some(&json!(6)));
    assert_eq!(check(&v, "language").map(|c| &c["status"]), Some(&json!("passed")));
    let screen = built(true, "screen")?;
    assert_eq!(screen["status"], "none", "a screen build has checks: {screen}");
    assert!(screen["reason"].is_string());
    Ok(())
}
