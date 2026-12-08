#!/usr/bin/env python3
"""Rewrite the transform binding of a real HEIC encode for the C6 fixtures.

Usage: patch-heic-transform.py MODE INPUT OUTPUT

Modes:
  aux-only   Remove the primary item's `irot`/`imir` association, leaving the
             transform associated only with an auxiliary image item.
  identity   Rewrite the primary item's `irot` angle to 0 (the identity).

`heif-enc` writes `irot` on the primary item (and, with `-t`, on the thumbnail)
and has no switch for an identity rotation or an auxiliary-only transform.
`exiv2` cannot write BMFF, so the C6 fixtures start from a real `heif-enc`
output and rewrite only the item-property tables:

  - `aux-only` edits `ipma` (the item-to-property association table): the
    primary item loses its `irot` association, which stays on the thumbnail.
    `ipco` and the pixels are untouched, so the container still decodes the same
    40x30 image; only the primary's display transform changes.
  - `identity` rewrites the one-byte `irot` payload from angle 3 (270 degrees
    counter-clockwise) to angle 0. Every offset and every other byte is left
    alone: the output is the same size as the input.

`ipma` is shorter after `aux-only`, so the `meta` box shrinks and every absolute
`iloc` base offset into `mdat` moves by the same delta. The script patches those
offsets and refuses any input shape it does not understand rather than writing a
container with dangling pointers.

The script is deliberately strict: it requires a top-level `ftyp`/`meta`/`mdat`
file, a version-0 `iloc` with 32-bit offsets, extents with zero offsets, a
version-0 or -1 `ipma`, and exactly one transform property. It re-parses its own
output, checks every file offset still lands inside the file, and checks the
association it was asked to change. Any failed check exits non-zero with a
message and installs nothing. Python 3 standard library only.
"""

from __future__ import annotations

import os
import struct
import sys
import tempfile
from collections import namedtuple

Box = namedtuple("Box", "kind start payload end")


class PatchError(Exception):
    """A failed precondition. No output is installed when one is raised."""


def read_box(data: bytes, offset: int, limit: int) -> Box:
    """Read one box header in `offset..limit` and return its byte range."""
    if limit - offset < 8:
        raise PatchError(f"box at {offset} is shorter than a header")
    size, kind = struct.unpack_from(">I4s", data, offset)
    header = 8
    if size == 1:
        if limit - offset < 16:
            raise PatchError(f"box at {offset} is missing its 64-bit size")
        size = struct.unpack_from(">Q", data, offset + 8)[0]
        header = 16
    elif size == 0:
        size = limit - offset
    if size < header or offset + size > limit:
        raise PatchError(
            f"box {kind!r} at {offset} declares {size} bytes, past its parent"
        )
    return Box(kind, offset, offset + header, offset + size)


def boxes(data: bytes, start: int, end: int) -> list[Box]:
    """Every direct child of `start..end`, in document order."""
    found: list[Box] = []
    cursor = start
    while cursor < end:
        box = read_box(data, cursor, end)
        found.append(box)
        cursor = box.end
    return found


def find(boxes_: list[Box], kind: bytes) -> Box | None:
    for box in boxes_:
        if box.kind == kind:
            return box
    return None


def make_box(kind: bytes, payload: bytes) -> bytes:
    size = 8 + len(payload)
    if size > 0xFFFFFFFF:
        raise PatchError(f"{kind!r} is too large for a 32-bit box size")
    return struct.pack(">I4s", size, kind) + payload


