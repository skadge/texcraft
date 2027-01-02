//! Modal dialogs: a one-line prompt that runs a command, a confirmation for actions that cannot
//! be undone, the keyboard shortcuts, and About. Each traps focus while open, closes with Escape
//! and returns focus to the window (standards/accessibility.md).

use egui::{Align, Layout, RichText};
use serde_json::Value;

use crate::App;
use crate::theme::Tokens;

/// A dialog that asks for one line of text, then runs a command with it.
pub(crate) struct Prompt {
    pub title: &'static str,
    pub label: &'static str,
    pub value: String,
    pub action: &'static str,
    pub command: &'static str,
    /// Builds the command's parameters from the text typed.
    pub params: Box<dyn Fn(&str) -> Value>,
    pub focus: bool,
}

/// A question before an action that cannot be undone.
pub(crate) struct Confirm {
    pub title: String,
    pub message: String,
    pub action: &'static str,
    pub command: &'static str,
    pub params: Value,
}

/// What happens once unsaved changes are saved or discarded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Next {
    Quit,
    NewProject,
    OpenProject(String),
    /// Choose a project folder, then open it.
    PickProject,
    /// Import a Project, at a source if given, with an address filled in.
    Import(Option<crate::import::Source>, String),
    /// Make a new project from a zip file or a folder's files (`project.import` with these
    /// parameters), to keep under this name.
    ImportProject(Value, String),
    /// Quit, and start the new version once this one has exited (an update in place).
    Restart,
    /// Reload the page, which loads the new version (the browser).
    Reload,
    /// Reload the page, whose typesetting engine did not load (the browser, #192).
    ReloadPage,
}

pub(crate) enum Dialog {
    Prompt(Prompt),
    Confirm(Confirm),
    /// The project has unsaved changes and `Next` would lose them.
    Unsaved(Next),
    Shortcuts,
    Settings,
    About,
    GoToFile(crate::goto_file::Palette),
    /// All Commands: every command, searchable.
    Commands(crate::commands::Palette),
    /// The formatted view's picker of a citation, a cross-reference or a figure's image.
    Choose(Box<crate::insert_pick::Chooser>),
    /// Import a Project: the sources, then a source's page.
    Import(Box<crate::import::ImportForm>),
    ForgeCommit(crate::forge::CommitForm),
    ForgeResolve(crate::forge::ResolveForm),
    ForgeMergeRequest(crate::forge::MergeRequestNote),
    /// Save Project to GitHub or GitLab: a new repository for the project.
    ForgeSave(Box<crate::forge_save::SaveForm>),
    ForgeServer(crate::forge_server::ServerForm),
    ForgeProposal(crate::forge_server::ProposalForm),
    /// Add a Connection (Settings › Accounts), or the question before Disconnect or Remove Server.
    Connection(Box<crate::accounts::Form>),
    /// A token for a remote's server, for a Sync, a push or a pull.
    GitToken(Box<crate::sync::TokenForm>),
    /// The user's email, for a commit that needs one (#205).
    GitIdentity(Box<crate::git_identity::Form>),
    Figure(Box<crate::figure_dialog::FigureForm>),
    /// What explaining a message sends, before the first one goes.
    /// Make with AI: a description, the model's LaTeX typeset, Insert.
    AiMake(Box<crate::ai_make::MakeForm>),
    /// Add a Reference with AI: a title or DOI, the drafted entry.
    AiReference(Box<crate::ai_make::ReferenceForm>),
    /// Ask AI to Change This: how to change the selection, in the user's words.
    AiInstruct(Box<crate::ai::InstructForm>),
    /// Agree to Send: a kind of AI request not agreed to yet, before it goes.
    AiAgree(Box<crate::ai::AgreeForm>),
    /// A dropped zip file, or files already in the project: what to do with them.
    Drop(Box<crate::drop::DropForm>),
    /// What's New: the latest release, its notes and how to update.
    Updates,
    /// The first build that lacked a TeX Live package: what to do about missing packages.
    MissingPackages(Box<crate::missing_packages::Form>),
    /// Keep Packages with the Project, which has some: add new ones only, or update them all.
    KeepPackages {
        focus: bool,
    },
    /// Pre-flight Checks: every check of the last print or accessible build.
    Checks(Box<crate::preflight::Form>),
    /// Manage Snippets: the user's snippets, each one's name, shortcut, abbreviation and LaTeX.
    Snippets(Box<crate::snippets::Form>),
    /// The Tabular view's Tools › Regenerate Keys.
    BibRegenerate(Box<crate::bib_tools::RegenerateForm>),
    /// The Tabular view's Tools › Add from DOI or arXiv.
    BibAdd(Box<crate::bib_tools::AddForm>),
    /// Word Count: the document's counts, and the selection's.
    WordCount(Box<crate::word_count::Form>),
    /// Customize Toolbar: the editor toolbar's buttons, and those to add (#128).
    Toolbar(Box<crate::toolbar_dialog::Form>),
    /// File › Project Settings…: the open project's own settings (#206).
    ProjectSettings(Box<crate::project_settings::Form>),
    /// Import Shortcuts…: what another editor's file would change, then what it did (#86).
    ImportShortcuts(Box<crate::shortcut_import::Form>),
    /// Shortcut Scheme…: the schemes, and what one changes (#86).
    ShortcutScheme(Box<crate::shortcut_schemes::Form>),
    /// After an export of the sources: what the document needs that is not in the zip.
    ExportReport(Box<crate::export_report::Form>),
}

