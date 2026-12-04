//! Git's own command line, for what this crate's HTTP client cannot carry (issue #73): a remote
//! over SSH, reached with the user's keys and SSH agent as `git push` reaches it, and the
//! credentials git keeps for an HTTPS server (its credential helpers).
//!
//! Git never asks for anything here: no terminal prompt and no password window, so a remote that
//! needs a password the user has not saved fails with git's own message instead of waiting.
//! Credentials are read for the HTTPS client and never printed or put in an error.

use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::{Credentials, Error, Fetched, Pushed, Result, ZERO_ID};

/// Whether `url` is an SSH address: `ssh://…`, or git's short form `user@host:path`.
pub fn is_ssh(url: &str) -> bool {
    let url = url.trim();
    url.starts_with("ssh://")
        || url.starts_with("git+ssh://")
        || (!url.contains("://") && url.split_once(':').is_some_and(|(h, _)| h.contains('@') && !h.contains('/')))
}

/// Whether git's command line is installed.
pub fn available() -> bool {
    git().arg("--version").output().is_ok_and(|o| o.status.success())
}

/// `git`, asking nothing: no terminal prompt, no password window, its messages in English.
fn git() -> Command {
    let mut c = Command::new("git");
    c.env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ASKPASS", "")
        .env("SSH_ASKPASS", "")
        .env("GCM_INTERACTIVE", "never")
        .env("LC_ALL", "C")
        .args(["-c", "core.askPass=", "-c", "credential.interactive=false"])
        .stdin(Stdio::null());
    c
}

fn run(c: &mut Command) -> Result<Output> {
    c.output().map_err(|e| Error::Local(format!("git could not run: {e}")))
}

/// Git's message when `out` failed, the meaning of the ones that have one.
fn failed(out: &Output, branch: &str) -> Error {
    let message = String::from_utf8_lossy(&out.stderr).trim().to_owned();
    if message.contains("[rejected]") || message.contains("non-fast-forward") || message.contains("fetch first") {
        return Error::NotFastForward { branch: branch.to_owned() };
    }
    if message.contains("Could not resolve hostname") || message.contains("Connection refused") || message.contains("Connection timed out") {
        return Error::Network(message);
    }
    Error::Server(message)
}

/// The commit at `reference` on the remote at `url`, or none when it has no such ref.
fn tip_at(url: &str, reference: &str) -> Result<Option<String>> {
    let out = run(git().args(["ls-remote", "--", url, reference]))?;
    if !out.status.success() {
        return Err(failed(&out, reference));
    }
    let listed = String::from_utf8_lossy(&out.stdout);
    Ok(listed.lines().find_map(|l| l.split_once('\t').filter(|(_, r)| *r == reference).map(|(id, _)| id.to_owned())))
}

/// `reference` (`refs/heads/main`) of the remote at `url` fetched into the repository at
/// `git_dir`: its commits received, the ref's commit said. `tips`: the commits the repository has
/// of it already (a pack is received only for others).
pub fn fetch(git_dir: &Path, url: &str, reference: &str, tips: &[String]) -> Result<Fetched> {
    let Some(tip) = tip_at(url, reference)? else {
        return Ok(Fetched { tip: None, head: None, received: false, messages: String::new() });
    };
    let have = run(git().arg("--git-dir").arg(git_dir).args(["cat-file", "-e", &format!("{tip}^{{commit}}")]))?.status.success();
    if have {
        return Ok(Fetched { tip: Some(tip), head: None, received: false, messages: String::new() });
    }
    let out = run(git().arg("--git-dir").arg(git_dir).args(["fetch", "--no-tags", "--no-write-fetch-head", "--quiet", "--", url, reference]))?;
    if !out.status.success() {
        return Err(failed(&out, reference));
    }
    let received = !tips.contains(&tip);
    Ok(Fetched { tip: Some(tip), head: None, received, messages: String::from_utf8_lossy(&out.stderr).trim().to_owned() })
}

/// `commit` of the repository at `git_dir` pushed to `reference` of the remote at `url`,
/// fast-forward only.
pub fn push(git_dir: &Path, url: &str, commit: &str, reference: &str) -> Result<Pushed> {
    let old = tip_at(url, reference)?;
    if old.as_deref() == Some(commit) {
        return Ok(Pushed { reference: reference.to_owned(), old, new: commit.to_owned(), objects: 0, up_to_date: true, messages: String::new() });
    }
    let out = run(git().arg("--git-dir").arg(git_dir).args(["push", "--quiet", "--no-verify", "--", url, &format!("{commit}:{reference}")]))?;
    if !out.status.success() {
        let branch = reference.strip_prefix("refs/heads/").unwrap_or(reference);
        return Err(failed(&out, branch));
    }
    let old = old.filter(|o| o != ZERO_ID);
    Ok(Pushed {
        reference: reference.to_owned(),
        old,
        new: commit.to_owned(),
        objects: 0,
        up_to_date: false,
        messages: String::from_utf8_lossy(&out.stderr).trim().to_owned(),
    })
}

/// The credentials git keeps for the HTTPS address `url` (its credential helpers), when it keeps
/// some; never asking the user for them.
pub fn credential(url: &str) -> Option<Credentials> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let mut child = git().args(["credential", "fill"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    {
        use std::io::Write as _;
        let mut input = child.stdin.take()?;
        input.write_all(format!("protocol=https\nhost={host}\npath={path}\n\n").as_bytes()).ok()?;
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let field = |name: &str| text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned);
    let (username, password) = (field("username")?, field("password")?);
    (!password.is_empty()).then(|| Credentials::new(username, password))
}
