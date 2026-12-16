#!/usr/bin/env bash
# Install the Bower FileChooser portal backend user files and edit the active
# user portal configuration (R-230, C-48, A-104, A-105, D-224, D-225).
# The script writes only XDG user files and backups beside changed files.

set -euo pipefail

SCRIPT_PATH="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/$(basename -- "${BASH_SOURCE[0]}")"

die() {
    printf 'Error: %s\n' "$1" >&2
    exit 1
}

usage() {
    printf 'Usage: %s (--check|--install|--uninstall) [--no-restart]\n' "${0##*/}" >&2
}

: "${HOME:?The HOME variable is not set.}"

DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
DESKTOP="${XDG_CURRENT_DESKTOP:-}"
DESKTOP_LOWER="${DESKTOP,,}"

PORTAL_FILE="$DATA_HOME/xdg-desktop-portal/portals/bower.portal"
DBUS_FILE="$DATA_HOME/dbus-1/services/org.freedesktop.impl.portal.desktop.bower.service"
UNIT_FILE="$CONFIG_HOME/systemd/user/bower-portal.service"
CONFIG_DIR="$CONFIG_HOME/xdg-desktop-portal"
PORTALS_CONF="$CONFIG_DIR/portals.conf"
if [[ -n "$DESKTOP_LOWER" && -f "$CONFIG_DIR/${DESKTOP_LOWER}-portals.conf" ]]; then
    ACTIVE_CONF="$CONFIG_DIR/${DESKTOP_LOWER}-portals.conf"
else
    ACTIVE_CONF="$PORTALS_CONF"
fi

action=''
no_restart=0
for arg in "$@"; do
    case "$arg" in
        --check|--install|--uninstall)
            if [[ -n "$action" ]]; then
                printf 'Error: the script accepts one action flag.\n' >&2
                usage
                exit 1
            fi
            action="${arg#--}"
            ;;
        --no-restart)
            no_restart=1
            ;;
        *)
            printf 'Error: the script does not know the argument %s.\n' "$arg" >&2
            usage
            exit 1
            ;;
    esac
done

if [[ -z "$action" ]]; then
    printf 'Error: the script needs one of --check, --install, or --uninstall.\n' >&2
    usage
    exit 1
fi

