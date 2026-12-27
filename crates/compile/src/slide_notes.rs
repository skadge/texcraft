//! The speaker's notes of a beamer presentation (`\note`): what its sources ask to be done with
//! them, and the job of a second PDF that shows them, for a presentation whose PDF has none.
//!
//! beamer leaves the notes out of the PDF unless an option shows them, on the far half of pages
//! twice as wide or high (`show notes on second screen=right`) or on pages between the slides
//! (`show notes`). The second PDF has them between the slides, which keeps each note: on a second
//! screen a slide has room for its last one only.

use std::collections::BTreeSet;
use std::sync::Arc;

use texcraft_project::ProjectPath;

use crate::Job;
use crate::engine_choice::{MAX_FILES, arguments, candidates, code, scan};

/// Where beamer puts the notes beside a slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// What a presentation's sources say of its notes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SourceNotes {
    /// It has a `\note`.
    pub written: bool,
    /// They are shown beside the slides, on a second screen.
    pub beside: Option<Side>,
    /// They are shown on pages of their own.
    pub between: bool,
}

/// The width of the notes' text in the second PDF, in points: a narrow column, so that it reads
/// large in the presenter view. A line [`NOTE_RULE`] points high and as wide as the text is under
/// each note, [`NOTE_GAP`] points below it: a long note is drawn smaller to fit its page, and the
/// line tells how much.
pub const NOTE_WIDTH: f32 = 230.0;
pub const NOTE_RULE: f32 = 1.0;
pub const NOTE_GAP: f32 = 4.0;

/// What is added to the preamble for the second PDF: the notes shown, black on white, with nothing
/// else to see on their pages. A white dot at the top is text on the page of a note that is a picture
/// alone: a page without any is one of another PDF, put in whole.
fn preamble() -> String {
    format!(
        r"
\setbeameroption{{show notes}}
\setbeamercolor{{note page}}{{fg=black,bg=white}}
\setbeamerfont{{note page}}{{size=\normalsize}}
\newbox\texcraftnote
\newdimen\texcraftroom
\setbeamertemplate{{note page}}{{%
  \setbox\texcraftnote\hbox{{\begin{{minipage}}{{{NOTE_WIDTH}pt}}\raggedright\color{{black}}\insertnote\par\end{{minipage}}}}%
  \texcraftroom=\dimexpr\ht\texcraftnote+\dp\texcraftnote\relax
  \nointerlineskip\vbox to\paperheight{{\hsize\paperwidth\vbox to10pt{{\color{{white}}\tiny.\vss}}\hbox to\paperwidth{{\hskip10pt
    \ifdim\texcraftroom>\dimexpr\paperheight-30pt\relax
      \resizebox{{!}}{{\dimexpr\paperheight-30pt\relax}}{{\vbox{{\box\texcraftnote\vskip{NOTE_GAP}pt\hrule width{NOTE_WIDTH}pt height{NOTE_RULE}pt}}}}%
    \else\vbox{{\box\texcraftnote\vskip{NOTE_GAP}pt\hrule width{NOTE_WIDTH}pt height{NOTE_RULE}pt}}\fi\hss}}\vss}}}}
"
    )
}

