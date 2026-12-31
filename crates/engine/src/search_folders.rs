//! The project's search folders in a session (#111, [`texcraft_compile::search`]): what they are,
//! adding and removing one (its `latexmkrc`, a file of the project), and a build's messages about
//! them. A build that could not find a file the project has in a folder it does not search says
//! so in TeXCraft's words, and offers to add that folder ([`Session::search_folder_offered`]).

use serde_json::{Value, json};
use texcraft_compile::search::{self, Kind, SearchFolders};
use texcraft_compile::{Outcome, Severity};
use texcraft_project::{Contents, ProjectPath};

use crate::{Result, Session};

/// The last build's offers of a search folder.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// For the last build's messages, by index: the folder whose search would have found the file
    /// it lacked, and what it is searched for.
    offered: Vec<(usize, String, Kind)>,
}

impl Session {
    /// The project's search folders, as its `latexmkrc` sets them; `None` without a main document.
    pub fn search_folders(&self) -> Option<SearchFolders> {
        let main = self.project.main()?;
        let file = ProjectPath::new(&search::file_for(main)).ok();
        let text = file.as_ref().and_then(|f| self.project.text(f).ok());
        Some(search::read(main, text, self.project.paths()))
    }

    /// The project's folders (with a file in them), sorted: those a search folder can be.
    pub fn project_folders(&self) -> Vec<String> {
        let mut folders: Vec<String> = self.project.paths().filter_map(|p| p.as_str().rsplit_once('/').map(|(d, _)| d.to_owned())).collect();
        let mut all = std::collections::BTreeSet::new();
        for f in folders.drain(..) {
            let mut at = f.as_str();
            loop {
                all.insert(at.to_owned());
                match at.rsplit_once('/') {
                    Some((up, _)) => at = up,
                    None => break,
                }
            }
        }
        all.into_iter().collect()
    }

    /// Adds project folder `folder` to the folders searched for `kind`; whether it was not there already.
    pub fn add_search_folder(&mut self, folder: &str, kind: Kind) -> Result<bool> {
        let folder = folder.trim().trim_matches('/');
        let main = self.project.main().cloned().ok_or("The project has no main document: its search folders are kept beside it.")?;
        // `` is the project's top folder, which every project has (#133).
        if !folder.is_empty() && !self.project_folders().iter().any(|f| f == folder) {
            return Err(format!("The project has no folder `{folder}`."));
        }
        let folders = self.search_folders().ok_or("The project has no main document.")?;
        if folders.covers(folder, kind) {
            return Ok(false);
        }
        if search::folder_of(main.as_str()) == folder {
            let name = if folder.is_empty() { "The project's top folder".to_owned() } else { format!("`{folder}`") };
            return Err(format!("{name} is the main document's folder: builds always search it."));
        }
        let file = ProjectPath::new(&folders.file).map_err(|e| e.to_string())?;
        let text = search::with_folder(self.project.text(&file).ok(), &search::written_for(folder, &main), kind);
        self.write_search_file(&file, text)?;
        Ok(true)
    }

    /// Takes project folder `folder` out of the folders searched for `kind`.
    pub fn remove_search_folder(&mut self, folder: &str, kind: Kind) -> Result<()> {
        let folder = folder.trim().trim_matches('/');
        let main = self.project.main().cloned().ok_or("The project has no main document.")?;
        let file = ProjectPath::new(&search::file_for(&main)).map_err(|e| e.to_string())?;
        let text = self.project.text(&file).map_err(|_| format!("`{folder}` is not a search folder: the project has no {}.", file.as_str()))?;
        let text = search::without_folder(text, folder, kind, &main)
            .ok_or_else(|| format!("`{folder}` is not one of {}'s search folders.", file.as_str()))?;
        let text = if kind == Kind::Files { search::without_lua(&text, &search::written_for(folder, &main)) } else { text };
        self.write_search_file(&file, text)
    }

