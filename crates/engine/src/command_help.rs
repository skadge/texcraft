//! What a LaTeX command is for, said in a line, for the editor's hover (#173).
//!
//! The language server describes a command by its signature, the package and line that define
//! it, and its definition's text. For a package's command that text is the package's inner
//! workings (`\textbf` in a beamer document is `\beamer@sortzero \beamerx@\textbf`), which tells
//! a writer nothing; this module says what the common commands do instead, and keeps the
//! definition only for the project's own commands, where it is the writer's.

/// A line on what `name` (without its backslash) does, for the commands most documents use.
pub(crate) fn purpose(name: &str) -> Option<&'static str> {
    Some(match name {
        // Text styles.
        "textbf" => "Sets its argument in bold.",
        "textit" => "Sets its argument in italics.",
        "emph" => "Emphasises its argument: italics in upright text, upright in italic text.",
        "texttt" => "Sets its argument in the typewriter (monospaced) font.",
        "textsc" => "Sets its argument in small capitals.",
        "textrm" => "Sets its argument in the upright serif font.",
        "textsf" => "Sets its argument in the sans-serif font.",
        "textup" => "Sets its argument upright.",
        "textsl" => "Sets its argument slanted.",
        "textmd" => "Sets its argument in medium weight (not bold).",
        "textnormal" => "Sets its argument in the document's normal font.",
        "underline" => "Underlines its argument.",
        "bfseries" => "Bold from here to the end of the group.",
        "itshape" => "Italics from here to the end of the group.",
        "ttfamily" => "The typewriter font from here to the end of the group.",
        "scshape" => "Small capitals from here to the end of the group.",
        "sffamily" => "The sans-serif font from here to the end of the group.",
        "rmfamily" => "The serif font from here to the end of the group.",
        "normalfont" => "The document's normal font from here to the end of the group.",
        "tiny" => "The smallest text size, from here to the end of the group.",
        "scriptsize" => "A very small text size, from here to the end of the group.",
        "footnotesize" => "The footnotes' text size, from here to the end of the group.",
        "small" => "A smaller text size, from here to the end of the group.",
        "normalsize" => "The document's normal text size, from here to the end of the group.",
        "large" => "A larger text size, from here to the end of the group.",
        "Large" => "A larger text size than \\large, from here to the end of the group.",
        "LARGE" => "A larger text size than \\Large, from here to the end of the group.",
        "huge" => "A very large text size, from here to the end of the group.",
        "Huge" => "The largest text size, from here to the end of the group.",
        "textcolor" => "Sets its second argument in the colour its first names.",
        "color" => "Text in the colour named, from here to the end of the group.",
        // Structure.
        "part" => "Starts a part of the document, numbered, with its title.",
        "chapter" => "Starts a chapter, numbered, with its title (books and reports).",
        "section" => "Starts a section, numbered, with its title; the starred form is not numbered.",
        "subsection" => "Starts a subsection, numbered, with its title.",
        "subsubsection" => "Starts a subsubsection, with its title.",
        "paragraph" => "Starts a run-in paragraph heading.",
        "subparagraph" => "Starts a run-in heading below \\paragraph.",
        "title" => "Sets the document's title, shown by \\maketitle.",
        "author" => "Sets the document's authors, shown by \\maketitle; separate them with \\and.",
        "date" => "Sets the date \\maketitle shows; empty braces show none.",
        "maketitle" => "Typesets the title, authors and date given before it.",
        "tableofcontents" => "Typesets the table of contents (it needs two builds to be up to date).",
        "listoffigures" => "Typesets the list of figures.",
        "listoftables" => "Typesets the list of tables.",
        "appendix" => "Numbers the chapters or sections after it as appendices (A, B…).",
        "documentclass" => "Chooses the kind of document (article, report, book, beamer…) and its options.",
        "usepackage" => "Loads packages, with their options in square brackets.",
        "input" => "Reads another file's text in its place.",
        "include" => "Reads another file on a new page (chapters of a long document).",
        "begin" => "Starts an environment, ended by the matching \\end.",
        "end" => "Ends the environment its \\begin started.",
        "item" => "Starts an item of a list (itemize, enumerate, description).",
        "footnote" => "Puts its argument in a numbered footnote.",
        "caption" => "Gives a figure or a table its numbered caption.",
        // References and citations.
        "label" => "Names this place (a section, figure, equation…) for \\ref and \\pageref.",
        "ref" => "The number of the place a \\label named.",
        "pageref" => "The page of the place a \\label named.",
        "eqref" => "The number of a labelled equation, in parentheses.",
        "autoref" => "The number of a labelled place, with its kind (Figure, Section…) before it.",
        "cref" => "The number of a labelled place, with its kind before it (cleveref).",
        "Cref" => "As \\cref, its kind capitalised, to start a sentence.",
        "cite" => "Cites bibliography entries by their keys.",
        "citep" => "Cites in parentheses: (Author, Year) (natbib).",
        "citet" => "Cites in the text: Author (Year) (natbib).",
        "parencite" => "Cites in parentheses (biblatex).",
        "textcite" => "Cites in the text (biblatex).",
        "bibliography" => "Typesets the bibliography from the .bib files named (BibTeX).",
        "bibliographystyle" => "Chooses the bibliography's style (BibTeX).",
        "addbibresource" => "Names a .bib file the bibliography is made from (biblatex).",
        "printbibliography" => "Typesets the bibliography (biblatex).",
        "url" => "Typesets a web address as it is, breaking it where it may, as a link.",
        "href" => "Makes its second argument a link to the address its first gives.",
        // Figures and tables.
        "includegraphics" => "Inserts an image file, its size and angle in square brackets (graphicx).",
        "centering" => "Centres the lines after it, to the end of the group or environment.",
        "hline" => "Draws a horizontal line across a table.",
        "multicolumn" => "Joins table cells across columns, with their alignment.",
        "toprule" => "The table's top rule (booktabs).",
        "midrule" => "A rule between a table's rows (booktabs).",
        "bottomrule" => "The table's bottom rule (booktabs).",
        // Spacing and breaks.
        "vspace" => "Adds vertical space of the length given; the starred form keeps it at a page's top.",
        "hspace" => "Adds horizontal space of the length given.",
        "vfill" => "Stretchable vertical space, filling what the page leaves.",
        "hfill" => "Stretchable horizontal space, filling what the line leaves.",
        "newpage" => "Ends the page here.",
        "clearpage" => "Ends the page here, and places the figures and tables still waiting.",
        "newline" => "Ends the line here, without ending the paragraph.",
        "linebreak" => "Breaks the line here, the line before stretched to the full width.",
        "pagebreak" => "Breaks the page here.",
        "noindent" => "Starts the paragraph without its indent.",
        "par" => "Ends the paragraph.",
        "smallskip" => "Adds a small vertical space.",
        "medskip" => "Adds a medium vertical space.",
        "bigskip" => "Adds a large vertical space.",
        // Definitions.
        "newcommand" => "Defines a new command, with its number of arguments.",
        "renewcommand" => "Redefines a command that exists.",
        "newenvironment" => "Defines a new environment.",
        "setlength" => "Sets a length (a margin, an indent, a space) to the value given.",
        "setcounter" => "Sets a counter (a page, section or footnote number) to the value given.",
        // Mathematics.
        "frac" => "A fraction: its first argument over its second.",
        "sqrt" => "A square root; an index in square brackets for another root.",
        "sum" => "A summation sign.",
        "int" => "An integral sign.",
        "mathbf" => "Bold letters in mathematics.",
        "mathrm" => "Upright letters in mathematics.",
        "mathit" => "Italic letters in mathematics.",
        "mathcal" => "Calligraphic capitals in mathematics.",
        "mathbb" => "Blackboard bold capitals (ℝ, ℕ) in mathematics (amssymb).",
        "text" => "Normal text inside mathematics (amsmath).",
        "left" => "A delimiter sized to what is between it and the matching \\right.",
        "right" => "Closes a delimiter \\left opened, at the same size.",
        // Slides.
        "frametitle" => "Sets the slide's title (beamer).",
        "framesubtitle" => "Sets the slide's subtitle (beamer).",
        "pause" => "Shows what follows on the next step of the slide (beamer).",
        "only" => "Shows its argument only on the steps given, taking no room on the others (beamer).",
        "onslide" => "Shows what follows only on the steps given (beamer).",
        "uncover" => "Shows its argument on the steps given, keeping its room on the others (beamer).",
        "alert" => "Highlights its argument (beamer).",
        "titlepage" => "Typesets the title page (beamer).",
        _ => return None,
    })
}

