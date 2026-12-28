//! The files a TeX file names: what it `\input`s, its packages and class, its bibliographies,
//! figures, listings and films. For the export of a project's sources, which looks for those the
//! project does not have. Comments and verbatim text are not read, and a name made by a macro
//! (`\input{\jobname.tikz}`) is left out: only TeX knows it.

use crate::tree::VERBATIM_ENVIRONMENTS;

/// What a file is read as, which says the endings TeX adds to its name and where it looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputKind {
    /// Read as TeX: `\input`, `\include`.
    Tex,
    /// A package or a beamer theme (`.sty`).
    Package,
    /// A class (`.cls`).
    Class,
    Bibliography,
    /// A BibTeX style (`.bst`).
    BibliographyStyle,
    Graphics,
    /// A folder of `\graphicspath`.
    GraphicsFolder,
    /// Any other file read as it is: a listing, a film.
    Data,
}

impl InputKind {
    /// The endings tried after the name as written.
    pub fn endings(self) -> &'static [&'static str] {
        match self {
            InputKind::Tex => &[".tex"],
            InputKind::Package => &[".sty"],
            InputKind::Class => &[".cls"],
            InputKind::Bibliography => &[".bib"],
            InputKind::BibliographyStyle => &[".bst"],
            InputKind::Graphics => &[".pdf", ".png", ".jpg", ".jpeg", ".jp2", ".jxl", ".svg", ".eps", ".mps", ".PDF", ".PNG", ".JPG", ".JPEG"],
            InputKind::GraphicsFolder | InputKind::Data => &[],
        }
    }
}

/// A file named in a TeX file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Input {
    pub kind: InputKind,
    /// As written, for a theme the package's name.
    pub name: String,
    /// Its line, from 1.
    pub line: u32,
}

