//! The site's choice of forges (docs/forges.md, "The site's forges"): the `[forges]` section of
//! `texcraft.toml`, which a university or a research institution that runs TeXCraft for its people
//! installs beside the web build or on its computers.
//!
//! ```toml
//! [forges]
//! public = ["gitlab.com"]          # which of gitlab.com and github.com; both when left out
//! user_servers = false             # whether users may add servers themselves; true when left out
//! overleaf = false                 # whether Overleaf is offered (import, sync); true when left out
//!
//! [[forges.server]]
//! name = "University GitLab"       # optional
//! address = "https://git.university.edu"
//! service = "gitlab"               # or "github", or "gitea" (Forgejo too); `type` is the same key
//! client_id = "…"
//!
//! [forges.client_id]               # optional: the site's own applications on the public forges
//! "gitlab.com" = "…"               # instead of TeXCraft's, which redirect only to TeXCraft's
//! "github.com" = "…"               # own addresses
//! ```
//!
//! - [`parse`] reads the file; [`Site::default`] is what a site without one offers: gitlab.com,
//!   github.com and any server a user adds. A file that cannot be read gives [`Site::unreadable`],
//!   which offers no forge at all: a site that meant to leave github.com out must not offer it
//!   because of a typo.
//! - [`Site::offers`] says whether a forge is one the site offers; [`Site::guard`] wraps a
//!   transport so that no request reaches one it does not, whatever asks.
//!
//! This is the site's policy, not a security boundary: another copy of TeXCraft is not bound by
//! it. What it gives is that this TeXCraft sends its users, and their sign-ins, only to the forges
//! the site chose.

use std::sync::Arc;

use crate::servers::{self, Server};
use crate::{GITHUB_COM, GITLAB_COM, Request, Sending, Service, Transport};

/// The name of the site's file.
pub const FILE: &str = "texcraft.toml";

/// The forges a site offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    /// Which of gitlab.com and github.com (their instances, `https://gitlab.com`).
    public: Vec<String>,
    /// Whether users may add servers themselves, and reach forges the site does not list.
    user_servers: bool,
    /// The site's own servers.
    servers: Vec<Server>,
    /// Why the site's file could not be read: then no forge is offered.
    unreadable: Option<String>,
    /// The site's own applications on gitlab.com and github.com, by client id.
    clients: Vec<(Service, String)>,
    /// Whether Overleaf's git server is offered: importing from Overleaf, and syncing with it.
    overleaf: bool,
}

/// Overleaf's git server, which projects on Overleaf are cloned from and synced with.
pub const OVERLEAF_GIT: &str = "https://git.overleaf.com";

impl Default for Site {
    /// A site without a file: gitlab.com, github.com, and any server a user adds.
    fn default() -> Self {
        Self {
            public: vec![GITLAB_COM.to_owned(), GITHUB_COM.to_owned()],
            user_servers: true,
            servers: Vec::new(),
            unreadable: None,
            clients: Vec::new(),
            overleaf: true,
        }
    }
}

impl Site {
    /// A site whose file could not be read, `why`: it offers no forge, and says why.
    pub fn unreadable(why: impl Into<String>) -> Self {
        Self { public: Vec::new(), user_servers: false, servers: Vec::new(), unreadable: Some(why.into()), clients: Vec::new(), overleaf: false }
    }

    /// Whether it offers Overleaf: importing a project from it, and syncing with one.
    pub fn offers_overleaf(&self) -> bool {
        self.unreadable.is_none() && self.overleaf
    }

    /// The client id of the site's own application on `service`'s public forge (gitlab.com,
    /// github.com), when its file names one: signing in there uses it instead of the build's.
    pub fn client_id(&self, service: Service) -> Option<&str> {
        self.clients.iter().find(|(s, _)| *s == service).map(|(_, id)| id.as_str())
    }

    /// Whether it offers forge `instance` (`https://gitlab.com`, `https://git.example.org`):
    /// gitlab.com and github.com when it lists them, its own servers, and any other when users
    /// may add servers.
    pub fn offers(&self, instance: &str) -> bool {
        if self.unreadable.is_some() {
            return false;
        }
        let instance = canonical(instance);
        if is_public(&instance) {
            return self.public.contains(&instance);
        }
        self.user_servers || self.servers.iter().any(|s| s.instance.eq_ignore_ascii_case(&instance))
    }

    /// Adds `servers` the site provides, after its own; one it lists already is left as it is.
    pub fn add_servers(&mut self, servers: Vec<Server>) {
        if self.unreadable.is_some() {
            return;
        }
        for server in servers {
            if !self.servers.iter().any(|s| s.instance.eq_ignore_ascii_case(&server.instance)) {
                self.servers.push(Server { provided: true, ..server });
            }
        }
    }

