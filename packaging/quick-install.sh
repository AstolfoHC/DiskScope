#!/bin/sh
# DiskScope one-command installer.
#
# Detects the distribution package manager, shows the exact dependency
# commands, asks for confirmation, builds DiskScope and installs it.
# It only touches disks through read-only SMART commands at runtime.
set -eu

PREFIX=/usr/local
ASSUME_YES=0
DRY_RUN=0
WITH_DEPS=1
CLEAN=0
REMOVE_SOURCE=0

usage() {
    cat <<'EOF'
Usage: packaging/quick-install.sh [OPTIONS]

  --prefix DIR    installation prefix (default: /usr/local)
  --no-deps       do not install distribution packages
  --clean         remove build artifacts (target/) after installation
  --remove-source remove the cloned source directory after installation
                  (a new clone will be required for updates)
  --dry-run       print every command without executing it
  -y, --yes       do not ask for confirmation
  -h, --help      show this help

Examples:
  ./packaging/quick-install.sh
  ./packaging/quick-install.sh --prefix "$HOME/.local"
  ./packaging/quick-install.sh --dry-run

Supported package managers: pacman, apt-get, dnf, zypper, apk, emerge.
EOF
}

while [ $# -gt 0 ]; do
    case "$1" in
        --prefix)
            [ $# -ge 2 ] || { echo "quick-install.sh: --prefix requires a value" >&2; exit 2; }
            PREFIX=$2
            shift 2
            ;;
        --no-deps)
            WITH_DEPS=0
            shift
            ;;
        --clean)
            CLEAN=1
            shift
            ;;
        --remove-source)
            REMOVE_SOURCE=1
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
            echo "quick-install.sh: unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

if [ "$REMOVE_SOURCE" -eq 1 ]; then
    case "$ROOT" in
        ""|"/")
            echo "quick-install.sh: refusing to remove '$ROOT'" >&2
            exit 1
            ;;
    esac
    if [ ! -f "$ROOT/Cargo.toml" ]; then
        echo "quick-install.sh: '$ROOT' does not look like the DiskScope checkout; refusing to remove it" >&2
        exit 1
    fi
    if [ -d "$ROOT/.git" ]; then
        dirty=$(git -C "$ROOT" status --porcelain 2>/dev/null || true)
        if [ -n "$dirty" ]; then
            echo "quick-install.sh: uncommitted changes in $ROOT; commit/stash them or remove the directory manually" >&2
            exit 1
        fi
    fi
fi

if [ "$(id -u)" -eq 0 ]; then
    SUDO=""
elif command -v sudo >/dev/null 2>&1; then
    SUDO=sudo
else
    SUDO=""
fi
SUDO_LABEL=${SUDO:+$SUDO }
export SUDO_LABEL

say() {
    printf '%s\n' "$*"
}

run() {
    if [ "$DRY_RUN" -eq 1 ]; then
        printf '+ %s\n' "$*"
    else
        "$@"
    fi
}

run_root() {
    if [ "$DRY_RUN" -eq 1 ]; then
        printf '+ %s%s\n' "$SUDO_LABEL" "$*"
        return 0
    fi
    if [ -n "$SUDO" ]; then
        "$SUDO" "$@"
    else
        "$@"
    fi
}

confirm() {
    if [ "$ASSUME_YES" -eq 1 ] || [ "$DRY_RUN" -eq 1 ]; then
        return 0
    fi
    if [ -t 0 ]; then
        printf '%s [y/N] ' "$1"
        read -r answer
        case "$answer" in
            y|Y|yes|YES) return 0 ;;
            *) say "Aborted."; exit 1 ;;
        esac
    fi
    say "Non-interactive session: re-run with --yes to proceed." >&2
    exit 1
}

detect_pm() {
    for pm in pacman apt-get dnf zypper apk emerge; do
        if command -v "$pm" >/dev/null 2>&1; then
            printf '%s\n' "$pm"
            return 0
        fi
    done
    return 1
}

# What is missing?
need_build=0
command -v cargo >/dev/null 2>&1 || need_build=1
if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1; then
    need_build=1
fi
if command -v pkg-config >/dev/null 2>&1; then
    pkg-config --exists sqlite3 >/dev/null 2>&1 || need_build=1
elif [ ! -f /usr/include/sqlite3.h ] && [ ! -f /usr/local/include/sqlite3.h ]; then
    need_build=1
fi
need_smart=0
command -v smartctl >/dev/null 2>&1 || need_smart=1

if [ "$REMOVE_SOURCE" -eq 1 ]; then
    confirm "Remove the source checkout $ROOT after installation?"