impl Dialog {
    /// The dialog's name for the control channel.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Dialog::Prompt(_) => "prompt",
            Dialog::Confirm(_) => "confirm",
            Dialog::Unsaved(_) => "unsaved",
            Dialog::Shortcuts => "shortcuts",
            Dialog::Settings => "settings",
            Dialog::About => "about",
            Dialog::GoToFile(_) => "go_to_file",
            Dialog::Commands(_) => "commands",
            Dialog::Choose(_) => "choose",
            Dialog::Import(_) => "import",
            Dialog::ForgeCommit(_) => "forge_commit",
            Dialog::ForgeResolve(_) => "forge_resolve",
            Dialog::ForgeMergeRequest(_) => "forge_merge_request",
            Dialog::ForgeSave(_) => "forge_save",
            Dialog::ForgeServer(_) => "forge_server",
            Dialog::ForgeProposal(_) => "forge_proposal",
            Dialog::Connection(_) => "connection",
            Dialog::GitToken(_) => "git_token",
            Dialog::GitIdentity(_) => "git_identity",
            Dialog::Figure(_) => "figure",
            Dialog::AiMake(_) => "ai_make",
            Dialog::AiReference(_) => "ai_reference",
            Dialog::AiInstruct(_) => "ai_instruct",
            Dialog::AiAgree(_) => "ai_agree",
            Dialog::Drop(_) => "drop",
            Dialog::Updates => "updates",
            Dialog::MissingPackages(_) => "missing_packages",
            Dialog::KeepPackages { .. } => "keep_packages",
            Dialog::Checks(_) => "preflight",
            Dialog::Snippets(_) => "snippets",
            Dialog::BibRegenerate(_) => "bib_regenerate",
            Dialog::BibAdd(_) => "bib_add",
            Dialog::WordCount(_) => "word_count",
            Dialog::Toolbar(_) => "toolbar",
            Dialog::ProjectSettings(_) => "project_settings",
            Dialog::ImportShortcuts(_) => "import_shortcuts",
            Dialog::ShortcutScheme(_) => "shortcut_scheme",
            Dialog::ExportReport(_) => "export_report",
        }
    }
}

/// Draws the open dialog when it draws its own window; whether it does.
fn own_window(app: &mut App, ctx: &egui::Context) -> bool {
    let draw: fn(&mut App, &egui::Context) = match app.view.dialog {
        Some(Dialog::Shortcuts) => shortcuts,
        Some(Dialog::Settings) => crate::settings::show,
        Some(Dialog::AiMake(_)) => crate::ai_make::make_dialog,
        Some(Dialog::AiReference(_)) => crate::ai_make::reference_dialog,
        Some(Dialog::AiInstruct(_)) => crate::ai::instruct_dialog,
        Some(Dialog::AiAgree(_)) => crate::ai::agree_dialog,
        Some(Dialog::Drop(_)) => crate::drop::dialog,
        Some(Dialog::Updates) => crate::updates::dialog,
        Some(Dialog::MissingPackages(_)) => crate::missing_packages::dialog,
        Some(Dialog::KeepPackages { .. }) => crate::keep_packages::dialog,
        Some(Dialog::Checks(_)) => crate::preflight::dialog,
        Some(Dialog::Snippets(_)) => crate::snippets::dialog,
        Some(Dialog::Toolbar(_)) => crate::toolbar_dialog::dialog,
        Some(Dialog::ProjectSettings(_)) => crate::project_settings::dialog,
        Some(Dialog::ImportShortcuts(_)) => crate::shortcut_import::dialog,
        Some(Dialog::ShortcutScheme(_)) => crate::shortcut_schemes::dialog,
        Some(Dialog::ExportReport(_)) => crate::export_report::dialog,
        Some(Dialog::BibRegenerate(_)) => crate::bib_tools::regenerate_dialog,
        Some(Dialog::BibAdd(_)) => crate::bib_tools::add_dialog,
        Some(Dialog::GoToFile(_)) => crate::goto_file::show,
        Some(Dialog::Commands(_)) => crate::commands::show,
        Some(Dialog::Choose(_)) => crate::insert_pick::show,
        Some(Dialog::ForgeServer(_) | Dialog::ForgeProposal(_)) => crate::forge_server::dialog,
        Some(Dialog::ForgeSave(_)) => crate::forge_save::dialog,
        Some(Dialog::GitToken(_)) => crate::sync::dialog,
        Some(Dialog::GitIdentity(_)) => crate::git_identity::dialog,
        Some(Dialog::Import(_)) => crate::import::dialog,
        Some(Dialog::Connection(_)) => crate::accounts::dialog,
        Some(Dialog::ForgeCommit(_) | Dialog::ForgeResolve(_) | Dialog::ForgeMergeRequest(_)) => crate::forge::dialog,
        _ => return false,
    };
    draw(app, ctx);
    true
}

