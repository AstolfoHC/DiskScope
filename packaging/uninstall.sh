#!/bin/sh
# Remove files installed by packaging/install.sh.
# User data is kept unless --purge is given.
set -eu

PREFIX=/usr/local
DESTDIR=
PURGE=0

usage() {
    cat <<'EOF'
Usage: packaging/uninstall.sh [--prefix DIR] [--destdir DIR] [--purge]

  --prefix DIR   installation prefix used at install time (default: /usr/local)
  --destdir DIR   staging directory
  --purge         also delete configuration and history database
  -h, --help      show this help

Configuration: ${XDG_CONFIG_HOME:-~/.config}/diskscope
History:       ${XDG_DATA_HOME:-~/.local/share}/diskscope
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || { echo "uninstall.sh: --prefix requires a value" >&2; exit 2; }
            PREFIX=$2; shift 2 ;;
        --destdir)
            [ $# -ge 2 ] || { echo "uninstall.sh: --destdir requires a value" >&2; exit 2; }
            DESTDIR=$2; shift 2 ;;
        --purge) PURGE=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "uninstall.sh: unknown argument: $1" >&2; usage >&2; exit 2 ;;
    esac
done

rm -f "$DESTDIR$PREFIX/bin/diskscope"
rm -f "$DESTDIR$PREFIX/share/man/man1/diskscope.1"
rm -rf "$DESTDIR$PREFIX/share/doc/diskscope"
rmdir "$DESTDIR$PREFIX/bin" 2>/dev/null || true
rmdir "$DESTDIR$PREFIX/share/man/man1" 2>/dev/null || true

echo "DiskScope binary and documentation removed."

if [ "$PURGE" = 1 ]; then
    CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/diskscope"
    DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/diskscope"
    rm -rf "$CONFIG_DIR" "$DATA_DIR"
    echo "Purged configuration ($CONFIG_DIR) and history ($DATA_DIR)."
else
    echo "Configuration and history kept. Use --purge to delete them."
fi
