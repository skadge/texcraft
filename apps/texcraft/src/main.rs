//! TeXCraft for the desktop: `texcraft [--control [PORT]] [FOLDER | FILE]`.
//!
//! `--control` (or `TEXCRAFT_CONTROL_PORT`) starts the control channel for agents and scripts,
//! docs/control-protocol.md.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod accent;
mod control;
mod desktop_theme;
#[cfg(target_os = "macos")]
mod mac_menu;
mod placement;
mod terminal;
mod thumbnails;

use std::sync::Arc;

use craft_ui::shell::embed::CloseDecision;
use std::time::Instant;

use craft_dialogs::{Answer, Dialogs, FileDialog};
use craft_settings::{Location, SaveStatus, SettingsStore};
use texcraft_ui_egui::prefs::Prefs;
use texcraft_ui_egui::{Pick, PickKind, PickRequest};

/// The preferences as stored in craft-settings' `config.toml`.
#[derive(Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
struct Stored(Prefs);

impl craft_settings::Settings for Stored {
    const APP_ID: &'static str = "texcraft";
    const SCHEMA_VERSION: u32 = 1;
}

struct Shell {
    app: texcraft_ui_egui::App,
    settings: SettingsStore<Stored>,
    /// Native pickers, shown without blocking the event loop.
    dialogs: Dialogs<Pick>,
    control: Option<control::Control>,
    /// The last save of the preferences failed (and was said).
    save_failed: bool,
    /// The desktop's accent colour, followed.
    accent: accent::DesktopAccent,
    /// The main window's size and place, kept for the next start.
    placement: placement::Remembered,
    terminals: terminal::Terminals,
}

fn file_dialog(req: PickRequest) -> FileDialog {
    let mut dialog = match req.kind {
        PickKind::Folder => FileDialog::folder(),
        PickKind::OpenFiles => FileDialog::open_many(),
        PickKind::SaveFile => FileDialog::save(),
    }
    .title(req.title);
    if let Some(dir) = req.directory {
        dialog = dialog.directory(dir);
    }
    if let Some(name) = req.file_name {
        dialog = dialog.file_name(name);
    }
    if let Some((name, extensions)) = req.filter {
        dialog = dialog.filter(name, &extensions);
    }
    dialog
}

impl Shell {
    /// Opens the terminals asked for, and says so when one did not open.
    fn terminals(&mut self, ctx: &egui::Context) {
        for dir in self.app.take_terminals() {
            self.terminals.open(dir, ctx);
        }
        for failure in self.terminals.failures() {
            let said = match failure {
                terminal::Failure::NoneFound => texcraft_ui_egui::i18n::t(
                    "No terminal was found on this computer. Install one, or name yours in the environment variable TERMINAL.",
                )
                .to_owned(),
                terminal::Failure::Failed(e) => texcraft_ui_egui::i18n::t("The terminal did not open: {error}").replace("{error}", &e),
            };
            self.app.report(said, true);
        }
    }

    fn pickers(&mut self, frame: &eframe::Frame) {
        for req in self.app.take_picks() {
            let pick = req.pick;
            self.dialogs.ask(file_dialog(req), pick);
        }
        self.dialogs.show_pending(Some(frame));
        for (pick, answer) in self.dialogs.take_answers() {
            match picked(answer) {
                Some(Ok(paths)) => self.app.picked(pick, paths),
                Some(Err(reason)) => self.app.pick_failed(reason),
                None => {}
            }
        }
    }
}

/// What a file dialog's answer hands the window: the paths chosen (a Save panel's one name
/// included), why no dialog could be shown, or nothing (cancelled, or a message box's button,
/// which TeXCraft does not ask for).
fn picked(answer: Answer) -> Option<Result<Vec<std::path::PathBuf>, String>> {
    match answer {
        Answer::Paths(paths) if !paths.is_empty() => Some(Ok(paths)),
        Answer::Saved { path, .. } => Some(Ok(vec![path])),
        Answer::Unavailable(reason) => Some(Err(reason)),
        Answer::Paths(_) | Answer::Cancelled | Answer::Message(_) => None,
    }
}

