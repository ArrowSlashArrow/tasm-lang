#!/usr/bin/env bash
# Builds TASM from this repository and installs it for development (see developer_setup.md).
#
# 1. Builds tasmc (rtasm/) and tasm-lsp (tasm-lsp/) in release mode.
# 2. Copies both binaries and stdlib/ into the TASM folder and adds that folder to PATH.
# 3. Builds the VS Code extension (vscode-ext/) and installs it with the `code` CLI.
#
# This overwrites any release installed with linux.sh, since both use the same folder.

set -euo pipefail

DEFAULT_DIR="$HOME/.local/bin/tasm"
TASMDIR="$DEFAULT_DIR"
SKIP_EXTENSION=false
ASSUME_YES=false

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

HELP=$(cat <<EOF
Usage: install/developer-setup.sh [options]

Builds TASM from this repository and installs it for development.

Options:
  --dir DIR          TASM folder (default: $DEFAULT_DIR,
                     which is also where tasmc looks for the stdlib)
  --skip-extension   don't build or install the VS Code extension
  -y, --yes          don't ask before replacing an existing installation
  -h, --help         show this help
EOF
)

step() { echo -e "\n\033[36m==> $1\033[0m"; }
warn() { echo -e "\033[33m$1\033[0m"; }
die()  { echo -e "\033[31mError: $1\033[0m" >&2; exit 1; }
has()  { command -v "$1" >/dev/null 2>&1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --dir)
            [ $# -ge 2 ] || die "--dir needs a value"
            TASMDIR="$2"
            shift 2
            ;;
        --skip-extension) SKIP_EXTENSION=true; shift ;;
        -y|--yes)         ASSUME_YES=true; shift ;;
        -h|--help)        echo "$HELP"; exit 0 ;;
        *)                die "unknown option $1 (see --help)" ;;
    esac
done
TASMDIR="${TASMDIR%/}"

case "${OSTYPE:-}" in
    msys*|cygwin*|win32*) die "on Windows, use install/developer-setup.ps1 instead." ;;
esac

release_build() {
    step "Building $1 (cargo build --release)"
    if ! (cd "$REPO/$1" && cargo build --release); then
        die "cargo build failed in $1/. Commits on the dev branch may not compile; try another commit. Nothing was installed."
    fi
}

# --- checks, before anything is built or changed ---
has cargo || die "cargo was not found. Install Rust from https://rustup.rs and try again."

if [ -f "$TASMDIR/tasmc" ] && ! $ASSUME_YES; then
    warn "An installation of tasm already exists in $TASMDIR"
    "$TASMDIR/tasmc" --version 2>/dev/null || true
    read -rp "> Replace it with a build of this repository? (y/n): " confirm
    if [ "$confirm" != "y" ]; then
        echo "Aborted. Nothing was changed."
        exit 0
    fi
fi

# --- 1. build ---
release_build rtasm
release_build tasm-lsp

# --- 2. install binaries and stdlib ---
step "Installing to $TASMDIR"
mkdir -p "$TASMDIR" || die "unable to create $TASMDIR."
for bin in "rtasm/target/release/tasmc" "tasm-lsp/target/release/tasm-lsp"; do
    dest="$TASMDIR/$(basename "$bin")"
    # remove first: overwriting a running binary (e.g. tasm-lsp in an open editor) fails with
    # "text file busy", but unlinking it is fine
    rm -f "$dest"
    cp "$REPO/$bin" "$dest" || die "unable to copy $bin to $TASMDIR."
    chmod +x "$dest"
done
# replace the whole stdlib so files removed from the repo don't linger
rm -rf "$TASMDIR/stdlib"
cp -r "$REPO/stdlib" "$TASMDIR/stdlib" || die "unable to copy stdlib/ to $TASMDIR."
echo "Installed tasmc, tasm-lsp and stdlib/"

if [ "$TASMDIR" != "$DEFAULT_DIR" ]; then
    warn "Note: tasmc looks for the stdlib in $DEFAULT_DIR/stdlib. Pass --stdlib \"$TASMDIR/stdlib\" to use this one."
fi

case "${SHELL:-}" in
    */zsh)  shell_rc="$HOME/.zshrc" ;;
    */bash) shell_rc="$HOME/.bashrc" ;;
    *)      shell_rc="$HOME/.profile" ;;
esac
if ! grep -qF "$TASMDIR" "$shell_rc" 2>/dev/null; then
    echo "export PATH=\"\$PATH:$TASMDIR\"" >> "$shell_rc"
    echo "Added $TASMDIR to PATH in $shell_rc. Restart your shell or run: source $shell_rc"
fi

# --- 3. VS Code extension ---
if $SKIP_EXTENSION; then
    echo -e "\n\033[32mSkipped the VS Code extension.\033[0m"
    exit 0
fi

step "Building the VS Code extension"
EXT="$REPO/vscode-ext"
missing=()
for cmd in npm npx code; do
    has "$cmd" || missing+=("$cmd")
done
if [ ${#missing[@]} -gt 0 ]; then
    warn "Skipping the extension: ${missing[*]} not found on PATH."
    echo "Install Node.js (for npm/npx) and enable the 'code' command in VS Code (Command Palette > 'Shell Command: Install code command in PATH'), then run this script again."
    exit 0
fi

# same steps as vscode-ext/build_package.ps1, without needing PowerShell
(
    cd "$EXT"
    if [ ! -d node_modules ]; then
        npm install || die "npm install failed in vscode-ext/."
    fi
    # bundle the server, so the extension doesn't fall back to an older tasm-lsp on PATH
    mkdir -p server
    cp "$REPO/tasm-lsp/target/release/tasm-lsp" server/tasm-lsp
    echo "y" | npx @vscode/vsce package
) || die "packaging the extension failed."

version="$(sed -n 's/^  "version": *"\([^"]*\)".*/\1/p' "$EXT/package.json" | head -n 1)"
vsix="$EXT/tasm-lang-gd-$version.vsix"
[ -f "$vsix" ] || die "packaging the extension failed: $vsix was not created."

step "Installing $(basename "$vsix") into VS Code"
code --install-extension "$vsix" --force \
    || die "code --install-extension failed. Install $vsix manually (Extensions > ... > Install from VSIX...)."

echo -e "\n\033[32mDone. In VS Code, run 'Developer: Restart Extension Host' (or reload the window) to load the extension.\033[0m"
