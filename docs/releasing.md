# Releasing TeXCraft

A release is a tag `vX.Y.Z` on `main`. CI checks it, builds the Linux packages and the browser
build, uploads them to the project's package registry and makes the GitLab release. Tagging,
pushing the tag and putting the browser build on TeXCraft's server are the operator's decisions; agents prepare
the commits only (AGENTS.md rule 4).

## Checklist

1. **Version.** Set `version` in `[workspace.package]` of `Cargo.toml` (every crate inherits it) and
   run `cargo check --workspace` so `Cargo.lock` follows. Versions before 1.0 bump the minor number
   for a release with new features.
2. **Progress log and roadmap.** Join the fragments of `docs/progress.d/` into `docs/progress.md`
   (RFC-0017): each fragment's text unchanged, newest first by the date of the commit that added it,
   then delete the fragment files. Until the craft-libs joiner (`cargo xtask progress --write`) is in
   this repository, this is done by hand. In `docs/ROADMAP.md`, mark the features the release
   completes `✅ X.Y.Z`, and update its status line.
3. **Changelog.** Add a `## X.Y.Z (date)` section at the top of `CHANGELOG.md`, written for users
   from the fragments, grouped by theme, with the known limits. The section's body becomes the
   GitLab release's description.
4. **Metainfo.** Add `<release version="X.Y.Z" date="...">` at the top of `<releases>` in
   `packaging/linux/io.gitlab.severin_lemaignan.TeXCraft.metainfo.xml` and check it:
   `appstreamcli validate --no-net packaging/linux/io.gitlab.severin_lemaignan.TeXCraft.metainfo.xml`.
5. **README.** Point "Downloads" at the releases page once the first release is out.
6. **Pins.** `CRAFT_FONTS_REV` in `.gitlab-ci.yml` and the craft-fonts `commit` in
   `packaging/flatpak/io.gitlab.severin_lemaignan.TeXCraft.yml` are the same commit. The tools' SHA-256 pins in
   `.gitlab-ci.yml` are filled (see "Pinned downloads").
7. **Checks.** `cargo xtask ci`, and `packaging/ci/release-notes.sh vX.Y.Z` prints the section (it
   fails when the tag, `Cargo.toml`, the changelog and the metainfo disagree).
8. **Try the packages from `main`** before tagging: start the `appimage`, `flatpak` and `web` jobs
   by hand in the latest `main` pipeline, download their artifacts, and do the manual checks below.
   In the browser build, switch to another tab and back: the editor must still answer (no test
   runs the web shell).
9. **Tag** `git tag -a vX.Y.Z -m "TeXCraft X.Y.Z"` and push the tag to `origin` (GitLab). Push it to
   the `github` mirror too if the mirror carries tags.
10. **Watch the tag's pipeline**, then check the release page and its four links.
11. **Deploy:** the tag's `deploy` job puts the website and the guide at https://texcraft.online and
    the browser build at https://app.texcraft.online by itself once `web` succeeds. Check that
    the app opens the new version, that the website names it (`packaging/ci/site-version.sh` fills it in), and https://beta.texcraft.online the beta it should keep, if any.

## Betas

A beta lets testers try a large feature before it reaches everyone (live collaboration first).
It is a tag `vX.Y.Z-beta.N` on the `beta` branch, for the version the feature will be released in.

- **The `beta` branch** is `main` with the feature's branch merged in. Merge `main` into it often, so
  the beta also has every fix. It goes to `main` when the feature is ready, and the release follows.
- **Cutting a beta** follows the checklist on `beta`, with the version `X.Y.Z-beta.N` in
  `Cargo.toml`. It needs a `## X.Y.Z-beta.N (date)` changelog section saying what to try and what is
  known not to work, and `<release version="X.Y.Z-beta.N" type="development" date="...">` in the
  metainfo. `release-notes.sh` checks them as for a release. Tagging and pushing are the operator's
  decision.
