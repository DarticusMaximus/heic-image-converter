# Orientation cross-check — 2026-11-23

Recorded evidence for stage-02 feature 03, task 6. This is a local-only check;
it is never wired into `scripts/ci.sh`, `.github/workflows/`, or the cargo
tests, and it uses no network. The verbatim console output of the recorded run
is in `orientation.txt` next to this file.

## What the check does

`scripts/verify-orientation.sh` reads `src-tauri/tests/fixtures/manifest.json`
at run time, so the expected dimensions, corners, and `corner_tolerance` come
from the manifest rather than from constants in the script. A change to the
manifest changes the check.

For each fixture it:

1. Produces a decoded image with the fixture's documented path:
   - the eight orientation JPEGs are read directly by ImageMagick and the
     explicit operation for the EXIF tag is applied;
   - the HEIC fixtures are decoded by `heif-convert` and never by the app;
2. samples the four exact corners at `(0,0)`, `(w-1,0)`, `(0,h-1)`,
   `(w-1,h-1)` with ImageMagick (after `-depth 8`, so 8-bit and 16-bit sources
   compare on one scale);
3. requires the decoded width and height to equal the manifest's `decoded`
   facts exactly, and each corner's R, G, B and A channels to fall within the
   manifest's top-level `corner_tolerance` (currently 8);
4. prints one `PASS <file>` line, or stops on the first mismatch with the
   fixture, corner, channel, expected value, got value, delta, and tolerance.

A final `summary: 13 of 13 checks passed` line is printed only when all checks
pass. Any mismatch or tool problem exits non-zero.

## Reproduce

From the repository root:

```sh
./scripts/verify-orientation.sh
```

The script requires `magick` (ImageMagick 7), `heif-convert` (libheif), and
`python3`; a preflight fails with a clear message when one is missing. It needs
no network and writes only to a temporary directory removed on exit.

The two primitive commands behind each layer are:

```sh
# JPEG: explicit operation for the tag, then sample the exact corners
magick src-tauri/tests/fixtures/orientation-6.jpg -rotate 90 -depth 8 \
  -format '%w %h\n%[pixel:p{0,0}]\n%[pixel:p{w-1,0}]\n%[pixel:p{0,h-1}]\n%[pixel:p{w-1,h-1}]\n' \
  info:

# HEIC: container decode alone, then sample the exact corners
heif-convert src-tauri/tests/fixtures/rotated.heic /tmp/rotated.png
magick /tmp/rotated.png -depth 8 \
  -format '%w %h\n%[pixel:p{0,0}]\n%[pixel:p{w-1,0}]\n%[pixel:p{0,h-1}]\n%[pixel:p{w-1,h-1}]\n' \
  info:
```

For `exif-orientation.heic` the second command gains `-rotate 90` (the explicit
EXIF-6 operation) between the read and `-depth 8`. For `deep10-rotated.heic` it
gains `-depth 8` to collapse the 16-bit PNG that `heif-convert` writes.

## Tool versions

| Tool | Version |
|---|---|
| ImageMagick (`magick -version`, first line) | `Version: ImageMagick 7.1.2-34 Q16-HDRI x86_64 c5d4ca8a0:20261014 https://imagemagick.org` |
| `heif-convert --version` | `1.23.6` (reports `libheif: 1.23.6`, `plugin path: /usr/lib/libheif`) |
| Python | `Python 3.14.8` |

Run date: 2026-11-23. Re-running the script produced byte-identical output
(two runs diffed empty), so the check is deterministic on this machine.

## The eight EXIF orientations

The source JPEGs are visually identical (40x30: red TL, green TR, blue BL,
white BR) and carry only the EXIF tag. Each row applies the explicit
ImageMagick operation for that tag; the last two columns are the manifest's
`decoded` facts that the sampled corners must match within tolerance 8.

| EXIF | Operation | Output | Measured dimensions | Expected corners (TL, TR, BL, BR) |
|---|---|---|---|---|
| 1 | identity | unchanged | 40x30 | red, green, blue, white |
| 2 | `-flop` | mirror horizontal | 40x30 | green, red, white, blue |
| 3 | `-rotate 180` | rotate 180° | 40x30 | white, blue, green, red |
| 4 | `-flip` | mirror vertical | 40x30 | blue, white, red, green |
| 5 | `-transpose` | flip across the main diagonal | 30x40 | red, blue, green, white |
| 6 | `-rotate 90` | rotate 90° clockwise | 30x40 | blue, red, white, green |
| 7 | `-transverse` | flip across the anti-diagonal | 30x40 | white, green, blue, red |
| 8 | `-rotate 270` | rotate 270° clockwise | 30x40 | green, white, red, blue |

