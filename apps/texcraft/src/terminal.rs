//! Open Terminal in Project Folder (#234): the system's own terminal, started in a folder.
//!
//! Which program and arguments is [`launches`], which starts nothing. The folder is always one
//! argument of its own (or the program's current folder), never part of a shell's command line.
//! On Linux the choice is `TERMINAL`, then `xdg-terminal-exec` (the user's default terminal), then
//! the desktop's own terminal, then any other known one.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use texcraft_ui_egui::TerminalHost;

/// How a terminal is told its folder. Several hand a new window over to a process that already
/// runs, in another folder, so those with an option for it get the option.
#[derive(Clone, Copy)]
enum Folder {
    /// One argument: this, then the folder.
    Joined(&'static str),
    /// These arguments, then the folder.
    After(&'static [&'static str]),
    /// The folder the program is started in.
    Current,
}

/// The terminals known on Linux, the most usual first.
const KNOWN: &[(&str, Folder)] = &[
    ("gnome-terminal", Folder::Joined("--working-directory=")),
    ("ptyxis", Folder::After(&["--new-window", "--working-directory"])),
    ("kgx", Folder::Joined("--working-directory=")),
    ("konsole", Folder::After(&["--workdir"])),
    ("xfce4-terminal", Folder::Joined("--working-directory=")),
    ("mate-terminal", Folder::Joined("--working-directory=")),
    ("qterminal", Folder::After(&["--workdir"])),
    ("lxterminal", Folder::Joined("--working-directory=")),
    ("io.elementary.terminal", Folder::Joined("--working-directory=")),
    ("cosmic-term", Folder::Current),
    ("deepin-terminal", Folder::After(&["--work-directory"])),
    ("tilix", Folder::Joined("--working-directory=")),
    ("terminator", Folder::Joined("--working-directory=")),
    ("kitty", Folder::Joined("--directory=")),
    ("ghostty", Folder::Joined("--working-directory=")),
    ("alacritty", Folder::After(&["--working-directory"])),
    ("wezterm", Folder::After(&["start", "--cwd"])),
    ("foot", Folder::Joined("--working-directory=")),
    ("urxvt", Folder::Current),
    ("xterm", Folder::Current),
];

/// The desktops (`XDG_CURRENT_DESKTOP`) and the terminals that come with them.
const DESKTOPS: &[(&str, &[&str])] = &[
    ("GNOME", &["gnome-terminal", "ptyxis", "kgx"]),
    ("Unity", &["gnome-terminal"]),
    ("X-Cinnamon", &["gnome-terminal"]),
    ("KDE", &["konsole"]),
    ("XFCE", &["xfce4-terminal"]),
    ("MATE", &["mate-terminal"]),
    ("LXQt", &["qterminal"]),
    ("LXDE", &["lxterminal"]),
    ("Pantheon", &["io.elementary.terminal"]),
    ("COSMIC", &["cosmic-term"]),
    ("Deepin", &["deepin-terminal"]),
];

/// A program to start in the folder, with its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Launch {
    program: PathBuf,
    args: Vec<OsString>,
}

/// What to try, in order, to open a terminal in `dir` on the system `os`
/// (`std::env::consts::OS`). `env` reads the environment and `find` gives the program a name
/// stands for, when it is installed.
fn launches(os: &str, dir: &Path, env: impl Fn(&str) -> Option<OsString>, find: impl Fn(&OsStr) -> Option<PathBuf>) -> Vec<Launch> {
    match os {
        "macos" => vec![Launch { program: "open".into(), args: vec!["-a".into(), "Terminal".into(), dir.into()] }],
        // PowerShell before cmd, which cannot start in a network folder.
        "windows" => vec![
            Launch { program: "wt.exe".into(), args: vec!["-d".into(), windows_terminal_folder(dir)] },
            Launch { program: "powershell.exe".into(), args: Vec::new() },
            Launch { program: "cmd.exe".into(), args: Vec::new() },
        ],
        _ => {
            let mut names: Vec<OsString> = env("TERMINAL").filter(|t| !t.is_empty()).into_iter().collect();
            names.push("xdg-terminal-exec".into());
            let desktop = env("XDG_CURRENT_DESKTOP").unwrap_or_default();
            for part in desktop.to_string_lossy().split(':') {
                let own = DESKTOPS.iter().filter(|(name, _)| name.eq_ignore_ascii_case(part)).flat_map(|(_, own)| *own);
                names.extend(own.map(OsString::from));
            }
            // Debian's choice for the computer.
            names.push("x-terminal-emulator".into());
            names.extend(KNOWN.iter().map(|(name, _)| OsString::from(name)));
            let mut found: Vec<Launch> = Vec::new();
            for program in names.iter().filter_map(|n| find(n)) {
                if !found.iter().any(|l| l.program == program) {
                    let args = folder_args(&program, dir);
                    found.push(Launch { program, args });
                }
            }
            found
        }
    }
}

