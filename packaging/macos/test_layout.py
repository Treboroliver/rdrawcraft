"""Exercise the Finder layout with the packaging venv: python -B packaging/macos/test_layout.py."""
import unittest
from datetime import datetime, timezone
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from ds_store import DSStore
from mac_alias import Alias, Bookmark, Data, TargetInfo, VolumeInfo, kBookmarkIconData, kBookmarkPath

import layout


# All visible root items of the real image, with positions independent of the producer.
PRIMARY = {"RDrawCraft.app": (160, 200), "Applications": (500, 200)}
EXTRAS = {
    "ATTRIBUTION.md": (78, 478),
    "LICENSE-APACHE": (242, 478),
    "LICENSE-MIT": (406, 478),
    "NOTICE": (570, 478),
    "README.txt": (78, 602),
    "THIRD-PARTY-LICENSES.txt": (242, 602),
    "rdrawcraft-cli": (406, 602),
}
BACKGROUND = ".background.tiff"


def background_alias():
    stamp = datetime(2026, 1, 1, tzinfo=timezone.utc)
    volume = VolumeInfo("RDrawCraft", stamp, b"H+", 5, 0, bytes(2))
    target = TargetInfo(0, BACKGROUND, 2, 18, stamp, bytes(4), bytes(4), posix_path="/" + BACKGROUND)
    return Alias(volume=volume, target=target, extra=[(100, bytes(384))])


class FinderLayoutTest(unittest.TestCase):
    def check_layout(self, icon_data_bytes, positions, *, reverse_keys=False):
        # The bookmark path is fixed. Only the length of a valid binary data field varies.
        fields = [(kBookmarkPath, [BACKGROUND]), (kBookmarkIconData, Data(b"x" * icon_data_bytes))]
        if reverse_keys:
            fields.reverse()
        raw = Bookmark([(1, dict(fields))]).to_bytes()
        alias = background_alias()
        with TemporaryDirectory() as scratch:
            root = Path(scratch)
            mount = root / "mount"
            mount.mkdir()
            for name in reversed(positions):
                (mount / name).touch()
            (mount / BACKGROUND).touch()
            source = root / "background.bookmark"
            source.write_bytes(raw)
            with patch.object(Alias, "for_file", return_value=alias) as make_alias:
                layout.configure(mount, source)
            make_alias.assert_called_once_with(str(mount / BACKGROUND))

            path = mount / ".DS_Store"
            with DSStore.open(str(path), "r") as store:
                keys = [(e.filename, e.code) for e in store]
                self.assertCountEqual(keys, [(".", c) for c in (b"vSrn", b"icvl", b"bwsp", b"icvp", b"pBBk")]
                                      + [(name, b"Iloc") for name in positions])
                self.assertEqual(store["."]["vSrn"], (b"long", 1))
                self.assertEqual(store["."]["icvl"], (b"type", b"icnv"))
                self.assertEqual(store["."]["bwsp"]["WindowBounds"], "{{120, 90}, {660, 488}}")
                view = store["."]["icvp"]
                self.assertEqual((view["backgroundType"], view["iconSize"]), (2, 96))
                self.assertEqual(view["backgroundImageAlias"], alias.to_bytes())
                self.assertEqual(Alias.from_bytes(view["backgroundImageAlias"]).target.posix_path, "/" + BACKGROUND)
                self.assertEqual(store["."]["pBBk"].get(kBookmarkPath), [BACKGROUND])
                for name, point in positions.items():
                    self.assertEqual(tuple(store[name]["Iloc"]), point)
            # Decoding and encoding a bookmark can change its representation. Check the actual saved bytes too.
            root_bookmark = b"\x00\x00\x00\x01\x00.pBBkblob" + len(raw).to_bytes(4, "big")
            self.assertIn(root_bookmark + raw, path.read_bytes())
            readback = root / "readback.bookmark"
            layout.verify(mount, readback)
            self.assertEqual(readback.read_bytes(), Bookmark.from_bytes(raw).to_bytes())

    def test_small_image(self):
        # The earlier seven-record image reported a 2,224-byte decoded/re-encoded bookmark.
        self.check_layout(2084, PRIMARY)

    def test_release_image(self):
        # The encoding adds 140 bytes. At 2,640..2,692 bookmark bytes the old producer
        # fails on the primary Iloc. At 2,180..2,256 a plain bulk write can omit the last key.
        for size in (2036, 2040, 2092, 2096, 2116, 2120, 2500, 2552, 2556, 3928):
            with self.subTest(icon_data_bytes=size):
                self.check_layout(size, PRIMARY | EXTRAS, reverse_keys=True)

    def test_bookmark_larger_than_a_leaf(self):
        # 4,072 bookmark bytes plus 18 bytes of entry overhead exceed a leaf's 4,088 bytes.
        with self.assertRaisesRegex(ValueError, "page size"):
            self.check_layout(3932, PRIMARY | EXTRAS)


if __name__ == "__main__":
    unittest.main()
