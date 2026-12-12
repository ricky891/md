#!/usr/bin/env bash
# Build md.
#
#   ./build.sh                 release binary  -> target/release/md
#   ./build.sh --app           also build md.app (macOS)  -> target/release/md.app
#   ./build.sh --install       build and install (md.app to ~/Applications on
#                              macOS; binary + desktop entry on Linux)
#   ./build.sh --debug         debug build
#   ./build.sh --target <triple>   cross-compile for a target (used by CI)
set -euo pipefail

cd "$(dirname "$0")"

profile=release
target=""
app=false
install=false

while [[ $# -gt 0 ]]; do
    case "$1" in
        --app) app=true ;;
        --install) install=true ;;
        --debug) profile=debug ;;
        --target) target="$2"; shift ;;
        -h|--help) sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
    shift
done

if ! command -v cargo >/dev/null; then
    echo "error: cargo not found — install Rust from https://rustup.rs" >&2
    exit 1
fi

args=()
[[ $profile == release ]] && args+=(--release)
[[ -n $target ]] && args+=(--target "$target")

echo "==> cargo build ${args[*]:-}"
cargo build "${args[@]}"

outdir="target/${target:+$target/}$profile"
bin="$outdir/md"
echo "==> built $bin ($(du -h "$bin" | cut -f1))"

is_macos=false
[[ $(uname -s) == Darwin ]] && is_macos=true

if $install && $is_macos; then app=true; fi

if $app; then
    if ! $is_macos; then
        echo "error: --app is only supported on macOS" >&2
        exit 1
    fi
    version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
    bundle="$outdir/md.app"
    rm -rf "$bundle"
    mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
    cp "$bin" "$bundle/Contents/MacOS/md"
    cp packaging/macos/md.icns "$bundle/Contents/Resources/md.icns"
    sed "s/__VERSION__/$version/g" packaging/macos/Info.plist > "$bundle/Contents/Info.plist"
    # Ad-hoc sign so Gatekeeper treats the bundle consistently on Apple Silicon.
    codesign --force --deep --sign - "$bundle" >/dev/null 2>&1 || true
    echo "==> built $bundle"
fi

if $install; then
    mkdir -p "$HOME/.local/bin"
    if $is_macos; then
        lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
        dest="$HOME/Applications/md.app"
        mkdir -p "$HOME/Applications"
        rm -rf "$dest"
        cp -R "$outdir/md.app" "$dest"
        # Earlier versions of this script installed to /Applications; remove
        # that copy so "Open With" doesn't list md twice.
        if [[ -d /Applications/md.app ]]; then
            if rm -rf /Applications/md.app 2>/dev/null; then
                "$lsregister" -u /Applications/md.app >/dev/null 2>&1 || true
                echo "==> removed old /Applications/md.app"
            else
                echo "warning: couldn't remove /Applications/md.app; delete it by hand" >&2
            fi
        fi
        # Register with Launch Services so "Open With" picks it up immediately,
        # and forget the build copy so it isn't offered as a second md.
        "$lsregister" -f "$dest" >/dev/null 2>&1 || true
        "$lsregister" -u "$PWD/$outdir/md.app" >/dev/null 2>&1 || true
        ln -sf "$dest/Contents/MacOS/md" "$HOME/.local/bin/md"
        echo "==> installed ~/Applications/md.app and ~/.local/bin/md"
    else
        install -m 755 "$bin" "$HOME/.local/bin/md"
        # Desktop entry + icon so md appears in "Open With" for markdown files.
        apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
        icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
        mkdir -p "$apps" "$icons"
        sed "s|^Exec=md|Exec=$HOME/.local/bin/md|" packaging/linux/md.desktop > "$apps/md.desktop"
        cp packaging/linux/md.png "$icons/md.png"
        command -v update-desktop-database >/dev/null && update-desktop-database "$apps" || true
        echo "==> installed ~/.local/bin/md and the md desktop entry"
    fi
    case ":$PATH:" in
        *":$HOME/.local/bin:"*) ;;
        *) echo "note: add ~/.local/bin to your PATH to run 'md' from anywhere" ;;
    esac
fi
