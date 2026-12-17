//! A problem said twice: once as an error, with its help, and again as a warning (#182).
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

#[cfg(test)]
mod tests {
    use super::drop_repeated;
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
}