/// What the sources of `job` say of the notes: its main document, and the files of the project
/// that it reads.
pub fn read(job: &Job) -> SourceNotes {
    let text = |path: &ProjectPath| job.files.iter().find(|(p, _)| p == path).map(|(_, b)| String::from_utf8_lossy(b));
    let mut found = SourceNotes::default();
    let mut seen: BTreeSet<ProjectPath> = BTreeSet::new();
    let mut queue = vec![job.main.clone()];
    while let Some(path) = queue.pop() {
        if seen.len() >= MAX_FILES || seen.contains(&path) {
            continue;
        }
        let Some(source) = text(&path) else { continue };
        seen.insert(path.clone());
        let mut reads = scan(&source).reads;
        for line in source.lines().map(code) {
            found.written |= has_note(line);
            for option in arguments(line, "\\setbeameroption") {
                found.option(&option);
            }
            // `\documentclass[notes]{beamer}`, `[notes=show]`.
            if let Some((options, _)) = line.split_once("\\documentclass[").and_then(|(_, rest)| rest.split_once(']')) {
                found.between |= options.split(',').any(|o| matches!(o.trim(), "notes" | "notes=show"));
            }
            reads.extend(arguments(line, "\\usetheme").into_iter().map(|t| format!("beamertheme{t}.sty")));
        }
        queue.extend(reads.iter().filter_map(|name| candidates(&path, name).into_iter().find(|c| text(c).is_some())));
    }
    found
}

impl SourceNotes {
    /// One of beamer's options, as `\setbeameroption` takes it: the last one says.
    fn option(&mut self, option: &str) {
        let (name, value) = option.split_once('=').map_or((option, ""), |(n, v)| (n, v.trim()));
        match name.trim() {
            "show notes" => (self.between, self.beside) = (true, None),
            "hide notes" => (self.between, self.beside) = (false, None),
            "show notes on second screen" => {
                self.between = false;
                self.beside = Some(match value {
                    "left" => Side::Left,
                    "top" => Side::Top,
                    "bottom" => Side::Bottom,
                    _ => Side::Right,
                });
            }
            _ => {}
        }
    }
}

/// Whether `code` has a `\note` (not `\notesize`, nor another command that starts so).
fn has_note(code: &str) -> bool {
    code.split("\\note").skip(1).any(|rest| rest.trim_start().starts_with(['{', '[', '<']))
}

/// `text` without the option that puts the notes on a second screen: it lays two pages on one, and
/// a later option does not undo that. `None` when it has none.
fn on_one_screen(text: &str) -> Option<String> {
    const SECOND: &str = "show notes on second screen";
    let mut changed = false;
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let options = arguments(code(line), "\\setbeameroption");
        let mut line = line.to_owned();
        for option in options.iter().filter(|o| o.trim().starts_with(SECOND)) {
            line = line.replace(option.as_str(), "show notes");
            changed = true;
        }
        out.push_str(&line);
    }
    changed.then_some(out)
}

/// The job of the second PDF, with the notes of `job` between its slides; `None` when its main
/// document has no `\begin{document}`.
pub fn job(job: &Job) -> Option<Job> {
    let mut out = job.clone();
    for (path, bytes) in out.files.iter_mut().filter(|(p, _)| matches!(p.extension().as_str(), "tex" | "sty" | "cls")) {
        if let Some(text) = std::str::from_utf8(bytes).ok().and_then(on_one_screen) {
            log::debug!("{path}: the notes are taken off the second screen");
            *bytes = Arc::from(text.into_bytes());
        }
    }
    let (_, bytes) = out.files.iter_mut().find(|(p, _)| *p == job.main)?;
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut at = 0;
    let begin = text.split_inclusive('\n').find_map(|line| {
        let here = code(line).find("\\begin{document}").map(|i| at + i);
        at += line.len();
        here
    })?;
    let (before, after) = text.split_at(begin);
    *bytes = Arc::from(format!("{before}{}{after}", preamble()).into_bytes());
    Some(out)
}