/// The name of the command a hover's signature (its first code block) is of, without its
/// backslash.
fn command_of(markdown: &str) -> Option<&str> {
    let first = markdown.lines().nth(1)?;
    let name = first.strip_prefix('\\')?;
    let end = name.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(name.len());
    // A one-character command (`\\`, `\,`) is a non-letter.
    let end = if end == 0 { name.chars().next()?.len_utf8() } else { end };
    Some(&name[..end])
}

/// The language server's description of a command, as a writer can use it: its signature, what
/// it does when it is a common one, where it comes from, and its definition only when that is
/// the project's own (`Defined in` one of its files).
pub(crate) fn tidy(markdown: &str) -> String {
    let Some(name) = command_of(markdown) else { return markdown.to_owned() };
    // Signature, then where it is defined, then the definition: blocks apart by a blank line.
    let blocks: Vec<&str> = markdown.split("\n\n").collect();
    let Some((signature, rest)) = blocks.split_first() else { return markdown.to_owned() };
    let mut out = (*signature).to_owned();
    if let Some(purpose) = purpose(name) {
        out.push_str("\n\n");
        out.push_str(purpose);
    }
    let own = rest.first().is_some_and(|place| place.starts_with("Defined in"));
    for block in rest {
        let definition = block.starts_with("```") || block.starts_with("~~~");
        if definition && !own {
            continue;
        }
        out.push_str("\n\n");
        out.push_str(block);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::tidy;

    #[test]
    fn a_package_command_says_what_it_does_without_the_package_inner_workings() {
        let server =
            "```latex\n\\textbf{}\n```\n\nbeamer (class), `beamerbaseoverlay.sty:629`\n\n```latex\n\\beamer@sortzero \\beamerx@\\textbf\n```";
        let shown = tidy(server);
        assert!(shown.contains("bold"), "{shown}");
        assert!(shown.contains("beamer (class)"), "{shown}");
        assert!(!shown.contains("beamer@sortzero"), "{shown}");
    }

    #[test]
    fn the_project_own_command_keeps_its_definition() {
        let server = "```latex\n\\R\n```\n\nDefined in `main.tex:3`\n\n```latex\n\\mathbb{R}\n```";
        assert!(tidy(server).contains("\\mathbb{R}"));
    }

    #[test]
    fn a_label_or_citation_is_left_as_it_is() {
        let server = "`sec:intro`: 1, page 1: Introduction";
        assert_eq!(tidy(server), server);
    }
}
