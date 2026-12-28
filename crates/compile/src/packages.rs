//! Missing TeX Live packages in the browser (docs/ROADMAP.md, W8): what the engine's worker
//! ([`crate::web_engine`]) answers when retex's module asks for a file of its package repository.
//!
//! retex's module (built with its `download` feature, `cargo xtask retex-wasm`) looks up a file
//! its tree lacks in TeX Live's package database, and fetches the package that holds it from a
//! repository that is a directory, named by `RETEX_REPOSITORY`: the module has no network. The
//! worker serves that directory ([`REPOSITORY_DIR`]) from a TeX Live mirror whose server sends
//! CORS headers ([`DEFAULT_SERVER`]): `/tlnet/<snapshot>/<file>` is
//! `<server>/<year>/<snapshot>/<file>`. The module checks the database's signature and each
//! archive's checksum, so the server is not trusted; it unpacks the run-time files into
//! `$RETEX_CACHE/texlive/<year>/`, which the worker keeps between visits.
//!
//! The snapshot: the server keeps dated snapshots of the year's tlnet, which do not change, and
//! names the newest in `<server>/<year>/current`. retex keeps the database it fetched, and the
//! directory it came from (`$RETEX_CACHE/texlive/<year>/tlpdb/repository`), and asks for its
//! archives there: so a database and the archives it describes always come from one snapshot.
//! The worker asks `current` when retex keeps no database ([`Downloads::repository`]), and once a
//! visit when it keeps one ([`Downloads::newest_url`]): when the server has a newer snapshot,
//! retex fetches its database, and the packages of another revision there are removed
//! ([`outdated`]), to be downloaded again when a document needs them (#243).
//!
//! Being a good client of a small server: one request at a time (the worker fetches between the
//! module's runs, one file after the other), only the files retex names (a database's three files
//! and `archive/<package>.tar.xz`), each at most once a visit; a refusal (429, with its
//! `Retry-After`), an unavailable server (503) or no answer holds every request back for a while
//! ([`Downloads::reply`]), and the build goes on without the package, saying why
//! ([`Downloads::take_notes`]).

use std::collections::HashSet;

/// The package server of the browser build: a mirror of TeX Live's tlnet, by year and snapshot,
/// whose server allows TeXCraft's site to read it. A self-hosted site sets its own in
/// `texcraft.toml` ([`site_server`]), a fork with `TEXCRAFT_TEXLIVE_REPOSITORY` at build time; a
/// user in Settings › Building.
pub const DEFAULT_SERVER: &str = match option_env!("TEXCRAFT_TEXLIVE_REPOSITORY") {
    Some(s) => s,
    None => "https://texlive.texcraft.online/tlnet",
};

/// The directory the module is given as its repository (`RETEX_REPOSITORY`), with the snapshot
/// after it.
pub const REPOSITORY_DIR: &str = "/tlnet";

/// The database's files, in the order retex reads them.
const DATABASE: [&str; 3] = ["tlpkg/texlive.tlpdb.sha512", "tlpkg/texlive.tlpdb.sha512.asc", "tlpkg/texlive.tlpdb.xz"];

/// How long a refusal without `Retry-After` (429) holds requests back, in seconds.
const BUSY_SECS: f64 = 60.0;
/// How long an unavailable server (503) holds requests back, in seconds.
const CLOSED_SECS: f64 = 600.0;
/// How long a server that did not answer, or answered with another error, holds requests back.
const FAILED_SECS: f64 = 120.0;
/// The longest a `Retry-After` is obeyed for; a longer one waits this long, then asks again.
const MAX_WAIT_SECS: f64 = 3600.0;

/// Where the browser build downloads missing packages from (`build.package_server`).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "String", into = "String")]
pub enum PackageServer {
    /// [`DEFAULT_SERVER`].
    #[default]
    Default,
    /// No downloads: a package the tree lacks stays missing.
    Off,
    /// Another mirror with the same layout: `https://…/tlnet` (without the year).
    Custom(String),
}

