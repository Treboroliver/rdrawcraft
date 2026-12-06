"""Write or check Finder view metadata on a private image mount."""
import sys
from pathlib import Path

from ds_store import DSStore, DSStoreEntry
from ds_store.store import ILocCodec, PlistCodec
from mac_alias import Alias

POSITIONS = {"RDrawCraft.app": (160, 200), "Applications": (500, 200)}
BOUNDS = "{{120, 90}, {660, 488}}"


def positions(volume):
    yield from POSITIONS.items()
    # All of the CLI and documentation remain accessible below the installation picture.
    others = sorted(p.name for p in volume.iterdir() if not p.name.startswith(".") and p.name not in POSITIONS)
    for index, name in enumerate(others):
        yield name, (78 + (index % 4) * 164, 478 + (index // 4) * 124)


def configure(volume, bookmark):
    background = volume / ".background.tiff"
    window = {
        "WindowBounds": BOUNDS,
        "ShowSidebar": False, "ShowToolbar": False, "ShowPathbar": False,
        "ShowStatusBar": False, "ShowTabView": False, "ContainerShowSidebar": False,
    }
    view = {
        "viewOptionsVersion": 1, "arrangeBy": "none",
        "backgroundType": 2, "backgroundImageAlias": Alias.for_file(str(background)).to_bytes(),
        "backgroundColorRed": 1.0, "backgroundColorGreen": 1.0, "backgroundColorBlue": 1.0,
        "gridOffsetX": 0.0, "gridOffsetY": 0.0, "gridSpacing": 100.0,
        "iconSize": 96.0, "textSize": 13.0, "labelOnBottom": True,
        "showItemInfo": False, "showIconPreview": True,
        "scrollPositionX": 0.0, "scrollPositionY": 0.0,
    }
    # ds_store 1.3.4 can lose the last entry when building a tree, or fail when splitting
    # a full leaf on insertion. Give the window settings and bookmark their own leaves at
    # creation. The real icvp and vSrn records separate those leaves from the icon locations.
    # A leaf has 4,088 usable bytes. Each root ustr takes 18 bytes plus two per character.
    # The first seed leaves room for the 18-byte icvl. Both seeds are replaced before close.
    native_bookmark = DSStoreEntry(".", "pBBk", "blob", bookmark.read_bytes())
    icon_view = DSStoreEntry(".", "icvp", PlistCodec, view)
    if native_bookmark.byte_length() > 4088 or icon_view.byte_length() + 18 + 2 * 4 > 4088:
        raise ValueError("Finder bookmark or icon-view settings exceed the disk image layout page size")
    entries = [
        DSStoreEntry(".", "vSrn", "long", 1),
        DSStoreEntry(".", "icvl", "type", b"icnv"),
        DSStoreEntry(".", "bwsp", "ustr", " " * 2020),
        icon_view,
        DSStoreEntry(".", "pBBk", "ustr", " " * 2030),
    ]
    entries.extend(DSStoreEntry(name, "Iloc", ILocCodec, point) for name, point in positions(volume))
    with DSStore.open(str(volume / ".DS_Store"), "w+", initial_entries=entries) as store:
        store["."]["bwsp"] = window
        store.insert(native_bookmark)


def verify(volume, bookmark):
    with DSStore.open(str(volume / ".DS_Store"), "r") as store:
        view = store["."]["icvp"]
        if store["."]["bwsp"]["WindowBounds"] != BOUNDS or view["backgroundType"] != 2 or view["iconSize"] != 96:
            raise ValueError("Invalid Finder window or background settings")
        if Alias.from_bytes(view["backgroundImageAlias"]).target.filename != ".background.tiff":
            raise ValueError("Incorrect Finder background alias")
        for name, position in positions(volume):
            if not (volume / name).exists() or tuple(store[name]["Iloc"]) != position:
                raise ValueError(f"Missing or misplaced disk image item: {name}")
        bookmark.write_bytes(store["."]["pBBk"].to_bytes())


if __name__ == "__main__":
    operation, mount, data = sys.argv[1:]
    {"configure": configure, "verify": verify}[operation](Path(mount), Path(data))