    /// Whether git may reach the server at `url` (a clone, a remote, a push): every server but
    /// gitlab.com and github.com when the site does not offer them, and Overleaf's when it does
    /// not offer Overleaf. Another git server is not a forge (a department's), and the site lists
    /// only forges.
    pub fn offers_git(&self, url: &str) -> bool {
        let instance = canonical(url);
        if instance == OVERLEAF_GIT {
            return self.offers_overleaf();
        }
        !is_public(&instance) || (self.unreadable.is_none() && self.public.contains(&instance))
    }

    /// Whether it offers `service`'s public forge (gitlab.com or github.com); Gitea has none.
    pub fn offers_public(&self, service: Service) -> bool {
        public_instance(service).is_some_and(|instance| self.offers(instance))
    }

    /// Whether users may add servers themselves.
    pub fn user_servers(&self) -> bool {
        self.unreadable.is_none() && self.user_servers
    }

    /// The site's own servers, `provided`.
    pub fn servers(&self) -> &[Server] {
        &self.servers
    }

    /// Why its file could not be read, when it could not: no forge is offered.
    pub fn unreadable_why(&self) -> Option<&str> {
        self.unreadable.as_deref()
    }

    /// The forges it lists by host, for a message: `gitlab.com, git.example.org`.
    pub fn offered_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.public.iter().map(|p| servers::host_of(p).to_owned()).collect();
        names.extend(self.servers.iter().map(|s| s.host().to_owned()));
        names
    }

    /// Why `instance` cannot be reached here, in words: the site's file could not be read, or
    /// it does not offer that forge (and which it offers).
    pub fn refusal(&self, instance: &str) -> String {
        if let Some(why) = &self.unreadable {
            return format!(
                "No forge can be reached: this TeXCraft's site configuration (texcraft.toml) cannot be read ({why}). Tell its administrator."
            );
        }
        if canonical(instance) == OVERLEAF_GIT {
            return "This TeXCraft does not offer Overleaf: its site leaves it out.".to_owned();
        }
        let host = servers::host_of(&canonical(instance)).to_owned();
        let offered = self.offered_names();
        if offered.is_empty() {
            format!("This TeXCraft does not offer {host}: its site offers no forge.")
        } else {
            format!("This TeXCraft does not offer {host}: its site offers {}.", offered.join(", "))
        }
    }

    /// `connect`'s transports, refusing every request to a forge the site does not offer.
    pub fn guard(self: &Arc<Self>, transport: Box<dyn Transport>) -> Box<dyn Transport> {
        Box::new(Guarded { site: Arc::clone(self), inner: transport })
    }
}

/// The folders a computer's site files are in, most binding first: the system-wide one
/// (`/etc/texcraft`, `/Library/Application Support/TeXCraft`, `%ProgramData%\TeXCraft`), then
/// `config` (the preferences' folder), when given. Inside a Flatpak the host's `/etc` is at
/// `/run/host/etc` (the manifest's `--filesystem=host-etc:ro`).
#[cfg(not(target_arch = "wasm32"))]
pub fn folders(config: Option<&std::path::Path>) -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    dirs.push("/Library/Application Support/TeXCraft".into());
    #[cfg(all(unix, not(target_os = "macos")))]
    dirs.push(if std::path::Path::new("/.flatpak-info").exists() { "/run/host/etc/texcraft" } else { "/etc/texcraft" }.into());
    #[cfg(windows)]
    if let Some(data) = std::env::var_os("ProgramData") {
        dirs.push(std::path::PathBuf::from(data).join("TeXCraft"));
    }
    dirs.extend(config.map(std::path::Path::to_path_buf));
    dirs
}

/// The site of a computer: the first `texcraft.toml` in `dirs` (one that cannot be read gives
/// [`Site::unreadable`]), with the servers of every older `texcraft-forges.toml` there added; and
/// what could not be read, each with its file.
#[cfg(not(target_arch = "wasm32"))]
pub fn load(dirs: &[std::path::PathBuf]) -> (Site, Vec<String>) {
    /// A file's text; `Err` when it is there but cannot be read; `None` when it is not there.
    fn read(file: &std::path::Path) -> Option<Result<String, String>> {
        match std::fs::read_to_string(file) {
            Ok(text) => Some(Ok(text)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => Some(Err(format!("{}: {e}", file.display()))),
        }
    }
    let mut problems = Vec::new();
    let mut site = Site::default();
    if let Some((file, text)) = dirs.iter().map(|d| d.join(FILE)).find_map(|f| read(&f).map(|t| (f, t))) {
        site = match text.and_then(|text| parse(&text).map_err(|e| format!("{}: {e}", file.display()))) {
            Ok((site, left_out)) => {
                problems.extend(left_out.into_iter().map(|p| format!("{}: {p}", file.display())));
                site
            }
            Err(why) => {
                problems.push(why.clone());
                Site::unreadable(why)
            }
        };
    }
    for file in dirs.iter().map(|d| d.join(servers::CONFIG_FILE)) {
        match read(&file) {
            None => {}
            Some(Err(why)) => problems.push(why),
            Some(Ok(text)) => match servers::parse_config(&text) {
                Ok((listed, left_out)) => {
                    site.add_servers(listed);
                    problems.extend(left_out.into_iter().map(|p| format!("{}: {p}", file.display())));
                }
                Err(e) => problems.push(format!("{}: {e}", file.display())),
            },
        }
    }
    (site, problems)
}

/// gitlab.com or github.com; none for Gitea.
fn public_instance(service: Service) -> Option<&'static str> {
    crate::oauth::instance(service)
}