/// The pages of each frame, as beamer's `.nav` file lists them (its pages counted from 1, notes'
/// pages included): from 0, in order. Frames that overlap or go back are left out.
pub fn frames(nav: &str) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = Vec::new();
    for rest in nav.split("\\beamer@framepages").skip(1) {
        let mut numbers = rest.split(['{', '}']).map(str::trim).filter(|s| !s.is_empty()).map(str::parse::<usize>);
        let (Some(Ok(first)), Some(Ok(last))) = (numbers.next(), numbers.next()) else { continue };
        if first >= 1 && last >= first && out.last().is_none_or(|r| r.end < first) {
            out.push(first - 1..last);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job_of(files: &[(&str, &str)]) -> Job {
        let mut project = texcraft_project::Project::new();
        for (path, text) in files {
            project.add(ProjectPath::new(path).unwrap(), texcraft_project::Contents::from_bytes(text.as_bytes().to_vec())).unwrap();
        }
        project.set_main(&ProjectPath::new(files[0].0).unwrap()).unwrap();
        Job::from_project(&project, 1).unwrap()
    }

    #[test]
    fn the_notes_and_how_they_are_shown_are_read_from_the_files_the_talk_reads() {
        let talk = |preamble: &str, body: &str| format!("\\documentclass{{beamer}}\n{preamble}\n\\begin{{document}}\n{body}\n\\end{{document}}\n");
        let of = |main: &str, others: &[(&str, &str)]| read(&job_of(&[&[("talk.tex", main)], others].concat()));
        let none = SourceNotes::default();
        // Another talk of the folder, a comment, and commands of other names say nothing.
        let other = ("other.tex", "\\setbeameroption{show notes on second screen=left}\\note{x}");
        assert_eq!(of(&talk("% \\setbeameroption{show notes}", "\\notesize \\footnote{a}"), &[other]), none);
        assert_eq!(of(&talk("", "\\note<2>[item]{a}"), &[]), SourceNotes { written: true, ..none });
        let shown = of(
            &talk("\\usetheme{ours}", "\\input{part}"),
            &[("beamerthemeours.sty", "\\setbeameroption{show notes on second screen=top}"), ("part.tex", "\\note{b}")],
        );
        assert_eq!(shown, SourceNotes { written: true, beside: Some(Side::Top), between: false });
        assert!(of(&talk("\\setbeameroption{show notes on second screen}\\setbeameroption{show notes}", ""), &[]).between);
        assert_eq!(of(&talk("\\setbeameroption{show notes on second screen}", ""), &[]).beside, Some(Side::Right));
    }

    #[test]
    fn the_second_pdf_s_job_changes_only_the_preamble() {
        let source = "\\documentclass{beamer}\n% \\begin{document}\n\\begin{document}\nx\n\\end{document}\n";
        let before = job_of(&[("talk.tex", source), ("a.tex", "a")]);
        let after = job(&before).unwrap();
        let text = String::from_utf8(after.files.iter().find(|(p, _)| p.as_str() == "talk.tex").unwrap().1.to_vec()).unwrap();
        let (head, tail) = source.split_at(source.rfind("\\begin{document}").unwrap());
        assert!(text.starts_with(head) && text.ends_with(tail) && text.contains("show notes"));
        assert_eq!(before.files.len(), after.files.len());
        assert!(job(&job_of(&[("talk.tex", "no document")])).is_none());
        let beside = job_of(&[("talk.tex", source), ("a.sty", "\\setbeameroption{show notes on second screen=left} % é\n")]);
        let after = job(&beside).unwrap();
        let theme = &after.files.iter().find(|(p, _)| p.as_str() == "a.sty").unwrap().1;
        assert!(theme.starts_with(b"\\setbeameroption{show notes}"));
    }

    #[test]
    fn a_nav_file_gives_the_frames_and_damage_in_it_gives_none() {
        let nav = "\\headcommand {\\beamer@framepages {1}{1}}\n\\headcommand {\\beamer@framepages {3}{5}}\n";
        assert_eq!(frames(nav), [0..1, 2..5]);
        let damaged = "\\beamer@framepages {0}{2} \\beamer@framepages {4}{3} \\beamer@framepages {x}{99999999999999999999999} \\beamer@framepages";
        assert!(frames(damaged).is_empty());
        let overlapping = "\\beamer@framepages {2}{4}\\beamer@framepages {3}{5}";
        assert_eq!(frames(overlapping), vec![1..4; 1]);
    }
}
