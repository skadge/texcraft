//! Changing the case of a passage of LaTeX source (issue #124): its letters change, its markup
//! does not. Command names (`\emph`), optional arguments (`[12]`), the arguments of commands that
//! name something rather than show text (`\label{…}`, `\cite{…}`, `\begin{…}`), formulas and
//! comments are kept as they are, so the document still builds the same way.

/// The case to give a passage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    /// EVERY LETTER A CAPITAL.
    Upper,
    /// every letter small.
    Lower,
    /// Each Word Starts With A Capital, The Rest Small.
    Title,
    /// Only the first letter of the passage a capital, the rest small.
    Sentence,
}

/// Commands whose braced arguments are names, keys or paths, never text.
const NAMING: &[&str] = &[
    "begin",
    "end",
    "label",
    "ref",
    "eqref",
    "pageref",
    "cref",
    "Cref",
    "autoref",
    "nameref",
    "vref",
    "cite",
    "citep",
    "citet",
    "citeauthor",
    "citeyear",
    "parencite",
    "textcite",
    "autocite",
    "footcite",
    "fullcite",
    "nocite",
    "input",
    "include",
    "includegraphics",
    "includeonly",
    "url",
    "href",
    "usepackage",
    "RequirePackage",
    "documentclass",
    "bibliography",
    "bibliographystyle",
    "addbibresource",
    "fontspec",
    "setmainfont",
    "setsansfont",
    "setmonofont",
    "newcommand",
    "renewcommand",
    "providecommand",
    "newenvironment",
    "renewenvironment",
    "color",
    "textcolor",
    "selectlanguage",
    "foreignlanguage",
    "hypersetup",
    "geometry",
    "setlength",
    "vspace",
    "hspace",
];

/// `text` with its letters in `case`, its markup unchanged.
#[must_use]
pub fn change(text: &str, case: Case) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    // Whether the next letter starts a word (Title) or is the passage's first (Sentence).
    let mut word_start = true;
    let mut first = true;
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        match c {
            '\\' => {
                let name_end = chars[i + 1..].iter().position(|c| !c.is_ascii_alphabetic()).map_or(chars.len(), |n| i + 1 + n);
                let name: String = chars[i + 1..name_end].iter().collect();
                if name.is_empty() {
                    // A control symbol (`\%`, `\\`) or `\(`…`\)` and `\[`…`\]`, formulas.
                    match chars.get(i + 1) {
                        Some('(') => i = copy_until(&chars, i, &mut out, "\\)"),
                        Some('[') => i = copy_until(&chars, i, &mut out, "\\]"),
                        Some(&s) => {
                            out.push('\\');
                            out.push(s);
                            i += 2;
                        }
                        None => {
                            out.push('\\');
                            i += 1;
                        }
                    }
                    continue;
                }
                out.push('\\');
                out.push_str(&name);
                i = name_end;
                // Optional arguments are settings (`[12]`, `[width=…]`); a naming command's
                // braced arguments are kept too.
                let naming = NAMING.contains(&name.as_str());
                loop {
                    let spaces = chars[i..].iter().take_while(|c| **c == ' ').count();
                    match chars.get(i + spaces) {
                        Some('[') => {
                            out.extend(&chars[i..i + spaces]);
                            i = copy_group(&chars, i + spaces, &mut out, '[', ']');
                        }
                        Some('{') if naming => {
                            out.extend(&chars[i..i + spaces]);
                            i = copy_group(&chars, i + spaces, &mut out, '{', '}');
                        }
                        _ => break,
                    }
                }
            }
            '$' => {
                let closing = if chars.get(i + 1) == Some(&'$') { "$$" } else { "$" };
                i = copy_until(&chars, i, &mut out, closing);
            }
            '%' => {
                let end = chars[i..].iter().position(|c| *c == '\n').map_or(chars.len(), |n| i + n);
                out.extend(&chars[i..end]);
                i = end;
            }
            c if c.is_alphabetic() => {
                let upper = match case {
                    Case::Upper => true,
                    Case::Lower => false,
                    Case::Title => word_start,
                    Case::Sentence => first,
                };
                if upper {
                    out.extend(c.to_uppercase());
                } else {
                    out.extend(c.to_lowercase());
                }
                word_start = false;
                first = false;
                i += 1;
            }
            c => {
                // An apostrophe inside a word does not start a new one (l’école, don't).
                word_start = !(c.is_alphanumeric() || matches!(c, '\'' | '’'));
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Copies the group opening at `at` with `open`, nested groups and all, up to its `close`;
/// returns where it ends. An unclosed group runs to the end.
fn copy_group(chars: &[char], at: usize, out: &mut String, open: char, close: char) -> usize {
    let mut depth = 0usize;
    let mut i = at;
    while let Some(&c) = chars.get(i) {
        out.push(c);
        i += 1;
        if c == '\\' {
            if let Some(&next) = chars.get(i) {
                out.push(next);
                i += 1;
            }
        } else if c == open {
            depth += 1;
        } else if c == close {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                break;
            }
        }
    }
    i
}

/// Copies from `at` (an opening `$`, `$$`, `\(` or `\[`) to the end of `closing`, unchanged;
/// returns where it ends. An unclosed formula runs to the end.
fn copy_until(chars: &[char], at: usize, out: &mut String, closing: &str) -> usize {
    let close: Vec<char> = closing.chars().collect();
    let opening = if close == ['\\', ')'] || close == ['\\', ']'] { 2 } else { close.len() };
    let mut i = at + opening;
    while i < chars.len() {
        if chars[i] == '\\' && !close.starts_with(&['\\']) {
            i += 2;
            continue;
        }
        if chars[i..].starts_with(&close) {
            i += close.len();
            out.extend(&chars[at..i]);
            return i;
        }
        i += 1;
    }
    out.extend(&chars[at..]);
    chars.len()
}
