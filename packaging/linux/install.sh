#!/bin/sh
# Installs RDrawCraft for the current user from the folder this script is in: the two programs in ~/.local/bin, the launcher entry and the icon
# under ~/.local/share, so that RDrawCraft shows in the application menu, and the licences under ~/.local/share/doc/rdrawcraft. Needs no administrator rights.
#
#   ./install.sh              install
#   ./install.sh --uninstall  remove what an install put there
#
# PREFIX (default ~/.local) is the folder the files go under.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
prefix=${PREFIX:-$HOME/.local}
id=app.rdrawcraft
bin=$prefix/bin
entry=$prefix/share/applications/$id.desktop
icon=$prefix/share/icons/hicolor/256x256/apps/$id.png
docs=$prefix/share/doc/rdrawcraft
# The licence files of the download: the two licences RDrawCraft is offered under, the credits and attributions, and the licences of the crates it is built from.
licences="LICENSE-MIT LICENSE-APACHE NOTICE ATTRIBUTION.md THIRD-PARTY-LICENSES.txt"

# Keep the list of owned resources explicit, so uninstall cannot delete somebody else's MIME types or theme icons.
document_paths() {
    echo "mime/packages/app.rdrawcraft.xml"
    for size in 48 128; do
        for type in rdrawcraft vsdx vssx vstx odg; do
            echo "icons/hicolor/${size}x${size}/mimetypes/app.rdrawcraft-$type.png"
        done
    done
}
refresh_caches() {
    # Refresh the desktop's caches when it has the tools; the menu entry also shows up without them, at the next login.
    if command -v update-mime-database >/dev/null 2>&1; then
        update-mime-database "$prefix/share/mime" >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$prefix/share/applications" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" >/dev/null 2>&1 || true
    fi
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$bin/rdrawcraft" "$bin/rdrawcraft-cli" "$entry" "$icon"
    for f in $(document_paths); do
        rm -f "$prefix/share/$f"
    done
    refresh_caches
    for f in $licences; do
        rm -f "$docs/$f"
    done
    # Only if it is empty: a folder that holds something else stays.
    rmdir "$docs" 2>/dev/null || true
    echo "RDrawCraft removed from $prefix"
    exit 0
fi
if [ $# -ne 0 ]; then
    echo "usage: install.sh [--uninstall]" >&2
    exit 2
fi

for f in rdrawcraft rdrawcraft-cli "$id.desktop" "$id.png" $licences; do
    if [ ! -f "$here/$f" ]; then
        echo "install.sh: $here/$f is missing: run this script from the unpacked folder" >&2
        exit 1
    fi
done

for f in $(document_paths); do
    [ -f "$here/documents/$f" ] || { echo "install.sh: missing documents/$f" >&2; exit 1; }
done
for f in $(document_paths); do
    install -Dm644 "$here/documents/$f" "$prefix/share/$f"
done

mkdir -p "$bin" "$prefix/share/applications" "$prefix/share/icons/hicolor/256x256/apps" "$docs"
cp "$here/rdrawcraft" "$here/rdrawcraft-cli" "$bin/"
chmod 755 "$bin/rdrawcraft" "$bin/rdrawcraft-cli"
cp "$here/$id.png" "$icon"
for f in $licences; do
    cp "$here/$f" "$docs/$f"
    chmod 644 "$docs/$f"
done
# The entry starts the program by the full path it was installed to, so it works when ~/.local/bin is not on the desktop's PATH.
sed "s|^Exec=rdrawcraft |Exec=\"$bin/rdrawcraft\" |" "$here/$id.desktop" >"$entry"
chmod 644 "$entry" "$icon"

refresh_caches

echo "RDrawCraft installed in $prefix"
case ":$PATH:" in
*":$bin:"*) ;;
*) echo "Add $bin to your PATH to run rdrawcraft and rdrawcraft-cli from a terminal." ;;
esac
