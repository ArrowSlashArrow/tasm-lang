#!/usr/bin/env bash

APPNAME="tasm"
TASMDIR="$HOME/.local/bin/$APPNAME"

HELP=$(cat <<'EOF'
This is the install script for the TASM language.
One of these actions must be specified as the first argument:
  - "remove": remove the current installed version of tasm if it exists
  - "install <version>": install the specified version. overwrites (with permission) any other version
EOF
)

INSTALLPROMPT=$(cat <<'EOF'
Which version would you like to install?
[0] x86_64-unknown-linux-gnu
[1] x86_64-unknown-linux-musl (static, no glibc dependency)
EOF
)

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

install() {
    local version="$1"

    # validate everything before touching the existing installation
    if [ -z "$version" ]; then
        echo "Specify a version: ./linux.sh install <version>"
        return 1
    fi

    echo "$INSTALLPROMPT"
    read -rp "> Option number: " choice
    case "$choice" in
        0) triple="x86_64-unknown-linux-gnu" ;;
        1) triple="x86_64-unknown-linux-musl" ;;
        *)
            echo "Invalid option. Aborting..."
            return 1
            ;;
    esac

    # download and unpack into a temporary directory first
    local url="https://github.com/ArrowSlashArrow/tasm-lang/releases/download/$version/tasm-$version-$triple.tar.gz"
    local outdir="/tmp/tasm-$version"
    local outfile="/tmp/tasm-$version.tar.gz"

    echo "Downloading $url..."
    if ! curl -fsSL "$url" -o "$outfile"; then
        echo -e "\033[31mUnable to download $url. Check that the version exists. Nothing was changed.\033[0m"
        rm -f "$outfile"
        return 1
    fi

    # remove stale temp dir
    rm -rf "$outdir"
    mkdir -p "$outdir"
    if ! tar -xzf "$outfile" -C "$outdir"; then
        echo -e "\033[31mUnable to extract the downloaded archive. Nothing was changed.\033[0m"
        rm -rf "$outdir" "$outfile"
        return 1
    fi

    local needs_stdlib=false
    if requires_stdlib "$version"; then
        needs_stdlib=true
    fi

    # verify the archive before replacing anything (v0.3.2 and older don't ship the stdlib)
    if [ ! -f "$outdir/tasmc" ]; then
        echo -e "\033[31mError: tasmc not found in downloaded archive. Nothing was changed.\033[0m"
        rm -rf "$outdir" "$outfile"
        return 1
    fi
    if $needs_stdlib && [ ! -d "$outdir/stdlib" ]; then
        echo -e "\033[31mError: stdlib/ not found in downloaded archive. Nothing was changed.\033[0m"
        rm -rf "$outdir" "$outfile"
        return 1
    fi

    # only now deal with an existing installation
    if [ -d "$TASMDIR" ]; then
        echo -e "\033[33mDetected an already installed version of tasm\033[0m"

        # try to print installed version (silently fail if broken)
        "$TASMDIR/tasmc" --version 2>/dev/null || true

        read -rp "> Confirm replacing this version with $APPNAME $version (y/n): " confirm
        if [ "$confirm" != "y" ]; then
            rm -rf "$outdir" "$outfile"
            return
        fi
    fi

    # swap: move the old installation aside, and put it back if copying the new one fails
    local backup="$TASMDIR.old"
    rm -rf "$backup"
    if [ -d "$TASMDIR" ]; then
        mv "$TASMDIR" "$backup"
    fi
    if ! { mkdir -p "$TASMDIR" && cp -r "$outdir"/. "$TASMDIR/" && chmod +x "$TASMDIR/tasmc"; }; then
        echo -e "\033[31mError: unable to copy files to $TASMDIR.\033[0m"
        rm -rf "$TASMDIR"
        if [ -d "$backup" ]; then
            mv "$backup" "$TASMDIR"
            echo "The previous installation was restored."
        fi
        rm -rf "$outdir" "$outfile"
        return 1
    fi
    rm -rf "$backup" "$outdir" "$outfile"

    # language server for editor support (only bundled in newer releases)
    if [ -f "$TASMDIR/tasm-lsp" ]; then
        chmod +x "$TASMDIR/tasm-lsp"
        echo "Installed language server (tasm-lsp)."
    else
        echo "This release does not include the language server (tasm-lsp)."
    fi

    # add to PATH in shell config if not already present
    local shell_rc
    case "$SHELL" in
        */zsh)  shell_rc="$HOME/.zshrc" ;;
        */bash) shell_rc="$HOME/.bashrc" ;;
        *)      shell_rc="$HOME/.profile" ;;
    esac

    if ! grep -qF "$TASMDIR" "$shell_rc" 2>/dev/null; then
        echo "export PATH=\"\$PATH:$TASMDIR\"" >> "$shell_rc"
        echo "Added executable path to PATH (in $shell_rc)"
    else
        echo "PATH entry already exists in $shell_rc, skipping."
    fi

    echo "$APPNAME $version [$triple] has been installed."
    echo "Restart your shell or run source ~/.bashrc for PATH changes to take effect."
}

remove() {
    if [ -d "$TASMDIR" ]; then
        rm -rf "$TASMDIR"

        # remove PATH entry from shell configs
        for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile"; do
            if [ -f "$rc" ]; then
                # remove any line that exports or appends TASMDIR to PATH
                sed -i "\|$TASMDIR|d" "$rc"
            fi
        done

        echo -e "\033[32m$APPNAME was removed.\033[0m"
    else
        echo "$APPNAME is already removed."
    fi
}

case "$1" in
    install) install "$2" ;;
    remove)  remove ;;
    *)       echo "$HELP" ;;
esac