/// The window's open dialog, if any.
pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    // Over Settings, when opened from there.
    if !matches!(app.view.dialog, Some(Dialog::Shortcuts)) {
        shortcuts_dialog(app, ctx);
    }
    if own_window(app, ctx) {
        return;
    }
    let project = app.project_name();
    let engine = app.session.backend_name();
    let keeping = Keeping {
        browser: app.session.library().is_some(),
        forge: app.session.forge().map(|l| l.address.service),
        failed: app.autosave.failure().map(str::to_owned),
    };
    let mut commit = false;
    let t = app.tokens;
    let framework = asks_in_framework(app, ctx);
    let Some(dialog) = app.view.dialog.as_mut() else { return };
    let mut outcome = Outcome::Open;
    if framework {
        (outcome, commit) = question(ctx, dialog, &project, keeping);
        after(app, outcome, commit);
        return;
    }
    let shown = crate::sheet::show(ctx, &t, "texcraft-dialog", 400.0, crate::sheet::Leave::Close, |ui| match dialog {
        Dialog::Prompt(p) => outcome = prompt(ui, &t, p),
        Dialog::Confirm(c) => outcome = confirm(ui, &t, c),
        Dialog::Unsaved(next) => (outcome, commit) = unsaved(ui, &t, &project, next, keeping),
        Dialog::Shortcuts
        | Dialog::Settings
        | Dialog::GoToFile(_)
        | Dialog::Commands(_)
        | Dialog::Choose(_)
        | Dialog::Import(_)
        | Dialog::ForgeCommit(_)
        | Dialog::ForgeResolve(_)
        | Dialog::ForgeMergeRequest(_)
        | Dialog::ForgeSave(_)
        | Dialog::ForgeServer(_)
        | Dialog::ForgeProposal(_)
        | Dialog::Connection(_)
        | Dialog::GitToken(_)
        | Dialog::GitIdentity(_)
        | Dialog::AiMake(_)
        | Dialog::AiReference(_)
        | Dialog::AiInstruct(_)
        | Dialog::AiAgree(_)
        | Dialog::Drop(_)
        | Dialog::MissingPackages(_)
        | Dialog::KeepPackages { .. }
        | Dialog::Checks(_)
        | Dialog::Snippets(_)
        | Dialog::Toolbar(_)
        | Dialog::ProjectSettings(_)
        | Dialog::ImportShortcuts(_)
        | Dialog::ShortcutScheme(_)
        | Dialog::ExportReport(_)
        | Dialog::BibRegenerate(_)
        | Dialog::BibAdd(_)
        | Dialog::Updates => {}
        Dialog::Figure(f) => outcome = crate::figure_dialog::form(ui, &t, f),
        Dialog::About => outcome = about(ui, &t, &engine),
        Dialog::WordCount(f) => outcome = crate::word_count::form(ui, &t, f),
    });
    if shown.close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        outcome = Outcome::Cancel;
    }
    after(app, outcome, commit);
}

