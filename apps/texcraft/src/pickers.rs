//! The native file dialogs, through craft-dialogs' file service: it never blocks the event loop,
//! gives a saved name without an extension the one of its format, and asks before a name so
//! completed replaces a file the dialog did not ask about.

use craft_dialogs::Wake;
use craft_dialogs::service::{ExtensionPolicy, FilePanels, FileService, ReplaceWords};
use craft_host::{Files, PickId, Picked};
use std::path::PathBuf;
use texcraft_ui_egui::i18n::t;
use texcraft_ui_egui::{Pick, PickKind, PickRequest};

pub struct Pickers {
    files: FileService,
    panels: FilePanels,
    /// The dialogs asked for and not answered yet.
    open: Vec<(PickId, Pick)>,
}

impl Pickers {
    pub fn new(wake: Wake) -> Self {
        let (files, panels) = FileService::new(wake);
        // Capitals the user typed are kept.
        let panels = panels.extension_policy(ExtensionPolicy { lowercase: false, ..ExtensionPolicy::default() });
        Self { files, panels, open: Vec::new() }
    }

    pub fn ask(&mut self, req: PickRequest) {
        let pick = req.pick;
        self.open.push((self.files.pick(request(req)), pick));
    }

    /// Shows the dialogs asked for, and gives the answers that came: the paths chosen, or why no
    /// dialog could be shown.
    pub fn answers(&mut self, frame: Option<&eframe::Frame>) -> Vec<(Pick, Result<Vec<PathBuf>, String>)> {
        // In the language of the moment.
        self.panels.set_replace_words(ReplaceWords {
            title: t("Replace the File?").to_owned(),
            question: t("“{name}” already exists. Replace it?").to_owned(),
            replace: t("Replace").to_owned(),
            cancel: t("Cancel").to_owned(),
        });
        self.panels.pump(frame);
        let mut answers = Vec::new();
        self.open.retain(|&(id, pick)| {
            let Some(picked) = self.files.take_answer(id) else { return true };
            answers.extend(paths(picked).map(|a| (pick, a)));
            false
        });
        answers
    }
}

fn request(req: PickRequest) -> craft_host::PickRequest {
    let kind = match req.kind {
        PickKind::Folder => craft_host::PickKind::Folder,
        PickKind::OpenFiles => craft_host::PickKind::OpenMany,
        PickKind::SaveFile => craft_host::PickKind::Save,
    };
    let mut out = craft_host::PickRequest::new(kind, format!("{:?}", req.pick)).title(req.title);
    out.directory = req.directory;
    if let Some((name, extensions)) = req.filter {
        out = out.filter(name, &extensions);
    }
    if kind == craft_host::PickKind::Save
        && let (Some(filter), Some(extension)) = (out.filters.first_mut(), extension(req.file_name.as_deref()))
    {
        // One type is offered: the one of the name.
        filter.extensions = vec![extension.clone()];
        // Linux's dialog leaves the extension out of the name it shows, unless the type has a
        // pattern that matches it.
        if cfg!(all(unix, not(target_os = "macos"))) {
            filter.extensions.extend(as_pattern(&extension));
        }
        out.suggested_extension = Some(extension);
    }
    out.file_name = req.file_name;
    out
}

fn extension(name: Option<&str>) -> Option<String> {
    name.and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase()).filter(|e| !e.is_empty())
}

/// `pdf` as a pattern that matches only it: `pd[f]`.
fn as_pattern(extension: &str) -> Option<String> {
    let last = extension.chars().next_back().filter(char::is_ascii_alphanumeric)?;
    Some(format!("{}[{last}]", &extension[..extension.len() - 1]))
}

/// What an answer hands the window: the paths chosen (a Save dialog's one name included), why no
/// dialog could be shown, or nothing (cancelled).
fn paths(picked: Picked) -> Option<Result<Vec<PathBuf>, String>> {
    match picked {
        Picked::Paths(paths) if !paths.is_empty() => Some(Ok(paths)),
        Picked::Saved { path, .. } => Some(Ok(vec![path])),
        Picked::Unavailable(reason) | Picked::Failed(reason) => Some(Err(reason)),
        Picked::Paths(_) | Picked::Cancelled | Picked::Contents(_) | Picked::Downloaded(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(name: &str, extension: &'static str) -> PickRequest {
        PickRequest {
            pick: Pick::SavePdf,
            kind: PickKind::SaveFile,
            title: "Save".to_owned(),
            directory: None,
            file_name: Some(name.to_owned()),
            filter: Some(("Files".to_owned(), vec![extension])),
        }
    }

    /// What the window is told when a dialog that suggests `name` answers `answer`.
    fn told(name: &str, extension: &'static str, answer: Picked) -> Vec<Result<Vec<PathBuf>, String>> {
        let mut pickers = Pickers::new(Wake::none());
        pickers.files.answer_next(answer).unwrap();
        pickers.ask(save(name, extension));
        pickers.answers(None).into_iter().map(|(_, a)| a).collect()
    }

    fn saved(path: &str) -> Picked {
        Picked::Saved { path: path.into(), file_type: None }
    }

    #[test]
    fn a_saved_file_has_the_extension_of_its_format() {
        let whole = |path: &str| vec![Ok(vec![PathBuf::from(path)])];
        assert_eq!(told("paper.pdf", "pdf", saved("/nowhere/paper.pdf")), whole("/nowhere/paper.pdf"));
        assert_eq!(told("paper.pdf", "pdf", saved("/nowhere/paper")), whole("/nowhere/paper.pdf"));
        assert_eq!(told("paper.md", "md", saved("/nowhere/other")), whole("/nowhere/other.md"));
        assert_eq!(told("paper.synctex.gz", "gz", saved("/nowhere/paper.synctex.gz")), whole("/nowhere/paper.synctex.gz"));
        assert_eq!(told("paper.pdf", "pdf", saved("/nowhere/Paper.PDF")), whole("/nowhere/Paper.PDF"), "as typed");
    }

    #[test]
    fn only_a_choice_or_a_problem_is_told() {
        assert_eq!(told("a.pdf", "pdf", Picked::Cancelled), []);
        assert!(matches!(told("a.pdf", "pdf", Picked::Unavailable("no portal".into()))[..], [Err(_)]));
    }
}