/// The arguments' part a command names its files in.
enum Names {
    /// Files separated by commas, in the braced argument of this index.
    In(usize),
    /// `{folder/}{file}`.
    FolderAndFile,
    /// A file in the first argument, a theme whose package starts with this.
    Theme(&'static str),
    /// `{{folder/}{folder/}}`.
    Folders,
}

fn command(name: &str) -> Option<(InputKind, Names)> {
    use InputKind::{Bibliography, BibliographyStyle, Class, Data, Graphics, GraphicsFolder, Package, Tex};
    use Names::{FolderAndFile, Folders, In, Theme};
    Some(match name {
        "input" | "@input" | "include" | "subfile" | "subfileinclude" | "loadglsentries" => (Tex, In(0)),
        "import" | "subimport" | "inputfrom" | "subinputfrom" | "includefrom" | "subincludefrom" => (Tex, FolderAndFile),
        "usepackage" | "RequirePackage" | "RequirePackageWithOptions" => (Package, In(0)),
        "documentclass" | "LoadClass" | "LoadClassWithOptions" => (Class, In(0)),
        "usetheme" => (Package, Theme("beamertheme")),
        "usecolortheme" => (Package, Theme("beamercolortheme")),
        "usefonttheme" => (Package, Theme("beamerfonttheme")),
        "useinnertheme" => (Package, Theme("beamerinnertheme")),
        "useoutertheme" => (Package, Theme("beameroutertheme")),
        "bibliography" | "addbibresource" | "addglobalbib" => (Bibliography, In(0)),
        "bibliographystyle" => (BibliographyStyle, In(0)),
        "includegraphics" | "includepdf" | "includesvg" | "pgfimage" => (Graphics, In(0)),
        "pgfdeclareimage" => (Graphics, In(1)),
        "graphicspath" => (GraphicsFolder, Folders),
        "lstinputlisting" | "verbatiminput" | "VerbatimInput" => (Data, In(0)),
        "inputminted" | "movie" => (Data, In(1)),
        _ => return None,
    })
}

/// The files `text` names, in its order.
pub fn inputs(text: &str) -> Vec<Input> {
    let code = code_only(text);
    let mut out = Vec::new();
    let mut rest = code.as_str();
    let mut line = 1u32;
    while let Some(at) = rest.find('\\') {
        line = line.saturating_add(newlines(&rest[..at]));
        rest = &rest[at + 1..];
        let end = rest.find(|c: char| !c.is_ascii_alphabetic() && c != '@').unwrap_or(rest.len());
        if end == 0 {
            // `\\`, `\%`: skip its character, whose line end is counted here.
            let c = rest.chars().next();
            line = line.saturating_add(u32::from(c == Some('\n')));
            rest = &rest[c.map_or(0, char::len_utf8)..];
            continue;
        }
        let (name, after) = rest.split_at(end);
        rest = after;
        if name == "verb" || name == "lstinline" {
            let after = after.strip_prefix('*').unwrap_or(after);
            if let Some(c) = after.chars().next().filter(|c| !c.is_alphanumeric() && !c.is_whitespace() && *c != '{')
                && let Some((said, past)) = after[c.len_utf8()..].split_once(c)
            {
                line = line.saturating_add(newlines(said));
                rest = past;
            }
            continue;
        }
        let Some((kind, names)) = command(name) else { continue };
        let args = arguments(after);
        let mut add = |name: &str| {
            let name = name.trim().trim_matches('"');
            // A macro, a parameter or an address on the web is no file's name.
            if !name.is_empty() && !name.contains(['\\', '#', '{', '}', '\n']) && !name.contains("://") {
                out.push(Input { kind, name: name.to_owned(), line });
            }
        };
        match (names, args.as_slice()) {
            // `\input name`, without braces.
            (Names::In(0), []) if name == "input" => {
                add(after.trim_start().split(|c: char| c.is_whitespace() || matches!(c, '\\' | '{' | '}')).next().unwrap_or_default());
            }
            (Names::In(i), args) => {
                let arg = args.get(i).copied().unwrap_or_default();
                // Only lists have commas between names: a file's name may have one.
                if matches!(kind, InputKind::Package | InputKind::Bibliography) { arg.split(',').for_each(add) } else { add(arg) }
            }
            (Names::Theme(prefix), [arg, ..]) => arg.split(',').map(str::trim).filter(|n| !n.is_empty()).for_each(|n| add(&format!("{prefix}{n}"))),
            (Names::FolderAndFile, [folder, file, ..]) => add(&format!("{}/{}", folder.trim().trim_end_matches('/'), file.trim())),
            (Names::Folders, [arg, ..]) => arguments(arg).into_iter().for_each(add),
            _ => {}
        }
    }
    out
}

fn newlines(text: &str) -> u32 {
    u32::try_from(text.matches('\n').count()).unwrap_or(u32::MAX)
}

/// Longest argument read, in characters: one never closed does not have the rest of the file read
/// again for every command.
const LONGEST: usize = 16 * 1024;

/// The braced arguments that follow in `text`, past stars and optional ones.
fn arguments(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text.strip_prefix('*').unwrap_or(text);
    loop {
        rest = rest.trim_start();
        let (open, close) = match rest.chars().next() {
            Some('{') => ('{', '}'),
            Some('[') => ('[', ']'),
            _ => return out,
        };
        let mut depth = 0usize;
        let end = rest.char_indices().take(LONGEST).find_map(|(i, c)| {
            match c {
                '{' => depth += 1,
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            (c == close && depth == 0 && i > 0).then_some(i)
        });
        let Some(end) = end else { return out };
        if open == '{' {
            out.push(&rest[1..end]);
        }
        rest = &rest[end + 1..];
    }
}

/// `text` without its comments and the lines of verbatim environments, its lines kept.
fn code_only(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut verbatim: Option<String> = None;
    for line in text.split_inclusive('\n') {
        if let Some(end) = &verbatim {
            if line.contains(end.as_str()) {
                verbatim = None;
            }
        } else {
            let mut escaped = false;
            let comment = line.char_indices().find_map(|(i, c)| {
                let found = c == '%' && !escaped;
                escaped = c == '\\' && !escaped;
                found.then_some(i)
            });
            let code = &line[..comment.unwrap_or(line.len())];
            let opened = VERBATIM_ENVIRONMENTS.iter().find_map(|e| code.find(&format!("\\begin{{{e}}}")).map(|at| (at, format!("\\end{{{e}}}"))));
            match opened {
                Some((at, end)) => {
                    out.push_str(&code[..at]);
                    if !code[at..].contains(&end) {
                        verbatim = Some(end);
                    }
                }
                None => out.push_str(code.trim_end_matches('\n')),
            }
        }
        if line.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{InputKind, inputs};

    fn names(text: &str) -> Vec<(InputKind, String)> {
        inputs(text).into_iter().map(|i| (i.kind, i.name)).collect()
    }

    #[test]
    fn the_files_a_document_names_are_found_whatever_the_command_s_arguments() {
        use InputKind::*;
        let doc = "\\documentclass[11pt]{house/letter}\n\\usepackage[a={b]}]{one, two}\n\\usetheme[x]{Home}\n\
            \\graphicspath{{img/}{../shared/}}\n\\input chapters/a \\import{parts/}{b}\n\
            \\includegraphics*[width=\\linewidth]{plot}\n\\movie[autostart]{\\includegraphics{still}}{talk.mp4}\n\
            \\inputminted{python}{run.py}\n\\bibliography{refs,more}\n";
        let want = [
            (Class, "house/letter"),
            (Package, "one"),
            (Package, "two"),
            (Package, "beamerthemeHome"),
            (GraphicsFolder, "img/"),
            (GraphicsFolder, "../shared/"),
            (Tex, "chapters/a"),
            (Tex, "parts/b"),
            (Graphics, "plot"),
            (Data, "talk.mp4"),
            (Graphics, "still"),
            (Data, "run.py"),
            (Bibliography, "refs"),
            (Bibliography, "more"),
        ];
        assert_eq!(names(doc), want.map(|(k, n)| (k, n.to_owned())));
        assert_eq!(inputs(doc).iter().find(|i| i.name == "plot").map(|i| i.line), Some(6));
    }

    #[test]
    fn comments_verbatim_text_and_names_made_by_macros_name_no_file() {
        let doc = "% \\input{old}\n50\\% \\input{new}\n\\begin{verbatim}\n\\input{shown}\n\\end{verbatim}\n\
            \\verb|\\input{said}| \\input{\\jobname.tikz} \\newcommand\\fig[1]{\\includegraphics{#1}} \\input{";
        assert_eq!(names(doc), [(InputKind::Tex, "new".to_owned())]);
    }
}
