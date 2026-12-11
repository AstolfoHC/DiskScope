#!/bin/sh
# Build and install DiskScope from source.
# Never invokes sudo: run it as root or with a writable --prefix.
set -eu

PREFIX=/usr/local
DESTDIR=
CARGO=${CARGO:-cargo}
NO_BUILD=0

usage() {
    cat <<'EOF'
Usage: packaging/install.sh [--prefix DIR] [--destdir DIR] [--no-build]

  --prefix DIR   installation prefix (default: /usr/local)
  --destdir DIR   staging directory for package builds
  --no-build      install an already built target/release/diskscope
  -h, --help      show this help

Environment:
  CARGO           cargo executable to use (default: cargo)

Runtime dependencies (optional, detected at runtime):
  smartmontools   SMART data for SATA/SAS/USB disks
  nvme-cli        NVMe fallback when smartmontools is absent
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || { echo "install.sh: --prefix requires a value" >&2; exit 2; }
            PREFIX=$2
            shift 2
            ;;
        --destdir)
            [ $# -ge 2 ] || { echo "install.sh: --destdir requires a value" >&2; exit 2; }
            DESTDIR=$2
            shift 2
            ;;
        --no-build)
            NO_BUILD=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "install.sh: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

if [ "$NO_BUILD" -eq 0 ]; then
    if ! command -v "$CARGO" >/dev/null 2>&1; then
        echo "install.sh: cargo not found; install a Rust toolchain first" >&2
        exit 1
    fi
fi

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

if [ "$NO_BUILD" -eq 0 ]; then
    echo "Building DiskScope (release)..."
    "$CARGO" build --release --locked
else
    echo "Using prebuilt target/release/diskscope (--no-build)."
fi

if [ ! -x target/release/diskscope ]; then
    echo "install.sh: target/release/diskscope is missing; build it first" >&2
    exit 1
fi

BINDIR="$DESTDIR$PREFIX/bin"
MANDIR="$DESTDIR$PREFIX/share/man/man1"
DOCDIR="$DESTDIR$PREFIX/share/doc/diskscope"

install -d "$BINDIR" "$MANDIR" "$DOCDIR"
install -m755 target/release/diskscope "$BINDIR/diskscope"
install -m644 packaging/diskscope.1 "$MANDIR/diskscope.1"
install -m644 README.md "$DOCDIR/README.md"

echo "Installed $BINDIR/diskscope"
echo "Man page: $MANDIR/diskscope.1"
echo "Optional runtime dependencies: smartmontools, nvme-cli"