/// What the open dialog's answer does: `outcome`, or Commit (`commit`) in the unsaved-changes
/// question.
fn after(app: &mut App, outcome: Outcome, commit: bool) {
    if commit && matches!(app.view.dialog.take(), Some(Dialog::Unsaved(_))) {
        keep_and_commit(app);
        return;
    }
    match outcome {
        Outcome::Open => {}
        Outcome::Cancel => app.view.dialog = None,
        Outcome::Run => match app.view.dialog.take() {
            // Go to Line moves the editor's caret: a view action, not an engine command.
            Some(Dialog::Prompt(p)) if p.command == "view.goto_line" => match (p.value.trim().parse::<u32>(), app.session.current().cloned()) {
                (Ok(line), Some(path)) if line > 0 => {
                    app.view.goto = Some((path, line));
                    app.editor.focus = true;
                }
                _ => app.view.status = Some((tl!("Type a line number, from 1.").to_owned(), true)),
            },
            // The formatted view's link, footnote and formula: an edit of the text.
            Some(Dialog::Prompt(p)) if p.command.starts_with("edit.") || p.command.starts_with("shortcuts.") => {
                let params = (p.params)(p.value.trim());
                crate::ui_cmd::run_with(app, p.command, &params);
            }
            Some(Dialog::Prompt(p)) if p.command == "build.save_pdf" => crate::save_pdf::save(app, Some(p.value.trim().to_owned())),
            Some(Dialog::Prompt(p)) => {
                let params = (p.params)(p.value.trim());
                if let Some(done) = app.run(p.command, params) {
                    match p.command {
                        "project.save_as" => {
                            app.remember_project();
                            if let Some(next) = app.after_save.take() {
                                app.proceed(next);
                            }
                        }
                        "project.from_template" => app.template_project_opened(),
                        "build.export" => crate::ui_cmd::export_started(app, &done),
                        "build.save_output" => {
                            let said = tl!("Saved to {path}.").replace("{path}", done["path"].as_str().unwrap_or_default());
                            app.view.status = Some((said, false));
                        }
                        "history.commit" => {
                            let said = if done["commit"].is_string() { tl!("Committed.") } else { tl!("Nothing changed since the last commit.") };
                            app.view.status = Some((said.to_owned(), false));
                        }
                        "history.version" => {
                            let said =
                                if done["commit"].is_string() { tl!("Version named.") } else { tl!("Nothing changed since the latest version.") };
                            app.view.status = Some((said.to_owned(), false));
                        }
                        _ => {}
                    }
                }
            }
            Some(Dialog::Confirm(c)) if c.command == crate::programs::ALLOW => crate::programs::agreed(app, &c.params),
            Some(Dialog::Confirm(c)) => match confirmed(app, &c) {
                Some(_) if c.command == "project.delete" => {
                    if let Some(name) = c.params["name"].as_str() {
                        app.forget_recent(name);
                    }
                }
                Some(_) if c.command == "history.restore" => {
                    let said = if crate::autosave::applies(app) {
                        tl!("Restored. It is saved after the next pause in typing, and the history keeps every version.")
                    } else {
                        tl!("Restored, as unsaved changes: the next save makes a new version.")
                    };
                    app.view.status = Some((said.to_owned(), false));
                }
                Some(_) if c.command == crate::invitations::ANSWER => crate::invitations::sent(app, c.params["id"].as_u64().unwrap_or_default()),
                Some(done) if c.command == "git.remove_remote" => crate::import::link::unlinked(app, &done),
                Some(done) if c.command == "project.replace" => {
                    let n = done["replaced"].as_u64().unwrap_or(0) as usize;
                    let files = done["files"].as_array().map_or(0, Vec::len);
                    let said = tl!("Replaced {matches} in {files}.")
                        .replace("{matches}", &crate::i18n::trn(n, "{n} match", "{n} matches"))
                        .replace("{files}", &crate::i18n::trn(files, "{n} file", "{n} files"));
                    app.view.status = Some((said, false));
                }
                _ => {}
            },
            Some(Dialog::Unsaved(next)) => app.save_then(next),
            Some(Dialog::Figure(f)) => crate::figure_dialog::apply(app, &f),
            _ => {}
        },
        Outcome::Discard => {
            if let Some(Dialog::Unsaved(next)) = app.view.dialog.take() {
                app.proceed(next);
            }
        }
    }
}

/// Runs a confirmed action; the project as it is is kept in a version before a restore
/// replaces it.
fn confirmed(app: &mut App, c: &Confirm) -> Option<Value> {
    if c.command == "history.restore" {
        crate::autosave::keep_a_version(app);
    }
    app.run(c.command, c.params.clone())
}

pub(crate) enum Outcome {
    Open,
    Cancel,
    Run,
    /// Go on without saving.
    Discard,
}

/// Why the question is asked now: what is about to replace the project.
fn why_now(next: &Next) -> &'static str {
    match next {
        Next::Quit => tl!("TeXCraft is about to close."),
        Next::NewProject => tl!("A new project is about to replace this one."),
        Next::OpenProject(_) | Next::PickProject => tl!("Another project is about to open in its place."),
        Next::Import(..) => tl!("An imported project is about to open in its place."),
        Next::ImportProject(..) => tl!("The imported project is about to open in its place."),
        Next::Restart => tl!("TeXCraft is about to restart into the new version."),
        Next::Reload => tl!("The page is about to reload with the new version."),
        Next::ReloadPage => tl!("The page is about to reload."),
    }
}