- **What CI does:** the same jobs as for a release (`check`, the AppImage and the browser build,
  `publish`, the GitLab release, the GitHub pre-release, `mirror`), except the Flatpak, which
  betas skip to save the runner its long build. `deploy` runs by itself and puts the beta's browser
  build at https://beta.texcraft.online (`packaging/ci/deploy.sh`); a beta's deploy changes nothing
  else. A release's deploy keeps the latest beta there while that beta is of a version not yet
  released. Once the release is out, the beta's address says there is no beta and links the app.
- **Updates:** a release copy is never offered a beta. A beta is offered the next beta, and the
  release that ends it (`update::offered`).
- **Kept apart in the browser:** the app and the beta are different sites now; the beta still keeps its
  own IndexedDB database (`texcraft-beta`), its own keys in local and session storage (prefixed
  `texcraft-beta:`), and its own engine cache (`beta-texcraft-engine-…`). Testers sign in once more
  in the beta, and their browser projects there are separate from the release's.
- **Not kept apart on the desktop:** the beta AppImage uses the release's settings and data.
- **Signing in to GitLab from the beta** needs `https://beta.texcraft.online/` among the
  redirect URIs of TeXCraft's application on gitlab.com (`texcraft_forge::oauth::GITLAB_CLIENT_ID`).
  The operator adds it once.
- **Problems:** the Beta badge beside TeXCraft's mark, and Help › Report a Problem…, open a new
  GitHub issue (github.com/skadge/texcraft) with the version filled in.

## Windows and macOS

GitHub Actions on the mirror (`.github/workflows/experimental-builds.yml`) builds them on each tag that GitLab's `mirror` job pushes, and attaches a Windows zip and an ad-hoc-signed macOS app to the tag's GitHub release. GitHub's hosted runners for those systems are free for the public mirror and spare the GitLab runner. The mirror's token cannot push workflow files: a change to `.github/workflows/` is pushed to GitHub over SSH (`git push github main`) before GitLab's mirror job pushes the same commit. Start a run by hand with `gh workflow run experimental-builds -R skadge/texcraft --ref main`.

Both carry retex's TeX Live packages as a separate file, copied by `cargo xtask texlive-bundle`
after the build: the Windows zip has `retex-core-2026.tar.xz` and its `.sha256` beside
`texcraft.exe`, where retex looks; the macOS app has them in `Contents/Resources/`, where retex does
not look: TeXCraft does (`texcraft_compile::texlive_bundle`) and gives the file to retex
(`Retex::bundle` in its own process, the worker's `bundle`, which reaches the worker as
`RETEX_BUNDLE`).

## What CI does on a tag

| Stage | Job | What it does |
|---|---|---|
| check | `check` | `cargo xtask ci`: fmt, clippy, tests, layering, the wasm32 build. |
| check | `release-notes` | `packaging/ci/release-notes.sh`: the tag matches `Cargo.toml`, the changelog and the metainfo; writes the release description and `VERSION`. |
| package | `appimage` | Release build on Debian 12 with the craft-fonts faces (`CRAFT_FONTS_REQUIRED=1`), then `packaging/appimage/build-appimage.sh` with the pinned appimagetool and runtime. `TeXCraft-X.Y.Z-x86_64.AppImage`. |
| package | `flatpak` | `flatpak-cargo-generator` makes `cargo-sources.json` from `Cargo.lock`, `flatpak-builder` builds `packaging/flatpak/io.gitlab.severin_lemaignan.TeXCraft.yml` offline, the Flathub linter reports (not fatal), `flatpak build-bundle` writes `TeXCraft-X.Y.Z-x86_64.flatpak`. |
| package | `web` | `trunk build --release` in `apps/texcraft-web` (the `web` profile), packed as `texcraft-web-X.Y.Z.tar.gz`. |
| publish | `publish` | Uploads the three files and `SHA256SUMS` to the generic package registry, package `texcraft`, version `X.Y.Z`. |
| release | `release` | The GitLab release `TeXCraft X.Y.Z` with the changelog section and links to the uploaded files. |
| release | `deploy` | TeXCraft's server, over SSH with rsync: the website and the guide at texcraft.online, the release's browser build at app.texcraft.online, a beta's at beta.texcraft.online (see Betas and The server). |
| release | `pages` | By hand, once: the old GitLab Pages address frozen (see The server). |

