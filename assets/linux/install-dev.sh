#!/bin/sh
# Adds Radium Notebook to the app launcher of the current user, for development.
# It needs no root.
#
# Usage: assets/linux/install-dev.sh [binary]
# Without an argument it uses target/debug/radium-app, which `cargo run` builds.
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
binary=$(realpath -m -- "${1:-$root/target/debug/radium-app}")
data=${XDG_DATA_HOME:-$HOME/.local/share}

if [ ! -f "$binary" ] || [ ! -x "$binary" ]; then
    echo "There is no program at $binary. Build it first: cargo build -p radium-app" >&2
    exit 1
fi
# These characters would need escaping in the Exec line.
case $binary in
*[\"\`\$\\%]*)
    echo "The path $binary has a character that a .desktop file cannot hold as it is." >&2
    exit 1
    ;;
esac

mkdir -p "$data/applications" "$data/icons/hicolor"
cp -R "$root/assets/icon/linux/hicolor/." "$data/icons/hicolor/"

# The quotes allow spaces in the path.
while IFS= read -r line; do
    case $line in
    Exec=*) printf 'Exec="%s" %%f\n' "$binary" ;;
    *) printf '%s\n' "$line" ;;
    esac
done <"$root/assets/linux/radium-notebook.desktop" >"$data/applications/radium-notebook.desktop"

# An old icon cache would hide the new icons.
if [ -f "$data/icons/hicolor/icon-theme.cache" ]; then
    if command -v gtk-update-icon-cache >/dev/null; then
        gtk-update-icon-cache --force --ignore-theme-index "$data/icons/hicolor"
    else
        echo "Could not refresh the icon cache: gtk-update-icon-cache is missing." >&2
    fi
fi

echo "Installed $data/applications/radium-notebook.desktop, which starts $binary"