/// The arguments that open `program`, if it is a known terminal, in `dir`.
fn folder_args(program: &Path, dir: &Path) -> Vec<OsString> {
    let how = KNOWN.iter().find(|(name, _)| program.file_name() == Some(OsStr::new(name))).map_or(Folder::Current, |(_, how)| *how);
    match how {
        Folder::Joined(option) => {
            let mut arg = OsString::from(option);
            arg.push(dir);
            vec![arg]
        }
        Folder::After(options) => options.iter().map(OsString::from).chain([dir.into()]).collect(),
        Folder::Current => Vec::new(),
    }
}

/// `dir` as Windows Terminal reads it: a `;` separates its commands unless a `\` is before it.
fn windows_terminal_folder(dir: &Path) -> OsString {
    match dir.to_str() {
        Some(text) => text.replace(';', "\\;").into(),
        None => dir.into(),
    }
}

/// The changes that give a program started from the AppImage the user's own environment: what the
/// AppImage's runtime sets is taken away, and so is every folder of the AppImage in a list of
/// folders (`PATH`, `LD_LIBRARY_PATH`…). Nothing changes outside an AppImage.
fn host_env(vars: &[(OsString, OsString)]) -> Vec<(OsString, Option<OsString>)> {
    const OF_THE_RUNTIME: [&str; 4] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];
    let Some(app) = vars.iter().find(|(k, v)| k == "APPDIR" && !v.is_empty()).map(|(_, v)| PathBuf::from(v)) else { return Vec::new() };
    let mut changes = Vec::new();
    for (name, value) in vars {
        if OF_THE_RUNTIME.iter().any(|r| name == r) {
            changes.push((name.clone(), None));
            continue;
        }
        let all: Vec<PathBuf> = std::env::split_paths(value).collect();
        let kept: Vec<&PathBuf> = all.iter().filter(|p| !p.starts_with(&app)).collect();
        if kept.len() < all.len() {
            let left = if kept.is_empty() { None } else { std::env::join_paths(kept).ok() };
            changes.push((name.clone(), left));
        }
    }
    changes
}

/// Gives `command` the user's own environment ([`host_env`]).
#[cfg(target_os = "linux")]
pub(crate) fn with_host_env(command: &mut Command) {
    for (name, value) in host_env(&std::env::vars_os().collect::<Vec<_>>()) {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
}

/// The program `name` stands for: itself when it is a whole path, else the first one of that name
/// in `PATH`. A relative folder of `PATH` is left out: it would be looked for in the project.
fn find(name: &OsStr) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        return is_program(path).then(|| path.to_owned());
    }
    if path.components().count() != 1 {
        return None;
    }
    let dirs = std::env::var_os("PATH")?;
    std::env::split_paths(&dirs).filter(|d| d.is_absolute()).map(|d| d.join(path)).find(|p| is_program(p))
}

fn is_program(path: &Path) -> bool {
    craft_platform::open::is_application(path)
}

/// Whether a terminal can be opened from here: not from the Flatpak, whose manifest does not let
/// it start programs outside its sandbox (that would let any program out of it).
pub fn host() -> TerminalHost {
    if cfg!(target_os = "linux") && craft_update::process::in_sandbox() { TerminalHost::Sandboxed } else { TerminalHost::Available }
}

/// How long a program has to say it could not start, by ending with an error; after that it is
/// taken to be running.
const START: Duration = Duration::from_secs(2);

/// Why no terminal opened.
#[derive(Debug)]
pub enum Failure {
    /// None that TeXCraft knows of is installed.
    NoneFound,
    /// The last one tried, and what the system said.
    Failed(String),
}