fi

if [ "$WITH_DEPS" -eq 1 ] && { [ "$need_build" -eq 1 ] || [ "$need_smart" -eq 1 ]; }; then
    if pm=$(detect_pm); then
        pkgs=""
        case "$pm" in
            pacman)
                pkgs="rust sqlite"
                [ "$need_smart" -eq 1 ] && pkgs="$pkgs smartmontools"
                ;;
            apt-get)
                pkgs="cargo rustc libsqlite3-dev pkg-config build-essential"
                [ "$need_smart" -eq 1 ] && pkgs="$pkgs smartmontools"
                ;;
            dnf)
                pkgs="cargo rust sqlite-devel pkgconf-pkg-config gcc"
                [ "$need_smart" -eq 1 ] && pkgs="$pkgs smartmontools"
                ;;
            zypper)
                pkgs="cargo rust sqlite3-devel pkg-config gcc"
                [ "$need_smart" -eq 1 ] && pkgs="$pkgs smartmontools"
                ;;
            apk)
                pkgs="cargo rust sqlite-dev pkgconf gcc musl-dev"
                [ "$need_smart" -eq 1 ] && pkgs="$pkgs smartmontools"
                ;;
            emerge)
                pkgs="dev-lang/rust dev-db/sqlite"
                [ "$need_smart" -eq 1 ] && pkgs="$pkgs sys-apps/smartmontools"
                ;;
        esac
        say "Package manager: $pm"
        say "Packages needed: $pkgs"
        confirm "Install these packages with $pm?"
        case "$pm" in
            pacman)
                run_root pacman -S --needed --noconfirm $pkgs
                ;;
            apt-get)
                run_root apt-get update
                run_root apt-get install -y $pkgs
                ;;
            dnf)
                run_root dnf install -y $pkgs
                ;;
            zypper)
                run_root zypper --non-interactive install $pkgs
                ;;
            apk)
                run_root apk add $pkgs
                ;;
            emerge)
                run_root emerge --ask=n $pkgs
                ;;
        esac
    else
        say "warning: unsupported package manager." >&2
        say "Install Rust, SQLite development headers and smartmontools manually, then re-run with --no-deps." >&2
    fi
else
    say "Build/runtime dependencies already available."
fi

if [ "$DRY_RUN" -eq 0 ] && ! command -v cargo >/dev/null 2>&1; then
    say "cargo is still missing. Install a Rust toolchain first (or fix the package step)." >&2
    exit 1
fi

say "Building DiskScope (release)..."
run cargo build --release --locked

if [ "$DRY_RUN" -eq 0 ] && [ ! -x target/release/diskscope ]; then
    say "Build did not produce target/release/diskscope." >&2
    exit 1
fi

# Decide whether the install step needs root.
needs_root=0
if [ "$(id -u)" -ne 0 ]; then
    if [ -e "$PREFIX" ]; then
        [ -w "$PREFIX" ] || needs_root=1
    else
        [ -w "$(dirname "$PREFIX")" ] || needs_root=1
    fi
fi

if [ "$needs_root" -eq 1 ]; then
    if [ -z "$SUDO" ] && [ "$DRY_RUN" -eq 0 ]; then
        say "No write access to $PREFIX and sudo is unavailable." >&2
        say "Use --prefix \"\$HOME/.local\" or run as root." >&2
        exit 1
    fi
    say "Installing to $PREFIX (elevated privileges)..."
    if [ "$DRY_RUN" -eq 1 ]; then
        printf '+ %spackaging/install.sh --prefix %s --no-build\n' "$SUDO_LABEL" "$PREFIX"
    else
        "$SUDO" packaging/install.sh --prefix "$PREFIX" --no-build
    fi
else
    run packaging/install.sh --prefix "$PREFIX" --no-build
fi

if [ "$CLEAN" -eq 1 ] && [ "$REMOVE_SOURCE" -eq 0 ]; then
    say "Cleaning build artifacts (cargo clean)..."
    run cargo clean
fi

if [ "$DRY_RUN" -eq 1 ]; then
    if [ "$REMOVE_SOURCE" -eq 1 ]; then
        printf '+ rm -rf -- %s\n' "$ROOT"
    fi
    say "Dry run complete: nothing was changed."
else
    say "Done. Try: diskscope --list"
    if [ "$REMOVE_SOURCE" -eq 1 ]; then
        say "Removing source checkout in the background: $ROOT"
        cd /
        ( sleep 2; rm -rf -- "$ROOT" ) >/dev/null 2>&1 &
    fi
fi
