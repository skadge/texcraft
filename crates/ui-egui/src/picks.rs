//! Choosing files and folders. The interface does not show native pickers itself: it queues a
//! [`PickRequest`], the shell shows it (the desktop app through craft-dialogs, which never blocks
//! the event loop) and hands the answer back with [`App::picked`]. A shell without pickers (the
//! web app, for now) leaves them off, and the interface asks for a typed path instead.

use std::path::PathBuf;

use serde_json::json;

use crate::App;
use crate::drop::Item;

/// What a pick is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    OpenProject,
    SaveProjectAs,
    /// The folder to make a folder named as the untitled project in, and save it there.
    SaveProjectIn,
    SavePdf,
    /// Where to save one of the last build's files (`build.save_output`), by its kind.
    SaveOutput(&'static str),
    /// Where to write an export of the project.
    Export(texcraft_engine::Export, Option<texcraft_engine::ExportLayout>),
    AddFiles,
    /// An image to copy into the project and make a figure of (the figure picker's Add an
    /// Image from Your Computer…).
    FigureImage,
    /// Zip files to unzip into the project (Import a Zip File).
    ImportZip,
    /// A new or empty folder for a project made from a template.
    TemplateFolder,
    /// Import a Project's Change…: the folder new projects go in.
    CloneFolder,
    /// Import a Project's Zip File: the zip a new project is made of.
    ImportProjectZip,
    /// Import a Project's Folder in the browser: a folder whose files become a project kept in
    /// the browser (the desktop opens a folder where it is, with `OpenProject`).
    ImportProjectFolder,
    /// The file another editor keeps its shortcuts in (Import Shortcuts…).
    Shortcuts,
}

/// The kind of native dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickKind {
    Folder,
    OpenFiles,
    SaveFile,
}

#[derive(Debug, Clone)]
pub struct PickRequest {
    pub pick: Pick,
    pub kind: PickKind,
    /// Translated.
    pub title: String,
    pub directory: Option<PathBuf>,
    pub file_name: Option<String>,
    /// (translated name, extensions) of a file-type filter.
    pub filter: Option<(String, Vec<&'static str>)>,
}

impl App {
    /// Whether the shell shows native pickers for [`App::take_picks`].
    pub fn set_native_pickers(&mut self, on: bool) {
        self.native_pickers = on;
    }

    /// The picks to show, oldest first.
    pub fn take_picks(&mut self) -> Vec<PickRequest> {
        std::mem::take(&mut self.picks)
    }

    /// The answer to a pick: the paths chosen (never empty).
    pub fn picked(&mut self, pick: Pick, paths: Vec<PathBuf>) {
        let Some(first) = paths.first().map(|p| p.display().to_string()) else { return };
        match pick {
            Pick::OpenProject => {
                crate::import::folder_opened(self);
                self.open_project(&first);
            }
            Pick::SaveProjectAs => {
                if self.run("project.save_as", json!({"path": first})).is_some() {
                    self.remember_project();
                    if let Some(next) = self.after_save.take() {
                        self.proceed(next);
                    }
                }
            }
            Pick::SaveProjectIn => {
                let Some(name) = self.pending_name.take() else { return };
                let folder = std::path::Path::new(&first).join(&name);
                if folder.exists() {
                    let said = tl!("There is already a folder named {name} there: choose another place or name.");
                    self.view.status = Some((said.replace("{name}", &name), true));
                } else if self.run("project.save_as", json!({"path": folder.display().to_string()})).is_some() {
                    self.remember_project();
                    self.view.status = Some((tl!("The project is saved as {name}.").replace("{name}", &name), false));
                }
            }
            Pick::SavePdf => {
                self.run("build.save_pdf", json!({"path": first}));
            }
            Pick::Export(format, layout) => self.export_to(format, layout, &first),
            Pick::SaveOutput(kind) => self.save_output(kind, &first),
            Pick::TemplateFolder => self.template_folder_chosen(first),
            Pick::AddFiles => self.import_items(paths.into_iter().map(Item::Path).collect(), false),
            Pick::FigureImage => self.add_figure_image(Item::Path(PathBuf::from(&first))),
            Pick::ImportZip => self.unzip_items(paths.into_iter().map(Item::Path).collect()),
            Pick::CloneFolder => crate::import::parent_chosen(self, std::path::Path::new(&first)),
            Pick::ImportProjectZip => crate::import::zip_chosen(self, std::path::Path::new(&first)),
            Pick::Shortcuts => crate::shortcut_import::chosen(self, &first),
            // The browser hands its files over with `import_folder_project`.
            Pick::ImportProjectFolder => {}
        }
    }