impl PackageServer {
    /// `default`, `off`, or a server's address (`https://`, or `http://` on this computer).
    pub fn parse(s: &str) -> Result<PackageServer, String> {
        let s = s.trim();
        match s {
            "" | "default" => Ok(PackageServer::Default),
            "off" => Ok(PackageServer::Off),
            url => {
                let url = url.trim_end_matches('/');
                let local = ["http://127.0.0.1", "http://localhost"]
                    .iter()
                    .any(|h| url.strip_prefix(h).is_some_and(|r| r.is_empty() || r.starts_with([':', '/'])));
                let host = url.strip_prefix("https://").unwrap_or_default();
                if !(local || !host.is_empty() && !host.starts_with('/')) || url.contains(char::is_whitespace) {
                    return Err(format!("`{url}` is not a package server: give its https:// address, `default` or `off`."));
                }
                Ok(if url == DEFAULT_SERVER { PackageServer::Default } else { PackageServer::Custom(url.to_owned()) })
            }
        }
    }

    /// This choice on a site: `default` stands for the site's server when it names one
    /// ([`site_server`]).
    pub fn on_site(&self, site: Option<&PackageServer>) -> PackageServer {
        match (self, site) {
            (PackageServer::Default, Some(server)) => server.clone(),
            _ => self.clone(),
        }
    }

    /// The server's address, `None` when downloads are off.
    pub fn base(&self) -> Option<&str> {
        match self {
            PackageServer::Default => Some(DEFAULT_SERVER),
            PackageServer::Off => None,
            PackageServer::Custom(url) => Some(url),
        }
    }
}

/// The site's package server, from its `texcraft.toml`:
///
/// ```toml
/// [texlive]
/// repository = "https://texlive.example.org/tlnet"   # or "off"
/// ```
///
/// `None` without a `[texlive]` section; an error when the section cannot be read or its
/// repository is not a server's address (the site's choice is then not followed).
pub fn site_server(text: &str) -> Result<Option<PackageServer>, String> {
    #[derive(serde::Deserialize)]
    struct File {
        texlive: Option<Texlive>,
    }
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Texlive {
        repository: String,
    }
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    file.texlive.map(|t| PackageServer::parse(&t.repository).map_err(|e| format!("[texlive] repository: {e}"))).transpose()
}

impl TryFrom<String> for PackageServer {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        PackageServer::parse(&s)
    }
}

impl From<PackageServer> for String {
    fn from(p: PackageServer) -> String {
        match p {
            PackageServer::Default => "default".to_owned(),
            PackageServer::Off => "off".to_owned(),
            PackageServer::Custom(url) => url,
        }
    }
}

/// Whether `s` can name a snapshot: what `current` holds (`20261126`), a single path component.
fn is_snapshot(s: &str) -> bool {
    (1..=32).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The snapshot `current` names: its first line.
pub fn parse_snapshot(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body).ok()?;
    let line = text.lines().next()?.trim();
    is_snapshot(line).then(|| line.to_owned())
}

/// A file of the repository retex may ask for, at `path` in the module's files
/// (`/tlnet/20261126/archive/pgf.tar.xz`): its snapshot and its path in the snapshot. Anything
/// else under the directory is never fetched.
pub fn repository_file(path: &str) -> Option<(&str, &str)> {
    let rest = path.strip_prefix(REPOSITORY_DIR)?.strip_prefix('/')?;
    let (snapshot, file) = rest.split_once('/')?;
    if !is_snapshot(snapshot) {
        return None;
    }
    let archive = file.strip_prefix("archive/").and_then(|a| a.strip_suffix(".tar.xz"));
    let package_name = |p: &str| !p.is_empty() && !p.starts_with('.') && p.chars().all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c));
    (DATABASE.contains(&file) || archive.is_some_and(package_name)).then_some((snapshot, file))
}

/// The package of a repository file (`archive/pgf.tar.xz`: `pgf`); `None` for the database.
pub fn package_of(file: &str) -> Option<&str> {
    file.strip_prefix("archive/")?.strip_suffix(".tar.xz")
}

/// The repository directory of `snapshot`, for `RETEX_REPOSITORY`.
pub fn repository_dir(snapshot: &str) -> String {
    format!("{REPOSITORY_DIR}/{snapshot}")
}

/// What the module keeps as its database's repository (`tlpdb/repository`), if it is one of the
/// worker's directories: its snapshot.
pub fn kept_snapshot(repository: &str) -> Option<&str> {
    let snapshot = repository.trim().strip_prefix(REPOSITORY_DIR)?.strip_prefix('/')?;
    is_snapshot(snapshot).then_some(snapshot)
}