/// Where the project's changes go: the browser's storage or the project's folder, and the forge
/// it was opened from, if any.
#[derive(Debug, Clone)]
struct Keeping {
    browser: bool,
    forge: Option<texcraft_engine::forge::Service>,
    /// Why the last write failed, when the window saves by itself: the question is asked because
    /// of it.
    failed: Option<String>,
}

/// The unsaved-changes question. A project the window saves by itself is asked about only when
/// its last write failed (issue #23's wording, then, says so); one with no place yet, or with
/// saving by itself turned off, as before. In the browser, keeping is storing the project in the
/// browser (nothing leaves it); on the desktop, saving is writing the project's folder. Neither
/// sends the changes to a forge: for a project opened from one, committing is a choice of its own.
/// Returns the outcome, and whether Commit was chosen.
fn unsaved(ui: &mut egui::Ui, t: &Tokens, project: &str, next: &Next, keeping: Keeping) -> (Outcome, bool) {
    let words = unsaved_words(project, next, &keeping);
    title(ui, t, &words.title);
    ui.horizontal_wrapped(|ui| ui.label(words.message));
    unsaved_buttons(ui, t, words.keep, words.drop, keeping.forge)
}

/// What the unsaved-changes question says: its title, its message and its answers' names.
struct UnsavedWords {
    title: String,
    message: String,
    keep: &'static str,
    drop: &'static str,
}

/// The unsaved-changes question's words for `project`, before `next` (see [`unsaved`]).
fn unsaved_words(project: &str, next: &Next, keeping: &Keeping) -> UnsavedWords {
    if let Some(why) = keeping.failed.as_deref() {
        let (question, how, keep, drop) = if keeping.browser {
            (
                tl!("The last changes to {project} could not be kept in this browser"),
                tl!("{why} Try again, or download the project as a zip from the File menu to keep a copy."),
                tl!("Try Again"),
                tl!("Don't Keep"),
            )
        } else {
            (
                tl!("The last changes to {project} could not be saved"),
                tl!("{why} Try again, or leave them unsaved."),
                tl!("Try Again"),
                tl!("Don't Save"),
            )
        };
        return UnsavedWords {
            title: question.replace("{project}", project),
            message: format!("{} {}", why_now(next), how.replace("{why}", why)),
            keep,
            drop,
        };
    }
    let (question, how, keep, drop) = if keeping.browser {
        (
            tl!("Keep the changes to {project} in this browser?"),
            tl!("TeXCraft keeps your projects in this browser's storage; changes not kept there are lost."),
            tl!("Keep in This Browser"),
            tl!("Don't Keep"),
        )
    } else {
        (
            tl!("Save the changes to {project}?"),
            tl!("Saving writes them to the project's folder on this computer; changes not saved are lost."),
            tl!("Save"),
            tl!("Don't Save"),
        )
    };
    UnsavedWords { title: question.replace("{project}", project), message: format!("{} {how}", why_now(next)), keep, drop }
}

/// The commit answer's name for a project opened from `service`.
fn commit_words(service: texcraft_engine::forge::Service) -> &'static str {
    crate::forge::say(service, tl!("Commit to GitLab…"), tl!("Commit to GitHub…"), tl!("Commit to the Server…"))
}

/// Whether the open dialog is a question the suite's prompt asks: a confirmation or the
/// unsaved-changes question, in a window wide enough for a box. A phone's sheet keeps TeXCraft's
/// own drawing, which the suite has no sheet for; so does the one-line prompt, whose field the
/// suite's prompt would not give the keyboard first.
pub(crate) fn asks_in_framework(app: &App, ctx: &egui::Context) -> bool {
    matches!(app.view.dialog, Some(Dialog::Confirm(_) | Dialog::Unsaved(_))) && !crate::sheet::narrow(ctx, &app.tokens)
}