/// Starts the first of `launches` that opens in `dir`; it is given back when there is something
/// to wait for.
fn start(launches: &[Launch], dir: &Path) -> Result<Option<Child>, Failure> {
    let vars: Vec<(OsString, OsString)> = if cfg!(target_os = "linux") { std::env::vars_os().collect() } else { Vec::new() };
    let env = host_env(&vars);
    let mut failure = Failure::NoneFound;
    for launch in launches {
        match started(command(launch, dir, &env)) {
            Ok(child) => return Ok(child),
            Err(e) => {
                log::info!("{}: {e}", launch.program.display());
                failure = Failure::Failed(format!("{}: {e}", launch.program.display()));
            }
        }
    }
    Err(failure)
}

fn command(launch: &Launch, dir: &Path, env: &[(OsString, Option<OsString>)]) -> Command {
    let mut command = Command::new(&launch.program);
    command.args(&launch.args).current_dir(dir);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        let null = std::process::Stdio::null;
        for (name, value) in env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        // The folder by the name it was opened under, for a shell to show; and a process group of
        // its own, so Ctrl+C where TeXCraft was started does not close the terminal.
        command.env("PWD", dir).process_group(0);
        command.stdin(null()).stdout(null()).stderr(null());
    }
    // A console window of its own, whose input and output are the shell's.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        let _ = env;
        command.creation_flags(CREATE_NEW_CONSOLE);
    }
    command
}

/// Runs `command`: an error when it does not start, or ends with one within [`START`].
fn started(mut command: Command) -> Result<Option<Child>, String> {
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    // On Windows a process that ended leaves nothing behind, and a shell's own exit code is no
    // failure to start.
    if cfg!(windows) {
        return Ok(None);
    }
    let since = Instant::now();
    while since.elapsed() < START {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) if status.success() => return Ok(None),
            Some(status) => return Err(status.to_string()),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    Ok(Some(child))
}

/// Opens terminals off the window's thread, and hears of those that did not open.
pub struct Terminals {
    send: Sender<Failure>,
    failures: Receiver<Failure>,
}

impl Terminals {
    pub fn new() -> Self {
        let (send, failures) = channel();
        Self { send, failures }
    }

