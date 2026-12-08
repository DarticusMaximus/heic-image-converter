#!/usr/bin/env python3
"""Copy INPUT to OUTPUT with its single IFD0 Orientation changed from 1 to 6.

Usage: patch-exif-orientation.py INPUT OUTPUT

`heif-enc` turns a JPEG's EXIF orientation into container `irot`/`imir`
transforms at encode time, so an "EXIF-only" HEIC cannot be produced by tagging
the source JPEG. `exiv2` will not write the tag back either ("Writing to BMFF
images is not supported"), which leaves patching the encoded bytes. The result
is one fixture: a HEIC whose stored image is 40x30 with no container rotation
and whose EXIF Orientation claims 6, which is what
`stage-02/feature-03-orientation-truth` exists to fix.

The script is deliberately strict. It finds the file's only TIFF header,
requires exactly one IFD0 `Exif.Image.Orientation` entry (tag 0x0112, type
SHORT, count 1), requires its current value to be 1, and rewrites only those
two inline value bytes with the TIFF header's byte order. Every other byte,
and every offset in the file, is left alone: the output is the same size as
the input. Any failed check exits non-zero with a message and installs nothing.
Python 3 standard library only.
"""

from __future__ import annotations

import os
import struct
import sys
import tempfile

TAG_ORIENTATION = 0x0112
TYPE_SHORT = 3
EXPECTED_VALUE = 1
NEW_VALUE = 6

TIFF_MAGIC = ((b"II*\x00", "<"), (b"MM\x00*", ">"))


class PatchError(Exception):
    """A failed precondition. No output is installed when one is raised."""


def find_tiff_header(data: bytes) -> tuple[int, str]:
    """Return the byte offset and byte order of the file's only TIFF header."""
    found: list[tuple[int, str]] = []
    for magic, order in TIFF_MAGIC:
        start = 0
        while True:
            offset = data.find(magic, start)
            if offset < 0:
                break
            found.append((offset, order))
            start = offset + 1
    if not found:
        raise PatchError("no TIFF header (II*\\0 or MM\\0*) found")
    if len(found) > 1:
        offsets = ", ".join(str(offset) for offset, _ in sorted(found))
        raise PatchError(
            f"expected exactly one TIFF header, found {len(found)} at byte offsets {offsets}"
        )
    return found[0]


def locate_orientation(data: bytes) -> tuple[int, str, int]:
    """Return (value offset, byte order, current value) of the IFD0 tag.

    Only IFD0 is inspected: the tag this corpus needs is written there by
    `heif-enc`, and following the Exif sub-IFD or a thumbnail's IFD would make
    "exactly one entry" ambiguous.
    """
    tiff, order = find_tiff_header(data)
    if tiff + 8 > len(data):
        raise PatchError("TIFF header is truncated")

    ifd_offset = struct.unpack_from(f"{order}I", data, tiff + 4)[0]
    if ifd_offset < 8:
        raise PatchError(f"IFD0 offset {ifd_offset} overlaps the TIFF header")
    ifd = tiff + ifd_offset
    if ifd + 2 > len(data):
        raise PatchError(f"IFD0 offset {ifd_offset} points past the end of the file")

    count = struct.unpack_from(f"{order}H", data, ifd)[0]
    entries = ifd + 2
    if entries + count * 12 + 4 > len(data):
        raise PatchError(f"IFD0 claims {count} entries, past the end of the file")

    matches = [
        entries + index * 12
        for index in range(count)
        if struct.unpack_from(f"{order}H", data, entries + index * 12)[0] == TAG_ORIENTATION
    ]
    if not matches:
        raise PatchError("no IFD0 Exif.Image.Orientation (tag 0x0112) entry found")
    if len(matches) > 1:
        raise PatchError(
            f"expected exactly one IFD0 Exif.Image.Orientation entry, found {len(matches)}"
        )

    entry = matches[0]
    _, entry_type, entry_count = struct.unpack_from(f"{order}HHI", data, entry)
    if entry_type != TYPE_SHORT:
        raise PatchError(f"Orientation type is {entry_type}, expected SHORT ({TYPE_SHORT})")
    if entry_count != 1:
        raise PatchError(f"Orientation count is {entry_count}, expected 1")

    # Type SHORT with count 1 stores its value inline in the entry's 4-byte
    # value field, so the first two bytes are the value and the last two are
    # padding that must stay untouched.
    value_offset = entry + 8
    value = struct.unpack_from(f"{order}H", data, value_offset)[0]
    return value_offset, order, value


def verify_patch(original: bytes, patched: bytes, value_offset: int, order: str) -> None:
    """Assert the patched bytes differ from the input only at the value."""
    if len(patched) != len(original):
        raise PatchError(
            f"file size changed: {len(original)} bytes in, {len(patched)} bytes out"
        )
    if patched[:value_offset] != original[:value_offset]:
        raise PatchError("bytes before the Orientation value changed")
    if patched[value_offset + 2 :] != original[value_offset + 2 :]:
        raise PatchError("bytes after the Orientation value changed")
    if patched[value_offset : value_offset + 2] != NEW_VALUE.to_bytes(
        2, "little" if order == "<" else "big"
    ):
        raise PatchError("Orientation value bytes are not 6 in the TIFF byte order")

    offset, parsed_order, value = locate_orientation(patched)
    if (offset, parsed_order, value) != (value_offset, order, NEW_VALUE):
        raise PatchError(
            "patched file does not re-read as one EXIF Orientation of 6 "
            f"(offset {offset}, order {parsed_order!r}, value {value})"
        )


def patch(source: str, destination: str) -> None:
    with open(source, "rb") as handle:
        original = handle.read()

    value_offset, order, value = locate_orientation(original)
    if value != EXPECTED_VALUE:
        raise PatchError(
            f"Orientation is already {value}, expected {EXPECTED_VALUE}; "
            "refusing to touch a rotated or unexpected file"
        )

    patched = bytearray(original)
    patched[value_offset : value_offset + 2] = NEW_VALUE.to_bytes(
        2, "little" if order == "<" else "big"
    )
    verify_patch(original, bytes(patched), value_offset, order)

    # Write beside the destination and rename, so a failure can never leave a
    # half-written or unverified file behind.
    directory = os.path.dirname(os.path.abspath(destination)) or "."
    descriptor, temp_path = tempfile.mkstemp(
        dir=directory, prefix=f".{os.path.basename(destination)}.", suffix=".tmp"
    )
    try:
        with os.fdopen(descriptor, "wb") as handle:
            handle.write(patched)
        os.chmod(temp_path, os.stat(source).st_mode & 0o777)
        size = os.path.getsize(temp_path)
        if size != len(original):
            raise PatchError(
                f"file size changed on disk: {len(original)} bytes in, {size} bytes out"
            )
        with open(temp_path, "rb") as handle:
            written = handle.read()
        verify_patch(original, written, value_offset, order)
        os.replace(temp_path, destination)
    except BaseException:
        if os.path.exists(temp_path):
            os.unlink(temp_path)
        raise


def main(argv: list[str]) -> int:
    if len(argv) != 3:
        print("usage: patch-exif-orientation.py INPUT OUTPUT", file=sys.stderr)
        return 2
    source, destination = argv[1], argv[2]
    if os.path.abspath(source) == os.path.abspath(destination):
        print("error: INPUT and OUTPUT must be different files", file=sys.stderr)
        return 1
    try:
        patch(source, destination)
    except (PatchError, OSError) as error:
        print(f"error: {source}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