resolve_binary() {
    local candidate
    local -a candidates=()
    if [[ -n "${BOWER_BIN:-}" ]]; then
        candidates+=("$BOWER_BIN")
    fi
    candidate="$(command -v bower 2>/dev/null || true)"
    if [[ -n "$candidate" ]]; then
        candidates+=("$candidate")
    fi
    candidates+=("$HOME/.local/bin/bower")
    for candidate in "${candidates[@]}"; do
        if [[ "$candidate" == /* && -f "$candidate" && -x "$candidate" ]]; then
            printf '%s\n' "$candidate"
            return 0
        fi
    done
    printf 'Error: the script finds no absolute bower binary path. Set BOWER_BIN.\n' >&2
    return 1
}

format_exec() {
    local binary=$1
    if [[ "$binary" == *[[:space:]\\\"]* ]]; then
        binary=${binary//\\/\\\\}
        binary=${binary//\"/\\\"}
        printf '"%s" __portal' "$binary"
    else
        printf '%s __portal' "$binary"
    fi
}

print_portal_file() {
    printf '%s\n' \
        '[portal]' \
        'DBusName=org.freedesktop.impl.portal.desktop.bower' \
        'Interfaces=org.freedesktop.impl.portal.FileChooser' \
        'UseIn=Hyprland'
}

print_dbus_service() {
    printf '%s\n' \
        '[D-BUS Service]' \
        'Name=org.freedesktop.impl.portal.desktop.bower' \
        "Exec=$(format_exec "$BOWER_PATH")" \
        'SystemdService=bower-portal.service'
}

print_systemd_unit() {
    printf '%s\n' \
        '[Unit]' \
        'Description=Bower file chooser portal backend' \
        '[Service]' \
        'Type=dbus' \
        'BusName=org.freedesktop.impl.portal.desktop.bower' \
        "ExecStart=$(format_exec "$BOWER_PATH")" \
        '[Install]' \
        'WantedBy=default.target'
}

write_content() {
    local target=$1
    local dir tmp backup
    DID_CHANGE=0
    dir="$(dirname -- "$target")"
    mkdir -p -- "$dir" || die "the script cannot create the directory $dir."
    tmp="$(mktemp "${target}.XXXXXX")" || die "the script cannot create a temporary file for $target."
    if ! cat > "$tmp"; then
        rm -f -- "$tmp"
        die "the script cannot write the content for $target."
    fi
    if [[ -f "$target" ]] && cmp -s -- "$tmp" "$target"; then
        rm -f -- "$tmp"
        return 0
    fi
    if [[ -e "$target" ]]; then
        backup="${target}.bak"
        if [[ ! -e "$backup" ]]; then
            if ! cp -p -- "$target" "$backup"; then
                rm -f -- "$tmp"
                die "the script cannot back up $target."
            fi
        fi
        if ! chmod --reference="$target" "$tmp" 2>/dev/null; then
            :
        fi
    else
        if ! chmod 0644 "$tmp" 2>/dev/null; then
            :
        fi
    fi
    if ! mv -f -- "$tmp" "$target"; then
        rm -f -- "$tmp"
        die "the script cannot replace $target."
    fi
    DID_CHANGE=1
}

write_portal_config() {
    local target=$1
    local tmp backup
    DID_CHANGE=0
    if [[ ! -e "$target" ]]; then
        write_content "$target" <<'EOF'
[preferred]
org.freedesktop.impl.portal.FileChooser=bower;gtk
EOF
        return 0
    fi
    tmp="$(mktemp "${target}.XXXXXX")" || die "the script cannot create a temporary file for $target."
    if ! awk -v key='org.freedesktop.impl.portal.FileChooser=bower;gtk' '
        function is_preferred(line) {
            return line ~ /^[[:space:]]*\[preferred\][[:space:]]*$/
        }
        {
            line = $0
            if (line ~ /^[[:space:]]*\[/) {
                if (in_preferred && !emitted) {
                    print key
                    emitted = 1
                }
                in_preferred = is_preferred(line)
                if (in_preferred) {
                    seen_preferred = 1
                }
                print line
                next
            }
            if (in_preferred && line ~ /^[[:space:]]*org\.freedesktop\.impl\.portal\.FileChooser[[:space:]]*=/) {
                if (!emitted) {
                    print key
                    emitted = 1
                }
                next
            }
            print line
        }
        END {
            if (in_preferred && !emitted) {
                print key
                emitted = 1
            }
            if (!seen_preferred) {
                print "[preferred]"
                print key
            }
        }
    ' "$target" > "$tmp"; then
        rm -f -- "$tmp"
        die "the script cannot edit $target."
    fi
    if cmp -s -- "$tmp" "$target"; then
        rm -f -- "$tmp"
        return 0
    fi
    backup="${target}.bak"
    if [[ ! -e "$backup" ]]; then
        if ! cp -p -- "$target" "$backup"; then
            rm -f -- "$tmp"
            die "the script cannot back up $target."
        fi
    fi
    if ! chmod --reference="$target" "$tmp" 2>/dev/null; then
        :
    fi
    if ! mv -f -- "$tmp" "$target"; then
        rm -f -- "$tmp"
        die "the script cannot replace $target."
    fi
    DID_CHANGE=1
}

has_file_chooser_key() {
    local target=$1
    [[ -f "$target" ]] || return 1
    awk '
        /^[[:space:]]*\[/ {
            in_preferred = ($0 ~ /^[[:space:]]*\[preferred\][[:space:]]*$/)
            next
        }
        in_preferred && /^[[:space:]]*org\.freedesktop\.impl\.portal\.FileChooser[[:space:]]*=[[:space:]]*bower;gtk[[:space:]]*$/ {
            found = 1
        }
        END { exit(found ? 0 : 1) }
    ' "$target"
}

check_content() {
    local label=$1
    local path=$2
    local generator=$3
    if [[ -f "$path" ]] && cmp -s -- "$path" <("$generator"); then
        printf '%s: %s (installed)\n' "$label" "$path"
        return 0
    fi
    printf '%s: %s (not installed)\n' "$label" "$path"
    return 1
}

restart_portal() {
    local action=$1
    if systemctl --user restart xdg-desktop-portal.service; then
        return 0
    fi
    printf 'Error: the unit xdg-desktop-portal.service failed to restart.\n' >&2
    printf 'The files stay in place.\n' >&2
    if [[ "$action" == install ]]; then
        printf 'Rollback: %q --uninstall --no-restart\n' "$SCRIPT_PATH" >&2
    else
        printf 'Rollback: %q --install --no-restart\n' "$SCRIPT_PATH" >&2
    fi
    exit 1
}

run_check() {
    local status=0
    printf 'Bower binary: %s\n' "$BOWER_PATH"
    printf 'Active portal config: %s\n' "$ACTIVE_CONF"
    if ! check_content 'Portal file' "$PORTAL_FILE" print_portal_file; then
        status=1
    fi
    if ! check_content 'D-Bus service' "$DBUS_FILE" print_dbus_service; then
        status=1
    fi
    if ! check_content 'Systemd unit' "$UNIT_FILE" print_systemd_unit; then
        status=1
    fi
    if has_file_chooser_key "$ACTIVE_CONF"; then
        printf 'FileChooser key: %s (set)\n' "$ACTIVE_CONF"
    else
        printf 'FileChooser key: %s (missing)\n' "$ACTIVE_CONF"
        status=1
    fi
    return "$status"
}

run_install() {
    local changed=0
    write_content "$PORTAL_FILE" < <(print_portal_file)
    if [[ $DID_CHANGE -eq 1 ]]; then
        changed=1
        printf 'The script writes %s.\n' "$PORTAL_FILE"
    fi
    write_content "$DBUS_FILE" < <(print_dbus_service)
    if [[ $DID_CHANGE -eq 1 ]]; then
        changed=1
        printf 'The script writes %s.\n' "$DBUS_FILE"
    fi
    write_content "$UNIT_FILE" < <(print_systemd_unit)
    if [[ $DID_CHANGE -eq 1 ]]; then
        changed=1
        printf 'The script writes %s.\n' "$UNIT_FILE"
    fi
    write_portal_config "$ACTIVE_CONF"
    if [[ $DID_CHANGE -eq 1 ]]; then
        changed=1
        printf 'The script edits %s.\n' "$ACTIVE_CONF"
    fi
    if [[ $changed -eq 0 ]]; then
        printf 'The portal files and configuration are already installed.\n'
        return 0
    fi
    if [[ $no_restart -eq 0 ]]; then
        restart_portal install
    fi
    printf 'Rollback: %q --uninstall\n' "$SCRIPT_PATH"
}

remove_or_restore() {
    local target=$1
    local backup="${target}.bak"
    DID_CHANGE=0
    if [[ -e "$backup" ]]; then
        if ! mv -f -- "$backup" "$target"; then
            die "the script cannot restore $target from $backup."
        fi
        DID_CHANGE=1
        printf 'The script restores %s.\n' "$target"
    elif [[ -e "$target" ]]; then
        if ! rm -f -- "$target"; then
            die "the script cannot remove $target."
        fi
        DID_CHANGE=1
        printf 'The script removes %s.\n' "$target"
    fi
}

remove_config_if_created() {
    local target=$1
    local backup="${target}.bak"
    DID_CHANGE=0
    if [[ -e "$backup" ]]; then
        if ! mv -f -- "$backup" "$target"; then
            die "the script cannot restore $target from $backup."
        fi
        DID_CHANGE=1
        printf 'The script restores %s.\n' "$target"
        return 0
    fi
    if [[ -f "$target" ]] && cmp -s -- "$target" <(printf '%s\n' \
        '[preferred]' \
        'org.freedesktop.impl.portal.FileChooser=bower;gtk'); then
        if ! rm -f -- "$target"; then
            die "the script cannot remove $target."
        fi
        DID_CHANGE=1
        printf 'The script removes %s.\n' "$target"
    fi
}

run_uninstall() {
    local changed=0
    local conf
    local -a configs=("$PORTALS_CONF")
    if [[ -n "$DESKTOP_LOWER" ]]; then
        configs+=("$CONFIG_DIR/${DESKTOP_LOWER}-portals.conf")
    fi
    remove_or_restore "$PORTAL_FILE"
    if [[ $DID_CHANGE -eq 1 ]]; then
        changed=1
    fi
    remove_or_restore "$DBUS_FILE"
    if [[ $DID_CHANGE -eq 1 ]]; then
        changed=1
    fi
    remove_or_restore "$UNIT_FILE"
    if [[ $DID_CHANGE -eq 1 ]]; then
        changed=1
    fi
    for conf in "${configs[@]}"; do
        remove_config_if_created "$conf"
        if [[ $DID_CHANGE -eq 1 ]]; then
            changed=1
        fi
    done
    if [[ $changed -eq 0 ]]; then
        printf 'The script finds no portal files to remove.\n'
        return 0
    fi
    if [[ $no_restart -eq 0 ]]; then
        restart_portal uninstall
    fi
    printf 'The script removes the portal files and restores the backups.\n'
}

case "$action" in
    check)
        BOWER_PATH="$(resolve_binary)"
        if run_check; then
            exit 0
        fi
        exit 1
        ;;
    install)
        BOWER_PATH="$(resolve_binary)"
        run_install
        ;;
    uninstall)
        run_uninstall
        ;;
esac
