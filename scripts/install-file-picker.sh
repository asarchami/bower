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
    printf '       %s --route-toolkits [--firefox-profile DIR] [--default-files]\n' "${0##*/}" >&2
}

: "${HOME:?The HOME variable is not set.}"

DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
DESKTOP="${XDG_CURRENT_DESKTOP:-}"
DESKTOP_TOKENS=()
IFS=':' read -ra DESKTOP_PARTS <<< "$DESKTOP"
for desktop_part in "${DESKTOP_PARTS[@]}"; do
    desktop_token="${desktop_part#"${desktop_part%%[![:space:]]*}"}"
    desktop_token="${desktop_token%"${desktop_token##*[![:space:]]}"}"
    if [[ -n "$desktop_token" ]]; then
        DESKTOP_TOKENS+=("${desktop_token,,}")
    fi
done

PORTAL_FILE="$DATA_HOME/xdg-desktop-portal/portals/bower.portal"
DBUS_FILE="$DATA_HOME/dbus-1/services/org.freedesktop.impl.portal.desktop.bower.service"
UNIT_FILE="$CONFIG_HOME/systemd/user/bower-portal.service"
CONFIG_DIR="$CONFIG_HOME/xdg-desktop-portal"
PORTALS_CONF="$CONFIG_DIR/portals.conf"
MIMEAPPS_FILE="$CONFIG_HOME/mimeapps.list"
TOOLKIT_ENV_FILE="$CONFIG_HOME/environment.d/bower-portals.conf"
ACTIVE_CONF="$PORTALS_CONF"
for desktop_token in "${DESKTOP_TOKENS[@]}"; do
    if [[ -f "$CONFIG_DIR/${desktop_token}-portals.conf" ]]; then
        ACTIVE_CONF="$CONFIG_DIR/${desktop_token}-portals.conf"
        break
    fi
done

action=''
no_restart=0
route_toolkits=0
default_files=0
firefox_profile=''
while [[ $# -gt 0 ]]; do
    case "$1" in
        --check|--install|--uninstall)
            if [[ -n "$action" ]]; then
                printf 'Error: the script accepts one action flag.\n' >&2
                usage
                exit 1
            fi
            action="${1#--}"
            shift
            ;;
        --no-restart)
            no_restart=1
            shift
            ;;
        --route-toolkits)
            route_toolkits=1
            shift
            ;;
        --default-files)
            default_files=1
            shift
            ;;
        --firefox-profile)
            if [[ $# -lt 2 || -z "$2" || "$2" == --* ]]; then
                printf 'Error: --firefox-profile needs a directory.\n' >&2
                usage
                exit 1
            fi
            firefox_profile=$2
            shift 2
            ;;
        --firefox-profile=*)
            firefox_profile=${1#*=}
            if [[ -z "$firefox_profile" ]]; then
                printf 'Error: --firefox-profile needs a directory.\n' >&2
                usage
                exit 1
            fi
            shift
            ;;
        *)
            printf 'Error: the script does not know the argument %s.\n' "$1" >&2
            usage
            exit 1
            ;;
    esac
done

if [[ -z "$action" ]]; then
    if [[ $route_toolkits -eq 1 || $default_files -eq 1 || -n "$firefox_profile" ]]; then
        action='helpers'
    else
        printf 'Error: the script needs one of --check, --install, or --uninstall.\n' >&2
        usage
        exit 1
    fi
fi

if [[ "$action" == check ]]; then
    if [[ $route_toolkits -eq 1 || $default_files -eq 1 || -n "$firefox_profile" ]]; then
        printf 'Error: --check accepts no helper flags.\n' >&2
        usage
        exit 1
    fi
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
        'PartOf=graphical-session.target' \
        'After=graphical-session.target' \
        '[Service]' \
        'Type=dbus' \
        'BusName=org.freedesktop.impl.portal.desktop.bower' \
        "ExecStart=$(format_exec "$BOWER_PATH")" \
        '[Install]' \
        'WantedBy=graphical-session.target'
}

print_portal_config() {
    printf '%s\n' \
        '[preferred]' \
        'org.freedesktop.impl.portal.FileChooser=bower;gtk'
}

print_toolkit_env() {
    printf '%s\n' \
        '# Bower file chooser portal environment routes (R-231, D-228).' \
        'GTK_USE_PORTAL=1' \
        'GDK_DEBUG=portals' \
        'QT_QPA_PLATFORMTHEME=xdgdesktopportal'
}

