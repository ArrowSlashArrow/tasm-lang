#!/usr/bin/env bash
set -euo pipefail

APPNAME="tasm"
REPO="ArrowSlashArrow/tasm-lang"
# the XDG spec says to ignore a relative XDG_DATA_HOME
case "${XDG_DATA_HOME:-}" in
    /*) DATA_HOME="$XDG_DATA_HOME" ;;
    *)  DATA_HOME="$HOME/.local/share" ;;
esac
# tasmc, tasm-lsp and stdlib/ go here; tasmc finds the stdlib next to itself
TASMDIR="$DATA_HOME/$APPNAME"
# symlinks to the binaries go here
BINDIR="$HOME/.local/bin"
BINS=(tasmc tasm-lsp)
# installers before v0.3.3 put everything into this folder (and it on PATH)
LEGACY_DIR="$HOME/.local/bin/$APPNAME"
# marks the lines this script adds to shell config files, so `remove` deletes only those
MARKER="# added by the tasm installer"

HELP=$(cat <<'EOF'
This is the install script for the TASM language.
Run it without arguments to be asked what to do, or give one of these actions:
  - "install [version]": install the given version (e.g. v0.3.3 or 0.3.3), replacing any installed
    version. Without a version, it asks which one, suggesting the latest release.
  - "remove": remove the installed version of tasm, if there is one
  - "help": show this text

TASM is installed to ~/.local/share/tasm (or $XDG_DATA_HOME/tasm), with tasmc and tasm-lsp
linked into ~/.local/bin. An installation in ~/.local/bin/tasm (made by older versions of this
script) is moved there.

Options for "install":
  --toolchain gnu|musl   build to install, instead of asking (musl is static, with no glibc dependency)
  -y, --yes              replace an existing installation without asking

To run it without downloading it first:
  curl -fsSL https://tasm.mntpoint.org/linux.sh | bash -s -- install v0.3.3 --toolchain musl
EOF
)

MENUPROMPT=$(cat <<'EOF'
What would you like to do?
[0] Install or update tasm
[1] Remove tasm
EOF
)

INSTALLPROMPT=$(cat <<'EOF'
Which version would you like to install?
[0] x86_64-unknown-linux-gnu
[1] x86_64-unknown-linux-musl (static, no glibc dependency)
EOF
)

if [ -t 1 ]; then
    RED=$'\033[31m'
    GREEN=$'\033[32m'
    YELLOW=$'\033[33m'
    RESET=$'\033[0m'
else
    RED="" GREEN="" YELLOW="" RESET=""
fi
error() { printf '%s%s%s\n' "$RED" "$*" "$RESET" >&2; }
warn() { printf '%s%s%s\n' "$YELLOW" "$*" "$RESET"; }
success() { printf '%s%s%s\n' "$GREEN" "$*" "$RESET"; }

# Whether ask can read an answer: from stdin, or from the terminal when stdin is the script.
can_ask() {
    [ -t 0 ] || (true </dev/tty) 2>/dev/null
}

# Reads an answer into the variable named by $1. When the script itself comes from stdin
# (`curl ... | bash`), the answer is read from the terminal instead. Fails without a terminal.
ask() {
    local var="$1" prompt="$2" answer
    if [ -t 0 ]; then
        read -rp "$prompt" answer || return 1
    elif (true </dev/tty) 2>/dev/null; then
        read -rp "$prompt" answer </dev/tty || return 1
    else
        return 1
    fi
    printf -v "$var" '%s' "$answer"
}

# Prints the tag of the latest release (e.g. v0.3.3), or nothing if it can't be found.
# github.com/<repo>/releases/latest redirects to the release's page, which ends in its tag.
latest_version() {
    local url
    url="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest" 2>/dev/null)" || return 0
    case "$url" in
        */releases/tag/*) echo "${url##*/}" ;;
    esac
}