On `main`, `appimage`, `flatpak` and `web` can be started by hand; their files stay job artifacts
for 30 days and nothing is uploaded or released. Branches and merge requests run `check` only.

The packages embed the interface faces from storytold/craft-fonts (cloned inside the jobs at the
pinned commit) and the interface translations: until TeXCraft's cutover to storytold/craft-i18n,
its catalogs are `i18n/<locale>.tsv` in this repository, so every build embeds them. The `appimage`
and `web` jobs (and the Flatpak manifest) also check out storytold/craft-i18n at `CRAFT_I18N_REV`
(`CRAFT_I18N_DIR`, with `CRAFT_I18N_REQUIRED=1`, which makes a missing checkout an error): its
language data gives spelling SCOWL's English dictionaries (`CRAFT_PROOF_EMBED=en`, English only;
without them, as in `check`, English falls back to an old word list that lacks many words, #153),
whose notice About TeXCraft shows, and its shared catalogs (`locales/<locale>/common.tsv`)
translate the strings every Crafting App shares.

## Pinned downloads

The jobs download their tools; each download is pinned by version (in the URL) and by SHA-256,
checked by `packaging/ci/fetch-pinned.sh` before anything runs it:

- `APPIMAGETOOL_URL` / `APPIMAGETOOL_SHA256`: appimagetool 1.9.1.
- `APPIMAGE_RUNTIME_URL` / `APPIMAGE_RUNTIME_SHA256`: the static type2 runtime, release 20251108 (a
  dated release, not the rolling "continuous" one). Moving to a newer one means downloading it,
  checking it, and pinning its SHA-256 here.

The SHA-256 variables start empty: the first run stops and prints each file's checksum. Check it
against the release page (and, for appimagetool, its signature), then write it into
`.gitlab-ci.yml`.

Trunk is built from crates.io at `TRUNK_VERSION` (Cargo checks the crates' checksums); it fetches
the wasm-bindgen that matches `Cargo.lock` and binaryen's wasm-opt itself. The Flatpak tools come
from Debian (flatpak-builder) and from Flathub's signed `org.flatpak.Builder` (the cargo source
generator and the linter); the job prints the Builder's version and commit.

## What the update check reads

TeXCraft's update check (`crates/engine/src/update.rs`, docs/ROADMAP.md A8) reads releases in
the shape this pipeline makes them, so keep that shape:

