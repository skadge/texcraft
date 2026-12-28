#!/bin/sh
# Puts a release or a beta on TeXCraft's server (docs/releasing.md): over SSH, with rsync, as the
# user texcraft-deploy, whose key may only run rsync in /srv/texcraft (rrsync). The server's nginx
# serves site/ at https://texcraft.online (the website, and the user guide at /guide/), app/ at
# https://app.texcraft.online (the latest release's browser build) and beta/ at
# https://beta.texcraft.online (the latest beta's).
#
# A release puts up the website, the guide and app/; a beta puts up beta/ alone. A release whose
# version is not behind the latest beta's ends that beta: beta/ then says there is none and links
# the release.
#
#   packaging/ci/deploy.sh stable|beta dist/web
#
# Needs curl, jq, rsync and ssh; GitLab CI's CI_API_V4_URL and CI_PROJECT_ID; and the project's CI
# variables DEPLOY_SSH_KEY (a file: the private key) and DEPLOY_KNOWN_HOSTS (a file: the server's
# host key line), with DEPLOY_HOST (user@host) set in .gitlab-ci.yml.
set -eu
channel="$1"
build="$2"
: "${DEPLOY_SSH_KEY:?the CI variable DEPLOY_SSH_KEY (a file) is not set}"
: "${DEPLOY_KNOWN_HOSTS:?the CI variable DEPLOY_KNOWN_HOSTS (a file) is not set}"
: "${DEPLOY_HOST:?DEPLOY_HOST is not set}"

# The key as OpenSSH reads it: GitLab keeps a variable without its last line break, and one pasted
# from Windows has carriage returns; either makes ssh refuse it ("error in libcrypto").
key="$(mktemp)"
trap 'rm -f "$key"' EXIT
{ tr -d '\r' < "$DEPLOY_SSH_KEY"; echo; } > "$key"
chmod 600 "$key"
ssh="ssh -i $key -o IdentitiesOnly=yes -o UserKnownHostsFile=$DEPLOY_KNOWN_HOSTS -o StrictHostKeyChecking=yes -o BatchMode=yes"
# Files and folders readable by nginx; what this deploy no longer has goes, after the new files
# are all there (the old ones are swapped for them at the end, not one at a time).
put() {
  rsync -rlt --checksum --delete-delay --delay-updates --chmod=D755,F644 -e "$ssh" "$1/" "$DEPLOY_HOST:$2/"
}

# The engine's files of the version being replaced, so that a page opened before this deploy (or
# the browser's cached copy of it) still finds its engine; they are named after their contents, so
# they never clash with the new ones. Only the version just before is kept.
engine_of() { curl -fsS "$1/" | sed -n 's/.*name="texcraft-engine" content="engine-worker-\([0-9a-f]\{16\}\)_loader\.js".*/\1/p' | head -n 1; }
keep_engine() {
  from="$1"
  to="$2"
  old=$(engine_of "$from") || old=""
  if [ -n "$old" ] && [ ! -e "$to/retex-$old.wasm" ]; then
    for f in "engine-worker-${old}_loader.js" "engine-worker-${old}.js" "engine-worker-${old}_bg.wasm" "retex-${old}.wasm"; do
      curl -fsS -o "$to/$f" "$from/$f" || { echo "could not keep $f"; rm -f "$to/$f"; }
      for z in br gz; do
        if [ -e "$to/$f" ]; then
          curl -fsS -o "$to/$f.$z" "$from/$f.$z" || rm -f "$to/$f.$z"
        fi
      done
    done
  fi
}

rm -rf deploy
mkdir deploy
if [ "$channel" = beta ]; then
  cp -r "$build" deploy/beta
  keep_engine https://beta.texcraft.online deploy/beta
  put deploy/beta beta
  echo "beta.texcraft.online: $(head -n 1 deploy/beta/version.txt)"
  exit 0
fi

# The website, with the user guide (static HTML and CSS; its pictures are the README's, referenced
# as ../images/). Its home page names the release being put up.
running=$(head -n 1 "$build/version.txt")
cp -r site deploy/site
packaging/ci/site-version.sh "$running" deploy/site/index.html
cp -r docs/guide deploy/site/guide
cp -r docs/images deploy/site/images
cp -r "$build" deploy/app
keep_engine https://app.texcraft.online deploy/app
put deploy/site site
put deploy/app app
echo "texcraft.online, app.texcraft.online: $running"

# The newest beta among the project's release tags; it ends when this release is of its version or
# after it (0.36.0 ends 0.36.0-beta.2; 0.35.3 does not).
tags=$(curl -fsS "$CI_API_V4_URL/projects/$CI_PROJECT_ID/releases?per_page=100" | jq -r '.[].tag_name') || {
  echo "error: the project's releases could not be listed" >&2
  exit 1
}
beta=$(printf '%s\n' "$tags" | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+-beta\.[0-9]+$' | sed 's/^v//' | sort -V | tail -n 1)
ahead() {
  [ "${1%%-*}" != "${2%%-*}" ] && [ "$(printf '%s\n%s\n' "${1%%-*}" "${2%%-*}" | sort -V | tail -n 1)" = "${1%%-*}" ]
}
if [ -n "$beta" ] && ahead "$beta" "$running"; then
  echo "beta.texcraft.online: $beta, still ahead"
  exit 0
fi
# No beta under way: beta/ says so. A join link's #repo=… stays with the page, so the user opens it
# again in the release by hand.
mkdir -p deploy/beta
cat > deploy/beta/index.html <<'HTML'
<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><title>TeXCraft beta</title><link rel="stylesheet" href="https://texcraft.online/site.css"></head>
<body><main><h1>No beta of TeXCraft right now</h1>
<p>What was being tried here is in the release: <a href="https://app.texcraft.online/">open TeXCraft</a>.</p></main></body>
</html>
HTML
put deploy/beta beta
echo "beta.texcraft.online: none"