# stdlib is only bundled in releases newer than v0.3.2
requires_stdlib() {
    local v="${1#v}"
    if [[ "$v" =~ ^([0-9]+)\.([0-9]+)\.([0-9]+) ]]; then
        # 10# forces base 10 so leading zeros aren't read as octal
        local n=$(( 10#${BASH_REMATCH[1]} * 1000000000000 + 10#${BASH_REMATCH[2]} * 1000000 + 10#${BASH_REMATCH[3]} ))
        # 0.3.2 encodes to 3000002
        (( n > 3000002 ))
        return
    fi
    # unparseable version string: assume it's new enough to ship stdlib
    return 0
}

# Shell config file that puts BINDIR on PATH, and the line (for directory $2) that does it.
path_config() {
    case "$(basename "${SHELL:-}")" in
        zsh)  echo "$HOME/.zshrc" ;;
        bash) echo "$HOME/.bashrc" ;;
        fish) echo "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish" ;;
        *)    echo "$HOME/.profile" ;;
    esac
}
path_line() {
    case "$1" in
        *.fish) echo "contains -- \"$2\" \$PATH; or set -gx PATH \$PATH \"$2\" $MARKER" ;;
        *)      echo "export PATH=\"\$PATH:$2\" $MARKER" ;;
    esac
}

# Removes the PATH lines for directory $1 added by this script (and the unmarked line that older
# versions of it and developer-setup.sh added) from every shell config file it may have written to.
remove_path_lines() {
    local dir="$1" rc tmp removed=1
    local old_line="export PATH=\"\$PATH:$dir\""
    for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile" \
        "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; do
        [ -f "$rc" ] || continue
        if ! grep -qxF -e "$old_line" -e "$(path_line "$rc" "$dir")" "$rc"; then
            continue
        fi
        tmp="$(mktemp)"
        # whole-line, fixed-string matches only, so no other line is touched
        grep -vxF -e "$old_line" -e "$(path_line "$rc" "$dir")" "$rc" > "$tmp" || true
        # write back in place to keep the file's permissions and any symlink
        cat "$tmp" > "$rc"
        rm -f "$tmp"
        echo "Removed $dir from PATH in $rc"
        removed=0
    done
    return $removed
}

