//! A `.bib` file that is not found: biber then makes no bibliography, and every citation is
//! undefined. The message names the file, at the line that asks for it, and the summaries at
//! `\end{document}` are gone.

use serde_json::{Value, json};
use texcraft_compile::{Backend, Diagnostic, Job, Outcome, Severity, Status};
use texcraft_engine::Session;

struct NoDatabase;

impl Backend for NoDatabase {
    fn name(&self) -> String {
        "test".to_owned()
    }
    fn compile(&mut self, job: &Job) -> Outcome {
        let said = |severity, origin: &str, message: &str, line: Option<u32>| Diagnostic {
            severity,
            message: message.to_owned(),
            origin: Some(origin.to_owned()),
            file: line.map(|_| "main.tex".to_owned()),
            line,
            column: None,
            end_column: None,
            help: Vec::new(),
            fixes: Vec::new(),
            noticed: None,
            category: None,
        };
        let diagnostics = vec![
            said(Severity::Warning, "LaTeX", "Citation 'a' on page 1 undefined", Some(6)),
            said(Severity::Warning, "LaTeX", "There were undefined references", Some(7)),
            said(Severity::Warning, "Package biblatex", "Please (re)run Biber on the file: main and rerun LaTeX afterwards", Some(7)),
            said(Severity::Error, "biber", "Cannot find '../shared.bib'!", None),
        ];
        Outcome { status: Status::Built, diagnostics, ..Outcome::unavailable(job.id, "") }
    }
}

#[test]
fn a_missing_database_is_said_where_it_is_named() -> Result<(), Box<dyn std::error::Error>> {
    let mut s = Session::with_backend(Box::new(NoDatabase));
    let text = "\\documentclass{article}\n\\usepackage{biblatex}\n% \\addbibresource{../shared.bib}\n\\addbibresource{../shared.bib}\n\\begin{document}\n\\cite{a}\n\\end{document}\n";
    s.execute("file.write", &json!({"path": "main.tex", "text": text}))?;
    let result = s.execute("build.compile", &json!({"wait": true}))?;
    let listed = result["diagnostics"].as_array().cloned().unwrap_or_default();
    let lines: Vec<&Value> = listed.iter().map(|d| &d["line"]).collect();
    assert_eq!(lines, [6, 4], "{listed:?}");
    let missing = &listed[1];
    assert!(missing["message"].as_str().is_some_and(|m| m.contains("`../shared.bib` not found")), "{missing}");
    assert!(missing["help"][0].as_str().is_some_and(|h| h.contains("outside the project")), "{missing}");
    Ok(())
}