/// The TeX Live year retex's module makes its own tree for, as its `--version` says it (`TeX Live
/// 2026: /cache/texlive/2026 (no TeX Live installed: retex's own tree)`): the first year named.
pub fn module_year(version: &str) -> Option<u16> {
    version.split("TeX Live ").skip(1).find_map(|rest| rest.get(..4).filter(|y| y.bytes().all(|b| b.is_ascii_digit()))?.parse().ok())
}

/// Where retex keeps the database's repository, for TeX Live `year`, under its cache `/cache`.
pub fn kept_repository_path(year: u16) -> String {
    format!("/cache/texlive/{year}/tlpdb/repository")
}

/// The answer to a request, as the worker got it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// 200, with the body.
    Ok(Vec<u8>),
    /// Another status, with `Retry-After` when the server sent one and the browser shows it.
    Status { code: u16, retry_after: Option<String> },
    /// No answer: the network, a timeout, or a server that does not allow this site (CORS).
    Failed(String),
}

/// What the worker answers the module for a repository file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Bytes(Vec<u8>),
    /// The repository has no such file (`ENOENT`).
    Absent,
    /// The server cannot give it now (`EIO`): the build goes on without the package.
    Unavailable,
}

/// What to do for a repository file: fetch it from this URL, or answer now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    Fetch(String),
    Answer(Answer),
}

/// Why requests are held back.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Refusal {
    /// 429: too many requests.
    Busy,
    /// 503: the server is not available (its monthly budget spent, or down).
    Closed,
    /// Another status.
    Status(u16),
    /// No answer.
    Unreachable(String),
}

/// The package downloads of a visit: the server, what it refused or lacked, and the notes for the
/// build's log.
#[derive(Debug, Default)]
pub struct Downloads {
    server: PackageServer,
    /// The TeX Live year of retex's tree ([`module_year`]); downloads are off without one.
    year: Option<u16>,
    /// The snapshot `current` named in this visit.
    current: Option<String>,
    /// The URLs the server did not have, this visit.
    absent: HashSet<String>,
    /// Until when (milliseconds, `Date.now()`) requests are held back, and why.
    held: Option<(f64, Refusal)>,
    /// What the build's log says: the notes of refusals, and the packages downloaded.
    notes: Vec<Note>,
    /// A snapshot an archive was missing from: the database retex keeps may be of a snapshot the
    /// server no longer has.
    missing_from: Option<String>,
}

/// A line of the build's log about downloads.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// A package (or, `None`, the package database) was downloaded: its size in bytes.
    Downloaded { package: Option<String>, bytes: u64 },
    /// A package (or the database) was not downloaded: why, as the log says it.
    Refused { package: Option<String>, why: String },
}

impl Note {
    /// The note as the build's log shows it.
    pub fn text(&self) -> String {
        match self {
            Note::Downloaded { package: Some(p), bytes } => format!("Downloaded the LaTeX package {p} ({}).", size_text(*bytes)),
            Note::Downloaded { package: None, bytes } => format!("Downloaded the list of TeX Live packages ({}).", size_text(*bytes)),
            Note::Refused { package: Some(p), why } => format!("The LaTeX package {p} was not downloaded: {why}"),
            Note::Refused { package: None, why } => format!("The list of TeX Live packages was not downloaded: {why}"),
        }
    }

    /// A refusal as a warning record of retex's kind (`--message-format=json`), so that the
    /// build's messages list it with retex's own; `None` for a download.
    pub fn record(&self) -> Option<String> {
        matches!(self, Note::Refused { .. })
            .then(|| serde_json::json!({"type": "diagnostic", "severity": "warning", "message": self.text(), "origin": "TeXCraft"}).to_string())
    }
}

/// A `Retry-After` in seconds (its date form is not read: the default wait applies).
fn retry_secs(value: &str) -> Option<f64> {
    value.trim().parse::<u32>().ok().map(f64::from)
}

/// `840 kB`, `1.2 MB`.
pub fn size_text(bytes: u64) -> String {
    if bytes >= 1_000_000 { format!("{:.1} MB", bytes as f64 / 1e6) } else { format!("{} kB", bytes.div_ceil(1000)) }
}

