#!/usr/bin/env bash
set -euo pipefail

APPNAME="tasm"
TASMDIR="$HOME/.local/bin/$APPNAME"
# marks the lines this script adds to shell config files, so `remove` deletes only those
MARKER="# added by the tasm installer"

HELP=$(cat <<'EOF'
This is the install script for the TASM language.
One of these actions must be specified as the first argument:
  - "remove": remove the installed version of tasm, if there is one
  - "install <version>": install the given version (e.g. v0.3.3 or 0.3.3), replacing any installed version

Options for "install":
  --toolchain gnu|musl   build to install, instead of asking (musl is static, with no glibc dependency)
  -y, --yes              replace an existing installation without asking

To run it without downloading it first:
  curl -fsSL https://tasm.mntpoint.org/linux.sh | bash -s -- install v0.3.3 --toolchain musl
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

# Shell config file that puts TASMDIR on PATH, and the line that does it.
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
        *.fish) echo "contains -- \"$TASMDIR\" \$PATH; or set -gx PATH \$PATH \"$TASMDIR\" $MARKER" ;;
        *)      echo "export PATH=\"\$PATH:$TASMDIR\" $MARKER" ;;
    esac
}

# Removes the PATH lines added by this script (and the unmarked line that older versions of it
# and developer-setup.sh added) from every shell config file it may have written to.
remove_path_lines() {
    local rc tmp removed=1
    local old_line="export PATH=\"\$PATH:$TASMDIR\""
    for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile" \
        "${XDG_CONFIG_HOME:-$HOME/.config}/fish/config.fish"; do
        [ -f "$rc" ] || continue
        if ! grep -qxF -e "$old_line" -e "$(path_line "$rc")" "$rc"; then
            continue
        fi
        tmp="$(mktemp)"
        # whole-line, fixed-string matches only, so no other line is touched
        grep -vxF -e "$old_line" -e "$(path_line "$rc")" "$rc" > "$tmp" || true
        # write back in place to keep the file's permissions and any symlink
        cat "$tmp" > "$rc"
        rm -f "$tmp"
        echo "Removed $TASMDIR from PATH in $rc"
        removed=0
    done
    return $removed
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
    if [ -z "$version" ]; then
        error "Specify a version: ./linux.sh install <version>"
        return 1
    fi
    # release tags start with `v`; accept the version with or without it
    if [[ "$version" =~ ^[0-9] ]]; then
        version="v$version"
    fi

    local cmd missing=()
    for cmd in curl tar mktemp; do
        command -v "$cmd" >/dev/null 2>&1 || missing+=("$cmd")
    done
    if [ ${#missing[@]} -gt 0 ]; then
        error "Missing required commands: ${missing[*]}. Install them and try again."
        return 1
    fi

    if [ -z "$toolchain" ]; then
        echo "$INSTALLPROMPT"
        local choice
        if ! ask choice "> Option number: "; then
            error "Can't ask which build to install without a terminal. Pass --toolchain gnu or --toolchain musl."
            return 1
        fi
        case "$choice" in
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

    # only now deal with an existing installation
    if [ -d "$TASMDIR" ]; then
        warn "Detected an already installed version of tasm"

        # try to print installed version (silently fail if broken)
        "$TASMDIR/tasmc" --version 2>/dev/null || true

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
    if ! { mkdir -p "$TASMDIR" && cp -r "$outdir"/. "$TASMDIR/" && chmod +x "$TASMDIR/tasmc"; }; then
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
        echo "Installed language server (tasm-lsp)."
    else
        echo "This release does not include the language server (tasm-lsp)."
    fi

    success "$APPNAME $version [$triple] has been installed."

    # add to PATH in the shell's config file if it isn't there yet
    local shell_rc line
    shell_rc="$(path_config)"
    line="$(path_line "$shell_rc")"
    if grep -qxF -e "$line" -e "export PATH=\"\$PATH:$TASMDIR\"" "$shell_rc" 2>/dev/null; then
        echo "$TASMDIR is already added to PATH in $shell_rc."
    else
        mkdir -p "$(dirname "$shell_rc")"
        printf '\n%s\n' "$line" >> "$shell_rc"
        echo "Added $TASMDIR to PATH in $shell_rc."
    fi
    case ":$PATH:" in
        *":$TASMDIR:"*) ;;
        *) echo "Open a new terminal, or run \`source $shell_rc\`, to use tasmc." ;;
    esac
}

remove() {
    if [ -d "$TASMDIR" ]; then
        rm -rf "$TASMDIR"
        success "$APPNAME was removed."
    else
        echo "$APPNAME is already removed."
    fi
    # also when the folder was deleted by hand, which leaves the PATH lines behind
    remove_path_lines || true
}

case "${1:-}" in
    install) shift; install "$@" ;;
    remove)  remove ;;
    *)       echo "$HELP" ;;
esac
