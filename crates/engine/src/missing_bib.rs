//! A `.bib` file a build did not find: said at the line that names it. Without it biber makes no
//! bibliography at all, so every citation of the document is undefined.

use texcraft_compile::{Diagnostic, Severity};
use texcraft_latex::inputs::{self, InputKind};
use texcraft_project::{Project, ProjectPath};

/// The file biber's message says it did not find.
fn not_found(d: &Diagnostic) -> Option<&str> {
    d.message.strip_prefix("Cannot find '")?.strip_suffix("'!").filter(|_| d.origin.as_deref() == Some("biber"))
}

/// Whether `name`, from the main document's folder `depth` folders down, is outside the project.
fn is_outside(name: &str, depth: usize) -> bool {
    let up = name.split('/').take_while(|part| matches!(*part, ".." | ".")).filter(|part| *part == "..").count();
    up > depth || std::path::Path::new(name).is_absolute()
}

/// Says each file biber did not find in TeXCraft's words, where the project names it.
pub(crate) fn place(project: &Project, diagnostics: &mut [Diagnostic]) {
    let depth = project.main().map_or(0, |m| m.as_str().matches('/').count());
    for d in diagnostics {
        let Some(name) = not_found(d).map(str::to_owned) else { continue };
        d.severity = Severity::Error;
        d.message = format!("bibliography file `{name}` not found: no citation is resolved without it");
        d.help = vec![if is_outside(&name, depth) {
            "It is outside the project's folder, and builds only read the project's files: open the folder that has both, or copy the file into the \
             project."
                .to_owned()
        } else {
            "Check its name and its folder, or take this line out.".to_owned()
        }];
        let named = |path: &ProjectPath| {
            let text = project.text(path).ok()?;
            inputs::inputs(text).into_iter().find(|i| i.kind == InputKind::Bibliography && (i.name == name || format!("{}.bib", i.name) == name))
        };
        // The main document first: another of the project may name the file too.
        let paths = project.main().into_iter().chain(project.paths().filter(|p| [".tex", ".sty", ".cls"].iter().any(|e| p.as_str().ends_with(e))));
        if let Some((path, input)) = paths.filter_map(|p| Some((p, named(p)?))).next() {
            (d.file, d.line) = (Some(path.as_str().to_owned()), Some(input.line));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_outside;

    #[test]
    fn a_name_is_outside_when_it_climbs_above_the_project() {
        assert!(is_outside("../../shared.bib", 1) && is_outside("./../shared.bib", 0));
        assert!(!is_outside("../../shared.bib", 2) && !is_outside("refs/shared.bib", 0));
    }
}