impl Refusal {
    /// Why, as a sentence of the log.
    fn why(&self) -> String {
        match self {
            Refusal::Busy => "The TeX package server is busy; the build continues without the missing package, and asks again later.".to_owned(),
            Refusal::Closed => "The TeX package server is not available right now; the build continues without the missing package.".to_owned(),
            Refusal::Status(code) => {
                format!("The TeX package server answered with an error (HTTP {code}); the build continues without the missing package.")
            }
            Refusal::Unreachable(why) => {
                format!("The TeX package server could not be reached ({why}); the build continues without the missing package.")
            }
        }
    }
}

impl Downloads {
    pub fn new(server: PackageServer, year: Option<u16>) -> Downloads {
        Downloads { server, year, ..Downloads::default() }
    }

    /// Uses `server` from now on; a change forgets what the last one refused or lacked.
    pub fn set_server(&mut self, server: PackageServer) {
        if server != self.server {
            *self = Downloads::new(server, self.year);
        }
    }

    pub fn server(&self) -> &PackageServer {
        &self.server
    }

    /// The server's address of the year's files, when downloads are on.
    fn year_base(&self) -> Option<String> {
        Some(format!("{}/{}", self.server.base()?, self.year?))
    }

    fn held(&self, now: f64) -> Option<&Refusal> {
        self.held.as_ref().filter(|(until, _)| now < *until).map(|(_, why)| why)
    }

    /// Before a run: `RETEX_REPOSITORY`, when downloads are on. `kept` is what retex keeps as its
    /// database's repository ([`kept_repository_path`]): its snapshot is the one to ask, as the
    /// database describes its archives. Without one, the snapshot `current` named; `None` while
    /// that is not known ([`Self::snapshot_url`]).
    pub fn repository(&self, kept: Option<&str>) -> Option<String> {
        self.year_base()?;
        let snapshot = kept.and_then(kept_snapshot).map(str::to_owned).or_else(|| self.current.clone())?;
        Some(repository_dir(&snapshot))
    }

    /// The URL of `current`, when the worker should ask it before a run: downloads on, retex
    /// keeping no database, the snapshot not known yet, and no refusal holding requests back.
    pub fn snapshot_url(&self, kept: Option<&str>, now: f64) -> Option<String> {
        let base = self.year_base()?;
        let wanted = kept.and_then(kept_snapshot).is_none() && self.current.is_none() && self.held(now).is_none();
        wanted.then(|| format!("{base}/current"))
    }

    /// `current`'s answer.
    pub fn snapshot_reply(&mut self, reply: Reply, now: f64) {
        match reply {
            Reply::Ok(body) => match parse_snapshot(&body) {
                Some(s) => self.current = Some(s),
                None => self.refuse(None, Refusal::Status(200), None, now),
            },
            // The server has no tlnet of this year.
            Reply::Status { code: 404, .. } => {
                let year = self.year.unwrap_or_default();
                self.notes.push(Note::Refused { package: None, why: format!("The TeX package server has no TeX Live {year}.") });
                self.held = Some((now + CLOSED_SECS * 1000.0, Refusal::Status(404)));
            }
            other => self.failed(None, other, now),
        }
    }

    /// For the file the module opens at `path` (under [`REPOSITORY_DIR`]): what to fetch, or the
    /// answer.
    pub fn plan(&self, path: &str, now: f64) -> Plan {
        let (Some(base), Some((snapshot, file))) = (self.year_base(), repository_file(path)) else { return Plan::Answer(Answer::Absent) };
        if self.held(now).is_some() {
            return Plan::Answer(Answer::Unavailable);
        }
        let url = format!("{base}/{snapshot}/{file}");
        if self.absent.contains(&url) { Plan::Answer(Answer::Absent) } else { Plan::Fetch(url) }
    }

    /// The files to fetch with the one at `path`: the database's other files with one of them
    /// (retex reads the three in one go, so the module then stops once, not three times).
    pub fn with(path: &str) -> Vec<String> {
        match repository_file(path) {
            Some((snapshot, file)) if DATABASE.contains(&file) => DATABASE.iter().map(|f| format!("{}/{f}", repository_dir(snapshot))).collect(),
            _ => vec![path.to_owned()],
        }
    }