class Container:
    """The parsed pieces of a `ftyp`/`meta`/`mdat` image container."""

    def __init__(self, data: bytes):
        self.data = data
        top = boxes(data, 0, len(data))
        kinds = [box.kind for box in top]
        if kinds != [b"ftyp", b"meta", b"mdat"]:
            raise PatchError(
                f"expected top-level ftyp/meta/mdat, found {[k.decode('latin1') for k in kinds]}"
            )
        self.meta = top[1]
        self.mdat = top[2]
        self.meta_children = boxes(data, self.meta.payload + 4, self.meta.end)

        pitm = find(self.meta_children, b"pitm")
        if pitm is None:
            raise PatchError("no pitm box: the primary item is unknown")
        version = data[pitm.payload]
        if version == 0:
            self.primary = struct.unpack_from(">H", data, pitm.payload + 4)[0]
        elif version == 1:
            self.primary = struct.unpack_from(">I", data, pitm.payload + 4)[0]
        else:
            raise PatchError(f"pitm version {version} is not 0 or 1")

        iprp = find(self.meta_children, b"iprp")
        if iprp is None:
            raise PatchError("no iprp box")
        iprp_children = boxes(data, iprp.payload, iprp.end)
        self.ipco = find(iprp_children, b"ipco")
        self.ipma = find(iprp_children, b"ipma")
        if self.ipco is None or self.ipma is None:
            raise PatchError("iprp needs both ipco and ipma")

        self.properties = boxes(data, self.ipco.payload, self.ipco.end)
        self.ipma_version, self.ipma_flags, self.entries = self._parse_ipma()
        self.item_types = self._parse_iinf()

    def _parse_ipma(self) -> tuple[int, bytes, list[dict]]:
        payload = self.data[self.ipma.payload : self.ipma.end]
        if len(payload) < 8:
            raise PatchError("ipma is too short for its header")
        version = payload[0]
        flags = payload[1:4]
        if version > 1:
            raise PatchError(f"ipma version {version} is not 0 or 1")
        id_bytes = 2 if version == 0 else 4
        assoc_bytes = 2 if flags[2] & 1 else 1
        # `entry_count` is a 32-bit field, unlike iinf's 16-bit one.
        count = struct.unpack_from(">I", payload, 4)[0]
        cursor = 8
        entries: list[dict] = []
        for _ in range(count):
            if cursor + id_bytes + 1 > len(payload):
                raise PatchError("ipma entry runs past the box")
            item = int.from_bytes(payload[cursor : cursor + id_bytes], "big")
            cursor += id_bytes
            assoc_count = payload[cursor]
            cursor += 1
            if cursor + assoc_count * assoc_bytes > len(payload):
                raise PatchError("ipma associations run past the box")
            associations = [
                int.from_bytes(payload[cursor + i * assoc_bytes : cursor + (i + 1) * assoc_bytes], "big")
                for i in range(assoc_count)
            ]
            cursor += assoc_count * assoc_bytes
            entries.append({"item": item, "assoc": associations, "width": assoc_bytes})
        if cursor != len(payload):
            raise PatchError(f"ipma has {len(payload) - cursor} trailing byte(s)")
        return version, flags, entries

    def _parse_iinf(self) -> dict[int, bytes]:
        iinf = find(self.meta_children, b"iinf")
        if iinf is None:
            return {}
        payload = self.data[iinf.payload : iinf.end]
        if len(payload) < 6:
            raise PatchError("iinf is too short for its header")
        version = payload[0]
        cursor = 6
        if version == 0:
            count = struct.unpack_from(">H", payload, 4)[0]
        else:
            count = struct.unpack_from(">I", payload, 4)[0]
            cursor = 8
        types: dict[int, bytes] = {}
        for _ in range(count):
            if cursor + 8 > len(payload):
                raise PatchError("iinf entry runs past the box")
            size, kind = struct.unpack_from(">I4s", payload, cursor)
            if kind != b"infe" or size < 16 or cursor + size > len(payload):
                raise PatchError("iinf holds a box that is not a usable infe")
            entry_version = payload[cursor + 8]
            if entry_version < 2:
                raise PatchError(f"infe version {entry_version} carries no item_type")
            id_bytes = 2 if entry_version == 2 else 4
            item = int.from_bytes(payload[cursor + 12 : cursor + 12 + id_bytes], "big")
            type_offset = cursor + 12 + id_bytes + 2
            types[item] = payload[type_offset : type_offset + 4]
            cursor += size
        return types

    def transform_indices(self) -> list[int]:
        """1-based `ipco` indices of every `irot`/`imir` property."""
        return [
            index
            for index, box in enumerate(self.properties, start=1)
            if box.kind in (b"irot", b"imir")
        ]

    def entry(self, item: int) -> dict | None:
        for entry in self.entries:
            if entry["item"] == item:
                return entry
        return None

    def transforms_for(self, item: int) -> list[int]:
        entry = self.entry(item)
        if entry is None:
            return []
        transforms = set(self.transform_indices())
        width = entry["width"]
        mask = 0x7FFF if width == 2 else 0x7F
        return [value & mask for value in entry["assoc"] if (value & mask) in transforms]

    def iloc_bases(self) -> list[tuple[int, int]]:
        """`(byte offset of the value, value)` for every absolute base offset."""
        iloc = find(self.meta_children, b"iloc")
        if iloc is None:
            raise PatchError("no iloc box")
        payload = self.data[iloc.payload : iloc.end]
        if payload[0] != 0:
            raise PatchError(f"iloc version {payload[0]} is not the supported 0")
        offset_size = payload[4] >> 4
        length_size = payload[4] & 0x0F
        base_size = payload[5] >> 4
        if (offset_size, length_size, base_size) != (4, 4, 4):
            raise PatchError(
                "iloc sizes are "
                f"offset {offset_size}, length {length_size}, base {base_size}; expected 4/4/4"
            )
        count = struct.unpack_from(">H", payload, 6)[0]
        cursor = 8
        found: list[tuple[int, int]] = []
        for _ in range(count):
            if cursor + 4 > len(payload):
                raise PatchError("iloc item runs past the box")
            cursor += 2  # item_ID
            cursor += 2  # data_reference_index
            if cursor + base_size + 2 > len(payload):
                raise PatchError("iloc base offset runs past the box")
            base = int.from_bytes(payload[cursor : cursor + base_size], "big")
            if base:
                if base < self.meta.end:
                    raise PatchError(
                        f"iloc base offset {base} points inside meta; only mdat-relative offsets are supported"
                    )
                found.append((iloc.payload + cursor, base))
            cursor += base_size
            extent_count = struct.unpack_from(">H", payload, cursor)[0]
            cursor += 2
            for _ in range(extent_count):
                if cursor + offset_size + length_size > len(payload):
                    raise PatchError("iloc extent runs past the box")
                extent_offset = int.from_bytes(payload[cursor : cursor + offset_size], "big")
                if extent_offset:
                    raise PatchError(
                        f"iloc extent offset {extent_offset} is not zero; only base-relative extents are supported"
                    )
                cursor += offset_size + length_size
        return found

    def rebuild(self, *, ipma_payload: bytes | None, iloc_payload: bytes | None) -> bytes:
        """Assemble the file with replaced `ipma`/`iloc` payloads."""
        meta_children = bytearray()
        for box in self.meta_children:
            if box.kind == b"ipma":
                assert ipma_payload is not None
                meta_children += make_box(b"ipma", ipma_payload)
            elif box.kind == b"iloc" and iloc_payload is not None:
                meta_children += make_box(b"iloc", iloc_payload)
            elif box.kind == b"iprp" and ipma_payload is not None:
                children = bytearray()
                for child in boxes(self.data, box.payload, box.end):
                    if child.kind == b"ipma":
                        children += make_box(b"ipma", ipma_payload)
                    else:
                        children += self.data[child.start : child.end]
                meta_children += make_box(b"iprp", bytes(children))
            else:
                meta_children += self.data[box.start : box.end]

        meta = make_box(b"meta", self.data[self.meta.payload : self.meta.payload + 4] + bytes(meta_children))
        return self.data[: self.meta.start] + meta + self.data[self.meta.end :]


