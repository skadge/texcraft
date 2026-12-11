//! Indentation as a file already has it (#122).

use texcraft_latex::indent::{Unit, detect};

#[test]
fn a_files_steps_of_spaces_are_its_level() {
    let four = "\\begin{itemize}\n    \\item One\n    \\begin{enumerate}\n        \\item Two\n    \\end{enumerate}\n\\end{itemize}\n";
    assert_eq!(detect(four), Some(Unit::Spaces(4)));
    let two = "\\begin{itemize}\n  \\item One\n  \\begin{enumerate}\n    \\item Two\n  \\end{enumerate}\n\\end{itemize}\n";
    assert_eq!(detect(two), Some(Unit::Spaces(2)));
}

#[test]
fn tabs_win_when_most_indented_lines_start_with_one() {
    let tabs = "\\begin{itemize}\n\t\\item One\n\t\\item Two\n  \\item Three\n\\end{itemize}\n";
    assert_eq!(detect(tabs), Some(Unit::Tab));
}

#[test]
fn blank_lines_and_lined_up_continuations_are_not_levels() {
    let text = "\\begin{figure}\n    \\centering\n\n    \\includegraphics{a}\n    \\caption{A long caption that goes on\n                    and on}\n\\end{figure}\n";
    assert_eq!(detect(text), Some(Unit::Spaces(4)));
}

#[test]
fn a_file_without_indentation_says_nothing() {
    assert_eq!(detect("\\section{A}\nText.\n\nMore text.\n"), None);
}
