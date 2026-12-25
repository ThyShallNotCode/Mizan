#!/bin/sh
# Adds Mizan to this user's applications menu: the desktop entry, pointing at omr-desktop in this
# folder, and the icon. Run it from the unpacked folder, and again after moving the folder. With
# --remove, it takes them out of the menu again.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
data="${XDG_DATA_HOME:-$HOME/.local/share}"
entry="$data/applications/mizan.desktop"
icon_256="$data/icons/hicolor/256x256/apps/mizan.png"
icon_512="$data/icons/hicolor/512x512/apps/mizan.png"

refresh_menu() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$data/applications" || true
    fi
}

case "${1:-}" in
"") ;;
--remove)
    rm -f "$entry" "$icon_256" "$icon_512"
    refresh_menu
    echo "Mizan is no longer in the applications menu."
    exit 0
    ;;
*)
    echo "Unknown option: $1" >&2
    echo "Run it alone to add Mizan to the applications menu, or with --remove to take it out." >&2
    exit 2
    ;;
esac

mkdir -p "$data/applications" "$(dirname "$icon_256")" "$(dirname "$icon_512")"
cp "$here/mizan-256.png" "$icon_256"
cp "$here/mizan-512.png" "$icon_512"
# Exec holds the path in double quotes. In the desktop entry a backslash, double quote, backquote
# and dollar sign there take a backslash, and that backslash another, and a percent sign is
# written twice; sed's replacement then needs the backslash, its | and & escaped.
exec_path=$(printf '%s\n' "$here/omr-desktop" | sed \
    -e 's/\\/\\\\\\\\/g' \
    -e 's/["`$]/\\\\&/g' \
    -e 's/%/%%/g' \
    -e 's/[\\|&]/\\&/g')
sed "s|^Exec=.*|Exec=\"$exec_path\"|" "$here/mizan.desktop" > "$entry"
refresh_menu
echo "Mizan is in the applications menu ($entry)."
