#!/usr/bin/env bash
# Assembles TeXCraft's AppDir from release binaries and packs it into an AppImage with appimagetool.
#
#   cargo build --release -p texcraft -p texcraft-cli      # with CRAFT_FONTS_DIR, see docs/releasing.md
#   cargo xtask texlive-bundle --out target/release        # the TeX Live packages, beside them
#   APPIMAGETOOL=/path/to/appimagetool packaging/appimage/build-appimage.sh [OUT_DIR]
#
# Environment:
#   APPIMAGETOOL   appimagetool to run (an extracted AppRun or the AppImage itself). Required.
#   RUNTIME_FILE   the AppImage runtime to embed (type2-runtime's runtime-x86_64). Optional: without
#                  it appimagetool downloads the newest one, so CI always passes a pinned file.
#   TARGET_DIR     where the binaries are, and the TeX Live packages' file retex-core-YEAR.tar.xz
#                  with its .sha256 (default: target/release).
#   VERSION        the version in the file name (default: the workspace version from Cargo.toml).
#
# The AppDir holds the two binaries, retex's TeX Live packages in usr/share/retex/ (a separate,
# unchanged file, which retex finds in ../share/retex/ relative to the program), the desktop
# entry, the icons and the metainfo. The binaries link only glibc (libc, libm, libgcc_s) and open
# the rest at run time. Of those, the libraries every desktop has, and which must match its display
# server and driver, come from the system (libX11, libxcb, libwayland-client, libvulkan or libEGL:
# AppImage's list of what not to bundle, https://github.com/AppImage/pkg2appimage excludelist). The
# others are in usr/lib/fallback/, this machine's copies (Debian's packages, with their licences in
# usr/share/doc/), used only where the system has none (see AppRun). The oldest
# glibc they need is printed at the end; it is at most the build machine's (Debian 12's 2.36 in CI).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
ID="io.gitlab.severin_lemaignan.TeXCraft"
ARCH="${ARCH:-x86_64}"
OUT_DIR="${1:-$ROOT/target/appimage}"
TARGET_DIR="${TARGET_DIR:-$ROOT/target/release}"
VERSION="${VERSION:-$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml")}"
: "${APPIMAGETOOL:?set APPIMAGETOOL to appimagetool (see docs/releasing.md)}"

for bin in texcraft texcraft-cli; do
  [ -x "$TARGET_DIR/$bin" ] || { echo "error: $TARGET_DIR/$bin is missing; build the release binaries first" >&2; exit 1; }
done
# The TeX Live packages: one archive, and its checksum, which must match.
shopt -s nullglob
bundles=("$TARGET_DIR"/retex-*.tar.xz)
shopt -u nullglob
if [ "${#bundles[@]}" -ne 1 ] || [ ! -f "${bundles[0]}.sha256" ]; then
  echo "error: $TARGET_DIR needs one retex-NAME-YEAR.tar.xz and its .sha256: run cargo xtask texlive-bundle --out $TARGET_DIR" >&2
  exit 1
fi
BUNDLE="${bundles[0]}"
BUNDLE_SUM="$(cut -d' ' -f1 "$BUNDLE.sha256")"
[ "$(sha256sum "$BUNDLE" | cut -d' ' -f1)" = "$BUNDLE_SUM" ] || { echo "error: $BUNDLE does not match its .sha256" >&2; exit 1; }

APPDIR="$OUT_DIR/TeXCraft.AppDir"
rm -rf "$APPDIR"
mkdir -p "$APPDIR"

# The programs.
install -Dm755 "$TARGET_DIR/texcraft" "$APPDIR/usr/bin/texcraft"
install -Dm755 "$TARGET_DIR/texcraft-cli" "$APPDIR/usr/bin/texcraft-cli"
install -Dm755 "$ROOT/packaging/appimage/AppRun" "$APPDIR/AppRun"
# The TeX Live packages, unchanged, where retex looks for them (../share/retex/ from usr/bin/).
install -Dm644 -t "$APPDIR/usr/share/retex" "$BUNDLE" "$BUNDLE.sha256"

