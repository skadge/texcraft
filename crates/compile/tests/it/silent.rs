//! A failed build without an error message says which step failed (#112).

use texcraft_compile::{Outcome, SilentFailure, Status};

fn failed(log: &str) -> Outcome {
    Outcome { status: Status::Failed, log: log.to_owned(), ..Outcome::unavailable(1, "") }
}

#[test]
fn a_failure_without_an_error_says_which_step_failed() {
    assert_eq!(failed("").silent_failure(), Some(SilentFailure::NoLog));
    // TeX breaks the log's lines at 79 characters, also in the line that names the PDF.
    let wrote = "This is retex\n(./main.tex)\nOutput written on /a/long/folder/.retex/worker-ma\nin/main.pdf (1 page, 12268 bytes).\n";
    assert_eq!(failed(wrote).silent_failure(), Some(SilentFailure::PdfNotReceived));
    assert_eq!(failed("This is retex\n(./main.tex)\nNo pages of output.\n").silent_failure(), Some(SilentFailure::NoPdf));
    assert!(failed("x\n\nNo pages of output.\n\n").log_tail(1) == ["No pages of output."], "the tail skips blank lines");
}

#[test]
fn a_failure_with_an_error_or_a_build_is_not_silent() {
    let mut with_error = failed("");
    with_error.diagnostics.push(texcraft_compile::Diagnostic {
        severity: texcraft_compile::Severity::Error,
        message: "Undefined control sequence".to_owned(),
        origin: None,
        file: None,
        line: None,
        column: None,
        end_column: None,
        help: Vec::new(),
        fixes: Vec::new(),
        noticed: None,
        category: None,
    });
    assert_eq!(with_error.silent_failure(), None);
    assert_eq!(Outcome { status: Status::Built, ..failed("") }.silent_failure(), None);
}