/// The confirmation or the unsaved-changes question as the suite's prompt: a title row with
/// Close, the message, and its answers in the platform's order. Escape and Close cancel. Returns
/// the outcome, and whether Commit was chosen.
fn question(ctx: &egui::Context, dialog: &mut Dialog, project: &str, keeping: Keeping) -> (Outcome, bool) {
    use craft_ui::dialog::Prompt;
    use craft_ui::sections::{DialogRole, FooterButton};
    let mut open = true;
    let mut answers: Vec<(FooterButton, Outcome, bool)> = Vec::new();
    let picked = {
        let prompt = match dialog {
            Dialog::Confirm(c) => {
                // Enter answers a question with its action, but not this one: it may open while the
                // person types, and an agent can open it.
                let role =
                    if c.command == crate::programs::ALLOW || crate::invitations::accepts(c) { DialogRole::Other } else { DialogRole::Destructive };
                answers.push((FooterButton::new(c.action, role), Outcome::Run, false));
                answers.push((FooterButton::new(tl!("Cancel"), DialogRole::Cancel), Outcome::Cancel, false));
                Prompt::new(c.title.clone(), c.message.clone())
            }
            Dialog::Unsaved(next) => {
                let words = unsaved_words(project, next, &keeping);
                answers.push((FooterButton::new(words.keep, DialogRole::Accept), Outcome::Run, false));
                // Only for a project opened from a forge: committing sends the changes there.
                if let Some(service) = keeping.forge {
                    answers.push((FooterButton::new(commit_words(service), DialogRole::Other), Outcome::Open, true));
                }
                answers.push((FooterButton::new(tl!("Cancel"), DialogRole::Cancel), Outcome::Cancel, false));
                answers.push((FooterButton::new(words.drop, DialogRole::Alternate), Outcome::Discard, false));
                Prompt::new(words.title, words.message)
            }
            _ => return (Outcome::Open, false),
        };
        let buttons: Vec<FooterButton> = answers.iter().map(|(b, ..)| b.clone()).collect();
        let prompt = prompt.answers(buttons).opened(craft_ui::contract::Bind::bound(&mut open));
        let mut picked = None;
        // The prompt opens its own modal layer; the area only hands it a `Ui`.
        egui::Area::new(egui::Id::unique("texcraft-question")).order(egui::Order::Foreground).interactable(false).show(ctx, |ui| {
            picked = prompt.show(ui).picked;
        });
        picked
    };
    match picked.and_then(|at| answers.into_iter().nth(at)) {
        Some((_, outcome, commit)) => (outcome, commit),
        None if !open => (Outcome::Cancel, false),
        None => (Outcome::Open, false),
    }
}

/// The question's buttons: keep or save, Commit to the forge for a project opened from one,
/// Cancel, and leaving the changes.
fn unsaved_buttons(ui: &mut egui::Ui, t: &Tokens, keep: &str, drop: &str, forge: Option<texcraft_engine::forge::Service>) -> (Outcome, bool) {
    let mut outcome = Outcome::Open;
    let mut commit = false;
    ui.add_space(t.unit * 4.0);
    actions(ui, |ui| {
        if primary(ui, t, keep, true, false).clicked() {
            outcome = Outcome::Run;
        }
        // Only for a project opened from a forge: committing sends the changes there.
        if let Some(service) = forge
            && secondary(ui, commit_words(service), true).clicked()
        {
            commit = true;
        }
        if secondary(ui, tl!("Cancel"), true).clicked() {
            outcome = Outcome::Cancel;
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            if ui.add(egui::Button::new(RichText::new(drop).color(t.error)).min_size(egui::vec2(96.0, 30.0))).clicked() {
                outcome = Outcome::Discard;
            }
        });
    });
    (outcome, commit)
}

/// Commit to GitLab or GitHub, chosen in the unsaved-changes question: the changes are kept
/// first, so nothing is lost, then the commit dialog opens. What was about to happen does not;
/// the status line says so.
fn keep_and_commit(app: &mut App) {
    let browser = app.session.library().is_some();
    if app.session.dir().is_some() && app.run("project.save", serde_json::json!({})).is_none() {
        return;
    }
    crate::forge::ask_commit(app);
    let said = if browser {
        tl!("The changes are kept in this browser. Commit them, then try again.")
    } else {
        tl!("The changes are saved. Commit them, then try again.")
    };
    app.view.status = Some((said.to_owned(), false));
}

/// The dialog's title: at the top of its box with Close at the row's end, or in a phone's
/// sheet's top bar ([`crate::sheet::title`]). Close there does what Escape does.
pub(crate) fn title(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    crate::sheet::title(ui, t, text);
}

/// What a dialog's [`header`] was asked this pass.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Header {
    pub back: bool,
    pub close: bool,
}

/// A dialog's header, the same in every dialog: Back (when `back` names where it goes), the
/// title, `extra` (such as a search field) and Close at the row's end, Back and Close off while
/// `enabled` is false (an operation that cannot be stopped halfway runs). On a phone the sheet's
/// top bar has the title, Back and Close: only the title is passed on, and `extra` is not drawn.
pub(crate) fn header(ui: &mut egui::Ui, t: &Tokens, text: &str, back: Option<&str>, enabled: bool, extra: impl FnOnce(&mut egui::Ui)) -> Header {
    let mut asked = Header::default();
    if crate::sheet::in_sheet(ui) {
        crate::sheet::title(ui, t, text);
        return asked;
    }
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), 28.0), Layout::left_to_right(Align::Center), |ui| {
        if let Some(name) = back
            && crate::widgets::icon_button(ui, t, "arrow-left", name, enabled).clicked()
        {
            asked.back = true;
        }
        ui.add(egui::Label::new(RichText::new(text).font(t.title())).truncate());
        crate::widgets::right_aligned(ui, "dialog-header-end", |ui| {
            extra(ui);
            if crate::widgets::icon_button(ui, t, "x", tl!("Close"), enabled).clicked() {
                asked.close = true;
            }
        });
    });
    ui.add_space(t.unit * 3.0);
    asked
}

