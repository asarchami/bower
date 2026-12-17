#!/usr/bin/env bash
# Live check of the Bower FileChooser backend through the real
# xdg-desktop-portal frontend on a private session bus (R-225, R-228, N-47, M-2).
#
# Run this script only when a live session exists. It needs the Bower binary
# with the hidden `__portal` mode and xdg-desktop-portal. It starts its own
# bus and removes its temporary files on exit.

set -euo pipefail

BOWER_BIN="${BOWER_BIN:-bower}"
XDP_BIN="${XDP_BIN:-$(command -v xdg-desktop-portal || true)}"
TIMEOUT="${BOWER_PORTAL_TEST_TIMEOUT:-300}"

die() {
    printf 'Error: %s\n' "$1" >&2
    exit 1
}

usage() {
    printf 'Usage: %s [--help]\n' "${0##*/}"
    printf 'Set BOWER_BIN to the bower binary with the __portal mode.\n'
    printf 'Set XDP_BIN to the xdg-desktop-portal binary.\n'
}

for arg in "$@"; do
    case "$arg" in
        -h|--help)
            usage
            exit 0
            ;;
        *)
            printf 'Error: the script does not know the argument %s.\n' "$arg" >&2
            usage >&2
            exit 1
            ;;
    esac
done

for tool in dbus-daemon gdbus dbus-monitor busctl; do
    command -v "$tool" >/dev/null 2>&1 || die "the command $tool is not installed."
done
find_python() {
    local candidate
    for candidate in "${PORTAL_PYTHON:-}" /usr/bin/python3 python3; do
        [[ -n "$candidate" ]] || continue
        if command -v "$candidate" >/dev/null 2>&1 \
            && "$candidate" -c 'import gi; gi.require_version("Gio", "2.0"); from gi.repository import Gio' >/dev/null 2>&1; then
            command -v "$candidate"
            return 0
        fi
    done
    return 1
}
PYTHON_BIN="$(find_python || true)"
[[ -n "$PYTHON_BIN" ]] \
    || die "no Python with Gio is available. Set PORTAL_PYTHON."
