//! Changing the case of a passage (issue #124): letters change, markup does not.

use texcraft_latex::case::{Case, change};

#[test]
fn every_case_changes_the_letters_of_the_text() {
    let text = "le choix d’un nom";
    assert_eq!(change(text, Case::Upper), "LE CHOIX D’UN NOM");
    assert_eq!(change("LE Choix", Case::Lower), "le choix");
    assert_eq!(change(text, Case::Title), "Le Choix D’un Nom");
    assert_eq!(change("LE CHOIX. Un NOM", Case::Sentence), "Le choix. un nom");
}

#[test]
fn letters_beyond_ascii_change_too() {
    assert_eq!(change("élève à l’école", Case::Upper), "ÉLÈVE À L’ÉCOLE");
    assert_eq!(change("straße", Case::Upper), "STRASSE");
}

#[test]
fn commands_and_what_they_name_keep_their_case() {
    let text = "voir \\emph{ce mot}, \\cite[p.~3]{Smith2020} et \\ref{sec:Intro}";
    assert_eq!(change(text, Case::Upper), "VOIR \\emph{CE MOT}, \\cite[p.~3]{Smith2020} ET \\ref{sec:Intro}");
    let env = "\\begin{itemize} \\item un \\end{itemize}";
    assert_eq!(change(env, Case::Upper), "\\begin{itemize} \\item UN \\end{itemize}");
}

#[test]
fn optional_arguments_formulas_and_comments_are_kept() {
    let text = "un \\textls[12]{mot} $x + Y$ et \\(a\\) % Note\nfin";
    assert_eq!(change(text, Case::Upper), "UN \\textls[12]{MOT} $x + Y$ ET \\(a\\) % Note\nFIN");
}

#[test]
fn a_word_inside_a_command_still_starts_a_word() {
    assert_eq!(change("un \\emph{mot} bref", Case::Title), "Un \\emph{Mot} Bref");
}

#[test]
fn unclosed_markup_does_not_lose_text() {
    for text in ["\\", "$x", "\\(a", "\\cite{key", "\\textls[1", "%", "a\\"] {
        for case in [Case::Upper, Case::Lower, Case::Title, Case::Sentence] {
            assert_eq!(change(text, case).chars().count(), text.chars().count(), "{text:?} as {case:?}");
        }
    }
}
