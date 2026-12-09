# Fixture corpus

Small, synthetic images that the Rust test suite decodes and converts. Every
fixture is drawn locally by `generate.sh` and licensed `GPL-3.0-or-later`,
matching the `provenance.license` each manifest entry records; the only
non-generated asset in the corpus is the pinned `icc/sP3-display-p3.icc`
profile, licensed `CC0-1.0`. No photograph or staff image is present, and
nothing in the corpus is non-redistributable. The generator is deterministic:
re-running it reproduces the same bytes, which is why the manifest hashes stay
stable.

`manifest.json` (schema version 2) is the contract and the single source of
truth. For each fixture it records the format, the tags that justify the
fixture's place, a one-sentence `about`, its `provenance`, the generated `bytes`
and `sha256`, the per-channel source bit depth, EXIF orientation or frame count
where relevant, any embedded ICC profile, the decoded
dimensions/colour/corners, the optional `capture` block (hand-authored capture
facts for the two metadata fixtures, null elsewhere), the optional `expected`
and `defect` fields a gap would use (both null for every current fixture), and
the expected PNG and JPEG output. It also pins the corpus's
`assets` array. The integrity suite in `src-tauri/src/fixture_corpus.rs` reads
the manifest and fails when the directory contents, a file or asset hash, a
decode fact, a conversion output, the coverage of formats and awkward cases, or
the generated table below drifts from it.

Each fixture is at most **1.5 MiB** and the corpus totals at most **6 MiB**,
counting fixture bytes only — this README, `manifest.json`, `generate.sh`,
`patch-exif-orientation.py`, `patch-heic-transform.py`, and the `icc/` profile
are outside that budget. As of the current generator run the corpus holds 47
fixtures (45 decodable plus the two named corrupt inputs) totalling 2,674,530
bytes, and one asset. The
generated table below carries each file's size; the count and the budgets are
enforced by the integrity suite, so this paragraph is a snapshot and the suite
is the contract.

## Provenance and licensing

Every fixture carries a `provenance` object with a `kind`, a `detail` string, a
`license`, and an optional `url`:

- `kind` is exactly `generated` or `published`. A `published` fixture must carry
  an `https://` URL and a redistributable `license`; a `generated` fixture must
  have a null `url`, because there is nothing to link to.
- `detail` names the generator and process for a generated fixture, or the
  source and retrieval note for a published one. `license` is the license the
  bytes may be redistributed under.