[[ -n "$XDP_BIN" && -x "$XDP_BIN" ]] || die "xdg-desktop-portal is not installed. Set XDP_BIN."
if [[ "$BOWER_BIN" == */* ]]; then
    [[ -x "$BOWER_BIN" ]] || die "the Bower binary $BOWER_BIN is not executable."
else
    command -v "$BOWER_BIN" >/dev/null 2>&1 || die "the Bower binary $BOWER_BIN is not on PATH."
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/bower-file-picker-portal.XXXXXX")"
REAL_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
REAL_WAYLAND_DISPLAY="${WAYLAND_DISPLAY:-}"
ADDRESS=""
BUS_PID=""
BOWER_PID=""
XDP_PID=""
MONITOR_PID=""
CLIENT_PID=""

cleanup() {
    stop_response_monitor
    for pid in "$CLIENT_PID" "$XDP_PID" "$BOWER_PID" "$BUS_PID"; do
        if [[ -n "$pid" ]]; then
            kill "$pid" 2>/dev/null || true
        fi
    done
    wait 2>/dev/null || true
    rm -rf -- "$WORK"
}

trap cleanup EXIT

stop_response_monitor() {
    if [[ -n "$MONITOR_PID" ]]; then
        kill "$MONITOR_PID" 2>/dev/null || true
        wait "$MONITOR_PID" 2>/dev/null || true
        MONITOR_PID=""
    fi
}

start_response_monitor() {
    stop_response_monitor
    RESPONSE_LOG="$WORK/response.log"
    : > "$RESPONSE_LOG"
    if command -v stdbuf >/dev/null 2>&1; then
        stdbuf -oL dbus-monitor --address "$ADDRESS" \
            "type='signal',interface='org.freedesktop.portal.Request',member='Response'" \
            >"$RESPONSE_LOG" 2>/dev/null &
    else
        dbus-monitor --address "$ADDRESS" \
            "type='signal',interface='org.freedesktop.portal.Request',member='Response'" \
            >"$RESPONSE_LOG" 2>/dev/null &
    fi
    MONITOR_PID=$!
    sleep 0.2
}

response_code() {
    local token=$1
    awk -v token="$token" '
        /member=Response/ && index($0, token) > 0 { seen = 1; next }
        seen && /uint32 / { print $2; exit }
    ' "$RESPONSE_LOG" 2>/dev/null
}

wait_response() {
    local token=$1
    local deadline=$((SECONDS + TIMEOUT))
    local code=""
    while (( SECONDS < deadline )); do
        code="$(response_code "$token")"
        if [[ -n "$code" ]]; then
            printf '%s\n' "$code"
            return 0
        fi
        sleep 0.2
    done
    return 1
}

wait_for_name() {
    local name=$1
    local deadline=$((SECONDS + 10))
    while (( SECONDS < deadline )); do
        if gdbus call --address "$ADDRESS" \
            --dest org.freedesktop.DBus \
            --object-path /org/freedesktop/DBus \
            --method org.freedesktop.DBus.NameHasOwner "$name" 2>/dev/null | grep -q 'true'; then
            return 0
        fi
        sleep 0.1
    done
    return 1
}

unique_token() {
    printf 'bower_%s_%s_%s' "$$" "$1" "$RANDOM"
}

frontend_call() {
    local method=$1
    local parent=$2
    local title=$3
    local options=$4
    local reply
    printf 'call\t%s\t%s\t%s\t%s\n' "$method" "$parent" "$title" "$options" \
        >&"${PORTAL_CLIENT[1]}"
    IFS= read -r -u "${PORTAL_CLIENT[0]}" reply \
        || die "the persistent portal client stopped."
    if [[ "$reply" == ERROR* ]]; then
        die "the portal frontend call failed: ${reply#ERROR }"
    fi
    FRONTEND_REPLY="$reply"
}

frontend_close() {
    local handle=$1
    local reply
    printf 'close\t%s\n' "$handle" >&"${PORTAL_CLIENT[1]}"
    IFS= read -r -u "${PORTAL_CLIENT[0]}" reply \
        || die "the persistent portal client stopped."
    if [[ "$reply" == ERROR* ]]; then
        die "the portal Request.Close call failed: ${reply#ERROR }"
    fi
}

expect_code() {
    local label=$1
    local want=$2
    local got=$3
    if [[ "$got" != "$want" ]]; then
        printf 'Error: %s returned response %s, expected %s.\n' "$label" "$got" "$want" >&2
        exit 1
    fi
    printf '%s: response %s (ok)\n' "$label" "$got"
}

backend_has_object() {
    busctl --address "$ADDRESS" --no-pager introspect \
        org.freedesktop.impl.portal.desktop.bower "$1" >/dev/null 2>&1
}

check_open_file() {
    local token handle code
    token="$(unique_token open)"
    start_response_monitor
    frontend_call OpenFile "" "Bower Open Test" \
        "{'handle_token': <'$token'>}"
    handle="$FRONTEND_REPLY"
    [[ -n "$handle" ]] || die "OpenFile returned no handle."
    printf 'Accept the Open dialog and select one file.\n' >&2
    code="$(wait_response "$token")" || die "OpenFile sent no Response signal."
    stop_response_monitor
    expect_code OpenFile 0 "$code"
    grep -q "file://" "$RESPONSE_LOG" || die "OpenFile returned no file URI."
}

check_save_file() {
    local token handle code
    token="$(unique_token save)"
    start_response_monitor
    frontend_call SaveFile "" "Bower Save Test" \
        "{'handle_token': <'$token'>, 'current_name': <'bower-test.txt'>}"
    handle="$FRONTEND_REPLY"
    [[ -n "$handle" ]] || die "SaveFile returned no handle."
    printf 'Accept the Save dialog and choose one target file.\n' >&2
    code="$(wait_response "$token")" || die "SaveFile sent no Response signal."
    stop_response_monitor
    expect_code SaveFile 0 "$code"
    grep -q "file://" "$RESPONSE_LOG" || die "SaveFile returned no file URI."
}

check_save_files() {
    local token code
    token="$(unique_token savefiles)"
    start_response_monitor
    frontend_call SaveFiles "" "Bower SaveFiles Test" \
        "{'handle_token': <'$token'>, 'files': <[b'one.txt', b'two.txt']>}"
    printf 'Choose one folder and accept the SaveFiles dialog.\n' >&2
    code="$(wait_response "$token")" || die "SaveFiles sent no Response signal."
    stop_response_monitor
    expect_code SaveFiles 0 "$code"
    [[ "$(grep -o "file://" "$RESPONSE_LOG" | wc -l)" -ge 2 ]] \
        || die "SaveFiles returned fewer than two file URIs."
}

check_bad_input() {
    local token code
    token="$(unique_token bad)"
    start_response_monitor
    frontend_call SaveFiles "" "Bower Bad Input Test" \
        "{'handle_token': <'$token'>, 'files': <@aay []>}"
    code="$(wait_response "$token")" || die "the bad SaveFiles call sent no Response signal."
    stop_response_monitor
    expect_code "SaveFiles empty files" 2 "$code"
}

check_close() {
    local token handle deadline
    token="$(unique_token close)"
    frontend_call OpenFile "" "Bower Close Test" \
        "{'handle_token': <'$token'>}"
    handle="$FRONTEND_REPLY"
    [[ -n "$handle" ]] || die "OpenFile returned no handle for the Close test."
    deadline=$((SECONDS + 10))
    while (( SECONDS < deadline )); do
        if backend_has_object "$handle"; then
            break
        fi
        sleep 0.1
    done
    backend_has_object "$handle" || die "the backend exported no Request object."
    frontend_close "$handle"
    deadline=$((SECONDS + 10))
    while (( SECONDS < deadline )); do
        if ! backend_has_object "$handle"; then
            printf 'Close: the Request object is removed (ok)\n'
            return 0
        fi
        sleep 0.1
    done
    die "the Request object remains after Close."
}

check_two_requests() {
    local token_one token_two handle_one handle_two code_one code_two
    token_one="$(unique_token two_one)"
    token_two="$(unique_token two_two)"
    start_response_monitor
    frontend_call OpenFile "" "Bower Two One" \
        "{'handle_token': <'$token_one'>}"
    handle_one="$FRONTEND_REPLY"
    frontend_call OpenFile "" "Bower Two Two" \
        "{'handle_token': <'$token_two'>}"
    handle_two="$FRONTEND_REPLY"
    [[ -n "$handle_one" && -n "$handle_two" ]] || die "the two OpenFile calls returned no handles."
    [[ "$handle_one" != "$handle_two" ]] || die "the two OpenFile calls returned the same handle."
    printf 'Accept or cancel both dialogs.\n' >&2
    code_one="$(wait_response "$token_one")" || die "the first request sent no Response signal."
    code_two="$(wait_response "$token_two")" || die "the second request sent no Response signal."
    stop_response_monitor
    [[ "$code_one" == "0" || "$code_one" == "1" ]] \
        || die "the first request returned response $code_one."
    [[ "$code_two" == "0" || "$code_two" == "1" ]] \
        || die "the second request returned response $code_two."
    printf 'two requests: responses %s and %s (ok)\n' "$code_one" "$code_two"
}

mkdir -p \
    "$WORK/data/xdg-desktop-portal/portals" \
    "$WORK/config/xdg-desktop-portal" \
    "$WORK/runtime"
chmod 0700 "$WORK/runtime"
[[ -n "$REAL_WAYLAND_DISPLAY" ]] \
    || die "WAYLAND_DISPLAY is not set. Run this script in a Wayland session."
if [[ "$REAL_WAYLAND_DISPLAY" != /* ]]; then
    [[ -S "$REAL_RUNTIME_DIR/$REAL_WAYLAND_DISPLAY" ]] \
        || die "the Wayland socket $REAL_RUNTIME_DIR/$REAL_WAYLAND_DISPLAY is absent."
    ln -s "$REAL_RUNTIME_DIR/$REAL_WAYLAND_DISPLAY" \
        "$WORK/runtime/$REAL_WAYLAND_DISPLAY"
fi
export XDG_DATA_HOME="$WORK/data"
export XDG_CONFIG_HOME="$WORK/config"
export XDG_RUNTIME_DIR="$WORK/runtime"
export XDG_CURRENT_DESKTOP="Hyprland"

cat > "$XDG_DATA_HOME/xdg-desktop-portal/portals/bower.portal" <<'EOF'
[portal]
DBusName=org.freedesktop.impl.portal.desktop.bower
Interfaces=org.freedesktop.impl.portal.FileChooser
UseIn=Hyprland
EOF

cat > "$XDG_CONFIG_HOME/xdg-desktop-portal/portals.conf" <<'EOF'
[preferred]
org.freedesktop.impl.portal.FileChooser=bower;gtk
EOF

cat > "$WORK/portal-client.py" <<'PY'
import os
import sys

import gi

gi.require_version("Gio", "2.0")
from gi.repository import Gio, GLib

connection = Gio.DBusConnection.new_for_address_sync(
    os.environ["DBUS_SESSION_BUS_ADDRESS"],
    Gio.DBusConnectionFlags.AUTHENTICATION_CLIENT
    | Gio.DBusConnectionFlags.MESSAGE_BUS_CONNECTION,
    None,
    None,
)

for line in sys.stdin:
    line = line.rstrip("\n")
    if not line:
        continue
    parts = line.split("\t")
    try:
        if parts[0] == "call":
            method, parent, title, options_text = parts[1:5]
            options = GLib.Variant.parse(
                GLib.VariantType.new("a{sv}"), options_text, None, None
            )
            reply = connection.call_sync(
                "org.freedesktop.portal.Desktop",
                "/org/freedesktop/portal/desktop",
                "org.freedesktop.portal.FileChooser",
                method,
                GLib.Variant.new_tuple(
                    GLib.Variant("s", parent), GLib.Variant("s", title), options
                ),
                GLib.VariantType.new("(o)"),
                Gio.DBusCallFlags.NONE,
                10000,
                None,
            )
            print(reply.unpack()[0], flush=True)
        elif parts[0] == "close":
            connection.call_sync(
                "org.freedesktop.portal.Desktop",
                parts[1],
                "org.freedesktop.portal.Request",
                "Close",
                None,
                None,
                Gio.DBusCallFlags.NONE,
                10000,
                None,
            )
            print("ok", flush=True)
    except Exception as error:
        print(f"ERROR {error}", flush=True)
        sys.exit(1)
PY

ADDRESS_FILE="$WORK/bus-address"
dbus-daemon --session --nofork --print-address=1 >"$ADDRESS_FILE" 2>"$WORK/bus.log" &
BUS_PID=$!
for _ in $(seq 1 100); do
    if [[ -s "$ADDRESS_FILE" ]]; then
        break
    fi
    sleep 0.05
done
[[ -s "$ADDRESS_FILE" ]] || die "dbus-daemon printed no address."
ADDRESS="$(head -n 1 "$ADDRESS_FILE")"
export DBUS_SESSION_BUS_ADDRESS="$ADDRESS"
coproc PORTAL_CLIENT { "$PYTHON_BIN" -u "$WORK/portal-client.py" 2>"$WORK/client.log"; }
CLIENT_PID=$PORTAL_CLIENT_PID

"$BOWER_BIN" __portal >"$WORK/bower.log" 2>&1 &
BOWER_PID=$!
"$XDP_BIN" --replace >"$WORK/xdp.log" 2>&1 &
XDP_PID=$!

wait_for_name org.freedesktop.impl.portal.desktop.bower \
    || die "the Bower backend did not take its bus name."
wait_for_name org.freedesktop.portal.Desktop \
    || die "xdg-desktop-portal did not take its bus name."

printf 'OpenFile check:\n'
check_open_file
printf 'SaveFile check:\n'
check_save_file
printf 'SaveFiles check:\n'
check_save_files
printf 'Bad input response check:\n'
check_bad_input
printf 'Close check:\n'
check_close
printf 'Two request check:\n'
check_two_requests

printf 'All live FileChooser portal checks passed.\n'
