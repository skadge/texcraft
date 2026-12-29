//! Links opened in the browser the desktop names (Linux). eframe's own way asks
//! `xdg-settings` first, which guesses a browser when none was ever chosen, and may guess
//! another than the desktop's: `xdg-open` asks the desktop itself. eframe's way is the fallback.

use std::process::{Command, Stdio};

/// Takes the links out of what eframe would open.
struct DesktopLinks;

impl egui::Plugin for DesktopLinks {
    fn debug_name(&self) -> &'static str {
        "desktop links"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        output.platform_output.commands.retain(|command| match command {
            egui::OutputCommand::OpenUrl(open) if for_the_desktop(&open.url) => !start(open.url.clone()),
            _ => true,
        });
    }
}

pub(crate) fn install(ctx: &egui::Context) {
    // A browser named in the environment is a choice, and eframe's way follows it.
    if std::env::var_os("BROWSER").is_none_or(|b| b.is_empty()) {
        ctx.add_plugin(DesktopLinks);
    }
}

/// Web and mail addresses only. A PDF's link can name anything, and the desktop would open a file
/// or start a program for it.
fn for_the_desktop(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| ["http", "https", "mailto"].iter().any(|s| scheme.eq_ignore_ascii_case(s)))
}

/// Opens `url` without holding up the window; whether that began.
fn start(url: String) -> bool {
    let opening = std::thread::Builder::new().name("open link".into()).spawn(move || {
        let mut command = Command::new("xdg-open");
        command.arg(&url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::terminal::with_host_env(&mut command);
        let why = match command.status() {
            Ok(status) if status.success() => return,
            Ok(status) => status.to_string(),
            Err(e) => e.to_string(),
        };
        log::info!("xdg-open: {why}");
        if let Err(e) = webbrowser::open(&url) {
            log::warn!("the link did not open: {e}");
        }
    });
    opening.is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_web_and_mail_addresses_go_to_the_desktop() {
        for url in ["https://github.com/login/device", "HTTP://example.org", "mailto:?subject=a"] {
            assert!(super::for_the_desktop(url), "{url}");
        }
        for url in ["file:///usr/share/applications/a.desktop", "/bin/sh", "--help", "smb://host/x", "a/https:b", ""] {
            assert!(!super::for_the_desktop(url), "{url}");
        }
    }
}