# The libraries some systems lack, each in a folder of its name (see AppRun).
FALLBACK=(libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1 libXcursor.so.1 libXi.so.6 libXrandr.so.2
  libXrender.so.1 libXfixes.so.3 libXext.so.6 libwayland-egl.so.1)
known="$(PATH="$PATH:/usr/sbin:/sbin" ldconfig -p)"
for lib in "${FALLBACK[@]}"; do
  path="$(awk -v lib="$lib" '$1 == lib && /x86-64/ { print $NF; exit }' <<<"$known")"
  [ -n "$path" ] || { echo "error: $lib is not on this machine; install its package (see .gitlab-ci.yml)" >&2; exit 1; }
  path="$(readlink -f "$path")"
  package="$(dpkg -S "$path" | cut -d: -f1)"
  install -Dm644 "$path" "$APPDIR/usr/lib/fallback/$lib/$lib"
  install -Dm644 "/usr/share/doc/$package/copyright" "$APPDIR/usr/share/doc/$package/copyright"
  echo "Fallback library: $lib ($(dpkg-query -W -f '${Package} ${Version}' "$package"))"
done

# The desktop entry, icons and metainfo where a desktop looks for them, and the entry and icon at
# the top of the AppDir, where appimagetool and AppImage integrators look.
install -Dm644 "$ROOT/packaging/linux/$ID.desktop" "$APPDIR/usr/share/applications/$ID.desktop"
install -Dm644 "$ROOT/packaging/linux/$ID.metainfo.xml" "$APPDIR/usr/share/metainfo/$ID.metainfo.xml"
for dir in "$ROOT"/assets/app-icon/hicolor/*/apps; do
  size="$(basename "$(dirname "$dir")")"
  for icon in "$dir/$ID".*; do
    install -Dm644 "$icon" "$APPDIR/usr/share/icons/hicolor/$size/apps/$(basename "$icon")"
  done
done
ln -s "usr/share/applications/$ID.desktop" "$APPDIR/$ID.desktop"
ln -s "usr/share/icons/hicolor/256x256/apps/$ID.png" "$APPDIR/$ID.png"
ln -s "$ID.png" "$APPDIR/.DirIcon"

# The checks appimagetool would otherwise skip when the tools are missing.
if command -v desktop-file-validate >/dev/null; then
  desktop-file-validate "$APPDIR/usr/share/applications/$ID.desktop"
fi
if command -v appstreamcli >/dev/null; then
  appstreamcli validate --no-net "$APPDIR/usr/share/metainfo/$ID.metainfo.xml"
fi

OUTPUT="$OUT_DIR/TeXCraft-$VERSION-$ARCH.AppImage"
args=()
if [ -n "${RUNTIME_FILE:-}" ]; then
  args+=(--runtime-file "$RUNTIME_FILE")
fi
ARCH="$ARCH" "$APPIMAGETOOL" "${args[@]}" "$APPDIR" "$OUTPUT"

# The packed AppImage has the TeX Live packages, unchanged: extracted from it (no FUSE needed).
CHECK="$(mktemp -d)"
(cd "$CHECK" && "$OUTPUT" --appimage-extract "usr/share/retex/*" >/dev/null)
packed="$CHECK/squashfs-root/usr/share/retex/$(basename "$BUNDLE")"
if [ ! -f "$packed" ] || [ "$(sha256sum "$packed" | cut -d' ' -f1)" != "$BUNDLE_SUM" ]; then
  echo "error: $OUTPUT lacks usr/share/retex/$(basename "$BUNDLE") or it changed" >&2
  rm -rf "$CHECK"
  exit 1
fi
rm -rf "$CHECK"
echo "The AppImage has usr/share/retex/$(basename "$BUNDLE") (SHA-256 $BUNDLE_SUM)."

# What the AppImage asks of the system it runs on.
if command -v objdump >/dev/null; then
  glibc="$(objdump -T "$APPDIR/usr/bin/texcraft" "$APPDIR/usr/bin/texcraft-cli" "$APPDIR"/usr/lib/fallback/*/*.so* | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -n1)"
  echo "The AppImage needs ${glibc:-an unknown glibc} or newer."
fi
echo "Built $OUTPUT"