print_mimeapps_file() {
    printf '%s\n' \
        '[Default Applications]' \
        'inode/directory=org.bower.Bower.desktop'
}

print_firefox_user_js() {
    printf '%s\n' \
        '// Bower file picker portal preference (R-231, D-228).' \
        'user_pref("widget.use-xdg-desktop-portal.file-picker", 1);'
}

prepare_replace() {
    local target=$1
    local tmp=$2
    if [[ -f "$target" ]] && cmp -s -- "$tmp" "$target"; then
        rm -f -- "$tmp"
        return 1
    fi
    if [[ -e "$target" ]]; then
        if [[ ! -e "${target}.bak" ]] && ! cp -p -- "$target" "${target}.bak"; then
            rm -f -- "$tmp"
            return 2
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
        return 2
    fi
    return 0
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
    local rc=0
    prepare_replace "$target" "$tmp" || rc=$?
    if [[ $rc -eq 2 ]]; then
        die "the script cannot replace $target."
    fi
    if [[ $rc -eq 0 ]]; then
        DID_CHANGE=1
    fi
}

PORTAL_CONFIG_AWK='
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
    '
MIMEAPPS_AWK='
        function is_default(line) {
            return line ~ /^[[:space:]]*\[Default Applications\][[:space:]]*$/
        }
        {
            line = $0
            if (line ~ /^[[:space:]]*\[/) {
                if (in_default && !emitted) {
                    print key
                    emitted = 1
                }
                in_default = is_default(line)
                if (in_default) {
                    seen_default = 1
                }
                print line
                next
            }
            if (in_default && line ~ /^[[:space:]]*inode\/directory[[:space:]]*=/) {
                if (!emitted) {
                    print key
                    emitted = 1
                }
                next
            }
            print line
        }
        END {
            if (in_default && !emitted) {
                print key
                emitted = 1
            }
            if (!seen_default) {
                print "[Default Applications]"
                print key
            }
        }
    '
FIREFOX_AWK='
        {
            line = $0
            if (line ~ /^[[:space:]]*user_pref[[:space:]]*\([[:space:]]*"widget\.use-xdg-desktop-portal\.file-picker"/) {
                if (!emitted) {
                    print key
                    emitted = 1
                }
                next
            }
            print line
        }
        END {
            if (!emitted) {
                print key
            }
        }
    '

edit_file_with_key() {
    local target=$1
    local key=$2
    local program=$3
    local tmp
    local rc=0
    tmp="$(mktemp "${target}.XXXXXX")" || return 2
    if ! awk -v key="$key" "$program" "$target" > "$tmp"; then
        rm -f -- "$tmp"
        return 2
    fi
    prepare_replace "$target" "$tmp" || rc=$?
    return "$rc"
}

fail_die() {
    die "$2"
}

edit_managed_file() {
    local target=$1
    local key=$2
    local program=$3
    local failure=$4
    local rc=0
    edit_file_with_key "$target" "$key" "$program" || rc=$?
    if [[ $rc -eq 2 ]]; then
        "$failure" "$target" "the script cannot edit $target."
    fi
    if [[ $rc -eq 0 ]]; then
        DID_CHANGE=1
    fi
}

write_portal_config() {
    local target=$1
    DID_CHANGE=0
    if [[ ! -e "$target" ]]; then
        write_content "$target" <<'EOF'
[preferred]
org.freedesktop.impl.portal.FileChooser=bower;gtk
EOF
        return 0
    fi
    edit_managed_file "$target" 'org.freedesktop.impl.portal.FileChooser=bower;gtk' "$PORTAL_CONFIG_AWK" fail_die
}

fail_mime_edit() {
    local target=$1
    local reason=$2
    printf 'Error: %s: %s. The old entry stays.\n' "$reason" "$target" >&2
    printf 'Reversal: %q --uninstall --no-restart\n' "$SCRIPT_PATH" >&2
    exit 1
}

write_mimeapps_conf() {
    local target=$1
    local dir
    DID_CHANGE=0
    dir="$(dirname -- "$target")"
    if [[ ! -d "$dir" ]] && ! mkdir -p -- "$dir"; then
        fail_mime_edit "$target" "the script cannot create the directory $dir"
    fi
    if [[ ! -e "$target" ]]; then
        write_content "$target" < <(print_mimeapps_file)
        return 0
    fi
    if [[ ! -f "$target" ]]; then
        fail_mime_edit "$target" "the target is not a regular file"
    fi
    edit_managed_file "$target" 'inode/directory=org.bower.Bower.desktop' "$MIMEAPPS_AWK" fail_mime_edit
}

write_firefox_user_js() {
    local profile=$1
    local target="$profile/user.js"
    DID_CHANGE=0
    if [[ ! -e "$target" ]]; then
        write_content "$target" < <(print_firefox_user_js)
        return 0
    fi
    if [[ ! -f "$target" ]]; then
        die "the script cannot edit $target because it is not a regular file."
    fi
    edit_managed_file "$target" 'user_pref("widget.use-xdg-desktop-portal.file-picker", 1);' "$FIREFOX_AWK" fail_die
}

print_firefox_steps() {
    printf '%s\n' \
        'Firefox file picker route:' \
        '1. Open about:config in Firefox.' \
        '2. Accept the risk warning.' \
        '3. Search for widget.use-xdg-desktop-portal.file-picker.' \
        '4. Set the value to 1.' \
        'Or use --firefox-profile DIR to write user.js for one profile.'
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
    local failed=''
    if [[ "$action" == install ]]; then
        if ! systemctl --user daemon-reload; then
            failed='the systemd user manager reload'
        elif ! systemctl --user reenable bower-portal.service; then
            failed='the unit bower-portal.service reenable'
        elif ! systemctl --user restart bower-portal.service; then
            failed='the unit bower-portal.service restart'
        fi
    else
        if ! systemctl --user daemon-reload; then
            failed='the systemd user manager reload'
        fi
    fi
    if [[ -z "$failed" ]] \
        && ! systemctl --user restart xdg-desktop-portal.service; then
        failed='the unit xdg-desktop-portal.service restart'
    fi
    if [[ -z "$failed" ]]; then
        return 0
    fi
    printf 'Error: %s failed.\n' "$failed" >&2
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

apply_route_toolkits() {
    write_content "$TOOLKIT_ENV_FILE" < <(print_toolkit_env)
    if [[ $DID_CHANGE -eq 1 ]]; then
        printf 'The script writes %s.\n' "$TOOLKIT_ENV_FILE"
        printf 'Reversal: %q --uninstall --no-restart\n' "$SCRIPT_PATH"
        HELPER_CHANGED=1
    else
        printf 'The toolkit environment file %s is up to date.\n' "$TOOLKIT_ENV_FILE"
    fi
    print_firefox_steps
}

apply_firefox_profile() {
    local profile=$1
    if [[ ! -d "$profile" ]]; then
        printf 'Firefox profile %s is not a directory. The script writes no file.\n' "$profile"
        print_firefox_steps
        return 0
    fi
    write_firefox_user_js "$profile"
    if [[ $DID_CHANGE -eq 1 ]]; then
        printf 'The script writes %s.\n' "$profile/user.js"
        printf 'Reversal: %q --uninstall --firefox-profile %q --no-restart\n' "$SCRIPT_PATH" "$profile"
        HELPER_CHANGED=1
    else
        printf 'The Firefox preference in %s is already set.\n' "$profile/user.js"
    fi
}

apply_default_files() {
    write_mimeapps_conf "$MIMEAPPS_FILE"
    if [[ $DID_CHANGE -eq 1 ]]; then
        printf 'The script edits %s.\n' "$MIMEAPPS_FILE"
        printf 'Reversal: %q --uninstall --no-restart\n' "$SCRIPT_PATH"
        HELPER_CHANGED=1
    else
        printf 'The default directory handler in %s is already set.\n' "$MIMEAPPS_FILE"
    fi
}

run_helpers() {
    HELPER_CHANGED=0
    if [[ $route_toolkits -eq 1 ]]; then
        apply_route_toolkits
    fi
    if [[ -n "$firefox_profile" ]]; then
        apply_firefox_profile "$firefox_profile"
    fi
    if [[ $default_files -eq 1 ]]; then
        apply_default_files
    fi
}

write_managed() {
    local target=$1
    local generator=$2
    local verb=$3
    write_content "$target" < <("$generator")
    if [[ $DID_CHANGE -eq 1 ]]; then
        printf 'The script %s %s.\n' "$verb" "$target"
        return 0
    fi
    return 1
}

run_install() {
    local core_changed=0
    HELPER_CHANGED=0
    if write_managed "$PORTAL_FILE" print_portal_file writes; then
        core_changed=1
    fi
    if write_managed "$DBUS_FILE" print_dbus_service writes; then
        core_changed=1
    fi
    if write_managed "$UNIT_FILE" print_systemd_unit writes; then
        core_changed=1
    fi
    write_portal_config "$ACTIVE_CONF"
    if [[ $DID_CHANGE -eq 1 ]]; then
        core_changed=1
        printf 'The script edits %s.\n' "$ACTIVE_CONF"
    fi
    if [[ $route_toolkits -eq 1 || -n "$firefox_profile" || $default_files -eq 1 ]]; then
        run_helpers
    fi
    if [[ $core_changed -eq 0 && $HELPER_CHANGED -eq 0 ]]; then
        printf 'The portal files and configuration are already installed.\n'
        return 0
    fi
    if [[ $core_changed -eq 1 && $no_restart -eq 0 ]]; then
        restart_portal install
    fi
    if [[ $core_changed -eq 1 ]]; then
        printf 'Rollback: %q --uninstall\n' "$SCRIPT_PATH"
    fi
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

restore_backup_or_remove_generated() {
    local target=$1
    local generator=$2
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
    if [[ -f "$target" ]] && cmp -s -- "$target" <("$generator"); then
        if ! rm -f -- "$target"; then
            die "the script cannot remove $target."
        fi
        DID_CHANGE=1
        printf 'The script removes %s.\n' "$target"
    fi
}

uninstall_entry() {
    local kind=$1
    local target=$2
    local generator=$3
    if [[ "$kind" == file ]]; then
        remove_or_restore "$target"
    else
        restore_backup_or_remove_generated "$target" "$generator"
    fi
    [[ $DID_CHANGE -eq 1 ]]
}

UNINSTALL_CONFIGS=()

collect_uninstall_configs() {
    UNINSTALL_CONFIGS=("$PORTALS_CONF")
    local desktop_token conf target exists
    for desktop_token in "${DESKTOP_TOKENS[@]}"; do
        conf="$CONFIG_DIR/${desktop_token}-portals.conf"
        exists=0
        for target in "${UNINSTALL_CONFIGS[@]}"; do
            if [[ "$target" == "$conf" ]]; then
                exists=1
            fi
        done
        if [[ $exists -eq 0 ]]; then
            UNINSTALL_CONFIGS+=("$conf")
        fi
    done
}

uninstall_core_entries() {
    local changed=0 target
    for target in "$PORTAL_FILE" "$DBUS_FILE" "$UNIT_FILE"; do
        if uninstall_entry file "$target" ""; then
            changed=1
        fi
    done
    for target in "${UNINSTALL_CONFIGS[@]}"; do
        if uninstall_entry config "$target" print_portal_config; then
            changed=1
        fi
    done
    [[ $changed -eq 1 ]]
}

uninstall_helper_entries() {
    local changed=0
    if uninstall_entry config "$TOOLKIT_ENV_FILE" print_toolkit_env; then
        changed=1
    fi
    if uninstall_entry config "$MIMEAPPS_FILE" print_mimeapps_file; then
        changed=1
    fi
    if [[ -n "$firefox_profile" ]]; then
        if uninstall_entry config "$firefox_profile/user.js" print_firefox_user_js; then
            changed=1
        fi
    fi
    [[ $changed -eq 1 ]]
}

run_uninstall() {
    local core_changed=0
    local helper_changed=0
    collect_uninstall_configs
    if [[ $no_restart -eq 0 && -e "$UNIT_FILE" ]]; then
        systemctl --user disable --now bower-portal.service >/dev/null 2>&1 || true
    fi
    if uninstall_core_entries; then
        core_changed=1
    fi
    if uninstall_helper_entries; then
        helper_changed=1
    fi
    if [[ $core_changed -eq 0 && $helper_changed -eq 0 ]]; then
        printf 'The script finds no portal files to remove.\n'
        return 0
    fi
    if [[ $core_changed -eq 1 && $no_restart -eq 0 ]]; then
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
    helpers)
        run_helpers
        ;;
    install)
        BOWER_PATH="$(resolve_binary)"
        run_install
        ;;
    uninstall)
        run_uninstall
        ;;
esac
