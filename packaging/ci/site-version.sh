#!/bin/sh
# Writes the release's version and date into the website's home page, on the line that starts with
# "Version" in its class="facts" paragraph; the date is that of the version's CHANGELOG.md section.
#
#   packaging/ci/site-version.sh 0.40.2 deploy/site/index.html
set -eu
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
version="$1"
page="$2"
date="$(awk -v v="$version" '$1 == "##" && $2 == v { gsub(/[()]/, "", $3); print $3; exit }' "$ROOT/CHANGELOG.md")"
day="${date##*-}"
case "$date" in
  ????-01-??) month=January ;; ????-02-??) month=February ;; ????-03-??) month=March ;;
  ????-04-??) month=April ;; ????-05-??) month=May ;; ????-06-??) month=June ;;
  ????-07-??) month=July ;; ????-08-??) month=August ;; ????-09-??) month=September ;;
  ????-10-??) month=October ;; ????-11-??) month=November ;; ????-12-??) month=December ;;
  *) echo "error: CHANGELOG.md has no dated section \"## $version (YYYY-MM-DD)\"" >&2; exit 1 ;;
esac
facts="<p class=\"facts\">Version $version, released ${day#0} $month ${date%%-*}\\."
sed -i "s|<p class=\"facts\">Version [^,]*, released [^.]*\\.|$facts|" "$page"
grep -q "$facts" "$page" || { echo "error: $page has no version line to fill in" >&2; exit 1; }
