#!/usr/bin/env bash
# Build the release binary and link it into a PATH directory.
#
# The link points at `target/release/bower`, so one rebuild updates the command
# and no copy drifts. Run this script again after a pull (D-58).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET="${BOWER_BIN_DIR:-$HOME/.local/bin}"
BINARY="$ROOT/target/release/bower"

if ! command -v cargo >/dev/null 2>&1; then
    echo "Error: cargo is not installed." >&2
    exit 1
fi

echo "Build the release binary."
cargo build --release --manifest-path "$ROOT/Cargo.toml" -p bower

mkdir -p "$TARGET"
ln -sfn "$BINARY" "$TARGET/bower"
echo "Link $TARGET/bower to $BINARY."

case ":$PATH:" in
    *":$TARGET:"*) ;;
    *) echo "Note: $TARGET is not on PATH. Add it to your shell profile." ;;
esac

echo "The command answers:"
"$TARGET/bower" --version

echo "A running window keeps its old code. Close every bower window before the next start."
