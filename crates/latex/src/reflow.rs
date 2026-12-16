//! Reflowing lines of source to a width (#123): a paragraph's lines joined, then broken again
//! at spaces so that no line is longer than the width, where that changes nothing in the output.
//!
//! A line break is a space to TeX, so breaking at a space or joining lines with one changes
//! nothing; what would change the output is kept as it is:
//!
//! - **Paragraph breaks.** Blank lines stay, and no line becomes or stops being blank.
//! - **Comments.** A comment runs to its line's end, so nothing is joined after it, and a
//!   comment after text is not broken. A `%` right after a word stays with it, as it takes the
//!   line break away. Lines that are all comment are reflowed among themselves (#190): the
//!   lines with the same `%` lead (`% `, `%% `) are joined and broken again, each new line
//!   starting with that lead. A comment line with nothing after its `%`, or a directive
//!   (`% !TeX …`), stays as it is.
//! - **Verbatim text, formulas on lines of their own, tables and pictures.** Their lines, from
//!   `\begin` to `\end` (and `\[` to `\]`), are left as they are, as is `\verb|…|` in a line.
//! - **Forced line breaks.** A line ending with `\\` ends its run of lines.
//! - **Structure.** Lines starting with `\begin`, `\end`, a heading, and lines holding a single
//!   command (`\centering`, `\label{…}`, `\includegraphics{…}`) keep lines of their own; `\item`
//!   and `\bibitem` start a run.
//! - **The preamble.** Lines before `\begin{document}` are left as they are.
//!
//! Each run keeps its first line's indentation on the lines it is broken into. A word longer
//! than the width has a line of its own.

/// Environments whose lines are left as they are.
const KEPT: &[&str] = &[
    "verbatim",
    "Verbatim",
    "BVerbatim",
    "LVerbatim",
    "lstlisting",
    "minted",
    "comment",
    "alltt",
    "filecontents",
    "filecontents*",
    "equation",
    "equation*",
    "align",
    "align*",
    "alignat",
    "alignat*",
    "flalign",
    "flalign*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "eqnarray",
    "eqnarray*",
    "displaymath",
    "math",
    "split",
    "tabular",
    "tabular*",
    "tabularx",
    "tabulary",
    "longtable",
    "array",
    "tikzpicture",
    "picture",
    "figure",
    "figure*",
    "table",
    "table*",
    "wrapfigure",
    "wraptable",
];

/// Headings, which keep lines of their own.
const HEADINGS: &[&str] = &["part", "chapter", "section", "subsection", "subsubsection", "paragraph", "subparagraph"];

/// What a line is to reflowing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Empty or only spaces: a paragraph break.
    Blank,
    /// Left as it is, and not joined to the lines around it.
    Kept,
    /// Text that starts a run (`\item`), and may take the lines after it.
    Starts,
    /// Text.
    Text,
    /// A line that is all comment, outside kept environments: reflowed with the comment lines
    /// around it that have the same lead.
    Comment,
}

/// Lines `first..=last` of `text` (counted from 0) reflowed to `width` characters: their new
/// text, without the last line's line break; `None` when reflowing changes nothing.
pub fn reflow(text: &str, first: usize, last: usize, width: usize) -> Option<String> {
    let lines: Vec<&str> = text.split('\n').collect();
    let last = last.min(lines.len().checked_sub(1)?);
    if first > last {
        return None;
    }
    let kinds = kinds(&lines, last);
    let mut out: Vec<String> = Vec::new();
    let mut i = first;
    while i <= last {
        match kinds[i] {
            Kind::Blank | Kind::Kept => {
                out.push(lines[i].to_owned());
                i += 1;
            }
            Kind::Comment => {
                let lead = comment_lead(lines[i]);
                let mut end = i;
                while end < last && kinds[end + 1] == Kind::Comment && comment_lead(lines[end + 1]) == lead {
                    end += 1;
                }
                let bodies: Vec<&str> = lines[i..=end].iter().map(|l| &l[lead.len()..]).collect();
                let room = width.saturating_sub(lead.chars().count()).max(1);
                out.extend(fill(&bodies, room).into_iter().map(|l| format!("{lead}{l}")));
                i = end + 1;
            }
            Kind::Starts | Kind::Text => {
                // A run: this line and the text lines after it, to a line that ends it.
                let mut end = i;
                while !ends_run(lines[end]) && end < last && kinds[end + 1] == Kind::Text {
                    end += 1;
                }
                out.extend(fill(&lines[i..=end], width.max(1)));
                i = end + 1;
            }
        }
    }
    let new = out.join("\n");
    (new != lines[first..=last].join("\n")).then_some(new)
}