    /// Has builds look in project folder `folder` before TeX Live, for Lua modules too: first
    /// adds it to the search folders when it is not among them.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn search_packages_in(&mut self, folder: &str) -> Result<()> {
        self.add_search_folder(folder, Kind::Files)?;
        let main = self.project.main().cloned().ok_or("The project has no main document.")?;
        let file = ProjectPath::new(&search::file_for(&main)).map_err(|e| e.to_string())?;
        let old = self.project.text(&file).map_err(|e| e.to_string())?;
        let text = search::with_lua(old, &search::written_for(folder, &main));
        if text == old { Ok(()) } else { self.write_search_file(&file, text) }
    }

    fn write_search_file(&mut self, file: &ProjectPath, text: String) -> Result<()> {
        if self.project.get(file).is_some() {
            return self.write_text(file, text, crate::Origin::Local);
        }
        self.project.add(file.clone(), Contents::Text(text)).map_err(|e| e.to_string())?;
        self.touch();
        Ok(())
    }

    /// What `build.search_folders` says.
    pub(crate) fn search_folders_info(&self) -> Result<Value> {
        let f = self.search_folders().ok_or("The project has no main document: its search folders are kept beside it.")?;
        let unread = (!f.unread.is_empty()).then(|| {
            format!(
                "Lines {} of {} set TEXINPUTS or TEXFONTS otherwise than with ensure_path('TEXINPUTS', …) or ensure_path('TEXFONTS', …): TeXCraft does not read them.",
                f.unread.iter().map(usize::to_string).collect::<Vec<_>>().join(", "),
                f.file
            )
        });
        Ok(json!({"file": f.file, "exists": f.exists, "folders": f.folders, "unread": f.unread, "note": unread}))
    }

    /// A finished build's messages about a file or a font the project has in a folder builds do not
    /// search: said in TeXCraft's words instead of retex's advice for its command line, with the
    /// folder offered. The TeX Live packages the build
    /// lacked leave out those files.
    pub(crate) fn search_folder_messages(&mut self, outcome: &mut Outcome) {
        self.search.offered.clear();
        // What the packages kept with the project (#273) say as they load is not about the
        // document: from TeX Live they are not heard either.
        outcome.diagnostics.retain(|d| d.severity > Severity::Note || !d.file.as_deref().is_some_and(crate::keep_packages::is_kept));
        let Some(folders) = self.search_folders() else { return };
        let main_dir = self.project.main().map(|m| search::folder_of(m.as_str()).to_owned()).unwrap_or_default();
        let mut found_names = Vec::new();
        for (i, d) in outcome.diagnostics.iter_mut().enumerate() {
            if d.severity != Severity::Error {
                continue;
            }
            let (kind, name, files) = if let Some(font) = search::missing_font(&d.message) {
                (Kind::Fonts, font.to_owned(), search::fonts_named(font, self.project.paths()))
            } else if let Some(name) = search::missing_file(&d.message) {
                let files = search::files_named(&name, self.project.paths());
                (Kind::Files, name, files)
            } else {
                continue;
            };
            let Some(file) = files.into_iter().find(|f| {
                let dir = search::folder_of(f.as_str());
                dir != main_dir && !folders.covers(dir, kind)
            }) else {
                continue;
            };
            let folder = search::folder_of(file.as_str()).to_owned();
            d.help = advice(file, &folder, kind);
            found_names.push(name);
            self.search.offered.push((i, folder, kind));
        }
        outcome.missing.retain(|l| match l {
            texcraft_compile::missing::Lack::File { file, .. } => !found_names.iter().any(|n| n == file),
            texcraft_compile::missing::Lack::TexLive => true,
        });
    }

    /// The folder the last build's message `index` offers to add to the search folders, and what
    /// for.
    pub fn search_folder_offered(&self, index: usize) -> Option<(&str, Kind)> {
        self.search.offered.iter().find(|(i, ..)| *i == index).map(|(_, f, kind)| (f.as_str(), *kind))
    }

    /// The last build's offers, for `build.result`: each message's index and folder.
    pub(crate) fn search_folder_offers(&self) -> Value {
        Value::Array(
            self.search
                .offered
                .iter()
                .map(|(i, f, kind)| json!({"diagnostic": i, "folder": f, "command": "build.add_search_folder", "params": {"folder": f, "for": kind}}))
                .collect(),
        )
    }
}

/// What to do about project file `file`, in `folder`, that a build did not find.
fn advice(file: &ProjectPath, folder: &str, kind: Kind) -> Vec<String> {
    let name = file.file_name();
    let (in_it, it) = if folder.is_empty() {
        ("in the project's top folder".to_owned(), "the project's top folder".to_owned())
    } else {
        (format!("in {folder}/"), format!("{folder}/"))
    };
    let where_from = match kind {
        Kind::Files => "builds look next to the main document and in TeX Live only",
        Kind::Fonts => "builds look for fonts next to the main document, among the installed ones and in TeX Live only",
    };
    vec![
        format!("{name} is in the project, {in_it}, but {where_from}"),
        format!(
            "add {it} to this project's search folders (Settings › Building, or the command build.add_search_folder), or move {name} next to the main document"
        ),
    ]
}