def build_ipma(version: int, flags: bytes, entries: list[dict]) -> bytes:
    out = bytearray()
    out.append(version)
    out += flags
    out += struct.pack(">I", len(entries))
    for entry in entries:
        width = entry["width"]
        out += entry["item"].to_bytes(4 if version == 1 else 2, "big")
        out.append(len(entry["assoc"]))
        for value in entry["assoc"]:
            out += value.to_bytes(width, "big")
    return bytes(out)


def patch_aux_only(container: Container) -> bytes:
    transforms = container.transform_indices()
    if len(transforms) != 1:
        raise PatchError(
            f"expected exactly one irot/imir property, found {len(transforms)} at {transforms}"
        )
    transform = transforms[0]
    primary = container.entry(container.primary)
    if primary is None:
        raise PatchError(f"the primary item {container.primary} has no ipma entry")
    width = primary["width"]
    mask = 0x7FFF if width == 2 else 0x7F
    before = len(primary["assoc"])
    primary["assoc"] = [value for value in primary["assoc"] if (value & mask) != transform]
    if len(primary["assoc"]) == before:
        raise PatchError(f"the primary item {container.primary} is not associated with the transform")
    if container.transforms_for(container.primary):
        raise PatchError("the primary still associates a transform after removal")

    holders = [
        entry["item"]
        for entry in container.entries
        if entry["item"] != container.primary
        and any((value & (0x7FFF if entry["width"] == 2 else 0x7F)) == transform for value in entry["assoc"])
    ]
    image_types = {b"hvc1", b"hev1", b"avc1", b"vvc1", b"av01", b"grid", b"iovl"}
    images = [item for item in holders if container.item_types.get(item) in image_types]
    if not images:
        raise PatchError(
            "no auxiliary image item keeps the transform; holders were " + repr(holders)
        )

    ipma = build_ipma(container.ipma_version, container.ipma_flags, container.entries)
    rebuilt = container.rebuild(ipma_payload=ipma, iloc_payload=None)
    delta = len(rebuilt) - len(container.data)
    bases = container.iloc_bases()
    iloc = find(container.meta_children, b"iloc")
    assert iloc is not None
    iloc_payload = bytearray(container.data[iloc.payload : iloc.end])
    for position, base in bases:
        new_base = base + delta
        start = position - iloc.payload
        iloc_payload[start : start + 4] = new_base.to_bytes(4, "big")
    return container.rebuild(ipma_payload=ipma, iloc_payload=bytes(iloc_payload))


