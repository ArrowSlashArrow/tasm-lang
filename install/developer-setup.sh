#!/usr/bin/env bash
# Builds TASM from this repository and installs it for development (see developer_setup.md).
#
# 1. Builds tasmc (rtasm/) and tasm-lsp (tasm-lsp/) in release mode.
# 2. Copies both binaries and stdlib/ into the TASM folder, links the binaries into ~/.local/bin
#    and adds that to PATH if needed.
# 3. Builds the VS Code extension (vscode-ext/) and installs it with the `code` CLI.
#
# This overwrites any release installed with linux.sh, since both use the same folder by default.

set -euo pipefail

# the XDG spec says to ignore a relative XDG_DATA_HOME
case "${XDG_DATA_HOME:-}" in
    /*) DEFAULT_DIR="$XDG_DATA_HOME/tasm" ;;
    *)  DEFAULT_DIR="$HOME/.local/share/tasm" ;;
esac
TASMDIR="$DEFAULT_DIR"
# symlinks to the binaries go here
BINDIR="$HOME/.local/bin"
# installers before v0.3.3 put everything into this folder (and it on PATH)
LEGACY_DIR="$HOME/.local/bin/tasm"
MARKER="# added by the tasm installer"
SKIP_EXTENSION=false
ASSUME_YES=false

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

HELP=$(cat <<EOF
Usage: install/developer-setup.sh [options]

Builds TASM from this repository and installs it for development.

Options:
  --dir DIR          TASM folder (default: $DEFAULT_DIR).
                     tasmc and tasm-lsp are linked into $BINDIR either way.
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

existing=""
for dir in "$TASMDIR" "$LEGACY_DIR"; do
    if [ -f "$dir/tasmc" ]; then
        existing="$dir"
        break
    fi
done
if [ -n "$existing" ] && ! $ASSUME_YES; then
    warn "An installation of tasm already exists in $existing"
    "$existing/tasmc" --version 2>/dev/null || true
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
echo "Installed tasmc, tasm-lsp and stdlib/ (tasmc finds the stdlib next to itself)"

# link the binaries into BINDIR. Only a link is replaced without asking.
mkdir -p "$BINDIR" || die "unable to create $BINDIR."
for bin in tasmc tasm-lsp; do
    link="$BINDIR/$bin"
    if [ -e "$link" ] && [ ! -L "$link" ] && ! $ASSUME_YES; then
        die "$link exists and isn't a link. Remove it, or pass --yes to replace it."
    fi
    ln -sfn "$TASMDIR/$bin" "$link" || die "unable to link $link."
done
echo "Linked tasmc and tasm-lsp into $BINDIR"

# remove an installation made by an installer before v0.3.3, and the PATH line it added
if [ "$TASMDIR" != "$LEGACY_DIR" ] && [ -d "$LEGACY_DIR" ] && [ ! -L "$LEGACY_DIR" ]; then
    rm -rf "$LEGACY_DIR"
    echo "Removed the old installation folder $LEGACY_DIR"
fi
for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile"; do
    [ -f "$rc" ] || continue
    old_lines=(-e "export PATH=\"\$PATH:$LEGACY_DIR\"" -e "export PATH=\"\$PATH:$LEGACY_DIR\" $MARKER")
    if grep -qxF "${old_lines[@]}" "$rc"; then
        tmp="$(mktemp)"
        grep -vxF "${old_lines[@]}" "$rc" > "$tmp" || true
        cat "$tmp" > "$rc"
        rm -f "$tmp"
        echo "Removed $LEGACY_DIR from PATH in $rc"
    fi
done

# many distros put ~/.local/bin on PATH at login, but only when it exists then
case ":$PATH:" in
    *":$BINDIR:"*) ;;
    *)
        case "${SHELL:-}" in
            */zsh)  shell_rc="$HOME/.zshrc" ;;
            */bash) shell_rc="$HOME/.bashrc" ;;
            *)      shell_rc="$HOME/.profile" ;;
        esac
        # the same line as linux.sh, so that its `remove` deletes it
        line="export PATH=\"\$PATH:$BINDIR\" $MARKER"
        if ! grep -qxF "$line" "$shell_rc" 2>/dev/null; then
            printf '\n%s\n' "$line" >> "$shell_rc"
            echo "Added $BINDIR to PATH in $shell_rc."
        fi
        echo "Restart your shell or run: source $shell_rc"
        ;;
esac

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