/// The kinds of lines `0..=last`: which are kept is known only from the start of the text.
fn kinds(lines: &[&str], last: usize) -> Vec<Kind> {
    let has_document = lines.iter().any(|l| code(l).contains("\\begin{document}"));
    let mut in_body = !has_document;
    let mut open: Vec<String> = Vec::new();
    let mut display = false;
    let mut out = Vec::with_capacity(last + 1);
    for line in &lines[..=last] {
        let c = code(line);
        let inside = !open.is_empty() || display;
        let mut touched = false;
        for (begin, name) in environments(c) {
            touched |= KEPT.contains(&name.as_str());
            if begin && name == "document" {
                in_body = true;
            } else if begin && (KEPT.contains(&name.as_str()) || !open.is_empty()) {
                open.push(name);
            } else if !begin && open.last() == Some(&name) {
                open.pop();
            }
        }
        // `\[ … \]` on lines of their own; one opened and closed on a line leaves it a line.
        let (opens, closes) = (escaped(c, '['), escaped(c, ']'));
        let was_display = display;
        if opens > closes {
            display = true;
        } else if closes > opens {
            display = false;
        }
        let trimmed = line.trim();
        // Kept: outside the body, in or at the edge of a kept environment or a displayed formula,
        // a comment, `$$`, or a line of its own.
        let structural = !in_body || inside || touched || was_display != display || opens + closes > 0 || !open.is_empty() || display;
        let kind = if trimmed.is_empty() {
            Kind::Blank
        } else if open.is_empty() && !inside && !display && !touched && comment_body(line).is_some() {
            Kind::Comment
        } else if structural || trimmed.starts_with('%') || trimmed.starts_with("$$") || keeps_its_line(trimmed) {
            Kind::Kept
        } else if starts_run(trimmed) {
            Kind::Starts
        } else {
            Kind::Text
        };
        out.push(kind);
    }
    out
}

/// A line's comment lead: its indentation, its `%` signs and the spaces after them (`  %% `).
fn comment_lead(line: &str) -> &str {
    let after_indent = line.trim_start_matches([' ', '\t']);
    let after_marks = after_indent.trim_start_matches('%');
    let body = after_marks.trim_start_matches([' ', '\t']);
    &line[..line.len() - body.len()]
}

/// The text of a line that is all comment, when it has text to reflow: not one with nothing after
/// its `%` (a separator, or a blank line of the comment), nor a directive (`%!TeX`, `% !TeX`).
fn comment_body(line: &str) -> Option<&str> {
    if !line.trim_start().starts_with('%') {
        return None;
    }
    let body = &line[comment_lead(line).len()..];
    (!body.trim().is_empty() && !body.starts_with('!')).then_some(body)
}

/// How many times `c` follows an odd run of backslashes in `code` (`\[`, not `\\[2pt]`).
fn escaped(code: &str, c: char) -> usize {
    let (mut run, mut n) = (0usize, 0usize);
    for ch in code.chars() {
        if ch == c && run % 2 == 1 {
            n += 1;
        }
        run = if ch == '\\' { run + 1 } else { 0 };
    }
    n
}

/// The environments `\begin{…}` and `\end{…}` of a line's code, in order: whether it begins,
/// and the name.
fn environments(code: &str) -> Vec<(bool, String)> {
    let mut out = Vec::new();
    for (at, _) in code.match_indices('\\') {
        let rest = &code[at + 1..];
        let (begin, after) = if let Some(a) = rest.strip_prefix("begin{") {
            (true, a)
        } else if let Some(a) = rest.strip_prefix("end{") {
            (false, a)
        } else {
            continue;
        };
        if let Some(close) = after.find('}') {
            out.push((begin, after[..close].trim().to_owned()));
        }
    }
    out
}

/// A line that keeps a line of its own: an environment's start or end, a heading, or a single
/// command with no text around it (`\centering`, `\label{a}`, `\includegraphics[…]{a}`).
fn keeps_its_line(trimmed: &str) -> bool {
    let Some(rest) = trimmed.strip_prefix('\\') else { return false };
    let name: String = rest.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
    if name == "begin" || name == "end" || HEADINGS.contains(&name.trim_end_matches('*')) {
        return true;
    }
    // A single command: no space outside its braces and brackets.
    let mut depth = 0i32;
    for c in code(trimmed).chars() {
        match c {
            '{' | '[' => depth += 1,
            '}' | ']' => depth -= 1,
            c if c.is_whitespace() && depth <= 0 => return false,
            _ => {}
        }
    }
    true
}

