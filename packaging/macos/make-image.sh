#!/usr/bin/env bash
# Build Finder metadata at the path macOS assigns the image when someone opens it.
set -euo pipefail
stage=$1
source_dir=$2
destination=$3
here=$(cd "$(dirname "$0")" && pwd)
mount=/Volumes/RDrawCraft
tiffutil -cathidpicheck "$here/dmg/disk-background.png" "$here/dmg/disk-background@2x.png" -out "$source_dir/.background.tiff"

# Install exactly the two pinned wheels in the temporary build stage. A Mac's system Python may predate 3.11.
python=""
for candidate in "${RDRAWCRAFT_PACKAGING_PYTHON:-python3}" python3.14 python3.13 python3.12 python3.11; do
    if "$candidate" -c 'import sys; sys.exit(sys.version_info < (3, 11))' 2>/dev/null; then
        python=$candidate
        break
    fi
done
[ -n "$python" ] || { echo "The disk image build needs Python 3.11 or newer" >&2; exit 1; }
"$python" -m venv "$stage/layout-tools"
python="$stage/layout-tools/bin/python"
"$python" -m pip --isolated install --disable-pip-version-check --no-cache-dir --only-binary=:all: --require-hashes -r "$here/layout-requirements.txt"

# A runner may still be releasing a previous volume. Retry creation before mounting anything.
attempt=1
until hdiutil create -quiet -volname RDrawCraft -fs HFS+ -format UDRW -srcfolder "$source_dir" -ov "$stage/writable.dmg"; do
    [ "$attempt" -lt 3 ] || exit 1
    attempt=$((attempt + 1))
    sleep 5
done
# Query by backing image so a collision at /Volumes/RDrawCraft can never select another disk.
volume_field() {
    hdiutil info -plist | "$python" -c '
import os, plistlib, sys
image = os.path.realpath(sys.argv[1])
with open(sys.argv[3], "rb") as receipt:
    disk = plistlib.load(receipt)["system-entities"][0]["dev-entry"]
volumes = [{"path": e["mount-point"], "disk": disk}
           for item in plistlib.loads(sys.stdin.buffer.read())["images"]
           if os.path.realpath(item.get("image-path", "")) == image
           and any(e.get("dev-entry") == disk for e in item["system-entities"])
           for e in item["system-entities"] if e.get("mount-point")]
if len(volumes) != 1:
    sys.exit("Cannot identify the mounted disk image: " + image)
print(volumes[0][sys.argv[2]])
' "$attached_image" "$1" "$stage/attachment.plist"
}
detach() {
    local device
    device=$(volume_field disk) || return 1
    hdiutil detach -quiet "$device"
}
attach() {
    if [ -e "$mount" ] || [ -L "$mount" ]; then
        echo "Disk image packaging needs the free mountpoint $mount" >&2
        return 1
    fi
    attached_image=$2
    # Let macOS choose its normal mount. A simultaneous attach can claim the name first.
    hdiutil attach -plist -nobrowse -noautoopen "$1" "$attached_image" </dev/null > "$stage/attachment.plist"
    trap detach EXIT
    local actual
    actual=$(volume_field path)
    [ "$actual" = "$mount" ] || { echo "Disk image mounted at $actual, expected $mount" >&2; return 1; }
}
# The bookmark helper is a build tool and stays outside the image.
xcrun swiftc -module-cache-path "$stage/swift-cache" "$here/image-bookmark.swift" -o "$stage/image-bookmark"
attach -readwrite "$stage/writable.dmg"
"$stage/image-bookmark" create "$mount/.background.tiff" "$stage/background.bookmark" > "$stage/tiff.identity"
"$python" "$here/layout.py" configure "$mount" "$stage/background.bookmark"
detach
trap - EXIT
hdiutil convert -quiet "$stage/writable.dmg" -format UDZO -ov -o "$destination"
hdiutil verify -quiet "$destination"
attach -readonly "$destination"
cmp "$source_dir/.background.tiff" "$mount/.background.tiff"
"$python" "$here/layout.py" verify "$mount" "$stage/readback.bookmark"
# The structured reader re-encodes pBBk. Read the original blob from its unique root record too.
"$python" -c '
from pathlib import Path
import sys
store, authored, output = map(Path, sys.argv[1:])
tag = b"\x00\x00\x00\x01\x00.pBBkblob"
_, found, tail = store.read_bytes().partition(tag)
raw = authored.read_bytes()
stored = tail[4:4 + len(raw)]
if not found or tag in tail or tail[:4] != len(raw).to_bytes(4, "big") or stored != raw:
    sys.exit("Stored Finder bookmark differs from the original or its record is ambiguous")
output.write_bytes(stored)
' "$mount/.DS_Store" "$stage/background.bookmark" "$stage/stored.bookmark"
"$stage/image-bookmark" verify "$mount/.background.tiff" "$stage/readback.bookmark" "$stage/stored.bookmark" > "$stage/readback.identity"
cmp "$stage/tiff.identity" "$stage/readback.identity"
codesign --verify --strict "$mount/RDrawCraft.app"
for type in rdrawcraft vsdx vssx vstx odg; do
    cmp "$here/icons/$type.icns" "$mount/RDrawCraft.app/Contents/Resources/Document-$type.icns"
done
[ "$(readlink "$mount/Applications")" = /Applications ]
detach
trap - EXIT