    /// The answer for the file at `path`, fetched from `url`.
    pub fn reply(&mut self, path: &str, url: &str, reply: Reply, now: f64) -> Answer {
        let file = repository_file(path);
        let package = file.and_then(|(_, f)| package_of(f)).map(str::to_owned);
        match reply {
            Reply::Ok(body) => {
                if file.is_some_and(|(_, f)| f.ends_with(".xz")) {
                    self.notes.push(Note::Downloaded { package, bytes: body.len() as u64 });
                }
                Answer::Bytes(body)
            }
            Reply::Status { code: 404 | 410, .. } => {
                self.absent.insert(url.to_owned());
                if package.is_some() {
                    self.missing_from = file.map(|(s, _)| s.to_owned());
                }
                Answer::Absent
            }
            other => {
                self.failed(package, other, now);
                Answer::Unavailable
            }
        }
    }

    fn failed(&mut self, package: Option<String>, reply: Reply, now: f64) {
        let (refusal, retry_after) = match reply {
            Reply::Status { code: 429, retry_after } => (Refusal::Busy, retry_after),
            Reply::Status { code: 503, retry_after } => (Refusal::Closed, retry_after),
            Reply::Status { code, .. } => (Refusal::Status(code), None),
            Reply::Failed(why) => (Refusal::Unreachable(why), None),
            Reply::Ok(_) => (Refusal::Status(200), None),
        };
        let secs = retry_after.as_deref().and_then(retry_secs).map(|s| s.clamp(1.0, MAX_WAIT_SECS));
        self.refuse(package, refusal, secs, now);
    }

    /// Holds requests back for `secs` (the refusal's own wait without it).
    fn refuse(&mut self, package: Option<String>, refusal: Refusal, secs: Option<f64>, now: f64) {
        let secs = secs.unwrap_or(match refusal {
            Refusal::Busy => BUSY_SECS,
            Refusal::Closed => CLOSED_SECS,
            _ => FAILED_SECS,
        });
        self.notes.push(Note::Refused { package, why: refusal.why() });
        self.held = Some((now + secs * 1000.0, refusal));
    }

    /// The notes since the last call, for the build's log.
    pub fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    /// A snapshot an archive was missing from since the last call: the server may have dropped
    /// it, so `current` is worth asking again.
    pub fn take_missing_from(&mut self) -> Option<String> {
        self.missing_from.take()
    }

    /// The URL of `current`, to ask whether the server has a newer snapshot than that of the
    /// database retex keeps (`kept`); `None` without such a database, with downloads off, and
    /// while requests are held back.
    pub fn newest_url(&self, kept: Option<&str>, now: f64) -> Option<String> {
        kept.and_then(kept_snapshot)?;
        let base = self.year_base()?;
        self.held(now).is_none().then(|| format!("{base}/current"))
    }

    /// `current`'s answer to that question: the server's snapshot, when it is not `kept`'s.
    /// Nothing is missing if the server does not answer (offline, for one): the build goes on with
    /// what retex has, without a note, and a busy or closed server is left alone for a while.
    pub fn newer(&mut self, kept: Option<&str>, reply: Reply, now: f64) -> Option<String> {
        match reply {
            Reply::Ok(body) => {
                let newest = parse_snapshot(&body)?;
                self.current = Some(newest.clone());
                (kept.and_then(kept_snapshot) != Some(newest.as_str())).then_some(newest)
            }
            other @ Reply::Status { code: 429 | 503, .. } => {
                let notes = self.notes.len();
                self.failed(None, other, now);
                self.notes.truncate(notes);
                None
            }
            _ => None,
        }
    }
}

/// What a newer package database makes of the packages retex installed ([`outdated`]).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outdated {
    /// The packages of another revision in the new database, or no longer in it.
    pub packages: Vec<String>,
    /// Their files, relative to retex's tree (`texmf-dist/...`).
    pub files: Vec<String>,
    /// `installed.tsv` without them.
    pub installed: String,
}

