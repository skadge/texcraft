//! The project's search folders in a session (#111, [`texcraft_compile::search`]): what they are,
//! adding and removing one (its `latexmkrc`, a file of the project), and a build's messages about
//! them. A build that could not find a file the project has in a folder it does not search says
//! so in TeXCraft's words, and offers to add that folder ([`Session::search_folder_offered`]).

use serde_json::{Value, json};
use texcraft_compile::search::{self, SearchFolders};
use texcraft_compile::{Outcome, Severity};
use texcraft_project::{Contents, ProjectPath};

use crate::{Result, Session};

/// The last build's offers of a search folder.
#[derive(Debug, Default)]
pub(crate) struct State {
    /// For the last build's messages, by index: the folder whose search would have found the file
    /// it lacked.
    offered: Vec<(usize, String)>,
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

    /// Adds project folder `folder` to the search folders; whether it was not there already.
    pub fn add_search_folder(&mut self, folder: &str) -> Result<bool> {
        let folder = folder.trim().trim_matches('/');
        let main = self.project.main().cloned().ok_or("The project has no main document: its search folders are kept beside it.")?;
        if folder.is_empty() || !self.project_folders().iter().any(|f| f == folder) {
            return Err(format!("The project has no folder `{folder}`."));
        }
        let folders = self.search_folders().ok_or("The project has no main document.")?;
        if folders.covers(folder) {
            return Ok(false);
        }
        if search::folder_of(main.as_str()) == folder {
            return Err(format!("`{folder}` is the main document's folder: builds always search it."));
        }
        let file = ProjectPath::new(&folders.file).map_err(|e| e.to_string())?;
        let text = search::with_folder(self.project.text(&file).ok(), &search::written_for(folder, &main));
        self.write_search_file(&file, text)?;
        Ok(true)
    }

    /// Takes project folder `folder` out of the search folders.
    pub fn remove_search_folder(&mut self, folder: &str) -> Result<()> {
        let folder = folder.trim().trim_matches('/');
        let main = self.project.main().cloned().ok_or("The project has no main document.")?;
        let file = ProjectPath::new(&search::file_for(&main)).map_err(|e| e.to_string())?;
        let text = self.project.text(&file).map_err(|_| format!("`{folder}` is not a search folder: the project has no {}.", file.as_str()))?;
        let text =
            search::without_folder(text, folder, &main).ok_or_else(|| format!("`{folder}` is not one of {}'s search folders.", file.as_str()))?;
        self.write_search_file(&file, text)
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
                "Lines {} of {} set TEXINPUTS otherwise than with ensure_path('TEXINPUTS', …): TeXCraft does not read them.",
                f.unread.iter().map(usize::to_string).collect::<Vec<_>>().join(", "),
                f.file
            )
        });
        let searched = self.builds_search_folders();
        let builds = (!searched).then_some(
            "This engine's builds do not search these folders yet (retex's desktop embedding takes no search path): move the files next to the main document. Builds in the browser, latexmk and Overleaf search them.",
        );
        Ok(
            json!({"file": f.file, "exists": f.exists, "folders": f.folders, "unread": f.unread, "note": unread, "searchedByBuilds": searched, "builds": builds}),
        )
    }

    /// A finished build's messages about a file the project has in a folder builds do not
    /// search: said in TeXCraft's words instead of retex's shell advice (`TEXINPUTS=… retex …`),
    /// with the folder offered when builds would search it. The TeX Live packages the build
    /// lacked leave out those files.
    pub(crate) fn search_folder_messages(&mut self, outcome: &mut Outcome) {
        self.search.offered.clear();
        let Some(folders) = self.search_folders() else { return };
        let searches = self.builds_search_folders();
        let main_dir = self.project.main().map(|m| search::folder_of(m.as_str()).to_owned()).unwrap_or_default();
        let mut found_names = Vec::new();
        for (i, d) in outcome.diagnostics.iter_mut().enumerate() {
            if d.severity != Severity::Error {
                continue;
            }
            let Some(name) = search::missing_file(&d.message) else { continue };
            let files = search::files_named(&name, self.project.paths());
            let Some(file) = files.into_iter().find(|f| {
                let dir = search::folder_of(f.as_str());
                dir != main_dir && !(searches && folders.covers(dir))
            }) else {
                continue;
            };
            let folder = search::folder_of(file.as_str()).to_owned();
            d.help = advice(file, &folder, searches);
            found_names.push(name);
            if searches {
                self.search.offered.push((i, folder));
            }
        }
        outcome.missing.retain(|l| match l {
            texcraft_compile::missing::Lack::File { file, .. } => !found_names.iter().any(|n| n == file),
            texcraft_compile::missing::Lack::TexLive => true,
        });
    }

    /// The folder the last build's message `index` offers to add to the search folders.
    pub fn search_folder_offered(&self, index: usize) -> Option<&str> {
        self.search.offered.iter().find(|(i, _)| *i == index).map(|(_, f)| f.as_str())
    }

    /// The last build's offers, for `build.result`: each message's index and folder.
    pub(crate) fn search_folder_offers(&self) -> Value {
        Value::Array(
            self.search
                .offered
                .iter()
                .map(|(i, f)| json!({"diagnostic": i, "folder": f, "command": "build.add_search_folder", "params": {"folder": f}}))
                .collect(),
        )
    }
}

/// What to do about project file `file`, in `folder`, that a build did not find; `searches`: whether
/// builds search the project's search folders.
fn advice(file: &ProjectPath, folder: &str, searches: bool) -> Vec<String> {
    let name = file.file_name();
    if searches {
        return vec![
            format!("{name} is in the project, in {folder}/, but builds look next to the main document and in TeX Live only"),
            format!(
                "add {folder}/ to this project's search folders (Settings › Building, or the command build.add_search_folder), or move {name} next to the main document"
            ),
        ];
    }
    vec![
        format!("{name} is in the project, in {folder}/, but builds look next to the main document and in TeX Live only"),
        format!(
            "move {name} next to the main document: desktop builds cannot search other folders of the project yet (the project's search folders are used by builds in the browser, latexmk and Overleaf)"
        ),
    ]
}