    /// Files the user chose or dropped, by path and contents (the browser has no paths on disk):
    /// a file's name, or for the files of a dropped folder their path from the folder's name.
    /// They are added to the project at the top level, a zip file asked about first; on the
    /// start page a folder or a zip file makes a new project. Dropped ones (read after
    /// [`App::take_dropped_files`]) make a figure in the formatted view when they are one image,
    /// as on the desktop.
    pub fn add_files(&mut self, files: Vec<(String, Vec<u8>)>) {
        let items = files.into_iter().map(|(name, bytes)| Item::Bytes(name.replace('\\', "/"), bytes)).collect();
        let dropped = std::mem::take(&mut self.reading_drop);
        self.import_items(items, dropped);
    }

    /// Files dropped on the window this frame: added to the project (from their path on the
    /// desktop, their contents in the browser). While files are dragged over, says what a drop does.
    pub(crate) fn dropped_files(&mut self, ctx: &egui::Context) {
        let (dropped, hovered) = ctx.input(|i| (i.raw.dropped_files.clone(), i.raw.hovered_files.clone()));
        if !hovered.is_empty() {
            let t = self.tokens;
            let screen = ctx.content_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("drop-files")));
            painter.rect_filled(screen, 0.0, t.canvas.gamma_multiply(0.85));
            painter.rect_stroke(screen.shrink(12.0), t.corner(), egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
            painter.text(screen.center(), egui::Align2::CENTER_CENTER, self.drop_says(&hovered), t.title(), t.text);
        }
        if dropped.is_empty() {
            return;
        }
        self.drop_at = ctx.input(|i| i.pointer.hover_pos());
        // On the desktop a dropped file has its path on disk; in the browser only a name, and
        // its contents are read asynchronously by the shell (`take_dropped_files`).
        if cfg!(target_arch = "wasm32") {
            self.dropped.extend(dropped);
        } else {
            self.import_items(dropped.iter().map(|f| Item::Path(f.path().to_path_buf())).collect(), true);
        }
    }