# Whether $1 is a symlink into TASMDIR or LEGACY_DIR, i.e. one this script may replace or remove.
is_our_link() {
    [ -L "$1" ] || return 1
    case "$(readlink "$1")" in
        "$TASMDIR"/*|"$LEGACY_DIR"/*) return 0 ;;
        *) return 1 ;;
    esac
}

# Removes the folder and PATH lines of an installation made by an installer before v0.3.3.
remove_legacy() {
    if [ -d "$LEGACY_DIR" ] && [ ! -L "$LEGACY_DIR" ]; then
        rm -rf "$LEGACY_DIR"
        echo "Removed the old installation folder $LEGACY_DIR"
    fi
    remove_path_lines "$LEGACY_DIR" || true
}

install() {
    local version="" toolchain="" assume_yes=false
    while [ $# -gt 0 ]; do
        case "$1" in
            --toolchain)
                [ $# -ge 2 ] || { error "--toolchain needs a value: gnu or musl"; return 1; }
                toolchain="$2"
                shift 2
                ;;
            --toolchain=*) toolchain="${1#*=}"; shift ;;
            -y|--yes) assume_yes=true; shift ;;
            -*) error "Unknown option $1"; echo "$HELP"; return 1 ;;
            *)
                if [ -n "$version" ]; then
                    error "Unexpected argument $1"
                    return 1
                fi
                version="$1"
                shift
                ;;
        esac
    done

    # validate everything before touching the existing installation
    local cmd missing=()
    for cmd in curl tar mktemp; do
        command -v "$cmd" >/dev/null 2>&1 || missing+=("$cmd")
    done
    if [ ${#missing[@]} -gt 0 ]; then
        error "Missing required commands: ${missing[*]}. Install them and try again."
        return 1
    fi

    if [ -z "$version" ]; then
        local latest prompt="> Version to install"
        latest="$(latest_version)"
        if [ -n "$latest" ]; then
            prompt+=" (press Enter for the latest, $latest)"
        fi
        if ! ask version "$prompt: "; then
            error "Can't ask which version to install without a terminal. Specify one: install <version>"
            return 1
        fi
        version="${version//[[:space:]]/}"
        if [ -z "$version" ]; then
            if [ -z "$latest" ]; then
                error "Couldn't find the latest release. Specify a version, e.g. v0.3.3."
                return 1
            fi
            version="$latest"
        fi
    fi
    # release tags start with `v`; accept the version with or without it
    if [[ "$version" =~ ^[0-9] ]]; then
        version="v$version"
    fi

    if [ -z "$toolchain" ]; then
        echo "$INSTALLPROMPT"
        local choice
        if ! ask choice "> Option number: "; then
            error "Can't ask which build to install without a terminal. Pass --toolchain gnu or --toolchain musl."
            return 1
        fi
        case "${choice//[[:space:]]/}" in
            0) toolchain="gnu" ;;
            1) toolchain="musl" ;;
            *)
                echo "Invalid option. Aborting..."
                return 1
                ;;
        esac
    fi
    case "$toolchain" in
        gnu|musl) ;;
        *) error "Unknown toolchain $toolchain: use gnu or musl."; return 1 ;;
    esac
    local triple="x86_64-unknown-linux-$toolchain"

    # download and unpack into a fresh temporary directory, removed when the script exits
    local url="https://github.com/ArrowSlashArrow/tasm-lang/releases/download/$version/tasm-$version-$triple.tar.gz"
    WORKDIR="$(mktemp -d)"
    trap 'rm -rf "$WORKDIR"' EXIT
    local outfile="$WORKDIR/tasm.tar.gz"
    local outdir="$WORKDIR/tasm"
    mkdir "$outdir"

    echo "Downloading $url..."
    if ! curl -fsSL "$url" -o "$outfile"; then
        error "Unable to download $url. Check that the version exists. Nothing was changed."
        return 1
    fi
    if ! tar -xzf "$outfile" -C "$outdir"; then
        error "Unable to extract the downloaded archive. Nothing was changed."
        return 1
    fi

    # verify the archive before replacing anything (v0.3.2 and older don't ship the stdlib)
    if [ ! -f "$outdir/tasmc" ]; then
        error "Error: tasmc not found in downloaded archive. Nothing was changed."
        return 1
    fi
    if requires_stdlib "$version" && [ ! -d "$outdir/stdlib" ]; then
        error "Error: stdlib/ not found in downloaded archive. Nothing was changed."
        return 1
    fi

    # don't overwrite a tasmc/tasm-lsp in BINDIR that this script didn't put there
    local bin conflicts=()
    for bin in "${BINS[@]}"; do
        if { [ -e "$BINDIR/$bin" ] || [ -L "$BINDIR/$bin" ]; } && ! is_our_link "$BINDIR/$bin"; then
            conflicts+=("$BINDIR/$bin")
        fi
    done
    if [ ${#conflicts[@]} -gt 0 ] && ! $assume_yes; then
        error "These files weren't installed by this script: ${conflicts[*]}"
        error "Remove them, or pass --yes to replace them. Nothing was changed."
        return 1
    fi

    # only now deal with an existing installation
    local existing=""
    if [ -d "$TASMDIR" ]; then
        existing="$TASMDIR"
    elif [ -d "$LEGACY_DIR" ]; then
        existing="$LEGACY_DIR"
    fi
    if [ -n "$existing" ]; then
        warn "Detected an already installed version of tasm in $existing"

        # try to print installed version (silently fail if broken)
        "$existing/tasmc" --version 2>/dev/null || true

        if ! $assume_yes; then
            local confirm
            if ! ask confirm "> Confirm replacing this version with $APPNAME $version (y/n): "; then
                error "Can't ask for confirmation without a terminal. Pass --yes to replace the installed version."
                return 1
            fi
            if [ "$confirm" != "y" ]; then
                echo "Nothing was changed."
                return 1
            fi
        fi
    fi

    # swap: move the old installation aside, and put it back if copying the new one fails
    local backup="$TASMDIR.old"
    rm -rf "$backup"
    if [ -d "$TASMDIR" ]; then
        mv "$TASMDIR" "$backup"
    fi
    if ! { mkdir -p "$TASMDIR" && cp -r "$outdir"/. "$TASMDIR/" && chmod +x "$TASMDIR/tasmc" \
        && mkdir -p "$BINDIR" && ln -sfn "$TASMDIR/tasmc" "$BINDIR/tasmc"; }; then
        error "Error: unable to copy files to $TASMDIR."
        rm -rf "$TASMDIR"
        if [ -d "$backup" ]; then
            mv "$backup" "$TASMDIR"
            echo "The previous installation was restored."
        fi
        return 1
    fi
    rm -rf "$backup"

    # language server for editor support (only bundled in newer releases)
    if [ -f "$TASMDIR/tasm-lsp" ]; then
        chmod +x "$TASMDIR/tasm-lsp"
        ln -sfn "$TASMDIR/tasm-lsp" "$BINDIR/tasm-lsp"
        echo "Installed language server (tasm-lsp)."
    else
        # don't leave a link to the language server of the replaced version
        if is_our_link "$BINDIR/tasm-lsp"; then
            rm -f "$BINDIR/tasm-lsp"
        fi
        echo "This release does not include the language server (tasm-lsp)."
    fi

    remove_legacy

    success "$APPNAME $version [$triple] has been installed to $TASMDIR, with links in $BINDIR."
    if ! requires_stdlib "$version"; then
        # these releases look for the stdlib in LEGACY_DIR and don't ship it
        warn "This release looks for the stdlib in $LEGACY_DIR/stdlib, and doesn't include it."
        warn "To use IMPORTSTD with it, pass --stdlib <path to stdlib>."
    fi

    # add BINDIR to PATH in the shell's config file if it isn't on PATH yet. Many distros put
    # ~/.local/bin on PATH at login, but only when it exists then.
    local shell_rc line
    case ":$PATH:" in
        *":$BINDIR:"*) return 0 ;;
    esac
    shell_rc="$(path_config)"
    line="$(path_line "$shell_rc" "$BINDIR")"
    if grep -qxF -e "$line" "$shell_rc" 2>/dev/null; then
        echo "$BINDIR is already added to PATH in $shell_rc."
    else
        mkdir -p "$(dirname "$shell_rc")"
        printf '\n%s\n' "$line" >> "$shell_rc"
        echo "Added $BINDIR to PATH in $shell_rc."
    fi
    echo "Open a new terminal, or run \`source $shell_rc\`, to use tasmc."
}

remove() {
    local bin removed=false
    for bin in "${BINS[@]}"; do
        if is_our_link "$BINDIR/$bin"; then
            rm -f "$BINDIR/$bin"
        fi
    done
    if [ -d "$TASMDIR" ]; then
        rm -rf "$TASMDIR"
        removed=true
    fi
    if [ -d "$LEGACY_DIR" ] && [ ! -L "$LEGACY_DIR" ]; then
        removed=true
    fi
    # also when the folder was deleted by hand, which leaves the PATH lines behind
    remove_legacy
    # the PATH line for BINDIR is only removed when nothing else is in it
    if [ -d "$BINDIR" ] && [ -z "$(ls -A "$BINDIR")" ]; then
        remove_path_lines "$BINDIR" || true
    fi
    if $removed; then
        success "$APPNAME was removed."
    else
        echo "$APPNAME is already removed."
    fi
}

# Asks what to do when no action is given. Options such as --toolchain are passed on to install.
menu() {
    if ! can_ask; then
        echo "$HELP"
        return 0
    fi
    echo "$MENUPROMPT"
    local choice
    ask choice "> Option number: " || return 1
    case "${choice//[[:space:]]/}" in
        0) install "$@" ;;
        1) remove ;;
        *)
            echo "Invalid option. Aborting..."
            return 1
            ;;
    esac
}

case "${1:-}" in
    install) shift; install "$@" ;;
    remove)  remove ;;
    help|-h|--help) echo "$HELP" ;;
    ""|-*)   menu "$@" ;;
    *)       error "Unknown action $1"; echo "$HELP"; exit 1 ;;
esac