fn is_public(instance: &str) -> bool {
    instance == GITLAB_COM || instance == GITHUB_COM
}

/// The instance a URL is of: its scheme and host, lower case, with github.com's API host and the
/// `www.` names counted as the forge's own.
fn canonical(url: &str) -> String {
    let url = url.trim();
    let (scheme, rest) = url.split_once("://").unwrap_or(("https", url));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().rsplit('@').next().unwrap_or_default().to_ascii_lowercase();
    let host = match host.as_str() {
        "api.github.com" | "www.github.com" => "github.com".to_owned(),
        "www.gitlab.com" => "gitlab.com".to_owned(),
        _ => host,
    };
    format!("{}://{host}", scheme.to_ascii_lowercase())
}

/// A transport that sends only to the forges a site offers.
struct Guarded {
    site: Arc<Site>,
    inner: Box<dyn Transport>,
}

impl Transport for Guarded {
    fn send(&self, request: Request) -> Sending<'_> {
        if self.site.offers(&request.url) {
            self.inner.send(request)
        } else {
            let why = self.site.refusal(&request.url);
            Box::pin(async move { Err(why) })
        }
    }
}

/// Reads the site's file, `texcraft.toml`. A file that cannot be read is an error (the caller
/// then uses [`Site::unreadable`]); a server or a public forge that cannot be one is left out, and
/// said in the list of problems. A file without a `[forges]` section offers what a site without
/// a file does.
pub fn parse(text: &str) -> Result<(Site, Vec<String>), String> {
    let file: File = toml::from_str(text).map_err(|e| e.to_string())?;
    let Some(forges) = file.forges else {
        return Ok((Site::default(), Vec::new()));
    };
    let mut problems = Vec::new();
    let public = match forges.public {
        None => Site::default().public,
        Some(names) => {
            let mut public = Vec::new();
            for name in names {
                let instance = canonical(&name);
                if is_public(&instance) {
                    if !public.contains(&instance) {
                        public.push(instance);
                    }
                } else {
                    problems.push(format!("public: {name:?} is not gitlab.com or github.com (list the site's own servers as [[forges.server]])"));
                }
            }
            public
        }
    };
    let mut servers = Vec::new();
    for (i, entry) in forges.server.into_iter().enumerate() {
        let service = match entry.service.as_deref().or(entry.kind.as_deref()) {
            None => Ok(Service::GitLab),
            Some(s) => Service::parse(s).ok_or_else(|| format!("service is \"gitlab\", \"github\" or \"gitea\", not {s:?}")),
        };
        match service.and_then(|service| Server::new(&entry.address, service, &entry.client_id).map_err(|e| e.to_string())) {
            Ok(server) if servers.iter().any(|s: &Server| s.instance == server.instance) => {
                problems.push(format!("server {} ({}): listed twice; the first is kept", i + 1, entry.address));
            }
            Ok(server) => {
                let name = entry.name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
                servers.push(Server { provided: true, name, ..server });
            }
            Err(why) => problems.push(format!("server {} ({}): {why}", i + 1, entry.address)),
        }
    }
    let mut clients = Vec::new();
    for (name, id) in forges.client_id {
        let service = match canonical(&name).as_str() {
            GITLAB_COM => Service::GitLab,
            GITHUB_COM => Service::GitHub,
            _ => {
                problems.push(format!("client_id: {name:?} is not gitlab.com or github.com (a server's own goes in its [[forges.server]])"));
                continue;
            }
        };
        match servers::check_client_id(&id) {
            Ok(_) if clients.iter().any(|(s, _)| *s == service) => {
                problems.push(format!("client_id: {name:?} names the same forge as another; one is kept"))
            }
            Ok(id) => clients.push((service, id)),
            Err(why) => problems.push(format!("client_id: {name:?}: {why}")),
        }
    }
    Ok((
        Site {
            public,
            user_servers: forges.user_servers.unwrap_or(true),
            servers,
            unreadable: None,
            clients,
            overleaf: forges.overleaf.unwrap_or(true),
        },
        problems,
    ))
}

#[derive(serde::Deserialize)]
struct File {
    forges: Option<Forges>,
}

/// `[forges]`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Forges {
    public: Option<Vec<String>>,
    user_servers: Option<bool>,
    overleaf: Option<bool>,
    #[serde(default)]
    server: Vec<Entry>,
    /// `[forges.client_id]`.
    #[serde(default)]
    client_id: std::collections::BTreeMap<String, String>,
}

/// One `[[forges.server]]`.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    #[serde(default)]
    name: Option<String>,
    address: String,
    #[serde(default)]
    service: Option<String>,
    #[serde(default, rename = "type")]
    kind: Option<String>,
    client_id: String,
}