/// A line that starts a run of its own: a list's item or a bibliography's entry.
fn starts_run(trimmed: &str) -> bool {
    ["\\item", "\\bibitem"].iter().any(|c| trimmed.strip_prefix(c).is_some_and(|r| !r.starts_with(|c: char| c.is_ascii_alphabetic())))
}

/// Whether nothing may be joined after `line`: it has a comment, or ends with a forced break.
fn ends_run(line: &str) -> bool {
    if comment_at(line).is_some() {
        return true;
    }
    let c = line.trim_end();
    let c = match c.rfind("\\\\") {
        // `\\[2pt]` and `\\*` end with what follows the break.
        Some(at) => &c[at + 2..],
        None => return false,
    };
    c.is_empty() || c == "*" || (c.starts_with('[') && c.ends_with(']')) || (c.starts_with("*[") && c.ends_with(']'))
}

/// The byte where `line`'s comment starts: a `%` not escaped and not in `\verb`.
fn comment_at(line: &str) -> Option<usize> {
    let mut chars = line.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match c {
            '\\' => {
                if line[at + 1..].starts_with("verb") {
                    let skip = verb_len(&line[at..]);
                    while chars.peek().is_some_and(|(b, _)| *b < at + skip) {
                        chars.next();
                    }
                } else {
                    chars.next();
                }
            }
            '%' => return Some(at),
            _ => {}
        }
    }
    None
}

/// A line without its comment.
fn code(line: &str) -> &str {
    comment_at(line).map_or(line, |at| &line[..at])
}

/// How many bytes `\verb|…|` (or `\verb*|…|`) at the start of `s` takes: all of `s` when it is
/// not closed, and just `\verb` when it is not one.
fn verb_len(s: &str) -> usize {
    let Some(rest) = s.strip_prefix("\\verb") else { return 0 };
    let rest_at = s.len() - rest.len();
    let (star, rest) = match rest.strip_prefix('*') {
        Some(r) => (1, r),
        None => (0, rest),
    };
    let Some(delim) = rest.chars().next().filter(|c| !c.is_ascii_alphabetic() && !c.is_whitespace()) else { return rest_at };
    let body = &rest[delim.len_utf8()..];
    match body.find(delim) {
        Some(close) => rest_at + star + delim.len_utf8() + close + delim.len_utf8(),
        None => s.len(),
    }
}

/// The words of a run of lines: what is between spaces, with `\verb|…|` and a comment each one
/// word (a comment glued to the word before it when no space is between them).
fn words(lines: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in lines {
        let (code, comment) = match comment_at(line) {
            Some(at) => (&line[..at], Some(&line[at..])),
            None => (*line, None),
        };
        let mut word = String::new();
        let mut rest = code;
        while let Some(c) = rest.chars().next() {
            if c.is_whitespace() {
                if !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                rest = &rest[c.len_utf8()..];
            } else if rest.starts_with("\\verb") && verb_len(rest) > "\\verb".len() {
                let n = verb_len(rest);
                word.push_str(&rest[..n]);
                rest = &rest[n..];
            } else if rest.starts_with('\\') {
                // A command and the character after it (`\%`, `\ `) stay together.
                let n = rest.chars().take(2).map(char::len_utf8).sum();
                word.push_str(&rest[..n]);
                rest = &rest[n..];
            } else {
                word.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
        match comment {
            Some(comment) if !word.is_empty() => {
                word.push_str(comment.trim_end());
                out.push(word);
            }
            Some(comment) => {
                if !word.is_empty() {
                    out.push(word);
                }
                out.push(comment.trim_end().to_owned());
            }
            None if !word.is_empty() => out.push(word),
            None => {}
        }
    }
    out
}

/// A run of lines filled to `width`, each line with the first's indentation.
fn fill(lines: &[&str], width: usize) -> Vec<String> {
    let first = lines.first().copied().unwrap_or_default();
    let indent = &first[..first.len() - first.trim_start_matches([' ', '\t']).len()];
    let indent_width = indent.chars().map(|c| if c == '\t' { 4 } else { 1 }).sum::<usize>();
    let mut out = Vec::new();
    let mut line = String::new();
    let mut line_width = 0;
    for w in words(lines) {
        let n = w.chars().count();
        if !line.is_empty() && indent_width + line_width + 1 + n > width {
            out.push(format!("{indent}{line}"));
            line.clear();
            line_width = 0;
        }
        if !line.is_empty() {
            line.push(' ');
            line_width += 1;
        }
        line.push_str(&w);
        line_width += n;
    }
    if !line.is_empty() || out.is_empty() {
        out.push(format!("{indent}{line}"));
    }
    out
}