`-auto-orient` is deliberately absent. On this machine (ImageMagick
7.1.2-34) it is wrong for EXIF 7 and returns white quadrants, while the
explicit `-transverse` produces the manifest corners. The other seven values
are also expressed explicitly, so ImageMagick is never asked to interpret the
tag itself.

## The 13 checks

| # | Check | Decode path | Operation applied | Expected |
|---|---|---|---|---|
| 1 | `orientation-1.jpg` | ImageMagick | identity | 40x30, red/green/blue/white |
| 2 | `orientation-2.jpg` | ImageMagick | `-flop` | 40x30, green/red/white/blue |
| 3 | `orientation-3.jpg` | ImageMagick | `-rotate 180` | 40x30, white/blue/green/red |
| 4 | `orientation-4.jpg` | ImageMagick | `-flip` | 40x30, blue/white/red/green |
| 5 | `orientation-5.jpg` | ImageMagick | `-transpose` | 30x40, red/blue/green/white |
| 6 | `orientation-6.jpg` | ImageMagick | `-rotate 90` | 30x40, blue/red/white/green |
| 7 | `orientation-7.jpg` | ImageMagick | `-transverse` | 30x40, white/green/blue/red |
| 8 | `orientation-8.jpg` | ImageMagick | `-rotate 270` | 30x40, green/white/red/blue |
| 9 | `rotated.heic` | `heif-convert` alone | none | 120x160, blue/red/white/green |
| 10 | `container-exif-rotate.heic` | `heif-convert` alone | none | 30x40, blue/red/white/green |
| 11 | `container-exif-mirror.heic` | `heif-convert` alone | none | 40x30, green/red/white/blue |
| 12 | `exif-orientation.heic` | `heif-convert` then EXIF-6 op | `-rotate 90` | 30x40, blue/red/white/green |
| 13 | `deep10-rotated.heic` | `heif-convert` then `-depth 8` | none | 30x40, blue/red/white/green |

Checks 10 and 11 are the precedence argument: `heif-convert` applies only the
container transform and ignores EXIF, and its output already matches the
manifest. Applying the file's EXIF tag on top would rotate or mirror these
files a second time. Check 12 is the composed reference the app implements for
an EXIF-only HEIC: `heif-convert` returns the 40x30 container pixels, and the
explicit EXIF-6 rotation turns them into the 30x40 upright result.

## Tolerance edges

Dimensions are compared exactly; only corner channels use the tolerance.
Measured maximum per-fixture RGB deltas against the manifest in this run:

| Fixture | Max RGB delta | Tolerance |
|---|---|---|
| `orientation-1.jpg` … `orientation-8.jpg` | 1 | 8 |
| `rotated.heic` | 1 | 8 |
| `container-exif-rotate.heic` | 1 | 8 |
| `container-exif-mirror.heic` | 1 | 8 |
| `exif-orientation.heic` | 0 | 8 |
| `deep10-rotated.heic` | 2 | 8 |

The largest edge is the 10-bit fixture, where forcing `-depth 8` differs from
the manifest's `Rgb16`-recorded corners by at most 2 per channel — still well
inside the tolerance of 8. The JPEG corners differ by at most 1 because
`decoded` was recorded from a decoded JPEG whose samples sit within one step of
the source palette. No fixture comes close to the tolerance, and the
dimension/pose assertions carry the real weight of the check.

## What each layer proves, and does not

- **JPEG `decoded` facts.** They were recorded by the app. ImageMagick's
  explicit operations corroborate them here; this is a second implementation
  of the rotations, not a second independent source of truth. The independent
  truth for the eight EXIF values is the literal spec matrix in CI, which
  involves no decoder at all.
- **HEIC checks.** `heif-convert` shares libheif with the app. Checks 9–13
  therefore verify the reference CLI's behaviour and the container/EXIF
  composition (container transform present, EXIF ignored or applied only in
  the composed EXIF-only case). They do **not** verify a second HEIC codec.
- **Independent HEIC evidence.** That evidence is the container structure
  itself: the `heif-info` reports recorded for the fixtures, the `ipco` walk in
  the source-review suite, and the two-transform fixtures that make a
  double-application observable.
- **Scope.** This recording is local evidence for the orientation path on this
  machine and toolchain. It is not a CI gate, does not run on other platforms,
  and would need to be repeated if any of the three tools or the fixtures
  changed.
