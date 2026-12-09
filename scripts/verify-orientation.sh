#!/usr/bin/env bash
#
# Local-only orientation cross-check for "HEIC Image Converter".
#
# This is recorded evidence, not a test gate: it is never wired into
# scripts/ci.sh, .github/workflows/, or cargo, and it uses no network. It
# requires `magick` (ImageMagick 7), `heif-convert` (libheif), and python3.
#
# What it does:
#   * For orientation-1.jpg ... orientation-8.jpg it applies the explicit
#     ImageMagick operation for the EXIF tag, samples the four exact corners at
#     (0,0), (w-1,0), (0,h-1), (w-1,h-1), and compares dimensions and corner
#     RGB(A) values with the manifest's `decoded` facts within the manifest's
#     `corner_tolerance`.
#   * For rotated.heic, container-exif-rotate.heic, and
#     container-exif-mirror.heic it decodes with `heif-convert` alone (no EXIF
#     application). Matching the manifest proves the container transform
#     already produced the upright pixels, so adding EXIF would double-rotate.
#   * For exif-orientation.heic it decodes with `heif-convert` (container only,
#     so 40x30) and then applies the explicit EXIF-6 operation (`-rotate 90`),
#     requiring the 30x40 upright corners the app produces.
#   * For deep10-rotated.heic it decodes with `heif-convert`, forces -depth 8,
#     and requires the 30x40 rotated palette corners.
#
# CAVEAT: never use ImageMagick's -auto-orient here. On this machine
# (ImageMagick 7.1.2-34) -auto-orient is wrong for EXIF orientation 7: it
# returns white quadrants. The explicit -transverse is correct. Every other
# value is also expressed as the explicit operation, so the script never asks
# ImageMagick to interpret the tag itself.
#
# What it does not prove:
#   * The JPEG `decoded` facts were recorded by the app; ImageMagick's explicit
#     operations corroborate them, they are not a second independent source.
#   * `heif-convert` shares libheif with the app. The HEIC checks verify the
#     reference CLI's behaviour and the container/EXIF composition, not a
#     second HEIC codec.
#   * The independent truth for the eight EXIF values is the literal spec
#     matrix in CI, which involves no decoder at all.
#
# Usage: scripts/verify-orientation.sh
# Exit: 0 only when all 13 checks pass; 1 on the first mismatch, a tool problem,
# or a short run.

set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"

fixtures_dir="$repo_root/src-tauri/tests/fixtures"
manifest="$fixtures_dir/manifest.json"

TOTAL_CHECKS=13
passed=0

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

require_tools() {
  local tool
  for tool in magick heif-convert python3; do
    command -v "$tool" >/dev/null 2>&1 ||
      die "required tool not found: $tool (install ImageMagick 7, libheif, and python3; this script is local-only and never runs in CI)"
  done
}

require_tools

[ -f "$manifest" ] || die "manifest not found: $manifest"
[ -d "$fixtures_dir" ] || die "fixture directory not found: $fixtures_dir"

work_dir="$(mktemp -d "${TMPDIR:-/tmp}/verify-orientation.XXXXXX")"
trap 'rm -rf "$work_dir"' EXIT

# Snapshot a decoded image: dimensions on the first line, then the four exact
# corners as ImageMagick prints them. `-depth 8` keeps Q16 output in 0-255 so
# 8-bit and 16-bit sources compare on the same scale.
snapshot() {
  local image=$1
  shift
  magick "$image" "$@" -depth 8 \
    -format '%w %h\n%[pixel:p{0,0}]\n%[pixel:p{w-1,0}]\n%[pixel:p{0,h-1}]\n%[pixel:p{w-1,h-1}]\n' \
    info:
}

