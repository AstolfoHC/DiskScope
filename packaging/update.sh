#!/bin/sh
# Update DiskScope: fast-forward the checkout, remove the previous install,
# then reinstall. Configuration and history are preserved.
set -eu

PREFIX=/usr/local
ASSUME_YES=0
DRY_RUN=0
NO_DEPS=0
NO_PULL=0
CLEAN=0

usage() {
    cat <<'EOF'
Usage: packaging/update.sh [OPTIONS]

  --prefix DIR    installation prefix used at install time (default: /usr/local)
  --no-deps       do not install distribution packages
  --no-pull       skip "git pull" (update from the current checkout)
  --clean         remove build artifacts (target/) after reinstallation
  --dry-run       print every command without executing it
  -y, --yes       do not ask for confirmation
  -h, --help      show this help

The previous installation is removed without --purge: configuration
(~/.config/diskscope) and history (~/.local/share/diskscope) are kept.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || { echo "update.sh: --prefix requires a value" >&2; exit 2; }
            PREFIX=$2
            shift 2
            ;;
        --no-deps)
            NO_DEPS=1
            shift
            ;;
        --no-pull)
            NO_PULL=1
            shift
            ;;
        --clean)
            CLEAN=1
            shift
            ;;
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        -y|--yes)
            ASSUME_YES=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "update.sh: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

if [ "$NO_PULL" -eq 0 ]; then
    if [ -d .git ]; then
        if [ "$DRY_RUN" -eq 1 ]; then
            printf '+ git pull --ff-only\n'
        else
            if [ -n "$(git status --porcelain 2>/dev/null || true)" ]; then
                echo "update.sh: local changes detected. Commit/stash them or use --no-pull." >&2
                exit 1
            fi
            echo "Updating sources (git pull --ff-only)..."
            git pull --ff-only
        fi
    else
        echo "update.sh: not a git checkout, skipping pull (use --no-pull to silence)" >&2
    fi
fi

if [ "$(id -u)" -eq 0 ]; then
    SUDO=""
elif command -v sudo >/dev/null 2>&1; then
    SUDO=sudo
else
    SUDO=""
fi

# Does removing/installing under PREFIX require root?
needs_root=0
if [ "$(id -u)" -ne 0 ]; then
    if [ -e "$PREFIX" ]; then
        [ -w "$PREFIX" ] || needs_root=1
    else
        [ -w "$(dirname "$PREFIX")" ] || needs_root=1
    fi
fi

echo "Removing the previous installation (config and history are kept)..."
if [ "$DRY_RUN" -eq 1 ]; then
    if [ "$needs_root" -eq 1 ]; then
        printf '+ %spackaging/uninstall.sh --prefix %s\n' "${SUDO:+$SUDO }" "$PREFIX"
    else
        printf '+ packaging/uninstall.sh --prefix %s\n' "$PREFIX"
    fi
elif [ "$needs_root" -eq 1 ]; then
    if [ -z "$SUDO" ]; then
        echo "update.sh: no write access to $PREFIX and sudo unavailable." >&2
        echo "Use --prefix \"\$HOME/.local\" or run as root." >&2
        exit 1
    fi
    "$SUDO" packaging/uninstall.sh --prefix "$PREFIX"
else
    packaging/uninstall.sh --prefix "$PREFIX"
fi

# Reinstall (quick-install handles dependencies and root escalation).
set -- --prefix "$PREFIX"
if [ "$NO_DEPS" -eq 1 ]; then
    set -- "$@" --no-deps
fi
if [ "$ASSUME_YES" -eq 1 ]; then
    set -- "$@" --yes
fi
if [ "$CLEAN" -eq 1 ]; then
    set -- "$@" --clean
fi
if [ "$DRY_RUN" -eq 1 ]; then
    set -- "$@" --dry-run
fi
exec packaging/quick-install.sh "$@"
