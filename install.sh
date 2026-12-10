#!/usr/bin/env bash
# Copy the Bower desktop entry to $XDG_DATA_HOME/applications/ (R-51, C-5, C-9).
# The script holds one target and asks one question.

set -euo pipefail

: "${HOME:?The HOME variable is not set.}"

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
SOURCE="$SCRIPT_DIR/assets/org.bower.Bower.desktop"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
TARGET="$DATA_HOME/applications/org.bower.Bower.desktop"

check_entry() {
    if ! command -v desktop-file-validate >/dev/null 2>&1; then
        printf 'Error: the desktop-file-validate program is not installed.\n' >&2
        printf 'Install the desktop-file-utils package first.\n' >&2
        exit 1
    fi
    desktop-file-validate "$SOURCE"
}

case "${1:-}" in
    --check)
        check_entry
        printf 'The desktop entry %s passes the check.\n' "$SOURCE"
        exit 0
        ;;
    "")
        ;;
    *)
        printf 'Error: the script does not know the argument %s.\n' "$1" >&2
        printf 'Usage: %s [--check]\n' "${0##*/}" >&2
        exit 1
        ;;
esac

printf 'The script copies %s to %s. Continue? [y/N] ' "$SOURCE" "$TARGET"
answer=''
read -r answer || answer=''
if [[ "${answer,,}" != "y" && "${answer,,}" != "yes" ]]; then
    printf 'The script copies no file.\n'
    exit 0
fi

mkdir -p -- "$(dirname -- "$TARGET")"
cp -- "$SOURCE" "$TARGET"
printf 'The script copies the desktop entry to %s.\n' "$TARGET"
