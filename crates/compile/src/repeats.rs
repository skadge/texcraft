//! A problem said twice: once as an error, with its help, and again as a warning (#182); once at
//! each undefined reference, and again for them all at the end of the document.
//!
//! An `\includegraphics` of a file that is not there stops with LaTeX's error ("File `x' not
//! found", which retex rewrites as "image `x` not found" with where the file may be), and the
//! graphics package then warns of the same file at the same line ("File `x' not found"). The
//! warning says nothing the error does not, so it is left out.

use crate::{Diagnostic, Severity};

/// The file a "File `name' not found" warning names.
fn missing_file(message: &str) -> Option<&str> {
    let rest = message.strip_prefix("File `")?;
    let end = rest.find('\'')?;
    rest[end..].contains("not found").then(|| &rest[..end])
}

/// Leaves out the warnings that a file is not found when an error at the same place names it.
pub fn drop_repeated(diagnostics: &mut Vec<Diagnostic>) {
    let repeats: Vec<bool> = diagnostics
        .iter()
        .map(|w| {
            let Some(name) = missing_file(&w.message).filter(|_| w.severity == Severity::Warning) else { return false };
            diagnostics.iter().any(|e| e.severity == Severity::Error && e.file == w.file && e.line == w.line && e.message.contains(name))
        })
        .collect();
    let mut repeated = repeats.into_iter();
    diagnostics.retain(|_| !repeated.next().unwrap_or(false));
}

/// Whether `message` is what LaTeX and biblatex say at the end of a document of all its undefined
/// references: that there were some, or that the bibliography is to be made (again).
fn is_summary(message: &str) -> bool {
    let run = ["Please (re)run ", "Please rerun "].iter().find_map(|p| message.strip_prefix(p));
    message.starts_with("There were undefined ") || run.is_some_and(|tool| tool.starts_with("Biber") || tool.starts_with("BibTeX"))
}

/// Whether `d` says which reference or citation is undefined, or why the bibliography was not made.
fn explains(d: &Diagnostic) -> bool {
    let m = d.message.as_str();
    let names = ["Reference ", "Citation ", "undefined reference ", "undefined citation "];
    names.iter().any(|n| m.starts_with(n)) && m.contains("undefined")
        || d.severity == Severity::Error && matches!(d.origin.as_deref(), Some("biber" | "BibTeX" | "bibtex"))
}

/// Leaves out the summaries of the undefined references when other messages say which they are.
/// Without such a message a summary stays, of the whole document: where TeX says it, at
/// `\end{document}`, there is nothing to correct.
pub fn drop_summaries(diagnostics: &mut Vec<Diagnostic>) {
    if diagnostics.iter().any(explains) {
        diagnostics.retain(|d| !is_summary(&d.message));
    }
    for d in diagnostics.iter_mut().filter(|d| is_summary(&d.message)) {
        (d.file, d.line, d.column, d.end_column) = (None, None, None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::{drop_repeated, drop_summaries};
    use crate::{Diagnostic, Severity};

    fn at(severity: Severity, message: &str, line: u32) -> Diagnostic {
        Diagnostic {
            severity,
            message: message.to_owned(),
            origin: Some("LaTeX".to_owned()),
            file: Some("chapter.tex".to_owned()),
            line: Some(line),
            column: None,
            end_column: None,
            help: Vec::new(),
            fixes: Vec::new(),
            noticed: None,
            category: None,
        }
    }

    #[test]
    fn a_missing_image_is_said_once_as_the_error() {
        let mut d = vec![
            at(Severity::Warning, "File `figs/car.jpg' not found", 66),
            at(Severity::Error, "image `figs/car.jpg` not found", 66),
            // Another file's warning, and the same warning at another line, stay.
            at(Severity::Warning, "File `figs/bus.jpg' not found", 66),
            at(Severity::Warning, "File `figs/car.jpg' not found", 70),
        ];
        drop_repeated(&mut d);
        let left: Vec<(&str, u32)> = d.iter().map(|d| (d.message.as_str(), d.line.unwrap_or(0))).collect();
        assert_eq!(left, [("image `figs/car.jpg` not found", 66), ("File `figs/bus.jpg' not found", 66), ("File `figs/car.jpg' not found", 70)]);
    }

    #[test]
    fn undefined_references_are_said_where_they_are() {
        let summaries = [
            at(Severity::Warning, "There were undefined references", 29),
            at(Severity::Warning, "Please (re)run Biber on the file: main and rerun LaTeX afterwards", 29),
        ];
        // As LaTeX, biblatex and retex word them.
        for m in ["Citation 'ghost' on page 1 undefined", "Reference `a' on page 1 undefined", "undefined reference `a`"] {
            let mut d = vec![at(Severity::Warning, m, 4)];
            d.extend(summaries.clone());
            drop_summaries(&mut d);
            assert_eq!(d, [at(Severity::Warning, m, 4)]);
        }
        let mut alone = summaries.to_vec();
        alone.push(at(Severity::Warning, "Empty bibliography", 26));
        drop_summaries(&mut alone);
        let lines: Vec<Option<u32>> = alone.iter().map(|d| d.line).collect();
        assert_eq!(lines, [None, None, Some(26)], "kept, but not on a line that has no mistake");
    }
}