impl Shell {
    /// Saves changed preferences once they settle, and comes back when they are due even if the
    /// window is idle (what the user agreed to send to an AI service is in them, and a run ended
    /// from a terminal never reaches `on_exit`). A save that fails is said once on the status line.
    fn save_prefs(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let tick = self.settings.tick(now);
        if let Some(due) = tick.next_deadline {
            ctx.request_repaint_after(due.saturating_duration_since(now));
        }
        match tick.status {
            SaveStatus::Failed(e) if !self.save_failed => {
                self.save_failed = true;
                log::warn!("saving the preferences: {e}");
                let what = texcraft_ui_egui::i18n::t("The preferences could not be saved, so changes are kept for this session only: {error}");
                self.app.report(what.replace("{error}", &e.to_string()), true);
            }
            SaveStatus::Saved => self.save_failed = false,
            _ => {}
        }
    }
}

impl eframe::App for Shell {
    /// The system menu's key equivalents go back into egui's input as the key presses they were.
    fn raw_input_hook(&mut self, ctx: &egui::Context, _raw_input: &mut egui::RawInput) {
        self.app.system_menu_poll(ctx);
    }

    /// Runs before `ui`, also while the window is hidden: closing asks about unsaved changes first,
    /// the window staying and coming forward meanwhile. A close the app lets through quits the
    /// platform's own way where closing the window is not safe (the craft-ui runtime's close path,
    /// through craft-quit: on macOS the window stays for the quit to close).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let app = &mut self.app;
        craft_ui::shell::embed::logic(ctx, || if app.close_requested() { CloseDecision::Hold } else { CloseDecision::Close });
        if self.app.take_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        craft_ui::shell::embed::before_ui(ui.ctx(), frame);
        if let Some(control) = &self.control {
            control.answer(&mut self.app, ui.ctx());
        }
        if let Some(color) = self.accent.poll(ui.ctx()) {
            self.app.set_desktop_accent(color);
        }
        self.placement.follow(ui.ctx());
        let app = &mut self.app;
        if let Err(e) = texcraft_engine::guard::catch_panic(|| app.frame(ui)) {
            log::error!("frame: {e}");
        }
        self.pickers(frame);
        for path in self.app.take_reveals() {
            if let Err(e) = craft_update::process::reveal(&path) {
                let what = texcraft_ui_egui::i18n::t("The file manager did not open: {error}");
                self.app.report(what.replace("{error}", &e), true);
            }
        }
        self.terminals(ui.ctx());
        for thumbnail in self.app.take_thumbnails() {
            thumbnails::store(&thumbnail);
        }
        // Read when the start page first shows a project, not all at start: it lists up to
        // two hundred.
        for project in self.app.take_wanted_thumbnails() {
            if let Some(thumbnail) = thumbnails::load(&project) {
                self.app.set_thumbnail(thumbnail);
                ui.ctx().request_repaint();
            }
        }
        if let Some(prefs) = self.app.take_changed_prefs() {
            self.settings.set(Stored(prefs));
        }
        self.save_prefs(ui.ctx());
    }

    fn on_exit(&mut self) {
        self.placement.save();
        if let Some(control) = &mut self.control {
            control.shut_down();
        }
        if let Err(e) = self.settings.flush() {
            log::warn!("saving the preferences: {e}");
        }
        // Restart Now, after an update put the new AppImage in place: the new version starts as
        // this one ends.
        if let Some(program) = self.app.restart_program()
            && let Err(e) = texcraft_engine::update::appimage::start(program)
        {
            log::error!("updates: {e}");
        }
    }
}

/// The window and taskbar icon: on Apple's grid on macOS, the full tile elsewhere (assets/app-icon).
#[cfg(target_os = "macos")]
const WINDOW_ICON: &[u8] = include_bytes!("../../../assets/app-icon/texcraft-macos-512.png");
#[cfg(not(target_os = "macos"))]
const WINDOW_ICON: &[u8] = include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/io.gitlab.severin_lemaignan.TeXCraft.png");

