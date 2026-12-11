#!/bin/sh
# The old address, https://texcraft-893d51.gitlab.io, after the move to texcraft.online
# (2026-12-11, docs/releasing.md). Browser projects are kept per address, so /edit/ stays: the
# latest release's browser build up to 0.35, frozen, where people still find their projects and
# download them. The website, the guide and /beta/ send each page on to its new address.
#
#   packaging/ci/pages-frozen.sh
#
# Needs curl and tar, and GitLab CI's CI_JOB_TOKEN and PACKAGE_REGISTRY_URL.
set -eu
frozen=0.35.2

# A page that sends the browser on to $2, written at $1.
moved() {
  mkdir -p "$(dirname "$1")"
  cat > "$1" <<HTML
<!DOCTYPE html>
<html lang="en">
<head><meta charset="utf-8"><title>TeXCraft has moved</title>
<meta http-equiv="refresh" content="0; url=$2"><link rel="canonical" href="$2"></head>
<body><p>TeXCraft has moved to <a href="$2">$2</a>.</p></body>
</html>
HTML
}

rm -rf public
mkdir -p public/edit
curl -fsS --header "JOB-TOKEN: $CI_JOB_TOKEN" "$PACKAGE_REGISTRY_URL/$frozen/texcraft-web-$frozen.tar.gz" | tar -xz -C public/edit --strip-components=1
moved public/index.html https://texcraft.online/
moved public/beta/index.html https://beta.texcraft.online/
for page in docs/guide/*.html; do
  name=$(basename "$page")
  moved "public/guide/$name" "https://texcraft.online/guide/$name"
done
echo "/edit/: $(head -n 1 public/edit/version.txt), frozen; the rest sends on to texcraft.online"
