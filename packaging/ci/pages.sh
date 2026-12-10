#!/bin/sh
# Assembles GitLab Pages' public/ (docs/releasing.md, Betas): the website (site/) at the root, the
# user guide at /guide/, the latest release's browser build at /edit/ and the latest beta's at
# /beta/. Pages is one deployment, so each deploy puts up both: this pipeline's build for its own
# channel, and the other channel's from the package registry, where `publish` keeps every release's
# and beta's `texcraft-web-<version>.tar.gz`.
#
# A beta is put up only while it is ahead of the release (a beta of a version not yet released);
# otherwise /beta/ says the beta is over and links the release.
#
#   packaging/ci/pages.sh stable|beta dist/web
#
# Needs curl, jq and tar, and GitLab CI's CI_API_V4_URL, CI_PROJECT_ID, CI_JOB_TOKEN, CI_PAGES_URL
# and PACKAGE_REGISTRY_URL.
set -eu
channel="$1"
build="$2"

rm -rf public
cp -r site public
# The user guide (static HTML and CSS); its pictures are the README's, referenced as ../images/.
cp -r docs/guide public/guide
cp -r docs/images public/images

# The project's release tags, newest first; and the newest version of a channel among them.
tags=$(curl -fsS "$CI_API_V4_URL/projects/$CI_PROJECT_ID/releases?per_page=100" | jq -r '.[].tag_name') || {
  echo "error: the project's releases could not be listed" >&2
  exit 1
}
newest() { printf '%s\n' "$tags" | grep -E "$1" | sed 's/^v//' | sort -V | tail -n 1; }
release=$(newest '^v[0-9]+\.[0-9]+\.[0-9]+$')
beta=$(newest '^v[0-9]+\.[0-9]+\.[0-9]+-beta\.[0-9]+$')

# A version's browser build from the package registry, into the folder $2.
fetch() {
  mkdir -p "$2"
  curl -fsS --header "JOB-TOKEN: $CI_JOB_TOKEN" "$PACKAGE_REGISTRY_URL/$1/texcraft-web-$1.tar.gz" | tar -xz -C "$2" --strip-components=1
}

# Whether the beta $1 is of a version after the release $2 (0.36.0-beta.2 after 0.35.0, not after
# 0.36.0).
ahead() {
  [ -z "$2" ] && return 0
  [ "${1%%-*}" != "${2%%-*}" ] && [ "$(printf '%s\n%s\n' "${1%%-*}" "${2%%-*}" | sort -V | tail -n 1)" = "${1%%-*}" ]
}

if [ "$channel" = beta ]; then
  cp -r "$build" public/beta
  if [ -n "$release" ]; then
    fetch "$release" public/edit || { echo "error: release $release's browser build could not be fetched" >&2; exit 1; }
  fi
else
  cp -r "$build" public/edit
  running=$(head -n 1 "$build/version.txt")
  if [ -n "$beta" ] && ahead "$beta" "$running"; then
    fetch "$beta" public/beta || { echo "error: beta $beta's browser build could not be fetched" >&2; exit 1; }
  fi
fi
echo "/edit/: ${release:-none} ($channel deploy); /beta/: $(head -n 1 public/beta/version.txt 2>/dev/null || echo none)"

# No beta under way: /beta/ says so. A join link's #repo=… stays with the page, so the user opens
# it again in the release by hand.
if [ ! -e public/beta/index.html ]; then
  mkdir -p public/beta
  cat > public/beta/index.html <<'EOF'
<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><title>TeXCraft beta</title><link rel="stylesheet" href="../site.css"></head>
<body><main><h1>No beta of TeXCraft right now</h1>
<p>What was being tried here is in the release: <a href="../edit/">open TeXCraft</a>.</p></main></body>
</html>
EOF
fi

# The engine's files of each folder's version being replaced, so that a page opened before this
# deploy (or the browser's cached copy of it) still finds its engine; they are named after their
# contents, so they never clash with the new ones. Only the version just before is kept.
engine_of() { curl -fsS "$1/" | sed -n 's/.*name="texcraft-engine" content="engine-worker-\([0-9a-f]\{16\}\)_loader\.js".*/\1/p' | head -n 1; }
for folder in edit beta; do
  from="$CI_PAGES_URL/$folder"
  to="public/$folder"
  old=$(engine_of "$from") || old=""
  if [ -n "$old" ] && [ -e "$to/version.txt" ] && [ ! -e "$to/retex-$old.wasm" ]; then
    for f in "engine-worker-${old}_loader.js" "engine-worker-${old}.js" "engine-worker-${old}_bg.wasm" "retex-${old}.wasm"; do
      curl -fsS -o "$to/$f" "$from/$f" || { echo "could not keep $folder/$f"; rm -f "$to/$f"; }
      # Their compressed copies (the web job's), when that deploy had them.
      for z in br gz; do
        if [ -e "$to/$f" ]; then
          curl -fsS -o "$to/$f.$z" "$from/$f.$z" || rm -f "$to/$f.$z"
        fi
      done
    done
  fi
done