    /// What dropping `hovered` does, for the overlay shown while they are dragged over.
    fn drop_says(&self, hovered: &[egui::HoveredFile]) -> &'static str {
        let paths: Vec<&std::path::Path> = hovered.iter().filter_map(|h| h.path.as_deref()).collect();
        let zip = |p: &&std::path::Path| p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("zip"));
        let known = !paths.is_empty();
        if self.start {
            return if known && paths.iter().any(|p| p.is_dir()) {
                tl!("Drop to open the folder as a project")
            } else if known && paths.iter().any(zip) {
                tl!("Drop to make a new project from the zip file")
            } else {
                tl!("Drop a folder or a zip file to make a new project from it")
            };
        }
        if known && paths.iter().all(zip) {
            tl!("Drop to unzip into the project, or to add the zip file")
        } else {
            tl!("Drop to add the files and folders to the project")
        }
    }

    /// An image dropped while the formatted view is shown becomes a figure after the block holding
    /// the caret (`figure.insert`), its caption left for the figure dialog. Dropped at `pointer` on
    /// a slide the caret is not in, it goes in that slide: after the block under the pointer, else
    /// at the end of the slide's content.
    pub(crate) fn figure_for_drop(&mut self, image: &str, pointer: Option<egui::Pos2>) {
        let Some(path) = self.session.current().cloned() else { return };
        let is_image = texcraft_engine::project::ProjectPath::new(image).is_ok_and(|p| texcraft_engine::cmd::is_image(&p));
        if !is_image || !self.editor.formatted.shows(&path) {
            return;
        }
        crate::editor::send_edits(self);
        let Ok(mut text) = self.session.project().text(&path).map(str::to_owned) else { return };
        let mut caret = crate::formatted_edit::caret_byte(self).min(text.len());
        let dropped_on = pointer.and_then(|p| self.editor.formatted.slide_under(p, caret)).filter(|b| *b <= text.len());
        if let Some(byte) = dropped_on {
            caret = byte;
        }
        // An empty style or heading the caret stands in (Bold pressed, nothing typed) is not left.
        if dropped_on.is_none()
            && let Some(empty) = texcraft_latex::edit::empty_markup_at(&text, caret)
        {
            let d = &mut self.editor.source.doc;
            let (s, e) = (d.buffer.byte_to_char(empty.start), d.buffer.byte_to_char(empty.end));
            let before = d.selection.clone();
            let after = texcraft_buffer::Selection::single(s, s);
            if d.buffer.edit(texcraft_buffer::Transaction::replace(s, e, ""), &before, &after, texcraft_buffer::EditKind::Other).is_ok() {
                d.selection = after;
                crate::editor::send_edits(self);
                text = self.session.project().text(&path).map(str::to_owned).unwrap_or(text);
                caret = empty.start;
            }
        }
        // Where a table goes: in the item holding the caret, not in the preamble or after the body.
        let at = texcraft_latex::edit::block_point(&text, caret);
        let stem = image.rsplit('/').next().unwrap_or(image).rsplit_once('.').map_or(image, |(s, _)| s).to_owned();
        let label: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':')).collect();
        let chars = text.get(..at).map_or(0, |s| s.chars().count());
        let params = json!({"path": path.as_str(), "at": chars, "image": image, "width": 0.8, "placement": "htbp", "label": format!("fig:{label}")});
        if let Some(done) = self.run("figure.insert", params) {
            // The caret in the new figure's caption, where its text goes next.
            let caption = done["inserted"].as_str().and_then(|s| s.find("\\caption{")).map(|i| at + i + "\\caption{".len());
            self.editor.sync(Some(&path), &self.session);
            if let Some(byte) = caption {
                let d = &mut self.editor.source.doc;
                let c = d.buffer.byte_to_char(byte.min(d.buffer.text().len()));
                d.selection = texcraft_buffer::Selection::single(c, c);
                d.buffer.seal();
                self.editor.formatted.editing.reveal = true;
            }
            let said = tl!("{image} is in a new figure: give it a caption with Edit Figure….").replace("{image}", image);
            self.view.status = Some((said, false));
        }
    }

    /// An image the browser read for the figure picker's Add an Image from Your Computer…: copied
    /// into the project beside its other images and made a figure at the caret.
    pub fn add_figure_file(&mut self, name: String, bytes: Vec<u8>) {
        self.add_figure_image(Item::Bytes(name.replace('\\', "/"), bytes));
    }

    /// Files dropped in the browser, for the shell to read and give to [`App::add_files`].
    pub fn take_dropped_files(&mut self) -> Vec<egui::DroppedFileHandle> {
        let dropped = std::mem::take(&mut self.dropped);
        self.reading_drop |= !dropped.is_empty();
        dropped
    }

    /// A pick the shell could not show: its reason goes to the status line.
    pub fn pick_failed(&mut self, reason: String) {
        self.view.status = Some((reason, true));
    }

    /// The main document's name without its extension, for a suggested file name.
    pub(crate) fn main_stem(&self) -> String {
        self.session.project().main().map_or("document".to_owned(), |m| m.file_name().rsplit_once('.').map_or(m.file_name(), |(s, _)| s).to_owned())
    }

    /// The file name suggested for an export: the main document's, or for the sources the project's
    /// (its folder, or its name in the browser).
    pub(crate) fn export_name(&self, format: texcraft_engine::Export) -> String {
        let project = self.session.dir().and_then(|d| d.file_name()).filter(|_| format == texcraft_engine::Export::Zip);
        let stem = project.map_or_else(|| self.main_stem(), |n| n.to_string_lossy().into_owned());
        format!("{stem}.{}", format.extension())
    }

    /// Exports the project to `path` and says on the status line what was written. It blocks
    /// while retex builds and converts the document.
    pub(crate) fn export_to(&mut self, format: texcraft_engine::Export, layout: Option<texcraft_engine::ExportLayout>, path: &str) {
        // On its thread: the window stays usable; `poll_export` says when it is done.
        if let Some(done) = self.run("build.export", json!({"format": format, "layout": layout, "path": path, "background": true})) {
            crate::ui_cmd::export_started(self, &done);
        }
    }

    /// Saves the last build's output of `kind` to `path` (in the browser, downloads it under that
    /// name) and says so on the status line.
    pub(crate) fn save_output(&mut self, kind: &str, path: &str) {
        let Some(done) = self.run("build.save_output", json!({"output": kind, "path": path})) else { return };
        let written = done["path"].as_str().unwrap_or(path);
        let said = if done["download"].as_bool() == Some(true) {
            tl!("Downloading {file}.").replace("{file}", written)
        } else {
            tl!("Saved to {path}.").replace("{path}", written)
        };
        self.view.status = Some((said, false));
    }

    /// Queues `pick` with the project's folder as the starting place.
    pub(crate) fn request_pick(&mut self, pick: Pick) {
        let directory = self.session.dir().cloned();
        let (kind, title, file_name, filter) = match pick {
            Pick::OpenProject => (PickKind::Folder, tl!("Open Project Folder"), None, None),
            Pick::SaveProjectAs => (PickKind::Folder, tl!("Save Project to Folder"), None, None),
            Pick::SaveProjectIn => (PickKind::Folder, tl!("Choose Where to Make the Project's Folder"), self.pending_name.clone(), None),
            Pick::SavePdf => {
                let stem = self.main_stem();
                (PickKind::SaveFile, tl!("Save PDF As"), Some(format!("{stem}.pdf")), Some((tl!("PDF documents").to_owned(), vec!["pdf"])))
            }
            Pick::Export(format, layout) => {
                let kind = crate::preview::export_label(format, layout).to_owned();
                (PickKind::SaveFile, tl!("Export As"), Some(self.export_name(format)), Some((kind, vec![format.extension()])))
            }
            Pick::SaveOutput(kind) => {
                let name = self.session.outputs().into_iter().find(|o| o.kind == kind).map(|o| o.name);
                let ext = name.as_deref().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_owned()).unwrap_or_default();
                let filter = (!ext.is_empty()).then(|| (tl!("Files of this kind").to_owned(), vec![output_extension(&ext)]));
                (PickKind::SaveFile, tl!("Save Build Output As"), name, filter)
            }
            Pick::AddFiles => (PickKind::OpenFiles, tl!("Add Files to the Project"), None, None),
            Pick::FigureImage => (
                PickKind::OpenFiles,
                tl!("Add an Image for the Figure"),
                None,
                Some((tl!("Images").to_owned(), vec!["png", "jpg", "jpeg", "gif", "webp", "pdf", "eps", "svg"])),
            ),
            Pick::ImportZip => (PickKind::OpenFiles, tl!("Import a Zip File"), None, Some((tl!("Zip files").to_owned(), vec!["zip"]))),
            Pick::TemplateFolder => (PickKind::Folder, tl!("Choose a New or Empty Folder for the Project"), None, None),
            Pick::CloneFolder => (PickKind::Folder, tl!("Choose Where New Projects Go"), None, None),
            Pick::ImportProjectZip => {
                (PickKind::OpenFiles, tl!("Import a Zip File as a Project"), None, Some((tl!("Zip files").to_owned(), vec!["zip"])))
            }
            Pick::Shortcuts => (
                PickKind::OpenFiles,
                tl!("Import Shortcuts from Another Editor's File"),
                None,
                Some((tl!("Files of shortcuts").to_owned(), vec!["json", "xml", "ini", "txsprofile", "shortcuts"])),
            ),
            Pick::ImportProjectFolder => (PickKind::Folder, tl!("Import a Folder as a Project"), None, None),
        };
        let directory = match pick {
            // Where new projects go.
            Pick::CloneFolder => self.prefs.clone_folder.as_ref().map(PathBuf::from).or_else(|| self.documents.clone()).or(directory),
            // Not among the project's files.
            Pick::Shortcuts => None,
            _ => directory,
        };
        self.picks.push(PickRequest { pick, kind, title: title.to_owned(), directory, file_name, filter });
    }
}

/// An output's extension as a `'static` file-type filter.
fn output_extension(ext: &str) -> &'static str {
    match ext {
        "pdf" => "pdf",
        "synctex" => "synctex",
        _ => "log",
    }
}
