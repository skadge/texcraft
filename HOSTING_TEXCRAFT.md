# Hosting TeXCraft

This is for a university, a research institution or anyone else who runs TeXCraft for their own
people: the browser app on their own web server, the forges it offers, the TeX Live packages it
downloads, and the desktop app on managed computers.

TeXCraft needs no server code. The browser app is a folder of static files: the typesetting
engine runs in the page, and projects stay in each person's browser or on the forges they choose.

## Contents

- [The browser app](#the-browser-app)
- [Choosing the forges: `texcraft.toml`](#choosing-the-forges-texcrafttoml)
- [Signing in to your forge](#signing-in-to-your-forge)
- [TeX Live packages](#tex-live-packages)
- [The desktop app on managed computers](#the-desktop-app-on-managed-computers)
- [What TeXCraft still asks elsewhere](#what-texcraft-still-asks-elsewhere)
- [Limits](#limits)

## The browser app

1. **Download** `texcraft-web-X.Y.Z.tar.gz` and `SHA256SUMS` from the
   [releases page](https://github.com/skadge/texcraft/releases), and check the
   archive: `sha256sum --ignore-missing -c SHA256SUMS`.
2. **Unpack** it: `tar xzf texcraft-web-X.Y.Z.tar.gz` gives a folder `web/`. Put its contents at
   the root of a site, or in any folder of one: the files use relative addresses.
3. **Serve them over HTTPS** with any static web server. Serve `.wasm` files as
   `application/wasm`. Each file has compressed copies beside it (`.br` and `.gz`); let the server
   send them to browsers that accept them (nginx: `gzip_static on;`, and `brotli_static on;` with
   the Brotli module).
4. **Let browsers revalidate** `index.html`, `version.txt` and `texcraft.toml` (no long
   `max-age`), so that an update and a change of the forges reach people at their next visit.

**Updating** is replacing the files with a newer release's. The app compares its version with
`version.txt` beside it once a day, and offers to reload.

**Keep the address.** A browser keeps each person's projects per site address: at a new address
the app starts empty, and the projects stay behind at the old one. If the address has to change,
keep the old one serving the app for a while, so that people can download their projects
(File › Download Project as Zip) and bring them over.

## Choosing the forges: `texcraft.toml`

By default TeXCraft offers gitlab.com, github.com, and any self-managed GitLab, GitHub
Enterprise Server, or Gitea or Forgejo server a person adds. A site chooses otherwise with a file named `texcraft.toml`:

```toml
[forges]
# Which of "gitlab.com" and "github.com" to offer; both when the line is left out.
public = []
# Whether people may add a server themselves (Settings › Accounts, or a link); true when left out.
user_servers = false
# Whether Overleaf is offered: importing a project from it, and syncing with one; true when left out.
overleaf = false

# The site's own servers: as many [[forges.server]] as needed.
[[forges.server]]
name = "University GitLab"          # shown in TeXCraft; the address when left out
address = "https://git.university.edu"
service = "gitlab"                  # "github" for a GitHub Enterprise Server, "gitea" for Gitea
                                    # or Forgejo ("forgejo" works too); `type` works too
client_id = "…"                     # the application registered for everyone (next section)

# Optional: your own applications on gitlab.com and github.com, in place of TeXCraft's (next section).
[forges.client_id]
"gitlab.com" = "…"
```

- **In the browser**, put `texcraft.toml` beside the app's `index.html`. The app reads it at each
  visit. No file (a 404, or the server's own page answered instead) means the defaults.
- **TeXCraft offers only those forges, everywhere**: in Import a Project, Save Project
  Online, Link to a Repository, Settings › Accounts and links that propose a server. A project
  on another forge cannot be opened, and TeXCraft says which forges it offers.
- **The engine enforces it**, not only the interface: no request goes to a forge the site does not
  offer, from any command, the agent tools included.
- **A file that cannot be read** (not valid TOML, or a key TeXCraft does not know) offers no forge
  at all, and Settings › Accounts says why. A typo never quietly offers a forge you left out. A
  server TeXCraft cannot use (an `http://` address, a missing `client_id`) is left out, and said
  there too.
- **Without Overleaf** (`overleaf = false`), Import a Project and Settings › Accounts show no
  Overleaf, and a project linked to Overleaf neither pulls from it nor pushes to it: TeXCraft says
  the site leaves Overleaf out. (Overleaf is reached only from the desktop app: the browser
  cannot reach its git server.)
- **People see** the site's servers in Settings › Accounts as "Provided by your organisation.",
  under their `name`, and cannot remove them.

This is the site's choice for its TeXCraft, not a lock: it makes sure that this TeXCraft sends
people, and their sign-ins, only to the forges you chose. Another copy of TeXCraft is not bound by
it.

## Signing in to your forge

For people to sign in to your forge with their account (rather than with a personal access
token), register TeXCraft there once, as an application for everyone.

**A self-managed GitLab** (Admin Area › Applications › New application):

| Field | Value |
|---|---|
| Name | `TeXCraft` |
| Redirect URIs | Your app's address, and the same with `/` at the end (`https://texcraft.university.edu` and `https://texcraft.university.edu/`); for the desktop app also `http://127.0.0.1:47321/callback` |
| Confidential | **Unticked**: TeXCraft runs on people's computers and can keep no secret |
| Scopes | `api`, `read_api`, `read_user` |

Put the **Application ID** it gives in `client_id`. It is not a secret.

**In the browser** the forge must also answer requests from the app's page (CORS). TeXCraft checks
the server when one is added, and says so when it gets no answer. Settings › Accounts › Add a
Connection… › GitLab Server runs the same check, which is a quick way to test your server.

**A Gitea or Forgejo server** (Site Administration › Integrations › Applications, for everyone;
or a person's own Settings › Applications), version 1.21 or later (Forgejo 1.21 or later):

| Field | Value |
|---|---|
| Application name | `TeXCraft` |
| Redirect URIs | Your app's address, and the same with `/` at the end; for the desktop app also `http://127.0.0.1:47321/callback` |
| Confidential client | **Unticked** (it is ticked when the form opens): TeXCraft keeps no secret, and signs in with PKCE |

Put the **Client ID** it gives in `client_id`; the secret it shows is not used. Signing in asks for
the scopes `write:repository`, `read:user` and `read:organization`. A personal access token with
the same scopes works too.

**In the browser** a Gitea or Forgejo server answers the app's page only when its `app.ini`
lets it in:

```ini
[cors]
ENABLED = true
ALLOW_DOMAIN = https://texcraft.university.edu
```

This covers its API and the sign-in's token endpoint (`/login/oauth/access_token`) alike (checked
on Gitea 1.24 and Forgejo 11). The key is `ALLOW_DOMAIN`; with `ENABLED = true` and no
`ALLOW_DOMAIN`, any page may use the API.

A commit from TeXCraft goes through Gitea's files API, which commits on top of the branch as it
is: it refuses the commit when a file it changes was changed meanwhile, and TeXCraft then takes
the new commits in and tries again, but a commit made meanwhile to other files is not a refusal,
and TeXCraft's commit goes on top of it (as on GitLab). Signing out cannot end the sign-in on the
server: people remove TeXCraft under Settings › Applications › Authorized OAuth2 applications.

**A GitHub Enterprise Server** (Settings › Developer settings › OAuth Apps): the name `TeXCraft`,
the homepage `https://gitlab.com/severin-lemaignan/texcraft`, the callback URL
`http://127.0.0.1:47321/callback`, and **Enable Device Flow** ticked; its **Client ID** goes in
`client_id`. Signing in works in the desktop app. In the browser, it
takes a personal access token instead, on every site, TeXCraft's own included: TeXCraft's server
finishes sign-ins to github.com only.

**gitlab.com and github.com.** TeXCraft's own applications there send people back only to
TeXCraft's addresses, so on your site signing in to gitlab.com in the browser needs your own
application: register it on gitlab.com (User Settings › Applications, or your group's) with the
same fields as above, your app's address as the redirect, and put its Application ID under
`[forges.client_id]` as `"gitlab.com" = "…"`. Likewise `"github.com" = "…"` names your own OAuth
App on github.com (with Device Flow enabled), which the desktop app then signs in as. People who
signed in before keep their sign-in until they sign out.

**github.com in the browser** takes a personal access token on your site; Import a Project asks for
it. GitHub finishes a sign-in only for an application that proves itself with a secret, which a web
page cannot keep. On TeXCraft's own addresses, TeXCraft's server adds that secret; it answers no
other site. Your own application under `[forges.client_id]` does not change this: TeXCraft has no
setting yet for a server of yours that would do the same. The desktop app signs in to github.com
without a token, whichever site your people use.

A GitHub organisation can restrict which applications reach its repositories. Its owners then have
to approve TeXCraft (or your own application) before members who signed in can open them.

## TeX Live packages

The browser app carries a small TeX tree. A document that needs another package downloads it, while
it builds, from a TeX Live mirror: by default TeXCraft's, `https://texlive.texcraft.online/tlnet`.
Each package is checked against TeX Live's signed database, so the mirror is not trusted with
what runs. People can choose another mirror, or none, in Settings › Building › Package server.

**Host your own mirror for real use.** TeXCraft's mirror is a small server, kept for trying
TeXCraft and for its own site: use it to test your installation, but if you expect many people to
use your TeXCraft, please host a mirror yourself, close to them. It is a plain web server with the
files below and one CORS header.

- **Its layout** is TeX Live's `tlnet` by year, then by dated snapshot:
  `<server>/<year>/<snapshot>/` holds `tlpkg/texlive.tlpdb.xz`, `tlpkg/texlive.tlpdb.sha512`,
  `tlpkg/texlive.tlpdb.sha512.asc` and `archive/<package>.tar.xz`, as a CTAN mirror's
  `systems/texlive/tlnet/` does. Copy a CTAN mirror's tlnet into a new dated folder (rsync), and
  keep the folders already published as they are: a browser keeps the database of the snapshot it
  last used, and asks for its archives there. A snapshot never changes once published.
  `<server>/<year>/current` is a text file whose first line names the newest snapshot (`20261126`);
  change it last, once the new folder is complete. TeXCraft reads it once per visit, and then
  downloads again the packages that changed, when a document needs them.
- **It must answer the app's page** (CORS): every file is sent with
  `Access-Control-Allow-Origin` set to your app's address (nginx:
  `add_header Access-Control-Allow-Origin "https://texcraft.university.edu" always;`). Without it
  the browser refuses the answers, and no package downloads.
- **Make it the default** in `texcraft.toml`, beside the app's `index.html`:

  ```toml
  [texlive]
  repository = "https://texlive.university.edu/tlnet"   # or "off": no downloads at all
  ```

  Settings › Building › Package server then calls it "This site's server", and it is what people
  get unless they chose another server themselves. A `repository` TeXCraft cannot use leaves
  TeXCraft's mirror, and Settings › Accounts says why. A fork can also change the built-in default
  with `TEXCRAFT_TEXLIVE_REPOSITORY` at build time.

## The desktop app on managed computers

The desktop app (and `texcraft-cli mcp`, the tools for agents) reads `texcraft.toml` at start, from
the system-wide folder:

| System | Folder |
|---|---|
| Linux and other Unix systems | `/etc/texcraft/` (the Flatpak too, from 0.36.3: it reads the host's `/etc`, read-only) |
| macOS | `/Library/Application Support/TeXCraft/` |
| Windows | `%ProgramData%\TeXCraft\` |

The desktop app then looks in each person's settings folder; the first file found is used.
The older `texcraft-forges.toml`, with `[[server]]` entries (`address`, `service`, `client_id`),
still adds servers.

On the desktop, git servers that are not forges (a department's) are not affected by `[forges]`;
gitlab.com and github.com are refused there too when the site leaves them out, and Overleaf's
when `overleaf = false`.

## What TeXCraft still asks elsewhere

- **The browser app's TeX Live packages** come from TeXCraft's mirror unless `texcraft.toml` names
  your own ([above](#tex-live-packages)), which it should for more than a test.
- **The user guide** (Help › User Guide, F1) opens https://texcraft.online/guide/.
- **The desktop app's update check** asks gitlab.com for TeXCraft's latest release once a day (the
  GitHub mirror when gitlab.com cannot be reached). People can turn it off in Settings.
  The browser app asks only its own site (`version.txt`).
- **AI features** are off until a person connects their own model provider, on the desktop only.

## Limits

- **gitlab.com sign-in in the browser** needs your own application there
  ([`[forges.client_id]`](#signing-in-to-your-forge)): TeXCraft's sends people back only to
  TeXCraft's addresses. Without one, people use a personal access token.
- **github.com and GitHub Enterprise Server in the browser** take a personal access token on your
  site ([why](#signing-in-to-your-forge)). The desktop app signs in to both.
- **Gitea and Forgejo** are not supported yet
  ([#155](https://github.com/skadge/texcraft/issues/155)).
- **The web server** cannot be used to share projects between people: they share through a forge.
