//! The shell escape (#195): whether a document may run programs while it is built, which LaTeX
//! calls `\write18`. Off unless the person allows it for the project ([`crate::Job::programs`]):
//! builds then run only what retex answers itself (minted's `latexminted`, makeindex). This module
//! recognises a build that lacked it.

use crate::{Diagnostic, Outcome, Severity};

/// Whether this process runs in a Flatpak, whose sandbox has none of the programs installed on the
/// computer.
pub fn in_flatpak() -> bool {
    static FLATPAK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FLATPAK.get_or_init(|| std::env::var_os("FLATPAK_ID").is_some_and(|v| !v.is_empty()) || std::path::Path::new("/.flatpak-info").exists())
}

/// Whether `d` says that a package lacks the shell escape: retex's own words for a package's
/// complaint, or the package's.
pub fn is_refusal(d: &Diagnostic) -> bool {
    let names = |s: &str| {
        let s = s.to_lowercase();
        ["shell-escape", "shell escape", "write18"].iter().any(|w| s.contains(w))
    };
    d.severity >= Severity::Warning
        && (d.message.ends_with("needs to run external programs") || names(&d.message) || d.help.iter().any(|h| h.contains("--shell-escape")))
}

/// The first command the log says was refused: `runsystem(COMMAND)...`, then what became of it,
/// `disabled` for pdfTeX's `\write18` and `(Command execution disabled: …)` for LuaLaTeX's
/// shellesc. The log's lines are broken at 79 characters.
fn refused_command(log: &str) -> Option<String> {
    log.match_indices("runsystem(").find_map(|(at, start)| {
        let rest: String = log.get(at + start.len()..)?.chars().filter(|c| !matches!(c, '\n' | '\r')).take(1000).collect();
        let (command, became) = rest.split_once(")...")?;
        let became = became.trim_start_matches('(').to_lowercase();
        ["disabled", "command execution disabled", "all command execution disabled"].iter().any(|w| became.starts_with(w)).then(|| command.to_owned())
    })
}

/// Says, in a build that ran without the shell escape and lacked it, what to do about it: `advice`
/// replaces retex's about its own command line in each message about it. A build with errors
/// whose log alone says a command was refused gets a message of its own. Whether the build
/// lacked it.
pub fn advise(outcome: &mut Outcome, advice: &str) -> bool {
    let mut found = false;
    for d in outcome.diagnostics.iter_mut().filter(|d| is_refusal(d)) {
        d.help.retain(|h| !h.contains("--shell-escape"));
        d.help.push(advice.to_owned());
        found = true;
    }
    let failed = outcome.pdf.is_none() || outcome.errors() > 0;
    if !found
        && failed
        && let Some(command) = refused_command(&outcome.log)
    {
        outcome.diagnostics.push(Diagnostic {
            severity: Severity::Warning,
            message: format!("The document asked to run a program, which is not allowed: `{command}`"),
            origin: Some("TeXCraft".to_owned()),
            file: None,
            line: None,
            column: None,
            end_column: None,
            help: vec![advice.to_owned()],
            fixes: Vec::new(),
            noticed: None,
            category: None,
        });
        found = true;
    }
    found
}