# Compare a snapshot against the manifest entry named by $1. Prints one PASS
# line on success; on failure prints a readable reason to stderr and exits 1.
compare() {
  local label=$1
  local got_file=$2

  python3 - "$label" "$got_file" "$manifest" <<'PY'
import json
import re
import sys

label, got_path, manifest_path = sys.argv[1:4]

with open(manifest_path, "r", encoding="utf-8") as handle:
    manifest = json.load(handle)

tolerance = manifest["corner_tolerance"]
entries = {fixture["file"]: fixture for fixture in manifest["fixtures"]}
if label not in entries:
    sys.exit(f"FAIL {label}: no manifest entry")
fixture = entries[label]
decoded = fixture.get("decoded")
if not decoded:
    sys.exit(f"FAIL {label}: manifest has no `decoded` facts")

with open(got_path, "r", encoding="utf-8") as handle:
    lines = [line.strip() for line in handle if line.strip()]

if len(lines) != 5:
    sys.exit(f"FAIL {label}: could not sample dimensions and four corners")

def fail(message):
    sys.exit(f"FAIL {label}: {message}")

try:
    got_width, got_height = (int(part) for part in lines[0].split())
except ValueError:
    fail(f"unreadable dimensions {lines[0]!r}")

want_width = decoded["width"]
want_height = decoded["height"]
if (got_width, got_height) != (want_width, want_height):
    fail(f"dimensions expected {want_width}x{want_height}, got {got_width}x{got_height}")

pixel_re = re.compile(r"^(?:srgb|srgba)\(([^)]*)\)$", re.IGNORECASE)

def parse_pixel(text):
    match = pixel_re.match(text)
    if not match:
        fail(f"unreadable pixel sample {text!r}")
    parts = [part.strip() for part in match.group(1).split(",")]
    if len(parts) not in (3, 4):
        fail(f"unexpected pixel sample {text!r} (want 3 or 4 channels)")
    try:
        channels = [int(round(float(part.rstrip("%")) * (2.55 if part.endswith("%") else 1))) for part in parts]
    except ValueError:
        fail(f"unreadable pixel sample {text!r}")
    if len(channels) == 3:
        channels.append(255)  # no alpha channel in the decode: treat as opaque
    return channels

positions = ["TL", "TR", "BL", "BR"]
channel_names = ["red", "green", "blue", "alpha"]

for index, position in enumerate(positions):
    expected = decoded["corners"][index]
    got = parse_pixel(lines[index + 1])
    for channel in range(4):
        delta = abs(got[channel] - expected[channel])
        if delta > tolerance:
            fail(
                f"corner {position} {channel_names[channel]} channel expected "
                f"{expected[channel]}, got {got[channel]} (delta {delta} > tolerance {tolerance})"
            )

print(f"PASS {label}")
PY
}

# --- JPEG: explicit per-tag ImageMagick operation -------------------------

check_jpeg() {
  local file=$1
  shift
  snapshot "$fixtures_dir/$file" "$@" >"$work_dir/got.txt"
  compare "$file" "$work_dir/got.txt"
  passed=$((passed + 1))
}

check_jpeg orientation-1.jpg                       # EXIF 1: identity
check_jpeg orientation-2.jpg -flop                 # EXIF 2: mirror horizontal
check_jpeg orientation-3.jpg -rotate 180           # EXIF 3: rotate 180
check_jpeg orientation-4.jpg -flip                 # EXIF 4: mirror vertical
check_jpeg orientation-5.jpg -transpose            # EXIF 5: transpose
check_jpeg orientation-6.jpg -rotate 90            # EXIF 6: rotate 90 CW
check_jpeg orientation-7.jpg -transverse           # EXIF 7: transverse
check_jpeg orientation-8.jpg -rotate 270           # EXIF 8: rotate 270 CW

# --- HEIC: heif-convert alone, no EXIF application ------------------------

decode_heic() {
  local file=$1
  local output="$work_dir/${file%.heic}.png"
  if ! heif-convert "$fixtures_dir/$file" "$output" >"$work_dir/heif-convert.log" 2>&1; then
    printf 'error: heif-convert failed for %s:\n' "$file" >&2
    cat "$work_dir/heif-convert.log" >&2
    exit 1
  fi
  printf '%s\n' "$output"
}

check_container_heic() {
  local file=$1
  local image
  image="$(decode_heic "$file")"
  snapshot "$image" >"$work_dir/got.txt"
  compare "$file" "$work_dir/got.txt"
  passed=$((passed + 1))
}

# Container transform only: heif-convert already produced upright pixels, so
# these must match the manifest without any EXIF operation.
check_container_heic rotated.heic
check_container_heic container-exif-rotate.heic
check_container_heic container-exif-mirror.heic

# --- EXIF-only HEIC: container decode, then the explicit EXIF-6 rotation --

check_exif_only_heic() {
  local file=$1
  local orientation=$2
  local image
  image="$(decode_heic "$file")"
  snapshot "$image" -rotate "$orientation" >"$work_dir/got.txt"
  compare "$file" "$work_dir/got.txt"
  passed=$((passed + 1))
}

check_exif_only_heic exif-orientation.heic 90

# --- 10-bit rotated HEIC: container decode, depth forced to 8 ------------

check_ten_bit_heic() {
  local file=$1
  local image
  image="$(decode_heic "$file")"
  snapshot "$image" -depth 8 >"$work_dir/got.txt"
  compare "$file" "$work_dir/got.txt"
  passed=$((passed + 1))
}

check_ten_bit_heic deep10-rotated.heic

# --- Summary --------------------------------------------------------------

printf 'summary: %d of %d checks passed\n' "$passed" "$TOTAL_CHECKS"

if [ "$passed" -ne "$TOTAL_CHECKS" ]; then
  printf 'error: %d of %d checks passed\n' "$passed" "$TOTAL_CHECKS" >&2
  exit 1
fi
