#!/usr/bin/env bash
# Two TeXCraft windows in one live session on this machine, to try live editing by hand:
# Ada hosts a copy of examples/article, Bob joins it. Each window has its own settings and data
# (its own TEXCRAFT_CONFIG_DIR and XDG_DATA_HOME), so they behave as two people's.
#
#   packaging/dev/live-demo.sh            build, then open both windows already in the session
#   packaging/dev/live-demo.sh --manual   open both windows outside any session: start and join by hand
#                                 (File › Live Session, or the people icon in the sections rail)
#   packaging/dev/live-demo.sh --repository  a live project through a GitLab or GitHub repository:
#                                 Ada saves and shares the article, Bob imports it (steps printed)
#   packaging/dev/live-demo.sh --clean    remove the demo's folder first
#
# The windows answer their control channel only while they are drawn: with the screen locked the
# script waits. # Everything goes under $LIVE_DEMO_DIR (default: target/live-demo). Close the windows (or press
# Ctrl+C here) to stop.
set -euo pipefail
cd "$(dirname "$0")/../.."

manual=0
repository=0
for a in "$@"; do
    case "$a" in
        --manual) manual=1 ;;
        --repository) manual=1; repository=1 ;;
        --clean) rm -rf "${LIVE_DEMO_DIR:-target/live-demo}" ;;
        *) echo "unknown option $a" >&2; exit 2 ;;
    esac
done

dir="$(mkdir -p "${LIVE_DEMO_DIR:-target/live-demo}" && cd "${LIVE_DEMO_DIR:-target/live-demo}" && pwd)"
live_port="${LIVE_PORT:-7860}"
drive=packaging/dev/live-demo.py

cargo build -p texcraft
bin="$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')/debug/texcraft"

# Ada's project: a copy of the example, made once.
if [ ! -d "$dir/ada/project" ]; then
    mkdir -p "$dir/ada"
    cp -r examples/article "$dir/ada/project"
fi
# Bob's copy arrives through the session: his folder must be new or empty when he joins.
rm -rf "$dir/bob/project"
mkdir -p "$dir/bob"

pids=()
cleanup() { kill "${pids[@]}" 2>/dev/null || true; }
trap cleanup EXIT INT TERM

launch() { # name control-port [folder]
    local name=$1 port=$2
    mkdir -p "$dir/$name/config" "$dir/$name/data"
    local token
    token="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"
    echo "$token" > "$dir/$name/token"
    TEXCRAFT_CONFIG_DIR="$dir/$name/config" XDG_DATA_HOME="$dir/$name/data" \
        TEXCRAFT_CONTROL_TOKEN="$token" \
        "$bin" --control "$port" "${@:3}" >"$dir/$name/log.txt" 2>&1 &
    pids+=($!)
    python3 "$drive" "$port" "$token" --wait
}

launch ada 7851 "$dir/ada/project"
launch bob 7852

if [ "$repository" = 1 ]; then
    cat <<MSG

Two windows are open: Ada's with the article, Bob's empty. Each is its own person (own settings,
sign-ins and shared documents under $dir/<name>/data). Each needs a name in Settings › Review.
  Ada:  File › Save Project to GitLab or GitHub (a new private repository), then in the Live
        panel (people icon): Share the Project Live. The repository gets a branch texcraft-live.
  Bob:  Import a Project from the same repository (sign in; same account is fine) into a folder
        under $dir/bob. It opens live: the Live panel says where it is shared.
  Then: take turns (type, Save to the Repository Now / Get the Others' Work, or wait for the
        automatic versions: 5 minutes' pause, at most 15 minutes), go offline and edit both, commit
        with plain git into a third clone and push. With both online: Ada starts a session,
        Bob joins it at 127.0.0.1:$live_port with no folder: his copy's work goes along.
MSG
elif [ "$manual" = 1 ]; then
    cat <<MSG

Two windows are open: Ada's with the article, Bob's empty.
  In Ada's: File › Live Session › Start a Live Session (or the people icon), then Start.
  In Bob's: the same panel, Join, with the address 127.0.0.1:$live_port and a new folder,
            for instance $dir/bob/project.
MSG
else
    ada_token="$(cat "$dir/ada/token")" bob_token="$(cat "$dir/bob/token")"
    python3 "$drive" 7851 "$ada_token" session.start "{\"port\": $live_port, \"name\": \"Ada\"}"
    python3 "$drive" 7851 "$ada_token" view.side.live >/dev/null
    python3 "$drive" 7852 "$bob_token" session.join \
        "{\"address\": \"127.0.0.1:$live_port\", \"folder\": \"$dir/bob/project\", \"name\": \"Bob\"}"
    python3 "$drive" 7852 "$bob_token" view.side.live >/dev/null
    cat <<MSG

Ada (host) and Bob (guest) are in one live session. Things to try:
  - type in either window: the text appears in the other, with the writer's caret and name;
  - select text: the other window shows the selection in the writer's colour;
  - Follow (in the panel) or click a badge in the top bar: that window follows the other person;
  - the chat at the bottom of the Live Session panel: Enter sends;
  - add or delete a file in one window;
  - Leave the Session in Bob's window, or close Ada's: the other window says so.
To drive a window from another terminal:
  python3 $drive 7851 \$(cat $dir/ada/token) session.status
  python3 $drive 7852 \$(cat $dir/bob/token) --screenshot /tmp/bob.png
MSG
fi
echo
echo "Logs: $dir/ada/log.txt and $dir/bob/log.txt. Ctrl+C here closes both windows."
wait