/// A footer's progress, in the place of its buttons while an operation runs (Import, New
/// Project): a thin moving bar and the phase, a live region said at each phase.
pub(crate) fn progress(ui: &mut egui::Ui, t: &Tokens, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(160.0, 4.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 2.0, t.separator);
        let at = (ui.input(|i| i.time) as f32 * 0.8).fract() * 0.7;
        let bar = egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * at, rect.top()),
            egui::pos2(rect.left() + rect.width() * (at + 0.3), rect.bottom()),
        );
        ui.painter().rect_filled(bar, 2.0, t.accent);
        let said = ui.add(egui::Label::new(RichText::new(text).font(t.small()).color(t.text_muted)).selectable(false));
        crate::status::announce(ui, &said, text);
    });
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
}

/// The minimum size of a footer's buttons.
const BUTTON: egui::Vec2 = egui::vec2(80.0, 30.0);

/// A footer's primary button, the one coloured action of a dialog (docs/design.md): the accent,
/// or `t.error` when it destroys something. Added first in [`actions`], it is the right-most.
pub(crate) fn primary(ui: &mut egui::Ui, t: &Tokens, label: &str, enabled: bool, danger: bool) -> egui::Response {
    let fill = if danger { t.error } else { t.accent };
    let text = RichText::new(label).color(t.on_accent).font(t.strong());
    ui.add_enabled(enabled, egui::Button::new(text).fill(fill).stroke(egui::Stroke::NONE).min_size(BUTTON + egui::vec2(8.0, 0.0)))
}

/// A footer's other buttons (Cancel, Back, Not Now), at the left of the primary one.
pub(crate) fn secondary(ui: &mut egui::Ui, label: &str, enabled: bool) -> egui::Response {
    ui.add_enabled(enabled, egui::Button::new(label).min_size(BUTTON))
}

/// The dialog's actions, from the right: the last row of its box, or a phone's sheet's bottom
/// bar ([`crate::sheet::actions`]).
pub(crate) fn actions(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    crate::sheet::actions(ui, add);
}

/// Cancel and the primary action, right-aligned. Returns the outcome chosen.
pub(crate) fn buttons(ui: &mut egui::Ui, t: &Tokens, action: &str, danger: bool, enabled: bool) -> Outcome {
    let mut outcome = Outcome::Open;
    ui.add_space(t.unit * 4.0);
    actions(ui, |ui| {
        if primary(ui, t, action, enabled, danger).clicked() {
            outcome = Outcome::Run;
        }
        if secondary(ui, tl!("Cancel"), true).clicked() {
            outcome = Outcome::Cancel;
        }
    });
    outcome
}

fn prompt(ui: &mut egui::Ui, t: &Tokens, p: &mut Prompt) -> Outcome {
    title(ui, t, p.title);
    let label = ui.label(RichText::new(p.label).color(t.text_muted));
    // The field is named by the label above it (AGENTS.md rule 21).
    let edit = ui.add(egui::TextEdit::singleline(&mut p.value).desired_width(f32::INFINITY).margin(egui::vec2(8.0, 6.0))).labelled_by(label.id);
    if p.focus {
        edit.request_focus();
        p.focus = false;
    }
    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let ready = !p.value.trim().is_empty();
    match buttons(ui, t, p.action, false, ready) {
        Outcome::Open if enter && ready => Outcome::Run,
        o => o,
    }
}

fn confirm(ui: &mut egui::Ui, t: &Tokens, c: &Confirm) -> Outcome {
    title(ui, t, &c.title);
    ui.label(c.message.as_str());
    buttons(ui, t, c.action, true, !crate::invitations::accepts(c))
}

/// Whether the Keyboard Shortcuts dialog lists `b` while AI is not offered: not when it is AI's.
fn not_ai(b: &craft_keymap::CommandDef) -> bool {
    !crate::ui_cmd::is_ai(&b.command.id)
}

/// The Keyboard Shortcuts editor's options: AI's commands are listed only while AI is offered
/// (issue #43); hidden, they keep their shortcuts.
pub(crate) fn shortcut_options(app: &App) -> craft_menu::shortcuts::Options {
    let ai = crate::ai::offered(app);
    craft_menu::shortcuts::Options::default().with(|o| {
        o.title = Some(tl!("Keyboard Shortcuts").to_owned());
        o.visible = (!ai).then_some(not_ai as fn(&craft_keymap::CommandDef) -> bool);
    })
}

