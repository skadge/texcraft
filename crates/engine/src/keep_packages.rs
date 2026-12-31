//! Keeping the document's packages with the project (#273, [`texcraft_compile::keep`]): copies of
//! the classes and packages its last build read, in the project's `packages` folder, which builds
//! then look in before TeX Live. The document goes on being typeset with them when TeX Live's
//! change, here and wherever the project goes.

use serde_json::{Value, json};
use texcraft_compile::search::PACKAGES;

use crate::{Result, Session};

/// Whether project file `path` is in the folder of kept packages.
pub(crate) fn is_kept(path: &str) -> bool {
    below(path).is_some()
}

/// `path` below the folder of kept packages, if it is in it.
fn below(path: &str) -> Option<&str> {
    path.strip_prefix(PACKAGES)?.strip_prefix('/')
}

impl Session {
    /// How many files the project's folder of kept packages has.
    pub fn kept_packages(&self) -> usize {
        self.project.paths().filter(|p| is_kept(p.as_str())).count()
    }

    /// Why the packages cannot be kept now, if they cannot.
    pub(crate) fn can_keep_packages(&self) -> Result<()> {
        if cfg!(not(all(feature = "retex", not(target_arch = "wasm32")))) {
            return Err(
                "Keeping packages with the project needs the desktop app. A project that has them builds with them in the browser too.".to_owned()
            );
        }
        let main = self.project.main().ok_or("The project has no main document.")?;
        let built = self.last.as_ref().is_some_and(|o| o.status == texcraft_compile::Status::Built && o.synctex.is_some());
        if self.is_building() {
            return Err("A build is running: wait for it, or stop it, first.".to_owned());
        }
        if !built || self.last_of.as_ref() != Some(main) {
            return Err("Compile the document first: its last build says which packages it uses.".to_owned());
        }
        Ok(())
    }

    /// Copies the classes and packages the last build read into the project, and has builds look
    /// there first. Those there already stay as they are, or with `update` are replaced by the
    /// current ones. Every file is read before the project changes.
    #[cfg(all(feature = "retex", not(target_arch = "wasm32")))]
    pub(crate) fn keep_packages(&mut self, update: bool) -> Result<Value> {
        use texcraft_compile::keep;
        use texcraft_project::{Contents, ProjectPath};

        self.can_keep_packages()?;
        let main = self.project.main().cloned().ok_or("The project has no main document.")?;
        let last = self.last.as_ref().ok_or("Compile the document first.")?;
        let read = |from: &std::path::Path| -> Result<Contents> {
            // An agent's session reads only under its roots (AGENTS.md rule 18).
            let from = match &self.roots {
                // A link in a TeX tree may lead out of it: the resolved path is the one checked.
                Some(roots) => roots.check(from, crate::file_access::Access::Read)?,
                None => from.to_path_buf(),
            };
            std::fs::read(&from).map(Contents::from_bytes).map_err(|e| format!("reading {}: {e}", from.display()))
        };
        let path = |below: &str| ProjectPath::new(&format!("{PACKAGES}/{below}")).map_err(|e| e.to_string());

        let mut new = Vec::new();
        for file in keep::read_by_build(last, &main) {
            let to = path(&file.to)?;
            if self.project.get(&to).is_none() {
                new.push((to, read(&file.from)?));
            }
        }
        let (mut changed, mut unchanged, mut left) = (Vec::new(), 0, Vec::new());
        let there: Vec<ProjectPath> = self.project.paths().filter(|p| is_kept(p.as_str())).cloned().collect();
        if update && !there.is_empty() {
            let mut current = keep::Current::new(last, self.dir.as_deref(), &main);
            for file in there {
                let Some(from) = below(file.as_str()).and_then(|b| current.of(b)) else {
                    left.push(file.as_str().to_owned());
                    continue;
                };
                let contents = read(&from)?;
                if self.project.get(&file) == Some(&contents) {
                    unchanged += 1;
                } else {
                    changed.push((file, contents));
                }
            }
        } else {
            unchanged = there.len();
        }
        if new.is_empty() && self.kept_packages() == 0 {
            return Err("The last build used no class or package from outside the project.".to_owned());
        }
        if self.project.len() + new.len() >= texcraft_project::MAX_FILES {
            return Err(format!("The project would have more than the {} files it may have.", texcraft_project::MAX_FILES));
        }

        let names = |files: &[(ProjectPath, Contents)]| files.iter().map(|(p, _)| p.as_str().to_owned()).collect::<Vec<_>>();
        let (added, updated) = (names(&new), names(&changed));
        for (file, contents) in new {
            self.project.add(file, contents).map_err(|e| e.to_string())?;
        }
        for (file, contents) in changed {
            self.project.set(&file, contents).map_err(|e| e.to_string())?;
        }
        self.touch();
        self.search_packages_in(PACKAGES)?;
        Ok(json!({"folder": PACKAGES, "added": added, "updated": updated, "unchanged": unchanged, "left": left}))
    }

    #[cfg(not(all(feature = "retex", not(target_arch = "wasm32"))))]
    pub(crate) fn keep_packages(&mut self, _update: bool) -> Result<Value> {
        self.can_keep_packages()?;
        Ok(json!({"folder": PACKAGES}))
    }
}
