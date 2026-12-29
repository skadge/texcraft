//! Fonts the PDF could not draw (#193): retex's PDF backend writes to the log that a font has no
//! Type 1 font (`warning  (pdf backend): font `phvr8r` cannot be drawn: ...`), and the text set in
//! it is then blank in the PDF, while the build reports no problem. Each such font becomes a
//! diagnostic: an error when its glyphs are left out, a warning when another font draws them.

use crate::{Diagnostic, Severity};

/// What the PDF did with a font that has no Type 1 font.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Problem {
    /// Its glyphs are left out of the PDF.
    LeftOut(String),
    /// Its glyphs are drawn with another font's (Latin Modern for the EC fonts).
    Substituted(String),
}

/// The fonts the log says the PDF backend could not draw, each once, in the order the log
/// first names them.
fn problems(log: &str) -> Vec<Problem> {
    // TeX breaks the log's lines at 79 characters, also inside a font's name.
    let log = log.replace(['\n', '\r'], "");
    let mut out: Vec<Problem> = Vec::new();
    for (at, _) in log.match_indices("(pdf backend): font `") {
        let rest = &log[at + "(pdf backend): font `".len()..];
        let Some(end) = rest.find('`') else { continue };
        let (name, after) = (&rest[..end], &rest[end + 1..]);
        if name.is_empty() || name.contains(char::is_whitespace) {
            continue;
        }
        let problem = if after.starts_with(" cannot be drawn") {
            Problem::LeftOut(name.to_owned())
        } else if after.starts_with(" has no Type 1 font") {
            Problem::Substituted(name.to_owned())
        } else {
            continue;
        };
        if !out.contains(&problem) {
            out.push(problem);
        }
    }
    out
}

/// The TeX Gyre package whose font resembles the PostScript base font `tfm` (`phvr8r` is
/// Helvetica's, as the `helvet` package uses it).
fn gyre_for(tfm: &str) -> Option<&'static str> {
    let family = tfm.get(..3)?;
    Some(match family {
        "phv" => "tgheros",
        "ptm" => "tgtermes",
        "pcr" => "tgcursor",
        "ppl" => "tgpagella",
        "pbk" => "tgbonum",
        "pag" => "tgadventor",
        "pnc" => "tgschola",
        "pzc" => "tgchorus",
        _ => return None,
    })
}

fn diagnostic(problem: &Problem) -> Diagnostic {
    let (severity, message, help) = match problem {
        Problem::LeftOut(name) => {
            let mut help = Vec::new();
            if let Some(gyre) = gyre_for(name) {
                help.push(format!("`\\usepackage{{{gyre}}}` in the preamble sets this text in a TeX Gyre font that looks alike and can be drawn"));
            } else if name.starts_with("ec") || name.starts_with("tc") {
                help.push("`\\usepackage{lmodern}` sets the text in Latin Modern, whose fonts can be drawn".to_owned());
            } else {
                help.push("use another font, or install the TeX Live package that has its Type 1 font and its map file".to_owned());
            }
            (
                Severity::Error,
                format!("the text in font `{name}` is left out of the PDF: no Type 1 font or bitmap font was found for it, so that text is blank"),
                help,
            )
        }
        Problem::Substituted(name) => (
            Severity::Warning,
            format!("font `{name}` has no Type 1 font: its text is drawn with another font that has the same shapes but may differ"),
            vec!["`\\usepackage{lmodern}` sets the text in Latin Modern, whose fonts can be drawn".to_owned()],
        ),
    };
    Diagnostic {
        severity,
        message,
        origin: Some("PDF".to_owned()),
        file: None,
        line: None,
        column: None,
        end_column: None,
        help,
        fixes: Vec::new(),
        noticed: None,
        category: Some("fonts".to_owned()),
    }
}

/// Adds a diagnostic for each font the build's `log` says the PDF could not draw, unless one
/// already names it (retex in process may give its own).
pub fn add_from_log(log: &str, diagnostics: &mut Vec<Diagnostic>) {
    for problem in problems(log) {
        let (Problem::LeftOut(name) | Problem::Substituted(name)) = &problem;
        let named = format!("`{name}`");
        if diagnostics.iter().any(|d| d.message.contains(&named) && d.message.contains("font")) {
            continue;
        }
        diagnostics.push(diagnostic(&problem));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The end of a log as retex 2.10.8 wrote it in the browser (#193), lines broken at 79.
    const LOG: &str = "(./europasscv_en.aux) )
warning  (pdf backend): font `phvr8r` cannot be drawn: it has no Type 1 font in
 the font map and no bitmap font, so its glyphs are left out of the PDF

warning  (pdf backend): font `phvr8r` cannot be drawn: it has no Type 1 font in
 the font map and no bitmap font, so its glyphs are left out of the PDF

warning  (pdf backend): font `phvro8r` cannot be drawn: it has no Type 1 font i
n the font map and no bitmap font, so its glyphs are left out of the PDF
warning  (pdf backend): font `ecrm1000` has no Type 1 font: its glyphs are drawn
 with Latin Modern's (`ec-lmr10`)
Output written on europasscv_en.pdf (2 pages, 17413 bytes).
";

    #[test]
    fn text_left_out_of_the_pdf_is_an_error_for_each_font_once() {
        let mut d = Vec::new();
        add_from_log(LOG, &mut d);
        let errors: Vec<&Diagnostic> = d.iter().filter(|d| d.severity == Severity::Error).collect();
        assert_eq!(errors.len(), 2, "{d:?}");
        assert!(errors[0].message.contains("`phvr8r`") && errors[1].message.contains("`phvro8r`"));
        assert!(errors[0].help.iter().any(|h| h.contains("tgheros")), "Helvetica's look-alike is offered");
        // A font drawn with another is a warning.
        assert!(d.iter().any(|d| d.severity == Severity::Warning && d.message.contains("`ecrm1000`")));
    }

    #[test]
    fn a_font_already_reported_is_not_reported_again() {
        let mut d = Vec::new();
        add_from_log(LOG, &mut d);
        let before = d.len();
        add_from_log(LOG, &mut d);
        assert_eq!(d.len(), before);
        let mut none = Vec::new();
        add_from_log("Output written on x.pdf (1 page).\n", &mut none);
        assert!(none.is_empty());
    }
}