    /// Opens a terminal in `dir`. It outlives TeXCraft; [`Self::failures`] says when none opened.
    pub fn open(&self, dir: PathBuf, ctx: &egui::Context) {
        let (send, ctx) = (self.send.clone(), ctx.clone());
        let work = move || {
            let launched = match std::path::absolute(&dir) {
                Ok(dir) => start(&launches(std::env::consts::OS, &dir, |n| std::env::var_os(n), find), &dir),
                Err(e) => Err(Failure::Failed(e.to_string())),
            };
            match launched {
                // Waited for until it closes, so that no ended process is left behind.
                Ok(Some(mut child)) => {
                    let _ = child.wait();
                }
                Ok(None) => {}
                Err(failure) => {
                    let _ = send.send(failure);
                    ctx.request_repaint();
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("terminal".into()).spawn(work) {
            let _ = self.send.send(Failure::Failed(e.to_string()));
        }
    }

    /// The terminals that did not open since the last call.
    pub fn failures(&self) -> impl Iterator<Item = Failure> {
        self.failures.try_iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Folders whose names a shell or an option parser would read as something else.
    fn odd_folders() -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = ["/home/me/my paper", "/home/me/it's \"quoted\"; $(x)", "/-rf"].map(PathBuf::from).into();
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            dirs.push(OsString::from_vec(b"/home/me/th\xe8se".to_vec()).into());
        }
        dirs
    }

    fn env(vars: &'static [(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        move |name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| v.into())
    }

    /// Every program is installed, in /usr/bin.
    fn everything(name: &OsStr) -> Option<PathBuf> {
        Some(Path::new("/usr/bin").join(name))
    }

    fn place(found: &[Launch], program: &str) -> usize {
        found.iter().position(|l| l.program.ends_with(program)).unwrap_or_else(|| panic!("{program} is not tried"))
    }

    #[test]
    fn the_folder_is_never_split_or_changed() {
        for dir in odd_folders() {
            for (program, how) in KNOWN {
                let args = folder_args(Path::new(program), &dir);
                let ends = |a: &OsString| a.as_encoded_bytes().ends_with(dir.as_os_str().as_encoded_bytes());
                match how {
                    Folder::Current => assert!(args.is_empty(), "{program}"),
                    _ => assert!(args.last().is_some_and(ends) && args.iter().filter(|a| ends(a)).count() == 1, "{program}: {args:?}"),
                }
            }
            let mac = launches("macos", &dir, |_| None, everything);
            assert_eq!(mac[0].args.last().map(OsString::as_os_str), Some(dir.as_os_str()));
        }
    }

    #[test]
    fn windows_terminal_does_not_read_a_semicolon_as_its_own() {
        let found = launches("windows", Path::new(r"C:\a;b c"), |_| None, |_| None);
        assert_eq!(found[0].args.last().and_then(|a| a.to_str()), Some(r"C:\a\;b c"));
        assert!(found.len() > 1, "nothing to fall back to without Windows Terminal");
    }

    #[test]
    fn the_user_s_choice_comes_first_then_the_default_then_the_desktop_s() {
        let dir = Path::new("/p");
        let found = launches("linux", dir, env(&[("TERMINAL", "kitty"), ("XDG_CURRENT_DESKTOP", "ubuntu:KDE")]), everything);
        assert_eq!(place(&found, "kitty"), 0);
        assert!(place(&found, "xdg-terminal-exec") < place(&found, "konsole"));
        assert!(place(&found, "konsole") < place(&found, "gnome-terminal"), "the desktop's own is not preferred");
        assert_eq!(found.iter().filter(|l| l.program.ends_with("kitty")).count(), 1, "tried twice");
        // One TeXCraft does not know is started in the folder, with no option it may not have.
        let own = launches("linux", dir, env(&[("TERMINAL", "my-term")]), everything);
        assert_eq!(own[0], Launch { program: "/usr/bin/my-term".into(), args: Vec::new() });
    }

    #[test]
    fn only_installed_terminals_are_tried() {
        let xterm = |name: &OsStr| (name == "xterm").then(|| PathBuf::from("/usr/bin/xterm"));
        let found = launches("linux", Path::new("/p"), env(&[("TERMINAL", "gone")]), xterm);
        assert!(matches!(found.as_slice(), [one] if one.program.ends_with("xterm")), "{found:?}");
        let none = launches("linux", Path::new("/p"), |_| None, |_| None);
        assert!(matches!(start(&none, Path::new("/")), Err(Failure::NoneFound)));
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_fails_gives_way_to_the_next_and_is_named_when_it_is_the_last() {
        let run = |program: &str| Launch { program: program.into(), args: Vec::new() };
        assert!(start(&[run("/nowhere/term"), run("false"), run("true")], Path::new("/")).is_ok());
        let failed = start(&[run("true-is-not-here"), run("false")], Path::new("/"));
        assert!(matches!(failed, Err(Failure::Failed(e)) if e.starts_with("false")));
    }

    #[cfg(unix)]
    #[test]
    fn the_appimage_s_environment_stays_behind_and_the_user_s_goes_along() {
        let vars: Vec<(OsString, OsString)> = [
            ("APPDIR", "/tmp/.mount_TeX"),
            ("APPIMAGE", "/home/me/TeXCraft.AppImage"),
            ("ARGV0", "TeXCraft.AppImage"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_TeX/usr/lib"),
            ("PATH", "/tmp/.mount_TeX/usr/bin:/usr/bin:/home/me/bin"),
            ("HOME", "/home/me"),
        ]
        .map(|(k, v)| (k.into(), v.into()))
        .into();
        let changes = host_env(&vars);
        let change = |name: &str| changes.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        for gone in ["APPDIR", "APPIMAGE", "ARGV0", "LD_LIBRARY_PATH"] {
            assert_eq!(change(gone), Some(None), "{gone} is passed on");
        }
        assert_eq!(change("PATH"), Some(Some("/usr/bin:/home/me/bin".into())));
        assert_eq!(change("HOME"), None);
        // Outside an AppImage the user's own LD_LIBRARY_PATH is theirs.
        assert!(host_env(&vars[3..]).is_empty());
    }
}