/// The packages of `installed` (retex's `installed.tsv`: name, revision, ...) to install again
/// after the database `old` was replaced by `new`. retex takes a file its tree has without
/// comparing revisions, so an outdated package stays in use until its files are gone. They go
/// all at once: packages of two snapshots may not work together.
pub fn outdated(installed: &str, old: &str, new: &str) -> Outdated {
    let new = retex_texlive::Index::parse(new);
    let mut found = Outdated::default();
    for line in installed.lines() {
        let mut fields = line.split('\t');
        let name = fields.next().unwrap_or_default();
        let revision = fields.next().and_then(|r| r.parse::<u32>().ok());
        if revision.is_some() && new.package(name).map(|p| p.revision) == revision {
            found.installed.push_str(line);
            found.installed.push('\n');
        } else {
            found.packages.push(name.to_owned());
        }
    }
    drop(new);
    if !found.packages.is_empty() {
        let old = retex_texlive::Index::parse(old);
        found.files = found.packages.iter().filter_map(|p| old.package(p)).flat_map(|p| p.runfiles).collect();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_s_server_is_what_default_stands_for_there() {
        let site = "[forges]\npublic = []\n\n[texlive]\nrepository = \"https://texlive.example.org/tlnet/\"\n";
        let server = site_server(site).ok().flatten();
        assert_eq!(server, Some(PackageServer::Custom("https://texlive.example.org/tlnet".to_owned())));
        assert_eq!(PackageServer::Default.on_site(server.as_ref()).base(), Some("https://texlive.example.org/tlnet"));
        assert_eq!(PackageServer::Off.on_site(server.as_ref()), PackageServer::Off, "a user's own choice stays theirs");
        assert_eq!(site_server("[forges]\npublic = []\n"), Ok(None), "no [texlive]: TeXCraft's");
        assert!(site_server("[texlive]\nrepository = \"ftp://x\"\n").is_err() && site_server("[texlive]\nrepo = \"x\"\n").is_err());
    }

    const ARCHIVE: &str = "/tlnet/20261126/archive/epigraph.tar.xz";

    #[test]
    fn the_module_s_year_is_read_from_its_version() {
        let own = "retex 2.6.3 (LuaTeX 1.22 compatible)\nTeX Live 2026: /cache/texlive/2026 (no TeX Live installed: retex's own tree)\n";
        assert_eq!(module_year(own), Some(2026));
        let made = "retex 2.6.3 (TeX Live 2027, LaTeX 2027-06-01; LuaTeX 1.22 compatible)\nTeX Live 2027: /cache/texlive/2027 (…)\n";
        assert_eq!(module_year(made), Some(2027));
        assert_eq!(module_year("retex 2.6.3\npackage downloads: ask (TeX Live unknown)\n"), None);
    }

    /// Downloads from a server at `base` for TeX Live 2026, its snapshot known.
    fn downloads(base: &str) -> Downloads {
        let mut d = Downloads::new(PackageServer::parse(base).unwrap_or_default(), Some(2026));
        d.snapshot_reply(Reply::Ok(b"20261126\n".to_vec()), 0.0);
        d
    }

    fn status(code: u16, retry_after: Option<&str>) -> Reply {
        Reply::Status { code, retry_after: retry_after.map(str::to_owned) }
    }

    #[test]
    fn a_repository_file_is_fetched_from_its_snapshot_of_the_year() {
        let d = downloads("https://mirror.example/tlnet/");
        assert_eq!(
            d.plan("/tlnet/20261126/tlpkg/texlive.tlpdb.xz", 0.0),
            Plan::Fetch("https://mirror.example/tlnet/2026/20261126/tlpkg/texlive.tlpdb.xz".into())
        );
        assert_eq!(d.plan(ARCHIVE, 0.0), Plan::Fetch("https://mirror.example/tlnet/2026/20261126/archive/epigraph.tar.xz".into()));
        // Nothing else under the directory is ever asked of the server.
        for path in [
            "/tlnet/20261126/tlpkg/other",
            "/tlnet/20261126/archive/../../etc.tar.xz",
            "/tlnet/a/b/archive/x.tar.xz",
            "/tlnet/archive/x.tar.xz",
            "/texlive/x",
        ] {
            assert_eq!(d.plan(path, 0.0), Plan::Answer(Answer::Absent), "{path}");
        }
        assert_eq!(Downloads::with("/tlnet/20261126/tlpkg/texlive.tlpdb.sha512").len(), 3, "the database's files come together");
    }

    #[test]
    fn the_snapshot_is_asked_once_and_only_without_a_kept_database() {
        let mut d = Downloads::new(PackageServer::Default, Some(2026));
        assert_eq!(d.snapshot_url(None, 0.0), Some(format!("{DEFAULT_SERVER}/2026/current")));
        assert_eq!(d.repository(None), None, "no repository before the snapshot is known");
        // retex keeps a database: its snapshot is the one asked, without `current`.
        assert_eq!(d.snapshot_url(Some("/tlnet/20260401\n"), 0.0), None);
        assert_eq!(d.repository(Some("/tlnet/20260401\n")).as_deref(), Some("/tlnet/20260401"));
        d.snapshot_reply(Reply::Ok(b"20261126\n".to_vec()), 0.0);
        assert_eq!(d.snapshot_url(None, 0.0), None);
        assert_eq!(d.repository(None).as_deref(), Some("/tlnet/20261126"));
        assert_eq!(d.repository(Some("/tlnet/20260401")).as_deref(), Some("/tlnet/20260401"), "the kept database's snapshot wins");
    }

    /// #243: a browser that keeps a database moves to the server's newer snapshot.
    #[test]
    fn a_kept_database_is_compared_with_the_server_s_snapshot() {
        let kept = Some("/tlnet/20261126\n");
        let mut d = Downloads::new(PackageServer::Default, Some(2026));
        assert_eq!(d.newest_url(None, 0.0), None, "without a database, `snapshot_url` asks");
        assert_eq!(d.newest_url(kept, 0.0), Some(format!("{DEFAULT_SERVER}/2026/current")));
        assert_eq!(d.newer(kept, Reply::Ok(b"20261126\n".to_vec()), 0.0), None);
        assert_eq!(d.newer(kept, Reply::Ok(b"20261224\n".to_vec()), 0.0).as_deref(), Some("20261224"));
        // Offline or a server in trouble: nothing the build needs is missing, so nothing is said,
        // and only a server that asks for it is left alone.
        assert_eq!(d.newer(kept, Reply::Failed("offline".into()), 0.0), None);
        assert!(d.newest_url(kept, 0.0).is_some());
        assert_eq!(d.newer(kept, status(429, Some("30")), 0.0), None);
        assert_eq!(d.newest_url(kept, 0.0), None);
        assert_eq!(d.take_notes(), []);
    }

    #[test]
    fn packages_of_another_revision_are_outdated_with_their_old_files() {
        let old = "name ctex\ncategory Package\nrevision 1\nrunfiles size=2\n RELOC/tex/latex/ctex/ctex.sty\n RELOC/tex/latex/ctex/old.def\n\n\
                   name fandol\ncategory Package\nrevision 5\nrunfiles size=1\n RELOC/fonts/opentype/fandol/F.otf\n\n\
                   name url\ncategory Package\nrevision 7\nrunfiles size=1\n RELOC/tex/latex/url/url.sty\n";
        let new = "name ctex\ncategory Package\nrevision 2\nrunfiles size=1\n RELOC/tex/latex/ctex/ctex.sty\n\n\
                   name url\ncategory Package\nrevision 7\nrunfiles size=1\n RELOC/tex/latex/url/url.sty\n";
        let found = outdated("ctex\t1\taa\t0\t9\nurl\t7\tbb\t0\t9\nfandol\t5\tcc\t0\t9\n", old, new);
        assert_eq!(found.packages, ["ctex", "fandol"]);
        let mut files = found.files;
        files.sort();
        assert_eq!(files, ["texmf-dist/fonts/opentype/fandol/F.otf", "texmf-dist/tex/latex/ctex/ctex.sty", "texmf-dist/tex/latex/ctex/old.def"]);
        assert_eq!(found.installed, "url\t7\tbb\t0\t9\n");
    }

    #[test]
    fn without_a_year_or_with_downloads_off_nothing_is_fetched() {
        assert_eq!(Downloads::new(PackageServer::Default, None).snapshot_url(None, 0.0), None);
        let off = Downloads::new(PackageServer::Off, Some(2026));
        assert_eq!((off.snapshot_url(None, 0.0), off.repository(Some("/tlnet/20261126"))), (None, None));
        assert_eq!(off.plan(ARCHIVE, 0.0), Plan::Answer(Answer::Absent));
    }

    #[test]
    fn a_refusal_holds_every_request_back_for_its_retry_after() {
        let mut d = downloads("default");
        let Plan::Fetch(url) = d.plan(ARCHIVE, 0.0) else { panic!("fetched") };
        assert_eq!(d.reply(ARCHIVE, &url, status(429, Some("30")), 0.0), Answer::Unavailable);
        let other = "/tlnet/20261126/archive/kantlipsum.tar.xz";
        assert_eq!(d.plan(other, 29_000.0), Plan::Answer(Answer::Unavailable), "held: no request at all");
        assert!(matches!(d.plan(other, 31_000.0), Plan::Fetch(_)), "asked again once the wait is over");
        let notes = d.take_notes();
        assert!(notes[0].text().contains("epigraph") && notes[0].record().is_some(), "the log names the package: {notes:?}");
    }

    #[test]
    fn an_unavailable_server_is_said_and_left_alone_for_longer_than_a_busy_one() {
        let mut busy = downloads("default");
        let mut closed = downloads("default");
        busy.reply(ARCHIVE, "u", status(429, None), 0.0);
        closed.reply(ARCHIVE, "u", status(503, None), 0.0);
        let later = BUSY_SECS * 1000.0 + 1.0;
        assert!(matches!(busy.plan(ARCHIVE, later), Plan::Fetch(_)));
        assert_eq!(closed.plan(ARCHIVE, later), Plan::Answer(Answer::Unavailable));
        assert!(closed.take_notes()[0].text().contains("not available right now"));
        // A Retry-After far away is not obeyed for more than an hour.
        let mut long = downloads("default");
        long.reply(ARCHIVE, "u", status(503, Some("999999")), 0.0);
        assert!(matches!(long.plan(ARCHIVE, MAX_WAIT_SECS * 1000.0 + 1.0), Plan::Fetch(_)));
    }

    #[test]
    fn a_missing_archive_is_not_asked_again_and_is_not_a_refusal() {
        let mut d = downloads("default");
        let Plan::Fetch(url) = d.plan(ARCHIVE, 0.0) else { panic!("fetched") };
        assert_eq!(d.reply(ARCHIVE, &url, status(404, None), 0.0), Answer::Absent);
        assert_eq!(d.plan(ARCHIVE, 0.0), Plan::Answer(Answer::Absent));
        assert!(matches!(d.plan("/tlnet/20261126/archive/other.tar.xz", 0.0), Plan::Fetch(_)), "other files are still asked");
        assert!(d.take_notes().is_empty());
        assert_eq!(d.take_missing_from().as_deref(), Some("20261126"), "the kept database may be stale");
    }

    #[test]
    fn no_answer_holds_requests_back_and_a_download_is_listed() {
        let mut d = downloads("default");
        assert_eq!(d.reply(ARCHIVE, "u", Reply::Failed("timeout".into()), 0.0), Answer::Unavailable);
        assert!(d.take_notes()[0].text().contains("could not be reached (timeout)"));
        let mut d = downloads("default");
        assert_eq!(d.reply(ARCHIVE, "u", Reply::Ok(vec![0; 1500]), 0.0), Answer::Bytes(vec![0; 1500]));
        assert_eq!(d.take_notes(), [Note::Downloaded { package: Some("epigraph".into()), bytes: 1500 }]);
    }

    #[test]
    fn a_server_without_the_year_says_so() {
        let mut d = Downloads::new(PackageServer::Default, Some(2031));
        d.snapshot_reply(status(404, None), 0.0);
        assert!(d.take_notes()[0].text().contains("no TeX Live 2031"));
        assert_eq!(d.snapshot_url(None, 1000.0), None, "not asked again at once");
    }

    #[test]
    fn package_servers_are_https_addresses_or_this_computer() {
        assert_eq!(PackageServer::parse("off"), Ok(PackageServer::Off));
        assert_eq!(PackageServer::parse(&format!("{DEFAULT_SERVER}/")), Ok(PackageServer::Default));
        assert_eq!(PackageServer::parse("https://tl.example/tlnet/"), Ok(PackageServer::Custom("https://tl.example/tlnet".into())));
        assert!(PackageServer::parse("http://127.0.0.1:8080/tlnet").is_ok());
        for bad in ["http://tl.example/tlnet", "ftp://x", "https://", "https:///x", "http://localhost.evil.example", "tl.example"] {
            assert!(PackageServer::parse(bad).is_err(), "{bad}");
        }
        // Kept in the preferences as its text.
        let json = serde_json::to_string(&PackageServer::Custom("https://tl.example/tlnet".into())).unwrap_or_default();
        assert_eq!(serde_json::from_str::<PackageServer>(&json).ok(), Some(PackageServer::Custom("https://tl.example/tlnet".into())));
    }
}