The corpus is entirely `generated` except for one pinned asset,
`icc/sP3-display-p3.icc` (CC0-1.0, 480 bytes). That file is not a fixture; it
lives in the manifest's `assets` array and is pinned by size and SHA-256 exactly
like one (see [ICC asset](#icc-asset)). No personal, staff, or otherwise
non-redistributable image may enter the corpus: the policy is synthetic or CC0
only.

## Defect model

`decoded` records what the application's decoder produces today. The schema
keeps an `expected` block — the same shape as `decoded`, holding the correct
facts — and a `defect` block naming the gap and the stage-02 feature that owns
it, so a future divergence has a declared place to live. **No fixture declares
either one today:** every entry's `expected` and `defect` are null, and
`fixture_corpus::no_fixture_declares_an_open_defect` guards that, along with
`exif-orientation.heic`'s recorded 30x40 facts.

The rules the suite enforces when a gap is declared:

- `expected` is never standalone: it always comes with a `defect` explaining why
  `decoded` differs.
- A `defect` may stand alone only when the correct behavior cannot be written as
  decoded facts.
- `defect.owning` must equal one of the stage-02 feature ids in
  `STAGE_02_FEATURES` in `src-tauri/src/fixture_corpus.rs`, compared exactly. A
  prefix or a typo does not pass.

Feature 02 resolved its declared defect: the PM decision of 2026-11-20 settled
the multi-frame criterion in favour of first-frame conversion, so
`multipage.tiff`'s `defect` block is deleted and the behavior is asserted by the
matrix (see [Multi-frame inputs](#multi-frame-inputs)). Feature 03 promoted the
last one: `exif-orientation.heic` used to record a 40x30 stored-and-unrotated
decode against a 30x40 `expected`; it now records 30x40 upright with the
orientation-6 corners, and its `expected` and `defect` blocks are deleted.

`exif-orientation.heic` carries EXIF Orientation 6 and **no** container
transform: the generator encodes with `heif-enc` and then patches the tag in
place, because `heif-enc` would otherwise write the rotation into the container.
It decodes 30x40 upright only because a HEIC whose primary carries no transform
still gets its EXIF orientation applied. Its container-free counterexamples are
the two precedence fixtures: `container-exif-rotate.heic` (`irot` 270° ccw **and**
EXIF 6) decodes 30x40 upright, and `container-exif-mirror.heic` (`imir`
horizontal **and** EXIF 2) decodes 40x30 mirrored — in both, applying the EXIF
tag on top of libheif's decode would rotate or mirror a second time.

`aux-transform-exif.heic` and `identity-irot-exif.heic` pin the two false
positives the detector must ignore. The first is a real
`heif-enc --rotate-cw 90 -t 20` encode: the thumbnail keeps the `irot` 270° ccw
while the primary's association is removed, so only the thumbnail carries a
transform. The second rewrites the `irot` angle to 0, an identity transform on
the primary. Both carry EXIF Orientation 6 and must decode 30x40 upright; a
detector that counted any `irot` in `ipco`, or treated angle 0 as a rotation,
would leave them 40x30. `deep10-rotated.heic` is `irot` 270° ccw at 10-bit and
decodes 30x40 `Rgb16`, so a container rotation does not truncate the depth.

## Multi-frame inputs

Multi-frame files convert their **first frame/page** deterministically and are
not rejected (PM decision, 2026-11-20; the earlier stage criterion that asked for
a per-file failure was withdrawn). Three fixtures carry the case, and the matrix
asserts facts that only the kept frame can produce:

| Fixture | Kept frame | Evidence asserted by the matrix |
| --- | --- | --- |
| `multipage.tiff` | page 1, red `#e02020` | output corners are page 1's red; the test decodes page 2 itself and proves it is blue `#2040e0` |
| `anim.gif` | frame 1, red `#e02020` | output is pixel-identical to frame 1; frames 2 and 3 decode to green `#20c020` and blue `#2040e0` |
| `burst.heic` | primary image, 40x30 | output is the primary's 40x30 quadrant image, never the 20x15 black auxiliary |

`format_matrix::multi_frame_inputs_convert_their_first_frame` asserts all three
succeed and encodes each twice to byte-identical output, so the choice is
deterministic rather than incidental. The batch suite also proves
`multipage.tiff` converts successfully beside `truncated.jpg` and `garbage.png`
in every output format.

## Metadata fixtures

The two `metadata.*` fixtures carry the fields the metadata policy must reason
about. `metadata.jpg` stores all three EXIF dates, both offsets, Make/Model, GPS,
classic IPTC-IIM (caption, keywords, and byline in an APP13 Photoshop IRB), and
the CC0 Display P3 profile, with no `Orientation` tag. `metadata.heic` is the
same picture through `heif-enc`, which carries the EXIF as a HEIC `Exif` item and
the profile as `colr`/`prof` but **drops the IPTC**: HEIC has no IPTC box in this
seam, so it is the one format in the corpus that cannot carry IPTC at all,
input or output.

The shipped metadata rule is per output format:

| Field | JPEG output | PNG output | HEIC output |
| --- | --- | --- | --- |
| Capture date and offset | kept in APP1 `Exif` | kept in an `eXIf` chunk | not written |
| ICC profile | kept in APP2 `ICC_PROFILE` | kept in `iCCP` | not written |
| GPS, Make/Model, camera settings, `Orientation`, modified time | never | never | never |
| XMP, IPTC/Photoshop IRB (APP13), COM/text, PNG text chunks, `tIME` | never | never | never |

The `capture` block the generated table cannot derive is hand-authored from the
`generate.sh` recipe: `date_time_original`, `offset_time_original`,
`date_time_digitized`, `offset_time_digitized`, `date_time`, and `gps`. Only
`metadata.jpg` and `metadata.heic` declare one; every other fixture's `capture`
is null. `fixture_corpus::metadata_fixtures_carry_the_declared_capture_facts`
compares the block against the fixture bytes, and
`fixture_corpus::render_manifest_preserves_capture_facts` proves the ignored
updater preserves it byte for byte, so refreshing a hash never erases it.

`format_matrix::metadata_fixture_outputs_carry_no_iptc` converts both fixtures to
JPEG, PNG, and HEIC at both matrix presets — 12 outputs — and asserts every one
is free of it, using the per-format carrier: a JPEG APP13 segment with the
`Photoshop 3.0\0` header, a PNG text chunk (`iTXt`/`zTXt`/`tEXt`, any of which
could frame an IPTC payload), or a HEIC text/`Exif` box. A synthetic in-test
JPEG APP13 IRB control proves the walk really reports IPTC, so the negative
result is not a blind reader. The source positive control (`metadata.jpg`'s
APP13 begins the `8BIM` IPTC-IIM resource 0x0404) keeps the fixture honest. The
separate 255-output metadata gate (`outputs_carry_exactly_the_kept_metadata`) is
unchanged.

## Corner convention

Corners are sampled from the *decoded* image — after EXIF orientation and HEIC
container rotation have been applied — at top-left, top-right, bottom-left, and
bottom-right, in that order (`CORNER_NAMES`). Each corner is 8-bit RGBA; 12- and
16-bit inputs are converted to 8-bit RGBA before sampling, so a corner is always
four bytes.

The authoring palette is `R` = `#e02020`, `G` = `#20c020`, `B` = `#2040e0`,
`W` = `#f0f0f0`, the grays `#202020` / `#606060` / `#a0a0a0` / `#e0e0e0`, and
fully transparent `#00000000`. Two further sets join it:

- the wide-gamut fixtures use the display-P3 primaries `#ff0000` / `#00ff00` /
  `#0000ff` plus white `#ffffff` in the same quadrants;
- every mixed-batch fixture reuses `R` / `G` / `B` / `W` as its flat
  registration border, and `mix-10-menu.png` uses transparent corners.

The two corrupt fixtures have no palette: they exist to prove that undecodable
input fails with a clear error instead of producing partial output.

Corner comparisons are per-channel absolute differences and must be at most the
manifest's `corner_tolerance`, which is **8**. That margin absorbs the measured
drift — ±1–2 for JPEG and HEIC, ±4 for WebP at this quality — while staying
small enough that one palette entry cannot be mistaken for another. The
tolerance is asserted, not read, so widening it or recording `16-bit` corners
cannot quietly weaken every check.

### The mixed-batch registration border

Every mixed-batch fixture is 8-bit and carries a flat border of at least 16
pixels on all four sides in the colour the manifest records as its corners. The
border exists because HEIC, JPEG, and WebP are lossy: a textured edge would
drift at the corners, while a flat 16-pixel frame keeps the four sampled pixels
inside solid colour, comfortably within tolerance. The one alpha fixture paints
its border transparent, so its corners are `[0, 0, 0, 0]`; that exercises the
Rgba8 path without moving the corner contract. The border frames a textured
interior, but the interior is never sampled.

### What `decoded.corners` records

`decoded` records what the app's decoder actually produces, and a measured value
is preferred. The corpus is honest about a real inconsistency: older fixtures
(such as `photo.heic` and the `orientation-*.jpg` set) record the authored
palette values, `deep10.heic` and `exif-orientation.heic` record values measured
from their decoded pixels, and nine of the thirteen `mix-*` files do; the other
four still carry the authored border colour, within tolerance. Both conventions
pass because the suite compares every recorded corner with the actual decoded
pixels within `corner_tolerance` 8, and the authored palette values are within
that margin of what the lossy encoders produce.

A contributor authoring a new fixture should record the measured decoded value.
An existing palette-authored value may stay until that fixture is next
regenerated; re-recording measured values is a tidy-up, not a correctness fix,
and must never be used to move a fixture outside the tolerance of the pixels it
actually decodes.

## Generated table

The table below is rendered from `manifest.json` between the two marker
comments. Do not edit it by hand: `readme_table_is_current` fails when the block
disagrees with the manifest, and the ignored updater rewrites exactly this block
while leaving the prose untouched.

Corners render as `#rrggbb` when alpha is 255 and as `#rrggbbaa` otherwise.
`Bytes` is the generated file size; `Bits` is the per-channel source depth;
`Decoded`, `PNG out`, and `JPEG out` are dimensions plus the colour type where
the manifest records one; `Extras` carries the EXIF orientation or frame count;
and `Tags` are the manifest tags. An em dash (`—`) means the manifest records
nothing for that cell — a corrupt fixture has no decoded facts or outputs.

<!-- BEGIN FIXTURE TABLE -->
| File | Kind | Bytes | Bits | Decoded | Corners (TL/TR/BL/BR) | PNG out | JPEG out | Extras | Tags |
| --- | --- | ---: | ---: | --- | --- | --- | --- | --- | --- |
| `photo.png` | png | 216 | 8 | 40x30 Rgb8 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix` |
| `alpha.png` | png | 202 | 8 | 40x30 Rgba8 | #e02020 #20c020 #2040e0 #00000000 | 40x30 Rgba8 | 40x30; TL #e02020; TR #20c020; BL #2040e0; BR #ffffff | — | `format-matrix`, `alpha` |
| `gray.png` | png | 181 | 8 | 40x30 L8 | #202020 #606060 #a0a0a0 #e0e0e0 | 40x30 L8 | 40x30 | — | `format-matrix`, `grayscale` |
| `deep16.png` | png | 244 | 16 | 40x30 Rgb16 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix`, `high-bit-depth` |
| `anim.gif` | gif | 213 | 8 | 40x30 Rgba8 | #e02020 #e02020 #e02020 #e02020 | 40x30 Rgba8 | 40x30 | 3 frames | `format-matrix`, `animated-gif` |
| `photo.webp` | webp | 214 | 8 | 40x30 Rgb8 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix` |
| `photo.tiff` | tiff | 338 | 8 | 40x30 Rgb8 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix` |
| `multipage.tiff` | tiff | 1134 | 8 | 160x120 Rgb8 | #e02020 #e02020 #e02020 #e02020 | 160x120 Rgb8 | 160x120 | — | `format-matrix`, `multi-frame-tiff` |
| `photo.bmp` | bmp | 3654 | 8 | 40x30 Rgb8 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix` |
| `photo.heic` | heic | 560 | 8 | 40x30 Rgb8 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix` |
| `deep12.heic` | heic | 553 | 12 | 40x30 Rgb16 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `high-bit-depth` |
| `deep10.heic` | heic | 559 | 10 | 40x30 Rgb16 | #e11f22 #20c11f #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `high-bit-depth`, `ten-bit-heic` |
| `burst.heic` | heic | 690 | 8 | 40x30 Rgb8 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `multi-image-heic` |
| `rotated.heic` | heic | 634 | 8 | 120x160 Rgb8 | #2040e0 #e02020 #f0f0f0 #20c020 | 120x160 Rgb8 | 120x160 | — | `heic-rotation` |
| `container-exif-rotate.heic` | heic | 843 | 8 | 30x40 Rgb8 | #2040e0 #e02020 #f0f0f0 #20c020 | 30x40 Rgb8 | 30x40; TL #2040e0; TR #e02020; BL #f0f0f0; BR #20c020 | orientation 6 | `container-and-exif`, `heic-rotation` |
| `container-exif-mirror.heic` | heic | 843 | 8 | 40x30 Rgb8 | #20c020 #e02020 #f0f0f0 #2040e0 | 40x30 Rgb8 | 40x30; TL #20c020; TR #e02020; BL #f0f0f0; BR #2040e0 | orientation 2 | `container-and-exif`, `heic-rotation` |
| `deep10-rotated.heic` | heic | 569 | 10 | 30x40 Rgb16 | #2040e0 #e02020 #f0f0f0 #20c020 | 30x40 Rgb8 | 30x40; TL #2040e0; TR #e02020; BL #f0f0f0; BR #20c020 | — | `ten-bit-heic`, `heic-rotation` |
| `exif-orientation.heic` | heic | 833 | 8 | 30x40 Rgb8 | #2041e0 #e01f20 #f0f0f0 #20c020 | 30x40 Rgb8 | 30x40; TL #2041e0; TR #e01f20; BL #f0f0f0; BR #20c020 | orientation 6 | `exif-orientation`, `exif-only-heic` |
| `aux-transform-exif.heic` | heic | 1185 | 8 | 30x40 Rgb8 | #2041e0 #e01f20 #f0f0f0 #20c020 | 30x40 Rgb8 | 30x40; TL #2041e0; TR #e01f20; BL #f0f0f0; BR #20c020 | orientation 6 | `transform-binding`, `auxiliary-transform` |
| `identity-irot-exif.heic` | heic | 1186 | 8 | 30x40 Rgb8 | #2041e0 #e01f20 #f0f0f0 #20c020 | 30x40 Rgb8 | 30x40; TL #2041e0; TR #e01f20; BL #f0f0f0; BR #20c020 | orientation 6 | `transform-binding`, `identity-transform` |
| `orientation-1.jpg` | jpeg | 675 | 8 | 40x30 Rgb8 | #e02020 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | orientation 1 | `format-matrix`, `exif-orientation` |
| `orientation-2.jpg` | jpeg | 675 | 8 | 40x30 Rgb8 | #20c020 #e02020 #f0f0f0 #2040e0 | 40x30 Rgb8 | 40x30 | orientation 2 | `format-matrix`, `exif-orientation` |
| `orientation-3.jpg` | jpeg | 675 | 8 | 40x30 Rgb8 | #f0f0f0 #2040e0 #20c020 #e02020 | 40x30 Rgb8 | 40x30 | orientation 3 | `format-matrix`, `exif-orientation` |
| `orientation-4.jpg` | jpeg | 675 | 8 | 40x30 Rgb8 | #2040e0 #f0f0f0 #e02020 #20c020 | 40x30 Rgb8 | 40x30 | orientation 4 | `format-matrix`, `exif-orientation` |
| `orientation-5.jpg` | jpeg | 675 | 8 | 30x40 Rgb8 | #e02020 #2040e0 #20c020 #f0f0f0 | 30x40 Rgb8 | 30x40 | orientation 5 | `format-matrix`, `exif-orientation` |
| `orientation-6.jpg` | jpeg | 675 | 8 | 30x40 Rgb8 | #2040e0 #e02020 #f0f0f0 #20c020 | 30x40 Rgb8 | 30x40 | orientation 6 | `format-matrix`, `exif-orientation` |
| `orientation-7.jpg` | jpeg | 675 | 8 | 30x40 Rgb8 | #f0f0f0 #20c020 #2040e0 #e02020 | 30x40 Rgb8 | 30x40 | orientation 7 | `format-matrix`, `exif-orientation` |
| `orientation-8.jpg` | jpeg | 675 | 8 | 30x40 Rgb8 | #20c020 #f0f0f0 #e02020 #2040e0 | 30x40 Rgb8 | 30x40 | orientation 8 | `format-matrix`, `exif-orientation` |
| `wide-gamut.png` | png | 920 | 8 | 40x30 Rgb8 | #ff0000 #00ff00 #0000ff #ffffff | 40x30 Rgb8 | 40x30 | — | `wide-gamut` |
| `wide-gamut.heic` | heic | 1307 | 8 | 40x30 Rgb8 | #ff0000 #00ff00 #0000ff #ffffff | 40x30 Rgb8 | 40x30 | — | `wide-gamut` |
| `metadata.jpg` | jpeg | 1569 | 8 | 40x30 Rgb8 | #e01f20 #20c020 #2040e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix`, `metadata`, `wide-gamut` |
| `metadata.heic` | heic | 1606 | 8 | 40x30 Rgb8 | #e01f20 #20c020 #2041e0 #f0f0f0 | 40x30 Rgb8 | 40x30 | — | `format-matrix`, `metadata`, `wide-gamut` |
| `mix-01-portrait.heic` | heic | 542643 | 8 | 768x1024 Rgb8 | #e02020 #e02020 #e02020 #e02020 | 768x1024 Rgb8 | 768x1024 | — | `mixed-batch` |
| `mix-02-landscape.heic` | heic | 796082 | 8 | 1200x900 Rgb8 | #20c020 #20c020 #20c020 #20c020 | 1200x900 Rgb8 | 1200x900 | — | `mixed-batch` |
| `mix-03-square.heic` | heic | 354728 | 8 | 800x800 Rgb8 | #2040e0 #2040e0 #2040e0 #2040e0 | 800x800 Rgb8 | 800x800 | — | `mixed-batch` |
| `mix-04-wide.heic` | heic | 313100 | 8 | 1024x576 Rgb8 | #f0f0f0 #f0f0f0 #f0f0f0 #f0f0f0 | 1024x576 Rgb8 | 1024x576 | — | `mixed-batch` |
| `mix-05-phone.jpg` | jpeg | 219709 | 8 | 900x675 Rgb8 | #e02020 #e02020 #e02020 #e02020 | 900x675 Rgb8 | 900x675 | — | `mixed-batch` |
| `mix-06-camera.jpg` | jpeg | 344542 | 8 | 1200x800 Rgb8 | #20c020 #20c020 #20c020 #20c020 | 1200x800 Rgb8 | 1200x800 | — | `mixed-batch` |
| `mix-07-thumb.jpg` | jpeg | 6436 | 8 | 200x150 Rgb8 | #2040e0 #2040e0 #2040e0 #2040e0 | 200x150 Rgb8 | 200x150 | — | `mixed-batch` |
| `mix-08-screenshot.png` | png | 6181 | 8 | 750x1334 Rgb8 | #f0f0f0 #f0f0f0 #f0f0f0 #f0f0f0 | 750x1334 Rgb8 | 750x1334 | — | `mixed-batch` |
| `mix-09-screenshot-wide.png` | png | 5029 | 8 | 1280x800 Rgb8 | #e02020 #e02020 #e02020 #e02020 | 1280x800 Rgb8 | 1280x800 | — | `mixed-batch` |
| `mix-10-menu.png` | png | 3908 | 8 | 480x800 Rgba8 | #00000000 #00000000 #00000000 #00000000 | 480x800 Rgba8 | 480x800 | — | `mixed-batch` |
| `mix-11-illustration.webp` | webp | 5714 | 8 | 800x600 Rgb8 | #2040e0 #2040e0 #2040e0 #2040e0 | 800x600 Rgb8 | 800x600 | — | `mixed-batch` |
| `mix-12-scan.tiff` | tiff | 7460 | 8 | 900x1200 Rgb8 | #f0f0f0 #f0f0f0 #f0f0f0 #f0f0f0 | 900x1200 Rgb8 | 900x1200 | — | `mixed-batch` |
| `mix-13-fullres.png` | png | 43135 | 8 | 4032x3024 Rgb8 | #f0f0f0 #f0f0f0 #f0f0f0 #f0f0f0 | 4032x3024 Rgb8 | 4032x3024 | — | `mixed-batch` |
| `truncated.jpg` | jpeg | 200 | — | decode error | — | — | — | — | `truncated` |
| `garbage.png` | png | 10 | — | decode error | — | — | — | — | `corrupt` |
<!-- END FIXTURE TABLE -->

## ICC asset

The corpus carries exactly one non-generated file, pinned in the manifest's
`assets` array and re-read from disk by `assets_are_pinned_and_licensed`:

| File | Role | Origin | License | Bytes | SHA-256 |
| --- | --- | --- | --- | ---: | --- |
| `icc/sP3-display-p3.icc` | `icc-profile` | Blender 5.2 datafiles `colormanagement/icc/srgb_p3d65_display.icc`; embedded ICC copyright tag: CC0 | `CC0-1.0` | 480 | `cb51de38e482ee974c0c76b9689e16aad04bad16e226fed2f30c842d15ff3a3d` |

`icc/README.md` records the same origin, license, and pin. The profile is
committed rather than fetched so the wide-gamut fixtures carry identical bytes
with no network and no per-machine Blender install at test time.

The two wide-gamut fixtures exercise both decode paths with that one profile.
`wide-gamut.png` stores it in a PNG `iCCP` chunk; `wide-gamut.heic` carries it
in a HEIC `colr` box as colour type `prof`. ImageMagick's `-profile` *assigns*
the profile without converting pixels, so their recorded corners stay the P3
primaries. The shipped metadata policy keeps the profile for JPEG and PNG
output and drops it for HEIC: the encoded PNG carries the same 480-byte `iCCP`
chunk, the encoded JPEG the same APP2 `ICC_PROFILE` marker, and the encoded
HEIC neither. `format_matrix::outputs_carry_exactly_the_kept_metadata` and
`fixture_corpus::icc_profile_fixtures_and_outputs_agree` pin that rule.

## Hash pinning

Every entry pins the fixture's `bytes` and `sha256`. The
`fixtures_match_recorded_bytes_and_hash` test recomputes both from disk, so any
change to a fixture file — an intentional regeneration, a one-byte edit, or a
stray checkout conversion — fails `cargo test` until the hashes are refreshed.
That is deliberate: a fixture is test input, and changing it without refreshing
the pin means the suite is testing something nobody recorded.

Refresh the pins only after a change you intended, with the ignored updater:

```sh
cargo test -- --ignored update_fixture_manifest
```

The updater rewrites only `bytes` and `sha256` on fixtures and assets, plus the
generated table block. It never creates the README, never edits the prose, and
never rewrites `about`, tags, dimensions, corners, or outputs — those are
hand-authored expectations. If a regenerated fixture really does decode
differently, that is a finding to resolve deliberately (adjust the fixture or
the expectation and say why), never a value to auto-fit. The updater also
refuses to run when the fixture directory and the manifest list different files.

## Regenerating the corpus

Prerequisites, on a developer machine only: ImageMagick 7 (`magick`),
`heif-enc`, `heif-info`, `exiv2`, and Python 3 (`python3`). `generate.sh` fails
before drawing anything if one is missing. CI never runs the generator and never
installs these tools; it only reads the committed fixtures and their manifest,
so `cargo test` needs no external tooling and no network access.

```sh
cd src-tauri/tests/fixtures
./generate.sh

# back in src-tauri/
cargo test -- --ignored update_fixture_manifest
cargo test
```

`generate.sh` stages every file under a scratch directory and installs only
after every recipe and postcondition has passed, so a failure halfway through
leaves the committed corpus untouched. It also never rewrites a committed
fixture silently: if regenerating a file would change its bytes, it names the
file and exits non-zero with the `ALLOW_FIXTURE_CHANGES=1` message and installs
nothing. The comparison runs over the whole allowlist before anything is copied,
so one drifted file stops the entire install. Set `ALLOW_FIXTURE_CHANGES=1` only
after confirming the new bytes are the change you intended.

The generator also fails when `heif-info` reports the wrong bit depth, image
count, or dimensions for a HEIF fixture, when `magick identify` reports the
wrong page geometry, depth, or page count, or when a wide-gamut input is missing
its profile. A broken corpus cannot be committed silently.

### Determinism

Two consecutive generator runs must produce byte-identical fixtures. That check
is made by hand on a developer machine, never in CI, and these rules are what
make it pass:

- Never use `plasma:` or `+noise`: ImageMagick seeds both from the clock.
  Texture comes from the `-fx` math hash, `gradient:`, `-blur`, and `-compose`.
- Write every PNG with `-define png:exclude-chunks=date,time`; libheif and
  `exiv2` write no timestamps of their own.
- Force `-depth 8 -type TrueColor` (or `TrueColorAlpha`) before encoding. A
  16-bit output changes the recorded bit depth, inflates the corpus, and makes
  the HEIC bytes unstable.
- Use only deterministic operators. When in doubt, run the generator twice and
  compare the trees byte for byte; silence is the proof.

```sh
cp -a src-tauri/tests/fixtures /tmp/fx-run-1
(cd src-tauri/tests/fixtures && ./generate.sh)
diff -r /tmp/fx-run-1 src-tauri/tests/fixtures   # silent when deterministic
```

### The box helpers and non-fixture files

`patch-exif-orientation.py` (Python 3, standard library only) exists because
`heif-enc` converts a source JPEG's EXIF into container `irot`/`imir` transforms,
and `exiv2` refuses to write BMFF (`Writing to BMFF images is not supported`).
The helper copies the encoded HEIC, finds the one IFD0 `Exif.Image.Orientation`
SHORT, asserts its current value is 1, rewrites only its two value bytes to 6,
asserts the file size is unchanged, and exits non-zero with a clear message on
any failed assertion. That produces `exif-orientation.heic`: EXIF Orientation 6,
no container rotation, primary still 40x30.

`patch-heic-transform.py` (Python 3, standard library only) exists because
`heif-enc` has no identity rotation and no way to put a transform on an
auxiliary item alone. It parses `meta`/`iprp`/`ipco`/`ipma`/`iloc` from a real
two-image encode and then either removes the primary's transform association
(`aux-only`, which shortens `ipma` and patches the `iloc` offsets moved by the
smaller `meta`) or rewrites the one-byte `irot` angle to 0 (`identity`, a
same-size edit). It re-parses its own output, checks every extent still lands
inside the file, and refuses any input shape it does not understand, so it
cannot install a container with dangling offsets. That produces
`aux-transform-exif.heic` and `identity-irot-exif.heic` from one
`heif-enc --rotate-cw 90 -t 20` encode whose EXIF was patched to 6.

`NON_FIXTURE_FILES` in `src-tauri/src/fixture_corpus.rs` lists what may live in
this directory without being a fixture: `README.md`, `manifest.json`,
`generate.sh`, `patch-exif-orientation.py`, and `patch-heic-transform.py`. The
`icc/` subdirectory is not scanned as fixtures; its profile is pinned through the
manifest's `assets` array, and an unlisted file under `icc/` fails
`assets_are_pinned_and_licensed`. Any other file in the fixture directory fails
`manifest_covers_every_fixture_file` until it is added to the manifest or the
allowlist.

## Format aliasing

`.heic`, `.heif`, and `.hif` all map to the same `InputKind::Heic` through one
match arm in `InputKind::from_path`. `detects_input_kinds` asserts the `.heic`
and `.heif` spellings; `.hif` shares that arm but has no separate assertion. A
duplicate `.heif` or `.hif` fixture would cost bytes without exercising a path
the corpus does not already prove, so the corpus keeps a single HEIC extension.