- GitLab's `GET /projects/severin-lemaignan%2Ftexcraft/releases` (the latest 20, betas among
  them; a release copy takes the newest release, a beta the newest beta or release): `tag_name`
  `vX.Y.Z` or `vX.Y.Z-beta.N`, the changelog section as `description` (the
  What's New dialog shows it as text), `_links.self`, and the asset links named
  `TeXCraft-X.Y.Z-x86_64.AppImage`, `TeXCraft-X.Y.Z-x86_64.flatpak` and `SHA256SUMS` (with a
  line for the AppImage), their URLs on gitlab.com.
- When gitlab.com cannot be reached, the mirror's `GET /repos/skadge/texcraft/releases/latest`:
  the same tag, and the same files attached (GitHub's checksums are used there). GitHub leaves
  pre-releases out of it, so a beta copy is offered only releases then.
- Windows and macOS copies link `https://github.com/skadge/texcraft/releases/download/vX.Y.Z/`
  `TeXCraft-X.Y.Z-x86_64-windows.zip` and `TeXCraft-X.Y.Z-<arch>-macos.zip` (`aarch64` for Apple
  Silicon, `x86_64` for Intel).
- The browser build compares its version with `version.txt` beside its page, which
  `cargo xtask version-worker` (Trunk's post-build hook) writes.

An AppImage updates itself only from a release whose AppImage has its line in `SHA256SUMS`. To
try an update by hand, set `TEXCRAFT_PRETEND_VERSION` to an older version (craft-update's
convention) before starting a released AppImage: it is then offered the latest release.

## The packages

### AppImage

- Built on Debian 12; the job prints the oldest glibc the binaries need. That is 2.35 (0.40.1), so
  it runs on Ubuntu 22.04, Debian 12, Fedora 36 and later.
- The binaries link only glibc and open the display and graphics libraries at run time. Those that
  must match the desktop come from the system (libwayland-client or libX11, libvulkan or libEGL,
  and the driver). Ten others that some systems lack, such as `libxkbcommon-x11`, are Debian 12's
  copies in `usr/lib/fallback/`, with their licences in `usr/share/doc/`; `AppRun` uses only the
  ones the system does not have (#194). To try it: `ubuntu:22.04` in Docker with `xvfb`, without
  `libxkbcommon-x11-0`, is what the AppImage catalogue tests on. The runtime is the static type2 runtime, so libfuse2 is not
  needed; FUSE 3 (`fusermount3`) is, or run it with `--appimage-extract-and-run`.
- Run through a link named `texcraft-cli`, it is the command-line tool:
  `ln -s TeXCraft-X.Y.Z-x86_64.AppImage texcraft-cli; ./texcraft-cli mcp --automation-read-root DIR --automation-write-root DIR`.
- The build worker is the app started again from `std::env::current_exe()`, which is
  `usr/bin/texcraft` inside the mounted image; the mount lasts while the app runs.
- TeX Live: retex's bundle of TeX Live 2026 packages ships as a separate, unchanged file,
  `usr/share/retex/retex-core-2026.tar.xz` with its `.sha256` (about 10.3 MB, from the crate
  retex-data that `Cargo.lock` pins, copied by `cargo xtask texlive-bundle --out target/release`
  before `build-appimage.sh`, which refuses to pack without it and checks that the packed AppImage
  has it). The binaries are built without it (`cargo xtask texlive-bundle --check`, in `ci`, fails
  when an app links retex-data). retex finds it in `../share/retex/` from `usr/bin/` and unpacks
  it once into `~/.cache/retex/bundle/`; an installed TeX Live of the same year comes first, and
  other packages are downloaded into `~/.cache/retex/texlive/`, as for a source build. Without the
  file, builds fall back to an installed TeX Live and downloads, and Settings › Building ›
  Built-in packages, `build.builtin_packages` and the messages of a build that lacked a package
  say it was not found and where it was looked for.

### Flatpak

- Runtime `org.freedesktop.Platform` 26.08, the Rust of `org.freedesktop.Sdk.Extension.rust-stable`.
- Permissions (the manifest explains each): Wayland with X11 as a fallback, the GPU, the network
  (TeX Live downloads, templates, the control channel on the loopback) and the home folder
  (projects as folders, opened by path, with files written beside them).
- TeX Live inside the sandbox: the host's TeX Live is not visible; retex builds with its bundle of
  TeX Live packages (the file `/app/share/retex/retex-core-2026.tar.xz`: in CI the AppImage job's
  copy from `prebuilt/`, in a build from source the vendored crate retex-data's, checked against
  its `core.lock`; the `flatpak` job checks the built tree has it; unpacked into
  `~/.var/app/io.gitlab.severin_lemaignan.TeXCraft/cache/retex/bundle/` at the first build) and
  downloads other packages into `cache/retex/texlive/` there. TeXCraft's settings and kept templates are under
  `~/.var/app/io.gitlab.severin_lemaignan.TeXCraft/` too.
- Building it by hand (with org.flatpak.Builder from Flathub):

  ```sh
  flatpak install flathub org.flatpak.Builder
  flatpak run --command=flatpak-cargo-generator --filesystem="$PWD" org.flatpak.Builder Cargo.lock -o packaging/flatpak/cargo-sources.json
  flatpak run org.flatpak.Builder --user --install-deps-from=flathub --force-clean --install flatpak-build packaging/flatpak/io.gitlab.severin_lemaignan.TeXCraft.yml
  flatpak run io.gitlab.severin_lemaignan.TeXCraft
  ```

  Regenerate `cargo-sources.json` whenever `Cargo.lock` changes; it is not committed.

## Manual checks

With the packages from step 8 (or from the release):

- **AppImage**: `chmod +x TeXCraft-*.AppImage && ./TeXCraft-*.AppImage examples/article`. The window
  has its icon and the Inter interface face; the article builds and its PDF shows; edit a line and
  the rebuild is quick (the worker); double-click in the PDF opens the line. Try it on a Wayland
  and an X11 session if you can, and on a machine without a TeX Live and offline (the built-in packages: the article builds).
  `./TeXCraft-*.AppImage --version` and the `texcraft-cli` link: `texcraft-cli compile examples/article`.
- **Flatpak**: `flatpak install --user TeXCraft-*.flatpak` (it fetches the runtime from Flathub),
  then `flatpak run io.gitlab.severin_lemaignan.TeXCraft ~/path/to/texcraft/examples/article`: same checks,
  plus the article built offline from the built-in packages (`cache/retex/bundle/` in `~/.var/app/io.gitlab.severin_lemaignan.TeXCraft/`),
  Open Folder through the portal, and a template from New Project.
- **Browser**: `tar xzf texcraft-web-*.tar.gz && cd web && python3 -m http.server` (any static
  server), open it in a browser: the loading screen shows progress, the editor draws, files can be
  added and dropped, a template makes a project, and Compile builds it in the page (the first build
  of a visit fetches its TeX files). After the
  `deploy` job, the same at https://app.texcraft.online.
- **Release page**: the description is the changelog section, and the four links download.

## The server

Since 2026-12-11 (0.36), TeXCraft is served from the operator's server rather than GitLab Pages:

- **Addresses:** https://texcraft.online (the website and the user guide at `/guide/`;
  `www.texcraft.online` redirects there), https://app.texcraft.online (the release's browser build),
  https://beta.texcraft.online (the beta's) and https://texlive.texcraft.online (the TeX Live tree
  the browser build reads, `texcraft_compile::packages`; `texlive.skadge.org` redirects there).
- **How a deploy gets there:** the `deploy` job runs `packaging/ci/deploy.sh`, which rsyncs over SSH
  as `texcraft-deploy@maison.guakamole.org` into `/srv/texcraft/{site,app,beta}`. That user's key
  may only run rsync in `/srv/texcraft` (`rrsync` in its `authorized_keys`). The job reads two
  project CI variables, both of type File and protected: `DEPLOY_SSH_KEY` (the private key) and
  `DEPLOY_KNOWN_HOSTS` (the server's host key, from `ssh-keyscan -t ed25519 maison.guakamole.org`).
  Protected variables reach only protected refs: the tags `v*` are protected.
- **The server's side** (nginx sites, certificates, the deploy user) is in the operator's server
  configuration, not here.
- **The old address** (https://texcraft-893d51.gitlab.io): browser projects are kept per address,
  so its `/edit/` stays, frozen at 0.35.2, for people to open and download what they made there;
  its other pages send each visitor on to the new address. The manual `pages` job
  (`packaging/ci/pages-frozen.sh`) put that up once; it needs running again only if GitLab Pages
  loses it.

### The TeX Live packages of the browser app

`texlive.texcraft.online` serves dated snapshots of TeX Live, which nothing updates by itself: do it
now and then, and when a user reports a package fixed upstream (#243). On the server:

```sh
cd / && sudo -u texlive-deploy texlive-mirror
```

It adds a snapshot under `/tlnet/<year>/` and then names it in `current`; the snapshot it replaces
stays, for the pages open on it, and older ones are deleted. The app reads `current` once per visit
and moves to the newer snapshot by itself.

## Known limits

- The Windows zip and the macOS apps on the GitHub releases are unsigned, and are tested by users
  rather than before each release.
- In the browser, a document that needs a package outside the site's TeX tree does not build.
- The translation catalogs are new: what they lack shows in English.
- The packages are not signed, and the AppImage carries no AppImageUpdate information: it
  updates itself through TeXCraft's own check (above).
- The Flatpak uses a host TeX Live in the usual places only (a distribution's under /usr, the
  installer's in /usr/local/texlive or /opt/texlive).
- The Flatpak job needs a runner that runs containers privileged (bubblewrap's user namespaces).