/// Help › Keyboard Shortcuts: opens the suite's dialog (below) with nothing else open.
fn shortcuts(app: &mut App, ctx: &egui::Context) {
    if app.keys.dialog.is_none() {
        open_shortcuts(app, None);
    }
    shortcuts_dialog(app, ctx);
}

/// Opens the Keyboard Shortcuts dialog over what is open (Settings, for one), at `command`'s row
/// when one is given.
pub(crate) fn open_shortcuts(app: &mut App, command: Option<&craft_keymap::CommandRef>) {
    let mut state = craft_menu::shortcuts::DialogState::new();
    if let Some(command) = command {
        state.select(command);
    }
    app.keys.dialog = Some(state);
}

/// The suite's Keyboard Shortcuts dialog (craft-menu), while it is open: every command, its
/// shortcuts, recording, conflicts, undo and redo. It is a modal of its own over whatever is open,
/// with its own title, Cancel and OK, in the framework's look. Each change shows at once in the
/// menus and is kept in the preferences; Cancel puts back the shortcuts as they were when it opened.
pub(crate) fn shortcuts_dialog(app: &mut App, ctx: &egui::Context) {
    if app.keys.dialog.is_none() {
        return;
    }
    let options = shortcut_options(app);
    let t = app.tokens;
    let mut outcome = None;
    let mut run = None;
    let scheme = tf!("Shortcut scheme: {name}…", name = app.keys.scheme().label());
    // The dialog opens its own modal layer; the area only hands it a `Ui`.
    egui::Area::new(egui::Id::unique("texcraft-shortcuts")).order(egui::Order::Foreground).interactable(false).show(ctx, |ui| {
        if let Some(state) = app.keys.dialog.as_mut() {
            outcome = craft_menu::shortcuts::ShortcutsDialog::new(&mut app.keys.keymap)
                .options(&options)
                .under_sets(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (id, label) in [("shortcuts.scheme", scheme.as_str()), ("shortcuts.import", tl!("Import Shortcuts…"))] {
                            if crate::widgets::framed_button(ui, &t, None, label, label, true).clicked() {
                                run = Some(id);
                            }
                        }
                    });
                })
                .show(ui, state)
                .outcome;
        }
    });
    if let Some(id) = run {
        crate::ui_cmd::run(app, id);
    }
    use craft_menu::shortcuts::Outcome;
    if matches!(outcome, Some(Outcome::Ok | Outcome::Changed | Outcome::Cancel)) {
        app.prefs.shortcuts = app.keys.keymap.overrides().clone();
        app.prefs_changed = true;
    }
    if !app.keys.dialog.as_ref().is_some_and(craft_menu::shortcuts::DialogState::is_open) {
        app.keys.dialog = None;
        app.keys.refresh();
        if matches!(app.view.dialog, Some(Dialog::Shortcuts)) {
            app.view.dialog = None;
        }
    }
}

/// Where people can write to the project, as on the website.
const CONTACT: &str = "info@texcraft.online";

fn about(ui: &mut egui::Ui, t: &Tokens, engine: &str) -> Outcome {
    // Titled as its menu entry, as every dialog is; the name under the icon.
    title(ui, t, crate::i18n::tid("help.about", "About TeXCraft"));
    ui.vertical_centered(|ui| {
        let (icon, _) = ui.allocate_exact_size(egui::vec2(64.0, 64.0), egui::Sense::hover());
        crate::app_icon::paint(ui, icon);
        ui.add_space(t.unit * 2.0);
        ui.label(RichText::new("TeXCraft").font(t.title()));
        ui.label(tf!("Version {version}", version = env!("CARGO_PKG_VERSION")));
        ui.label(RichText::new(tf!("Typesetting engine: {engine}", engine = engine)).color(t.text_muted));
        ui.hyperlink_to(CONTACT, format!("mailto:{CONTACT}"));
        ui.add_space(t.unit * 2.0);
        ui.label(
            RichText::new(tl!("Free software under the MIT or Apache 2.0 licence. Icons from Lucide (ISC).")).font(t.small()).color(t.text_muted),
        );
    });
    // The embedded spelling dictionaries' notice, which their licence asks to go with every copy.
    if let Some(notice) = texcraft_engine::spelling::dictionary_notice() {
        ui.add_space(t.unit * 2.0);
        egui::CollapsingHeader::new(RichText::new(tl!("Spelling dictionaries: SCOWL")).font(t.small())).id_salt("about-scowl").show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(200.0).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(notice).font(t.small()).color(t.text_muted)).selectable(true));
            });
        });
    }
    let mut outcome = Outcome::Open;
    ui.add_space(t.unit * 4.0);
    actions(ui, |ui| {
        if secondary(ui, tl!("Close"), true).clicked() {
            outcome = Outcome::Cancel;
        }
    });
    outcome
}