const USAGE: &str = "usage: texcraft [--control [PORT]] [FOLDER | FILE]

  FOLDER            open the project in this folder
  FILE              open the project in the file's folder, showing the file
  LINK              a link that proposes a GitLab or GitHub Enterprise server to sign in to
                    (https://…?gitlab=…&client_id=…): TeXCraft asks before adding it
  --control [PORT]  start the control channel for agents and scripts on PORT (default: the first
                    free port from 7841); see docs/control-protocol.md. Also TEXCRAFT_CONTROL_PORT.
  --version         print the version";

/// What the command line asks for.
struct Args {
    folder: Option<String>,
    /// `Some(None)`: the control channel on the default port.
    control: Option<Option<u16>>,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args { folder: None, control: None };
    if let Some(port) = std::env::var("TEXCRAFT_CONTROL_PORT").ok().filter(|p| !p.is_empty()) {
        args.control = Some(Some(port.parse().map_err(|_| format!("TEXCRAFT_CONTROL_PORT is not a port: {port}"))?));
    }
    let mut list = std::env::args().skip(1).peekable();
    while let Some(a) = list.next() {
        match a.as_str() {
            "--control" => {
                let port = match list.peek() {
                    Some(next) if !next.starts_with('-') && next.parse::<u16>().is_ok() => list.next().and_then(|p| p.parse().ok()),
                    _ => None,
                };
                args.control = Some(port);
            }
            "--version" => {
                println!("texcraft {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                std::process::exit(0);
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}\n{USAGE}")),
            folder => args.folder = Some(folder.to_owned()),
        }
    }
    Ok(args)
}

/// Whether `arg` is a link that proposes a server (docs/forges.md): its query, if so.
fn server_link(arg: &str) -> Option<&str> {
    let (_, query) = arg.strip_prefix("https://").or_else(|| arg.strip_prefix("http://"))?.split_once('?')?;
    let pairs = texcraft_engine::forge::oauth::parse_query(query);
    pairs.iter().any(|(k, _)| k == "gitlab" || k == "github").then_some(query)
}

/// The graphics backends wgpu may try: on Windows Direct3D 12 and Vulkan only. egui-wgpu also
/// tries OpenGL by default, and merely looking for an OpenGL adapter loads the system's OpenGL
/// driver, which crashes the app on start with some AMD drivers (#166); every Windows that runs
/// TeXCraft has Direct3D 12. Elsewhere OpenGL stays a fallback (virtual machines, old GPUs).
/// `WGPU_BACKEND` (`dx12`, `vulkan`, `gl`…) still chooses.
fn wgpu_options() -> eframe::WgpuConfiguration {
    let mut config = eframe::WgpuConfiguration::default();
    if cfg!(windows)
        && eframe::wgpu::Backends::from_env().is_none()
        && let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup
    {
        setup.instance_descriptor.backends = eframe::wgpu::Backends::PRIMARY;
    }
    config
}

fn main() -> std::process::ExitCode {
    // In a Flatpak, the host's TeX Live (#197): first, since it may start this program again
    // with TEXMFCNF set, which the build worker and its builds then inherit.
    texcraft_compile::host_texlive::use_host_texlive();
    // Started again as the build worker (retex's `worker`): run that, and nothing of the window.
    if let Some(code) = texcraft_compile::worker_entry() {
        return code;
    }
    // Builds go to a worker running this program, which keeps the preamble snapshot.
    texcraft_compile::use_this_program_as_worker();
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("texcraft: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}

fn run() -> eframe::Result {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    // Warnings and errors by default; RUST_LOG=info (or debug) for more.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    texcraft_ui_egui::i18n::use_system_language();
    let (settings, report) = SettingsStore::<Stored>::open(Location::Auto);
    log::info!("preferences: {report:?}");
    let prefs = settings.get().0.clone();
    let system_title_bar = prefs.system_title_bar;
    let mut session = texcraft_engine::Session::new();
    // The AI token goes to the system's keychain (docs/ROADMAP.md, AI1).
    session.set_ai_secrets(Arc::new(texcraft_engine::ai::Keychain));
    // Sign-ins to GitLab and GitHub too, so a restart stays signed in (docs/forges.md, step 4).
    session.set_forge_secrets(Arc::new(texcraft_engine::ai::Keychain));
    // The forges the site offers (docs/forges.md, "The site's forges").
    session.use_computer_site(settings.dir());
    // The daily update check, and the update this kind of install allows (docs/ROADMAP.md, A8).
    session.enable_updates(texcraft_engine::update::Install::detect());
    // A commit with no email known waits for the window to ask the user for one (#205).
    session.set_asks_for_email(true);
    if let Some(data) = dirs::data_dir() {
        session.set_template_store(data.join("TeXCraft").join("templates"));
        // Live projects' shared documents (docs/collaboration.md §5.4): the user's, not the project's.
        session.set_live_store(data.join("TeXCraft").join("live"));
        // Copies of a live project find each other's sessions on the local network.
        session.set_live_discovery(texcraft_engine::live::mdns());
    }
    // The formats built while the window opens (retex's prepare), so the first build is quick;
    // the status bar says so while it runs.
    session.set_preparing(texcraft_compile::prepare_in_background(texcraft_compile::Engine::Auto));
    let mut app = texcraft_ui_egui::App::with_prefs(session, prefs);
    if let Some(why) = &report.read_only {
        let what = texcraft_ui_egui::i18n::t("The preferences cannot be saved, so changes are kept for this session only: {error}");
        app.report(what.replace("{error}", &why.to_string()), true);
    }
    app.set_native_pickers(true);
    app.set_file_manager(true);
    app.set_terminal(terminal::host());
    // Import a Project makes its folders in the documents folder until another is chosen.
    app.set_documents_dir(dirs::document_dir());
    match (&args.folder, args.folder.as_deref().and_then(server_link)) {
        (_, Some(query)) => {
            app.show_start_page();
            app.forge_propose_server(query);
        }
        // A project's link (texcraft://join#…): the Live panel, ready to open it.
        (Some(link), None) if link.starts_with("texcraft://") => app.open_live_link(link),
        (Some(path), None) => app.open_path(path),
        (None, None) => app.show_start_page(),
    }
    // Without the system's title bar, the top bar holds the window's controls.
    app.set_desktop_window(true);
    // Who draws the title bar on this desktop (craft-window's policy, the suite's rule): read
    // once, for the app's own bar; the setting and `TEXCRAFT_TITLEBAR` choose between that and
    // the system's.
    let backend = craft_window::policy::Backend::from_env();
    let frame = craft_window::policy::decide_for(craft_window::Prefix::new("TEXCRAFT"), backend, craft_window::policy::TitleBarPref::Integrated);
    app.set_frame_decision(frame.clone());
    let wanted = if system_title_bar && frame.overridden.is_none() { craft_window::policy::Frame::Native } else { frame.frame };
    let viewport = egui::ViewportBuilder::default().with_title("TeXCraft").with_app_id(texcraft_ui_egui::APP_ID);
    // Where the window was left (craft-window's restore).
    let placement = placement::Remembered::open(backend == craft_window::policy::Backend::Wayland);
    let viewport = placement.apply(viewport);
    let mut viewport = craft_window::policy::apply(viewport, &wanted);
    match eframe::icon_data::from_png_bytes(WINDOW_ICON) {
        Ok(icon) => viewport = viewport.with_icon(Arc::new(icon)),
        Err(e) => log::warn!("the window icon: {e}"),
    }
    let options = eframe::NativeOptions { viewport, wgpu_options: wgpu_options(), ..Default::default() };
    eframe::run_native(
        "TeXCraft",
        options,
        Box::new(|cc| {
            // The suite's UI runtime, under the window's own UI (texcraft_ui_egui::host): before
            // the first frame, and before the system menu, whose key equivalents it delivers.
            texcraft_ui_egui::host::install_runtime(&cc.egui_ctx)?;
            // In the creator, so that winit's default menu doesn't stay up.
            #[cfg(target_os = "macos")]
            let mut app = mac_menu::install(app, &cc.egui_ctx);
            let ctx = cc.egui_ctx.clone();
            let wake = ctx.clone();
            let dialogs = Dialogs::new(craft_dialogs::Wake::new(move || wake.request_repaint()));
            let control = match args.control {
                Some(port) => control::Control::start(port, ctx).unwrap_or_else(|e| {
                    eprintln!("{e}");
                    None
                }),
                None => None,
            };
            let accent = accent::DesktopAccent::start(cc.egui_ctx.clone());
            // The desktop's light or dark preference and its window-button layout, followed as
            // they change (on Linux through the settings portal, which the window system often
            // does not pass on, and which a Flatpak can read when gsettings cannot).
            if let Some(desktop) = desktop_theme::service(&cc.egui_ctx) {
                app.set_system_theme(desktop.theme);
                app.set_button_layout(desktop.button_layout);
            }
            Ok(Box::new(Shell { app, settings, dialogs, control, save_failed: false, accent, placement, terminals: terminal::Terminals::new() }))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Save panel answers with `Answer::Saved` (craft-dialogs since late 2026), not `Paths`: its
    /// name must reach the window, or Export and Save as Zip would write nothing.
    #[test]
    fn a_save_panel_answer_hands_its_path_to_the_window() {
        let path = std::path::PathBuf::from("/tmp/paper.pdf");
        assert_eq!(picked(Answer::Saved { path: path.clone(), filter: Some(0) }), Some(Ok(vec![path.clone()])));
        assert_eq!(picked(Answer::Paths(vec![path.clone()])), Some(Ok(vec![path])));
        assert_eq!(picked(Answer::Cancelled), None);
        assert_eq!(picked(Answer::Paths(Vec::new())), None);
        assert!(matches!(picked(Answer::Unavailable("no portal".into())), Some(Err(_))));
    }
}