def patch_identity(container: Container) -> bytes:
    transforms = container.transforms_for(container.primary)
    irot_indices = [index for index in transforms if container.properties[index - 1].kind == b"irot"]
    if b"imir" in [container.properties[index - 1].kind for index in transforms]:
        raise PatchError("the primary carries an imir; an identity rewrite is ambiguous")
    if len(irot_indices) != 1:
        raise PatchError(
            f"expected exactly one irot on the primary, found {len(irot_indices)}"
        )
    irot = container.properties[irot_indices[0] - 1]
    if irot.end - irot.payload != 1:
        raise PatchError(f"irot payload is {irot.end - irot.payload} bytes, expected 1")

    patched = bytearray(container.data)
    patched[irot.payload] &= 0xFC  # clear the two angle bits; keep reserved bits
    if patched[irot.payload] & 0b11 != 0:
        raise PatchError("failed to write the identity angle")

    changed = {index for index, (old, new) in enumerate(zip(container.data, patched)) if old != new}
    if changed != {irot.payload}:
        raise PatchError(f"identity rewrite changed bytes {sorted(changed)}, expected only {irot.payload}")
    return bytes(patched)


def verify(output: bytes, mode: str, source: Container) -> None:
    """Re-parse the output and check the association the mode promises."""
    checked = Container(output)
    if checked.primary != source.primary:
        raise PatchError(f"primary item changed from {source.primary} to {checked.primary}")
    # Every extent must still land inside the file.
    iloc = find(checked.meta_children, b"iloc")
    assert iloc is not None
    payload = output[iloc.payload : iloc.end]
    count = struct.unpack_from(">H", payload, 6)[0]
    cursor = 8
    for _ in range(count):
        cursor += 4
        base = int.from_bytes(payload[cursor : cursor + 4], "big")
        cursor += 4
        extent_count = struct.unpack_from(">H", payload, cursor)[0]
        cursor += 2
        for _ in range(extent_count):
            length = int.from_bytes(payload[cursor + 4 : cursor + 8], "big")
            cursor += 8
            if base + length > len(output):
                raise PatchError(f"an extent at {base} with {length} bytes runs past the file")

    transforms = checked.transforms_for(checked.primary)
    if mode == "aux-only":
        if transforms:
            raise PatchError(f"the primary still associates transforms {transforms}")
    else:
        if not transforms:
            raise PatchError("the primary lost its irot association")
        angles = [
            (
                checked.properties[index - 1].kind,
                output[checked.properties[index - 1].payload] & 0b11,
            )
            for index in transforms
        ]
        if angles != [(b"irot", 0)]:
            raise PatchError(f"expected one identity irot on the primary, found {angles}")


def patch(mode: str, source: str, destination: str) -> None:
    if mode not in ("aux-only", "identity"):
        raise PatchError(f"unknown mode {mode!r}; expected aux-only or identity")
    with open(source, "rb") as handle:
        original = handle.read()

    container = Container(original)
    output = patch_aux_only(container) if mode == "aux-only" else patch_identity(container)
    verify(output, mode, container)

    directory = os.path.dirname(os.path.abspath(destination)) or "."
    descriptor, temp_path = tempfile.mkstemp(
        dir=directory, prefix=f".{os.path.basename(destination)}.", suffix=".tmp"
    )
    try:
        with os.fdopen(descriptor, "wb") as handle:
            handle.write(output)
        os.chmod(temp_path, os.stat(source).st_mode & 0o777)
        with open(temp_path, "rb") as handle:
            written = handle.read()
        if written != output:
            raise PatchError("the written bytes differ from the verified output")
        os.replace(temp_path, destination)
    except BaseException:
        if os.path.exists(temp_path):
            os.unlink(temp_path)
        raise


def main(argv: list[str]) -> int:
    if len(argv) != 4:
        print("usage: patch-heic-transform.py MODE INPUT OUTPUT", file=sys.stderr)
        return 2
    mode, source, destination = argv[1], argv[2], argv[3]
    if os.path.abspath(source) == os.path.abspath(destination):
        print("error: INPUT and OUTPUT must be different files", file=sys.stderr)
        return 1
    try:
        patch(mode, source, destination)
    except (PatchError, OSError) as error:
        print(f"error: {source}: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
