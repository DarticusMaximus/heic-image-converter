//! Test-only golden format matrix: every supported input against every output
//! format at every quality preset, judged by decoding the output and comparing
//! it to a reference computed from the fixture itself.
//!
//! Nothing here changes application behavior. The module reuses the stage-02
//! corpus (`fixture_corpus`) and the one conversion entry point
//! (`convert::encode_bytes`).
//!
//! ## Reference rules (mirroring `convert::encode` exactly)
//!
//! - PNG output: 16-bit and 32-bit-float colour types collapse to their 8-bit
//!   counterpart through the same `image` methods `convert::to_eight_bit` calls
//!   (`to_luma8`, `to_luma_alpha8`, `to_rgb8`, `to_rgba8`); every other colour
//!   type is unchanged and alpha is preserved. `to_eight_bit` is private, so the
//!   matrix spells the table out instead of reaching into the module.
//! - JPEG and HEIC output: alpha is composited onto white with
//!   `c' = (c * a + 255 * (255 - a)) / 255` per channel, then the reference is
//!   `Rgb8`; that is the documented rule `decode::flatten_to_rgb` implements.
//! - No resize: every conversion uses `max_dimension: None` and
//!   `output_dir: None`, exactly as `fixture_corpus::output_settings` does.
//!
//! ## Cache
//!
//! One process-wide cache keyed by `(fixture, output format, preset)` stores the
//! encoded bytes and the decoded output. It is the only caller of
//! `convert::encode_bytes` on the comparison path, so parallel tests share a
//! single encode per key instead of re-encoding the same 12 MP fixture once per
//! test. The one documented exception is
//! `multi_frame_inputs_convert_their_first_frame`, which calls `encode_bytes`
//! directly twice per multi-frame fixture to prove the encoder is deterministic:
//! a second cache lookup returns the same `Arc` and therefore proves nothing
//! about the encoder.
//!
//! Lossy tolerances are frozen per (format, preset) from measurement, and the
//! ignored calibration test below reproduces every number. JPEG gates on three
//! fields (`LossyTolerance { mae, p99, probe }`); HEIC gates on two
//! (`HeicTolerance { mae, probe }`) because its fixed 4:2:0 seam makes the
//! 99th-percentile metric a property of the pinned codec rather than of the
//! conversion — `p99` is measured, printed, and recorded, but does not gate
//! (PM amendment, 2026-11-23). Task 1's exact PNG matrix and the negative
//! controls keep the lossy comparison honest.
//!
//! ## Combination coverage and the 12 MP scope guard (Task 4)
//!
//! The full corpus runs at Balanced and High only, so the Smallest and Maximum
//! presets are proven on seven 40x30 proxy fixtures — one per `InputKind` —
//! listed in `PROXY_FIXTURES`. That table is asserted exhaustive: the rank map
//! (`input_kind_rank`) is one exhaustive `match`, so a new `InputKind` variant
//! fails to compile until it is ranked, and the test also checks the table's
//! ranks are exactly `0..7` and that each named fixture really is that kind.
//! `every_format_output_preset_combination_is_proven` runs all 7 × 3 × 4 = 84
//! combinations through the same comparison helpers the corpus matrix uses and
//! prints the count with its own wall-clock duration.
//!
//! `mix-13-fullres.png` (4032x3024 = 12,192,768 px) is the documented High-only
//! exception, and it is the only non-error fixture at or above 12 megapixels.
//! High-only means **proven at High**, never skipped: the exact PNG test compares
//! this fixture at `Quality::High` while the in-budget corpus is compared at
//! `Quality::Balanced`, so the split is 42 + 1 = 43 non-error fixtures and the
//! test prints both counts. That is 85 fixture/preset pairs per output format and
//! 255 matrix outputs at the two presets.
//! `only_the_fullres_fixture_is_excluded_from_the_balanced_pass`
//! pins the stronger claim — the fixture is out of the Balanced pass and still
//! pixel-compared at High (`png_quality_for` returns `Quality::High` for it) —
//! and tests 1, 3, and 4 call the same predicate, so the guard proves the scope
//! they rely on rather than restating it.
//!
//! ## Lossy metrics
//!
//! Both metrics are computed on 8-bit channel values over the whole image:
//!
//! - `mae` — mean absolute per-channel error, `f32` in `0..=255`.
//! - `p99` — nearest-rank 99th percentile of the per-pixel maximum-channel
//!   absolute error: sort the per-pixel maxima ascending and take index
//!   `ceil(0.99 * n) - 1`. Nearest rank, not interpolation, so the printed
//!   measurement reproduces on any machine.
//! - `probe` — the largest per-channel deviation among the four corner samples.
//!
//! `p99` gates JPEG only. For HEIC it is a reporting value: the calibration test
//! prints it and the numbers below record it, but nothing compares it to a
//! ceiling.
//!
//! ## The frozen JPEG tolerances (Task 2)
//!
//! Derivation rule: `mae` is the measured maximum × 1.25 rounded **up to one
//! decimal** (6.1915 → 7.739375 → 7.8), `p99` is `ceil(measured maximum × 1.25)`
//! as an integer (46.25 → 47), and `probe` is the measured worst corner
//! deviation + 3. Each frozen field sits below its hard ceiling and never
//! increases as quality rises.
//!
//! The measurements come from
//! `measure_lossy_metrics_for_every_fixture_and_preset`
//! (`cargo test --locked format_matrix -- --ignored --nocapture`): 43 non-error
//! fixtures × 4 presets = 172 pairs. Where one fixture produced a maximum it is
//! named in parentheses; the probe maximum at Balanced and above is a single
//! level shared by many ordinary fixtures, so it is counted instead.
//!
//! | Preset | Measured max mae | Measured max p99 | Worst probe | Frozen mae | Frozen p99 | Frozen probe | Ceiling mae/p99/probe |
//! | --- | --- | --- | --- | --- | --- | --- | --- |
//! | Smallest | 6.1915 (`mix-05-phone.jpg`) | 37 (`wide-gamut.png`) | 3 (`photo.webp`) | 7.8 | 47 | 6 | 12.0 / 56 / 20 |
//! | Balanced | 4.2463 (`mix-02-landscape.heic`) | 28 (`orientation-5.jpg`, `orientation-8.jpg`) | 1 (22 of 43 fixtures) | 5.4 | 35 | 4 | 8.0 / 40 / 12 |
//! | High | 3.1194 (`mix-02-landscape.heic`) | 15 (`orientation-1.jpg` … `orientation-4.jpg`) | 1 (22 of 43 fixtures) | 3.9 | 19 | 4 | 6.0 / 32 / 12 |
//! | Maximum | 1.9105 (`mix-02-landscape.heic`) | 8 (`mix-02-landscape.heic`, `orientation-3.jpg`, `orientation-4.jpg`, `orientation-6.jpg`, `orientation-7.jpg`) | 1 (22 of 43 fixtures) | 2.4 | 10 | 4 | 5.0 / 28 / 12 |
//!
//! No measured maximum reached a hard ceiling. JPEG does no chroma subsampling:
//! `image` 0.25.10's encoder writes all three components with horizontal and
//! vertical sampling factor 1 (`h: 1, v: 1`, i.e. 4:4:4), so the low JPEG `p99`
//! comes from full-resolution chroma plus per-block DCT quantization, not from a
//! subsampling allowance. PNG stays exact (zero tolerance, no metric), and every
//! frozen lossy pair is also asserted to have `mae > 0`, so a reference
//! accidentally derived from the output cannot pass.
//!
//! ## The frozen HEIC tolerances (Task 3; policy amended 2026-11-23)
//!
//! HEIC output is gated on structure (dimensions and `Rgb8` colour type), a
//! frozen `HeicTolerance { mae, probe }`, and `mae > 0`. `p99` is measured,
//! printed by the calibration test, and recorded here and in `docs/BEHAVIOR.md`,
//! but it is not compared to any ceiling.
//!
//! The seam is fixed at 8-bit **4:2:0** (`heic::encode` builds
//! `Chroma::Yuv420`), so HEVC averages chroma over 2×2 blocks. On a boundary
//! between saturated colours a pixel of one side is reconstructed with its
//! neighbour's chroma — pure blue `(0, 0, 255)` comes back as roughly
//! `(103, 0, 103)` — and the nearest-rank 99th percentile lands inside that
//! boundary band. It stays in a narrow band across presets because 4:2:0 is
//! fixed: the measured maximum is 155 at Smallest and still 152 at Maximum. A
//! `p99` ceiling would therefore
//! document the pinned codec rather than test the conversion, which is why the
//! PM amended the policy: `mae` and `probe` gate, `p99` is reported, and the
//! HEIC `mae` ceilings are raised to 15.0/10.0/8.0/7.0 so the honest freeze fits.
//! Changing the seam to 4:2:2 or 4:4:4 is a product decision for its own feature.
//!
//! Measurement: 43 non-error fixtures × 4 presets = 172 pairs, via
//! `measure_lossy_metrics_for_every_fixture_and_preset`. The derivation is the
//! same as JPEG's for the two fields HEIC gates on: frozen `mae` is the measured
//! maximum × 1.25 rounded up to one decimal, frozen `probe` is the worst corner
//! deviation + 3 at freeze time.
//!
//! | Preset | Measured max mae | Measured max p99 (reporting) | Worst probe | Frozen mae | Frozen probe | Ceiling mae/probe |
//! | --- | --- | --- | --- | --- | --- | --- |
//! | Smallest | 7.4469 (`orientation-6.jpg`) | 155 (`wide-gamut.png`) | 12 (`orientation-6.jpg`) | 9.4 | 15 | 15.0 / 20 |
//! | Balanced | 6.0236 (`wide-gamut.png`) | 154 (`wide-gamut.png`) | 5 (`container-exif-rotate.heic`, `exif-orientation.heic`) | 7.6 | 7 | 10.0 / 12 |
//! | High | 5.4128 (`wide-gamut.png`) | 152 (`wide-gamut.png`) | 2 (`container-exif-rotate.heic`, `deep10-rotated.heic`, `exif-orientation.heic`, `orientation-4.jpg`, `orientation-6.jpg`, `mix-11-illustration.webp`) | 6.8 | 5 | 8.0 / 12 |
//! | Maximum | 5.2033 (`wide-gamut.png`) | 152 (`wide-gamut.png`) | 1 (24 of 43 fixtures) | 6.6 | 4 | 7.0 / 12 |
//!
//! No measured `mae` or `probe` reached its amended ceiling: the largest `mae` is
//! 7.4469 against 15.0 and the worst probe is 12 against 20. The high-`p99` band
//! is exactly the 4:2:0 boundary: `alpha.png`, `deep16.png`, `photo.png`,
//! `photo.bmp`, `photo.tiff` and `orientation-1.jpg` … `orientation-8.jpg`
//! measure 101-120, and `wide-gamut.png` measures 152-155. Their lossy
//! siblings already carry smoothing in their committed bytes — `photo.heic`
//! through the same 4:2:0 seam, `photo.webp` through WebP's own lossy chroma —
//! so they measure at most 37. `mix-11-illustration.webp`
//! measures 26/27/27/27 from the large saturated background and shape edges of
//! its flat 800x600 illustration (it carries no 16-pixel border: the
//! `mixed_texture` masters carry an opaque 16-pixel registration border, and
//! `mix-10-menu.png` a transparent one), while the other photographic fixtures
//! stay at or below 27 (`mix-05-phone.jpg` 26 at Smallest, falling to 3 at
//! Maximum, and `exif-orientation.heic` 26 at Smallest) and `mix-13-fullres.png`
//! measures 2/1/1/1. One
//! mechanism, an error spread from 1 to 155 across content: that spread is why
//! `p99` cannot be frozen as a conversion gate at any ceiling tight enough to be
//! meaningful.
//!
//! Feature 03's three orientation fixtures grow the corpus to 41 and move the
//! Balanced measured worst probe from 4 (`deep12.heic`) to 5
//! (`container-exif-rotate.heic`, `exif-orientation.heic`), 30x40 images whose
//! corners sit in a 4:2:0 boundary band. Frozen `probe` 7 still covers that
//! measurement, so the gate is unchanged and correct; it now carries a margin
//! of 2 instead of the freeze-time target of 3, and widening it to 8 would
//! violate feature 02's "tolerances may only tighten later" rule. Coverage is
//! therefore the hard requirement and the `+ 3` headroom is the freeze-time
//! target:
//! `measure_lossy_metrics_for_every_fixture_and_preset` asserts coverage and
//! **prints** the 2-unit margin note at Balanced, so the calibration passes with
//! the number stated rather than absorbed. Every `mae` and `p99` maximum, and
//! every other preset's worst probe, is unchanged by the growth.
//!
//! Stage 03 feature 02's two metadata fixtures (`metadata.jpg`, `metadata.heic`,
//! both 40x30 quadrant masters) grow the corpus to 43 and the calibration to 172
//! pairs. Every measured `mae`, `p99`, and worst-probe **level** is unchanged;
//! the only table changes are the shared-probe counts, because the new fixtures
//! tie the existing level: `metadata.heic` at the JPEG Balanced/High/Maximum
//! probe of 1, and `metadata.jpg` at the HEIC Maximum probe of 1. JPEG
//! Balanced/High/Maximum therefore move from 21 of 41 to 22 of 43 fixtures, and
//! HEIC Maximum from 23 of 41 to 24 of 43. No frozen tolerance needed widening.
//!
//! ## Depth, alpha, and odd-dimension geometry, recorded (Task 3)
//!
//! - **No output format preserves 10-bit.** `deep10.heic` is 10-bit at the
//!   container (`heic::probe` → `BitDepth::Ten`) and decodes to `Rgb16`; PNG
//!   output is 8-bit (`IHDR` bit depth 8) with colour type `Rgb8`, JPEG
//!   re-decodes as `Rgb8`, and HEIC probes as `BitDepth::Eight` and re-decodes
//!   as `Rgb8`. Asserted by `ten_bit_heic_converts_to_eight_bit_outputs`.
//! - **PNG keeps alpha; JPEG and HEIC never carry it.** PNG output keeps an
//!   8-bit alpha colour type (`Rgba8`/`La8`) and every alpha value exactly.
//!   `alpha.png` has a fully transparent 20x15 block from (20, 15); its
//!   bottom-right pixel stays `(0, 0, 0, 0)` through PNG. `mix-10-menu.png` is
//!   antialiased with 148 partially transparent edge pixels and all four corner
//!   pixels transparent. Fully transparent corners composite onto white: they
//!   measure exactly 255/255/255 on both lossy paths at all four presets with
//!   this pinned codec build. The test gates them at the two matrix presets
//!   (Balanced and High) within the frozen probe tolerance (HEIC 7/5, JPEG 4/4);
//!   Smallest and Maximum are calibrated by the measurement run, not gated
//!   there. The partial pixel (68, 80) —
//!   RGBA `(30, 36, 48, 114)` — composites to `(154, 157, 162)` under the
//!   documented formula and lands between its source colour and white in every
//!   lossy output. Asserted by
//!   `alpha_survives_png_and_lands_on_white_in_lossy_outputs`.
//! - **No odd-dimension adjustment.** `mix-05-phone.jpg` is 900x675 (odd height);
//!   its HEIC output re-decodes and probes at 900x675 at Balanced and High. The
//!   seam neither crops to 900x674 nor pads to 900x676. Asserted by
//!   `heic_output_preserves_an_odd_source_dimension`; every other fixture keeps
//!   exact-dimension assertions.
//!
//! ## Multi-frame inputs (Task 5; PM decision, 2026-11-20)
//!
//! Multi-frame inputs convert their **first frame/page** deterministically and
//! are not rejected; the withdrawn criterion asked for a per-file failure. The
//! matrix proves success plus a fact only the kept frame can produce:
//!
//! - `multipage.tiff` is a two-page 160x120 TIFF (page 1 red `#e02020`, page 2
//!   blue `#2040e0`). The output's four corners are page 1's red, and the test
//!   decodes page 2 itself (see `tiff_second_page`) to prove the blue page is a
//!   different picture rather than an assumption.
//! - `anim.gif` holds three uniform frames (red, green, blue). The output is
//!   pixel-identical to frame 1, while frames 2 and 3 decode to different
//!   pixels through `image::AnimationDecoder`.
//! - `burst.heic` carries a 40x30 primary image and a 20x15 black auxiliary.
//!   `heic::decode` honours the container's primary-image handle, so the output
//!   is 40x30 with the primary's quadrant corners, never the 20x15 auxiliary.
//!
//! Each fixture is also encoded twice directly in the test and asserted
//! byte-identical, which is the determinism claim the keyed cache cannot make.
//!
//! `no_fixture_claims_a_defect_owned_by_this_feature` pins the resolution: the
//! `multipage.tiff` defect block is gone from the manifest, and no fixture names
//! `stage-02/feature-02-golden-format-matrix` as a defect owner.
//!
//! ## Metadata walkers, positive readers, and the policy gate (Tasks 6–7)
//!
//! The container walks report only metadata the policy still forbids, and never
//! scan picture data for strings:
//!
//! - **PNG**: the chunk stream is parsed (signature, lengths, CRC-32, `IHDR`
//!   first, `IEND` last, no trailing bytes) and no `tEXt`, `zTXt`, `iTXt`, or
//!   `tIME` chunk may appear. `eXIf` and `iCCP` are kept metadata and are read
//!   positively instead.
//! - **JPEG**: marker segments are walked to the start of scan; no APP1 segment
//!   beginning the XMP namespace `http://ns.adobe.com/xap/1.0/`, no APP13
//!   segment beginning the Photoshop IRB header `Photoshop 3.0\0` (the carrier
//!   for IPTC-IIM captions, keywords, and bylines), and no COM (`0xFFFE`)
//!   comment segment may appear. APP0/JFIF, the coding segments, APP1 `Exif`,
//!   and APP2 `ICC_PROFILE` are allowed, and the last two are read positively.
//! - **HEIC**: the ISO-BMFF box tree is walked, including `meta`'s four-byte
//!   full-box version/flags prefix and nested containers (`iprp`/`ipco`,
//!   `iinf`, `ilst`); no `Exif` box, no `prof` box, no `colr` box carrying the
//!   ICC `prof` colour type, no known text atom (a `©`-prefixed atom or one of
//!   the ISO text atoms the walk lists) directly under `udta` or `ilst`, and no
//!   `infe` item naming text (`xml `/`xmp ` or a textual `mime` content type).
//!   A `colr`/`nclx` colour box is allowed and is the one colour box the
//!   policy keeps; this pinned encoder writes none, so the walk records it when
//!   present rather than requiring it. The HEIC rule is unchanged: HEIC output
//!   carries no date, no profile, and no text.
//!
//! Positive readers prove the kept metadata really is there, independently of
//! the walks: `png_chunk` extracts a payload after the same stream/CRC
//! validation, `jpeg_app_segment` extracts an APPn payload by marker and
//! namespace (reassembling APP2 `ICC_PROFILE` fragments by sequence/count),
//! `jpeg_photoshop_irb` extracts the APP13 Photoshop resource blocks, and
//! `decoded_icc_profile` asks `image`'s decoder for the decompressed profile
//! over the encoded bytes. The committed `wide-gamut.png`, `metadata.jpg`, and
//! HEIC inputs prove the readers find the profile and the date and that the HEIC
//! walk still names `prof`/`Exif`; `wide-gamut.png`'s `zTXt` and the synthetic
//! containers prove the text and COM/XMP rules are non-vacuous.
//!
//! `outputs_carry_exactly_the_kept_metadata` runs over all 43 non-error fixtures
//! and every output format at the matrix presets (the 12 MP fixture at High
//! only) and consumes the cached bytes, so it adds no encode. It is the
//! field-by-field policy gate: for each PNG/JPEG output it derives the expected
//! kept date from the manifest `capture` block (`DateTimeOriginal` when present
//! and shape-valid, else `DateTimeDigitized`; `DateTime` is never a fallback),
//! parses the output `eXIf`/APP1 `Exif` block back, and requires exactly that
//! date under its own tag plus its own offset — no GPS IFD, no `Orientation`,
//! no other field. An EXIF container is present exactly when the fixture records
//! a kept date; `iCCP`/APP2 `ICC_PROFILE` is present exactly when it records
//! `icc_profile`, and its decoded bytes equal the committed
//! `icc/sP3-display-p3.icc`. Every HEIC output and every metadata-free source
//! carries neither. The forbidden text rule stays asserted on the same outputs.
//! The walks are proven non-vacuous in both directions: every real output must
//! parse through `IHDR`/`IEND`, `SOI`/`SOS`, or `ftyp`/`meta` with nested boxes
//! reached, and the committed inputs and tiny synthetic containers add the
//! positive and negative controls named above.

use crate::convert;
use crate::decode;
use crate::fixture_corpus::{
    EXPECTED_CORNER_TOLERANCE, Fixture, STAGE_02_FEATURES, color_debug_name, fixture_path,
    load_manifest, rgb_corners_match, sample_corners, sample_rgb_corners,
};
use crate::formats::{ConvertSettings, InputKind, OutputFormat, Quality};
use crate::heic;
use exif::{Context, In, Tag};
use image::{AnimationDecoder, ColorType, DynamicImage, GenericImageView, ImageDecoder, RgbImage};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Write as _};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// The two presets the product steers people toward, and the ones the full
/// corpus runs at.
pub const MATRIX_PRESETS: [Quality; 2] = [Quality::Balanced, Quality::High];

/// Every preset, for claims that must hold regardless of the quality setting
/// (PNG output ignores it).
pub const ALL_PRESETS: [Quality; 4] = [
    Quality::Smallest,
    Quality::Balanced,
    Quality::High,
    Quality::Maximum,
];

/// Every output format, in the same rank order the cache orders them.
const ALL_OUTPUT_FORMATS: [OutputFormat; 3] =
    [OutputFormat::Png, OutputFormat::Jpeg, OutputFormat::Heic];

/// The documented matrix-corpus size: every manifest fixture that decodes,
/// except the two transform-precedence fixtures in [`MATRIX_EXCLUDED`]. The
/// corpus grew from 41 to 43 with this feature's two metadata fixtures, and the
/// policy gate pins the count so a stale claim fails instead of drifting.
const NON_ERROR_FIXTURES: usize = 43;

/// The documented matrix size: 42 fixtures at Balanced and High plus
/// `mix-13-fullres.png` at High = 85 fixture/preset pairs per output format,
/// x 3 formats = 255 outputs. The policy gate prints and asserts this count.
const MATRIX_OUTPUTS: usize = 255;

/// The seven 40x30 proxy fixtures that prove every format × output × preset
/// combination, one per `InputKind`, in the enum's order. The full corpus only
/// runs Balanced and High, so Smallest and Maximum are proven here instead.
///
/// This table is the only place the proxies are named; the coverage test asserts
/// it covers every `InputKind` variant exactly once (see `input_kind_rank`), so
/// a new variant cannot be added without extending this table.
const PROXY_FIXTURES: [(InputKind, &str); 7] = [
    (InputKind::Heic, "photo.heic"),
    (InputKind::Jpeg, "orientation-1.jpg"),
    (InputKind::Png, "photo.png"),
    (InputKind::Webp, "photo.webp"),
    (InputKind::Tiff, "photo.tiff"),
    (InputKind::Bmp, "photo.bmp"),
    (InputKind::Gif, "anim.gif"),
];

/// The proxy fixtures' documented geometry: all seven are 40x30 so a preset
/// sweep of 84 conversions stays inside the CI budget.
const PROXY_DIMS: (u32, u32) = (40, 30);

/// A stable rank per `InputKind`, used only to prove `PROXY_FIXTURES` is
/// exhaustive. The match has no wildcard on purpose: adding a variant to
/// `InputKind` breaks this function at compile time, which is what forces the
/// proxy table to grow with the enum instead of silently covering six of eight
/// kinds.
fn input_kind_rank(kind: InputKind) -> u8 {
    match kind {
        InputKind::Heic => 0,
        InputKind::Jpeg => 1,
        InputKind::Png => 2,
        InputKind::Webp => 3,
        InputKind::Tiff => 4,
        InputKind::Bmp => 5,
        InputKind::Gif => 6,
    }
}

/// `mix-13-fullres.png` is 4032x3024 (12,192,768 px) and runs at High only, per
/// the feature spec, so the Balanced pass stays inside the CI budget. High-only
/// is a proof, not a skip: `png_quality_for` sends it to `HIGH_ONLY_PRESET` and
/// the exact PNG test compares it there.
/// `only_the_fullres_fixture_is_excluded_from_the_balanced_pass` pins this as an
/// exact exception: it is the only non-error fixture at or above this area,
/// `runs_at_balanced` is false for it and true for every other one, and the PNG
/// exact pass still compares it at High.
const BALANCED_MAX_PIXELS: u64 = 12_000_000;

/// The documented geometry of the High-only fixture, asserted by the scope guard
/// so the 12 MP exception cannot drift to a different file unnoticed.
/// `HIGH_ONLY_PRESET` is the preset the exact PNG pass proves it at.
const FULLRES_FIXTURE: &str = "mix-13-fullres.png";
const FULLRES_DIMS: (u32, u32) = (4032, 3024);

/// The one fixture whose stored geometry has an odd dimension: 900x675. HEIC
/// chroma subsampling is 4:2:0, so this pair is asserted explicitly to pin
/// whether the seam crops or pads. It does not: the output re-decodes at the
/// source 900x675 (recorded in the module doc comment and `docs/BEHAVIOR.md`).
const ODD_DIMENSION_FIXTURE: &str = "mix-05-phone.jpg";
const ODD_DIMENSION_FIXTURE_DIMS: (u32, u32) = (900, 675);

/// The multi-frame inputs covered by the PM decision of 2026-11-20, with the
/// recorded geometry of the frame the policy keeps: page 1 of the two-page TIFF,
/// frame 1 of the three-frame GIF, and the primary image of the two-image HEIC.
const MULTI_FRAME_FIXTURES: [(&str, (u32, u32)); 3] = [
    ("multipage.tiff", (160, 120)),
    ("anim.gif", (40, 30)),
    ("burst.heic", (40, 30)),
];

/// The `burst.heic` auxiliary image, from `generate.sh`: a 20x15 black PNG
/// encoded as the container's second image. Nothing in the product can read it,
/// which is exactly why its geometry is asserted as *not* the output's.
const BURST_AUXILIARY_DIMS: (u32, u32) = (20, 15);

/// Palette red (`#e02020`): `multipage.tiff` page 1 and `anim.gif` frame 1.
const FIRST_FRAME_RED: [u8; 3] = [224, 32, 32];
/// Palette green (`#20c020`): `anim.gif` frame 2.
const SECOND_FRAME_GREEN: [u8; 3] = [32, 192, 32];
/// Palette blue (`#2040e0`): `multipage.tiff` page 2 and `anim.gif` frame 3.
const LATER_FRAME_BLUE: [u8; 3] = [32, 64, 224];

// ---------------------------------------------------------------------------
// Fixture selection and reference images
// ---------------------------------------------------------------------------

/// Fixtures whose purpose is the decode-time transform-versus-EXIF precedence.
/// They are 8-bit HEICs like `rotated.heic`, so they add no input format, preset,
/// or metadata case; `fixture_corpus` already decodes each one and encodes its
/// PNG/JPEG output. The matrix's documented 255-output budget is part of the
/// stage-03 acceptance, so these two stay out of the encode matrix rather than
/// moving that number. `the_matrix_excludes_only_the_transform_precedence_fixtures`
/// pins the exclusion to exactly these files.
const MATRIX_EXCLUDED: [&str; 2] = ["aux-transform-exif.heic", "identity-irot-exif.heic"];

/// Every fixture the manifest expects to decode, except the two transform-
/// precedence fixtures documented in [`MATRIX_EXCLUDED`]. `truncated.jpg` and
/// `garbage.png` record `error: "decode"` and are the corrupt-input tests' job,
/// not the matrix's.
fn non_error_fixtures() -> Vec<Fixture> {
    load_manifest()
        .fixtures
        .into_iter()
        .filter(|fixture| fixture.error.is_none())
        .filter(|fixture| !MATRIX_EXCLUDED.contains(&fixture.file.as_str()))
        .collect()
}

/// The matrix selects every decodable manifest fixture except the documented
/// transform-precedence pair. The budget constants only stay honest if a new
/// exclusion cannot slip in silently, so this guard names the two files, proves
/// both exist and decode, and proves every other non-error fixture is selected.
#[test]
fn the_matrix_excludes_only_the_transform_precedence_fixtures() {
    let manifest = load_manifest();
    let selected: std::collections::BTreeSet<String> = non_error_fixtures()
        .into_iter()
        .map(|fixture| fixture.file)
        .collect();

    for file in MATRIX_EXCLUDED {
        let fixture = manifest
            .fixtures
            .iter()
            .find(|fixture| fixture.file == file)
            .unwrap_or_else(|| panic!("the manifest has no {file}"));
        assert_eq!(fixture.kind, "heic", "{file} must be a HEIC input");
        assert!(
            fixture.error.is_none(),
            "{file} is a decodable fixture, not a corrupt input"
        );
        assert!(
            !selected.contains(file),
            "{file} must stay out of the encode matrix"
        );
    }

    for fixture in &manifest.fixtures {
        if fixture.error.is_some() {
            continue;
        }
        assert!(
            selected.contains(&fixture.file) || MATRIX_EXCLUDED.contains(&fixture.file.as_str()),
            "{} is neither in the matrix nor in MATRIX_EXCLUDED; a fixture cannot leave the matrix without being named",
            fixture.file
        );
    }

    assert_eq!(
        selected.len(),
        NON_ERROR_FIXTURES,
        "the matrix selects {} fixtures but the documented count is {NON_ERROR_FIXTURES}",
        selected.len()
    );
}

/// Whether a fixture belongs in the Balanced pass: everything up to ~12 MP.
/// `mix-13-fullres.png` is the documented High-only exception; the scope guard
/// test (`only_the_fullres_fixture_is_excluded_from_the_balanced_pass`) pins
/// that this predicate excludes exactly that one non-error fixture and that the
/// exact PNG pass still compares it, at `HIGH_ONLY_PRESET`.
fn runs_at_balanced(fixture: &Fixture) -> bool {
    let Some(decoded) = &fixture.decoded else {
        return true;
    };
    u64::from(decoded.width) * u64::from(decoded.height) <= BALANCED_MAX_PIXELS
}

/// The app's own decode of the fixture, which `fixture_corpus` pins with
/// dimensions, colour type, corners, and source depth.
fn fixture_image(fixture: &Fixture) -> DynamicImage {
    let path = fixture_path(&fixture.file);
    let kind = InputKind::from_path(&path).unwrap_or_else(|| {
        panic!(
            "{}: the fixture extension is not a supported input kind",
            fixture.file
        )
    });
    decode::load(&path, kind)
        .unwrap_or_else(|err| panic!("{}: decode::load failed: {err}", fixture.file))
}

/// PNG reference: collapse the 16-bit and 32-float variants to 8-bit, leave
/// every other colour type alone. Mirrors `convert::to_eight_bit`, which is
/// private.
fn png_reference(fixture: &Fixture) -> DynamicImage {
    let image = fixture_image(fixture);
    match image.color() {
        ColorType::L16 => DynamicImage::ImageLuma8(image.to_luma8()),
        ColorType::La16 => DynamicImage::ImageLumaA8(image.to_luma_alpha8()),
        ColorType::Rgb16 => DynamicImage::ImageRgb8(image.to_rgb8()),
        ColorType::Rgba16 => DynamicImage::ImageRgba8(image.to_rgba8()),
        ColorType::Rgb32F => DynamicImage::ImageRgb8(image.to_rgb8()),
        ColorType::Rgba32F => DynamicImage::ImageRgba8(image.to_rgba8()),
        _ => image,
    }
}

/// Lossy reference: composite alpha onto white, then `Rgb8`. Mirrors
/// `decode::flatten_to_rgb`; the formula is spelled out here so the reference
/// stays independent of the code under test.
///
/// Consumed by the JPEG matrix (Task 2) and the HEIC matrix (Task 3).
fn lossy_reference(fixture: &Fixture) -> DynamicImage {
    let image = fixture_image(fixture);
    if !image.color().has_alpha() {
        return DynamicImage::ImageRgb8(image.to_rgb8());
    }
    let rgba = image.to_rgba8();
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let alpha = u32::from(pixel[3]);
        let blend = |channel: u8| -> u8 {
            ((u32::from(channel) * alpha + 255 * (255 - alpha)) / 255) as u8
        };
        rgb.put_pixel(
            x,
            y,
            image::Rgb([blend(pixel[0]), blend(pixel[1]), blend(pixel[2])]),
        );
    }
    DynamicImage::ImageRgb8(rgb)
}

// ---------------------------------------------------------------------------
// The one conversion cache
// ---------------------------------------------------------------------------

/// A matrix conversion key: one fixture, one output format, one preset.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ConversionKey {
    file: String,
    format: OutputFormat,
    quality: Quality,
}

fn format_rank(format: OutputFormat) -> u8 {
    match format {
        OutputFormat::Png => 0,
        OutputFormat::Jpeg => 1,
        OutputFormat::Heic => 2,
    }
}

fn quality_rank(quality: Quality) -> u8 {
    match quality {
        Quality::Smallest => 0,
        Quality::Balanced => 1,
        Quality::High => 2,
        Quality::Maximum => 3,
    }
}

// `OutputFormat` and `Quality` are `PartialEq + Eq` but not `Ord`; the rank
// functions give the cache a stable, deterministic order without touching the
// application's enums.
impl Ord for ConversionKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.file
            .cmp(&other.file)
            .then_with(|| format_rank(self.format).cmp(&format_rank(other.format)))
            .then_with(|| quality_rank(self.quality).cmp(&quality_rank(other.quality)))
    }
}

impl PartialOrd for ConversionKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// One encoded output and its re-decoded image.
struct CachedConversion {
    bytes: Vec<u8>,
    image: DynamicImage,
}

static CACHE: OnceLock<Mutex<BTreeMap<ConversionKey, Arc<CachedConversion>>>> = OnceLock::new();

fn cache() -> &'static Mutex<BTreeMap<ConversionKey, Arc<CachedConversion>>> {
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// A label every matrix failure carries: fixture, output format, preset.
fn pair_label(file: &str, format: OutputFormat, quality: Quality) -> String {
    format!("{file} ({format:?} output, {quality:?} preset)")
}

/// The settings every matrix conversion uses: no resize, no output folder, the
/// chosen format and preset.
fn matrix_settings(format: OutputFormat, quality: Quality) -> ConvertSettings {
    ConvertSettings {
        format,
        quality,
        max_dimension: None,
        output_dir: None,
        overwrite: false,
    }
}

/// The matrix's single encode site. The lock is held for the whole encode so a
/// key is encoded exactly once even when tests run in parallel; each call after
/// the first hands back the same `Arc` without touching the encoder.
fn cached_conversion(file: &str, format: OutputFormat, quality: Quality) -> Arc<CachedConversion> {
    let key = ConversionKey {
        file: file.to_string(),
        format,
        quality,
    };
    let mut cache = cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(hit) = cache.get(&key) {
        return Arc::clone(hit);
    }

    let label = pair_label(file, format, quality);
    let path = fixture_path(file);
    let settings = matrix_settings(format, quality);
    let (bytes, _width, _height) = convert::encode_bytes(&path, &settings)
        .unwrap_or_else(|err| panic!("{label}: encode failed: {err}"));
    let image = decode_output(&bytes, format, &label);
    let entry = Arc::new(CachedConversion { bytes, image });
    cache.insert(key, Arc::clone(&entry));
    entry
}

/// Re-decode encoded bytes. PNG and JPEG are read from memory; HEIC has no
/// in-memory path (`image` cannot read HEIF), so the bytes go to a
/// `NamedTempFile` that lives just long enough for `heic::decode`.
fn decode_output(bytes: &[u8], format: OutputFormat, label: &str) -> DynamicImage {
    let result: Result<DynamicImage, String> = match format {
        OutputFormat::Png => image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .map_err(|err| err.to_string()),
        OutputFormat::Jpeg => image::load_from_memory_with_format(bytes, image::ImageFormat::Jpeg)
            .map_err(|err| err.to_string()),
        OutputFormat::Heic => {
            let mut file = tempfile::NamedTempFile::new()
                .unwrap_or_else(|err| panic!("{label}: could not create a HEIC temp file: {err}"));
            file.write_all(bytes)
                .unwrap_or_else(|err| panic!("{label}: could not write HEIC temp file: {err}"));
            heic::decode(file.path()).map_err(|err| err.to_string())
        }
    };
    result.unwrap_or_else(|err| {
        panic!(
            "{label}: encoded output ({} bytes) does not decode back: {err}",
            bytes.len()
        )
    })
}

/// Header facts of encoded HEIC bytes. `heic::probe` takes a path, so the bytes
/// go through the same `NamedTempFile` seam `decode_output` uses for HEIC.
fn probe_encoded_heic(bytes: &[u8], label: &str) -> heic::ProbeInfo {
    let mut file = tempfile::NamedTempFile::new()
        .unwrap_or_else(|err| panic!("{label}: could not create a HEIC temp file: {err}"));
    file.write_all(bytes)
        .unwrap_or_else(|err| panic!("{label}: could not write HEIC temp file: {err}"));
    heic::probe(file.path())
        .unwrap_or_else(|err| panic!("{label}: encoded HEIC does not probe: {err}"))
}

// ---------------------------------------------------------------------------
// Comparison layers
// ---------------------------------------------------------------------------

/// A frozen lossy tolerance per (format, preset), derived from measurement:
/// `mae` at measured max × 1.25 rounded up to one decimal, `p99` at
/// `ceil(measured max × 1.25)`, `probe` at measured worst corner deviation + 3.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LossyTolerance {
    mae: f32,
    p99: u8,
    probe: u8,
}

/// Frozen JPEG tolerances, indexed in `Quality` order (`Smallest`, `Balanced`,
/// `High`, `Maximum`). Measured maxima and the derivation are in the module doc
/// comment; `measure_lossy_metrics_for_every_fixture_and_preset` reproduces
/// them. Every field is below its hard ceiling and never increases as quality
/// rises.
const JPEG_TOLERANCES: [LossyTolerance; 4] = [
    // Smallest: measured max mae 6.1915, p99 37, worst probe 3.
    LossyTolerance {
        mae: 7.8,
        p99: 47,
        probe: 6,
    },
    // Balanced: measured max mae 4.2463, p99 28, worst probe 1.
    LossyTolerance {
        mae: 5.4,
        p99: 35,
        probe: 4,
    },
    // High: measured max mae 3.1194, p99 15, worst probe 1.
    LossyTolerance {
        mae: 3.9,
        p99: 19,
        probe: 4,
    },
    // Maximum: measured max mae 1.9105, p99 8, worst probe 1.
    LossyTolerance {
        mae: 2.4,
        p99: 10,
        probe: 4,
    },
];

/// The frozen JPEG tolerance for one preset.
fn jpeg_tolerance(quality: Quality) -> LossyTolerance {
    JPEG_TOLERANCES[usize::from(quality_rank(quality))]
}

/// A frozen HEIC tolerance. HEIC gates on `mae` and `probe` only: the seam is
/// fixed at 4:2:0, so the 99th-percentile metric is a property of the pinned
/// codec rather than of the conversion, and it is measured and reported instead
/// of gated (PM amendment, 2026-11-23; see the module doc comment).
#[derive(Debug, Clone, Copy, PartialEq)]
struct HeicTolerance {
    mae: f32,
    probe: u8,
}

/// Frozen HEIC tolerances, indexed in `Quality` order (`Smallest`, `Balanced`,
/// `High`, `Maximum`). Frozen `mae` is the measured maximum × 1.25 rounded up to
/// one decimal; frozen `probe` is the measured worst corner deviation + 3. The
/// measurements, the reported (non-gating) p99, and the amended ceilings are in
/// the module doc comment; `measure_lossy_metrics_for_every_fixture_and_preset`
/// reproduces them. Both fields sit below their ceiling and never increase as
/// quality rises.
const HEIC_TOLERANCES: [HeicTolerance; 4] = [
    // Smallest: measured max mae 7.4469, reported p99 155, worst probe 12.
    HeicTolerance {
        mae: 9.4,
        probe: 15,
    },
    // Balanced: measured max mae 6.0236, reported p99 154, worst probe 4 when
    // frozen (the 43-fixture corpus measures 5; see the module doc comment).
    HeicTolerance { mae: 7.6, probe: 7 },
    // High: measured max mae 5.4128, reported p99 152, worst probe 2.
    HeicTolerance { mae: 6.8, probe: 5 },
    // Maximum: measured max mae 5.2033, reported p99 152, worst probe 1.
    HeicTolerance { mae: 6.6, probe: 4 },
];

/// The frozen HEIC tolerance for one preset.
fn heic_tolerance(quality: Quality) -> HeicTolerance {
    HEIC_TOLERANCES[usize::from(quality_rank(quality))]
}

/// Mean absolute per-channel error, `f32` in 0..=255.
fn mae(reference: &RgbImage, actual: &RgbImage) -> f32 {
    assert_eq!(
        reference.dimensions(),
        actual.dimensions(),
        "the lossy metrics need matching dimensions"
    );
    let mut total: u64 = 0;
    let mut channels: u64 = 0;
    for (want, got) in reference.pixels().zip(actual.pixels()) {
        for channel in 0..3 {
            total += u64::from(want.0[channel].abs_diff(got.0[channel]));
            channels += 1;
        }
    }
    total as f32 / channels as f32
}

/// Nearest-rank 99th percentile of the per-pixel maximum-channel absolute error:
/// sort the maxima ascending and take index `ceil(0.99 * n) - 1`. No
/// interpolation, so the measurement reproduces on any machine.
fn p99(reference: &RgbImage, actual: &RgbImage) -> u8 {
    assert_eq!(
        reference.dimensions(),
        actual.dimensions(),
        "the lossy metrics need matching dimensions"
    );
    let mut maxima: Vec<u8> = reference
        .pixels()
        .zip(actual.pixels())
        .map(|(want, got)| {
            (0..3)
                .map(|channel| want.0[channel].abs_diff(got.0[channel]))
                .max()
                .unwrap_or(0)
        })
        .collect();
    maxima.sort_unstable();
    let rank = (0.99 * maxima.len() as f64).ceil() as usize;
    maxima[rank.saturating_sub(1)]
}

/// One pair's measured lossy quantities: both whole-image metrics plus the worst
/// per-channel corner deviation, which is the raw number the frozen `probe`
/// field is derived from (`+3`).
struct LossyMeasurement {
    mae: f32,
    p99: u8,
    worst_probe: u8,
}

fn measure_lossy(reference: &DynamicImage, actual: &DynamicImage) -> LossyMeasurement {
    assert_eq!(
        reference.dimensions(),
        actual.dimensions(),
        "the lossy measurement needs matching dimensions"
    );
    let reference_rgb = reference.to_rgb8();
    let actual_rgb = actual.to_rgb8();
    let worst_probe = sample_rgb_corners(reference)
        .iter()
        .zip(sample_rgb_corners(actual))
        .flat_map(|(want, got)| (0..3).map(move |channel| want[channel].abs_diff(got[channel])))
        .max()
        .unwrap_or(0);
    LossyMeasurement {
        mae: mae(&reference_rgb, &actual_rgb),
        p99: p99(&reference_rgb, &actual_rgb),
        worst_probe,
    }
}

/// The four corner probes must sit within `tolerance` of the reference corners,
/// per channel. This is the layer that proves alpha landed on white and that no
/// channel was swapped or dropped.
fn lossy_probes_within(
    reference: &DynamicImage,
    actual: &DynamicImage,
    tolerance: u8,
    context: &str,
) -> Result<(), String> {
    let reference_corners = sample_rgb_corners(reference);
    let actual_corners = sample_rgb_corners(actual);
    rgb_corners_match(&actual_corners, &reference_corners, tolerance).map_err(|detail| {
        format!("{context}: corner probe outside tolerance {tolerance}: {detail}")
    })
}

/// Full JPEG lossy comparison: structure first, then probes, then the two
/// whole-image metrics. JPEG keeps the full three-field gate. The `context` is
/// the fixture/format/preset label.
fn lossy_within(
    context: &str,
    reference: &DynamicImage,
    actual: &DynamicImage,
    tolerance: LossyTolerance,
) -> Result<(), String> {
    if reference.dimensions() != actual.dimensions() {
        return Err(format!(
            "{context}: dimensions differ: reference {}x{} but output {}x{}",
            reference.width(),
            reference.height(),
            actual.width(),
            actual.height()
        ));
    }

    // Structure layer, second half: the colour type must match the reference's
    // documented type. The lossy reference is always `Rgb8`, so this is also the
    // "JPEG and HEIC output is always Rgb8" assertion; without it a grayscale
    // output would silently pass after `to_rgb8` replication.
    if reference.color() != actual.color() {
        return Err(format!(
            "{context}: colour type differs: reference {} but output {}; lossy \
             output must match the reference colour type",
            color_debug_name(reference.color()),
            color_debug_name(actual.color())
        ));
    }

    lossy_probes_within(reference, actual, tolerance.probe, context)?;

    let reference_rgb = reference.to_rgb8();
    let actual_rgb = actual.to_rgb8();

    let measured_mae = mae(&reference_rgb, &actual_rgb);
    if measured_mae > tolerance.mae {
        return Err(format!(
            "{context}: mae {measured_mae:.3} exceeds the frozen tolerance {:.3}",
            tolerance.mae
        ));
    }

    let measured_p99 = p99(&reference_rgb, &actual_rgb);
    if measured_p99 > tolerance.p99 {
        return Err(format!(
            "{context}: p99 {measured_p99} exceeds the frozen tolerance {}",
            tolerance.p99
        ));
    }

    Ok(())
}

/// Full HEIC lossy comparison: structure (dimensions and `Rgb8` colour type),
/// probes, then `mae`. `p99` is deliberately absent — it is measured and printed
/// by the calibration test, but it does not gate (2026-11-23 amendment).
fn heic_within(
    context: &str,
    reference: &DynamicImage,
    actual: &DynamicImage,
    tolerance: HeicTolerance,
) -> Result<(), String> {
    if reference.dimensions() != actual.dimensions() {
        return Err(format!(
            "{context}: dimensions differ: reference {}x{} but output {}x{}",
            reference.width(),
            reference.height(),
            actual.width(),
            actual.height()
        ));
    }

    // The lossy reference is always `Rgb8`, so this is both halves of the
    // structure layer: the reference is what the documented rule says, and the
    // output really is `Rgb8` rather than a grayscale image that would pass
    // after `to_rgb8` replication.
    if reference.color() != ColorType::Rgb8 || actual.color() != ColorType::Rgb8 {
        return Err(format!(
            "{context}: colour type differs: reference {} but output {}; HEIC \
             output must be Rgb8",
            color_debug_name(reference.color()),
            color_debug_name(actual.color())
        ));
    }

    lossy_probes_within(reference, actual, tolerance.probe, context)?;

    let measured_mae = mae(&reference.to_rgb8(), &actual.to_rgb8());
    if measured_mae > tolerance.mae {
        return Err(format!(
            "{context}: mae {measured_mae:.3} exceeds the frozen tolerance {:.3}",
            tolerance.mae
        ));
    }

    Ok(())
}

/// PNG output is exact: compare raw pixels and report the first difference by
/// fixture, format, preset, coordinates, and channel value.
fn assert_png_pixels_equal(label: &str, reference: &DynamicImage, actual: &DynamicImage) {
    let reference = reference.to_rgba8();
    let actual = actual.to_rgba8();
    assert_eq!(
        reference.dimensions(),
        actual.dimensions(),
        "{label}: pixel comparison needs matching dimensions"
    );

    let reference_raw = reference.as_raw();
    let actual_raw = actual.as_raw();
    let Some(index) = reference_raw
        .iter()
        .zip(actual_raw.iter())
        .position(|(want, got)| want != got)
    else {
        return;
    };

    let pixel = index / 4;
    let channel = index % 4;
    let x = pixel as u32 % reference.width();
    let y = pixel as u32 / reference.width();
    let channel_name = ["red", "green", "blue", "alpha"]
        .get(channel)
        .copied()
        .unwrap_or("unknown");
    panic!(
        "{label}: PNG output is not pixel-exact: first difference at ({x}, {y}) \
         {channel_name} channel {channel}: decoded {} but reference {}",
        actual_raw[index], reference_raw[index]
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

/// The preset the exact-pixel layer runs at for the in-budget corpus. Test 2
/// proves every other preset emits the same PNG bytes, so this one exact
/// comparison covers them all. The documented 12 MP exception is not skipped:
/// `png_quality_for` sends it to `HIGH_ONLY_PRESET` and it gets the same exact
/// comparison there.
const PNG_EXACT_PRESET: Quality = MATRIX_PRESETS[0];

/// The preset the documented 12 MP exception is proven at. High-only is a proof,
/// not a skip, so this is a real exact-pixel comparison rather than an exclusion.
const HIGH_ONLY_PRESET: Quality = Quality::High;

/// The preset the PNG exact-pixel comparison runs at for one fixture: the
/// in-budget corpus at `PNG_EXACT_PRESET` (Balanced), and the single documented
/// over-budget fixture (`mix-13-fullres.png`) at `HIGH_ONLY_PRESET`. Every
/// non-error fixture therefore gets exactly one exact-pixel proof; nothing is
/// skipped. The scope guard asserts this mapping fixture by fixture.
fn png_quality_for(fixture: &Fixture) -> Quality {
    if runs_at_balanced(fixture) {
        PNG_EXACT_PRESET
    } else {
        HIGH_ONLY_PRESET
    }
}

/// Every fixture the manifest expects to decode must come back from PNG exactly
/// as the documented reference transform says: same dimensions, same colour
/// type, same bytes on every channel.
///
/// This is one comparison per non-error fixture, never a skip: the in-budget
/// corpus is compared at `PNG_EXACT_PRESET` (Balanced) and the documented
/// `mix-13-fullres.png` exception at `HIGH_ONLY_PRESET` (High). The printed line
/// names both counts, so the exemption is visible in the log.
#[test]
fn png_output_is_lossless_against_the_reference_for_every_fixture() {
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );

    let mut balanced_checked = 0usize;
    let mut high_only: Vec<&str> = Vec::new();

    for fixture in &fixtures {
        // Balanced for the in-budget corpus, High for the one documented 12 MP
        // exception. The scope guard pins that mapping; this loop proves the
        // pixels at whichever preset `png_quality_for` selects.
        let quality = png_quality_for(fixture);
        let reference = png_reference(fixture);
        let cached = cached_conversion(&fixture.file, OutputFormat::Png, quality);
        let actual = &cached.image;
        let label = pair_label(&fixture.file, OutputFormat::Png, quality);

        assert_eq!(
            actual.width(),
            reference.width(),
            "{label}: PNG output width is {} but the reference is {}",
            actual.width(),
            reference.width()
        );
        assert_eq!(
            actual.height(),
            reference.height(),
            "{label}: PNG output height is {} but the reference is {}",
            actual.height(),
            reference.height()
        );
        assert_eq!(
            color_debug_name(actual.color()),
            color_debug_name(reference.color()),
            "{label}: PNG output colour type is {} but the reference is {}",
            color_debug_name(actual.color()),
            color_debug_name(reference.color())
        );

        assert_png_pixels_equal(&label, &reference, actual);

        if quality == PNG_EXACT_PRESET {
            balanced_checked += 1;
        } else {
            high_only.push(fixture.file.as_str());
        }
    }

    assert!(
        balanced_checked > 0,
        "the PNG matrix checked no fixtures at {PNG_EXACT_PRESET:?}; the size gate or \
         the manifest is wrong"
    );
    assert_eq!(
        high_only,
        vec![FULLRES_FIXTURE],
        "only the documented {FULLRES_FIXTURE} may be proven at {HIGH_ONLY_PRESET:?} \
         instead of {PNG_EXACT_PRESET:?}"
    );
    assert_eq!(
        balanced_checked + high_only.len(),
        fixtures.len(),
        "every non-error fixture must be pixel-compared exactly once, at {PNG_EXACT_PRESET:?} \
         or {HIGH_ONLY_PRESET:?}"
    );
    println!(
        "png matrix: {balanced_checked} fixture(s) pixel-exact at {PNG_EXACT_PRESET:?} + \
         {} at {HIGH_ONLY_PRESET:?} = {} fixture(s) total (High-only: {high_only:?})",
        high_only.len(),
        balanced_checked + high_only.len()
    );
}

/// PNG output ignores the quality preset. Prove it by bytes rather than by
/// comparing the same pixels four times: every preset must emit exactly the
/// bytes Balanced emits.
#[test]
fn png_output_is_byte_identical_across_every_quality_preset() {
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );

    for fixture in &fixtures {
        let baseline = cached_conversion(&fixture.file, OutputFormat::Png, PNG_EXACT_PRESET);
        for quality in ALL_PRESETS {
            if quality == PNG_EXACT_PRESET {
                continue;
            }
            let other = cached_conversion(&fixture.file, OutputFormat::Png, quality);
            assert!(
                other.bytes == baseline.bytes,
                "{}: PNG output at {quality:?} differs from PNG output at \
                 {PNG_EXACT_PRESET:?} ({} vs {} bytes); PNG must ignore the quality preset",
                fixture.file,
                other.bytes.len(),
                baseline.bytes.len()
            );
        }
    }
}

/// JPEG is lossy, so the exact-pixel layer cannot apply. Every non-error fixture
/// at the two matrix presets must re-decode with the reference's dimensions and
/// colour type, corners within the frozen probe tolerance, and both whole-image
/// metrics within their frozen bounds. The `mae > 0` assertion on every pair keeps
/// the comparison from passing vacuously.
#[test]
fn jpeg_output_is_within_the_frozen_tolerance_for_every_fixture() {
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );

    let mut checked = 0usize;
    let mut high_only: Vec<&str> = Vec::new();

    for fixture in &fixtures {
        let reference = lossy_reference(fixture);
        for quality in MATRIX_PRESETS {
            // The documented 12 MP exception: High only, once per output format.
            if quality == Quality::Balanced && !runs_at_balanced(fixture) {
                high_only.push(fixture.file.as_str());
                continue;
            }

            let label = pair_label(&fixture.file, OutputFormat::Jpeg, quality);
            let cached = cached_conversion(&fixture.file, OutputFormat::Jpeg, quality);
            let measurement = measure_lossy(&reference, &cached.image);
            assert!(
                measurement.mae > 0.0,
                "{label}: measured mae is 0, so this pair proves nothing; the \
                 reference must not be derived from the output"
            );

            lossy_within(&label, &reference, &cached.image, jpeg_tolerance(quality))
                .unwrap_or_else(|err| panic!("{err}"));
            checked += 1;
        }
    }

    assert!(
        checked > 0,
        "the JPEG matrix checked no fixtures; the manifest is wrong"
    );
    println!(
        "jpeg matrix: {checked} fixture/preset pair(s) within the frozen tolerances; \
         High-only {}",
        high_only.len()
    );
}

/// HEIC is lossy and, unlike JPEG, is not gated on `p99`. Every non-error fixture
/// at the two matrix presets must re-decode through the seam with the reference's
/// dimensions and `Rgb8` colour type, corners within the frozen probe tolerance,
/// and `mae` within its frozen bound. The `mae > 0` assertion on every pair keeps
/// the comparison from passing vacuously. `p99` is measured by the calibration
/// test and recorded in the module doc comment; it is not asserted here.
#[test]
fn heic_output_is_within_the_frozen_tolerance_for_every_fixture() {
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );

    let mut checked = 0usize;
    let mut high_only: Vec<&str> = Vec::new();

    for fixture in &fixtures {
        let reference = lossy_reference(fixture);
        for quality in MATRIX_PRESETS {
            // The documented 12 MP exception: High only, once per output format.
            if quality == Quality::Balanced && !runs_at_balanced(fixture) {
                high_only.push(fixture.file.as_str());
                continue;
            }

            let label = pair_label(&fixture.file, OutputFormat::Heic, quality);
            let cached = cached_conversion(&fixture.file, OutputFormat::Heic, quality);
            let measurement = measure_lossy(&reference, &cached.image);
            assert!(
                measurement.mae > 0.0,
                "{label}: measured mae is 0, so this pair proves nothing; the \
                 reference must not be derived from the output"
            );

            heic_within(&label, &reference, &cached.image, heic_tolerance(quality))
                .unwrap_or_else(|err| panic!("{err}"));
            checked += 1;
        }
    }

    assert!(
        checked > 0,
        "the HEIC matrix checked no fixtures; the manifest is wrong"
    );
    println!(
        "heic matrix: {checked} fixture/preset pair(s) within the frozen mae and \
         probe tolerances (p99 measured, not gated); High-only {}",
        high_only.len()
    );
}

/// `mix-05-phone.jpg` is 900x675 — an odd height, which a 4:2:0 chroma plane
/// cannot fill without padding. The seam makes no adjustment: the HEIC output
/// re-decodes at 900x675, and so does the container header. Recorded here (and
/// in the module doc comment and `docs/BEHAVIOR.md`) so a future crop-to-even or
/// pad-to-even change fails instead of passing under a loose dimension check.
#[test]
fn heic_output_preserves_an_odd_source_dimension() {
    let fixture = non_error_fixtures()
        .into_iter()
        .find(|fixture| fixture.file == ODD_DIMENSION_FIXTURE)
        .unwrap_or_else(|| panic!("the corpus must carry {ODD_DIMENSION_FIXTURE}"));

    let reference = lossy_reference(&fixture);
    assert_eq!(
        (reference.width(), reference.height()),
        ODD_DIMENSION_FIXTURE_DIMS,
        "{ODD_DIMENSION_FIXTURE}: the fixture no longer has the recorded geometry"
    );
    assert_eq!(
        ODD_DIMENSION_FIXTURE_DIMS.1 % 2,
        1,
        "the odd-dimension fixture must keep an odd height for this assertion to mean anything"
    );

    for quality in MATRIX_PRESETS {
        let label = pair_label(&fixture.file, OutputFormat::Heic, quality);
        let cached = cached_conversion(&fixture.file, OutputFormat::Heic, quality);
        assert_eq!(
            (cached.image.width(), cached.image.height()),
            ODD_DIMENSION_FIXTURE_DIMS,
            "{label}: HEIC output changed the odd-height source geometry; the seam is \
             recorded as making no odd-dimension adjustment"
        );
        let info = probe_encoded_heic(&cached.bytes, &label);
        assert_eq!(
            (info.width, info.height),
            ODD_DIMENSION_FIXTURE_DIMS,
            "{label}: the HEIC container header changed the odd-height source geometry"
        );
    }
}

/// Bit depth recorded in a PNG's `IHDR` chunk: byte 24, after the 8-byte
/// signature, the 4-byte chunk length, `IHDR`, and the 4-byte width and height.
fn png_header_bit_depth(bytes: &[u8]) -> u8 {
    assert!(
        bytes.len() > 24 && &bytes[12..16] == b"IHDR",
        "the encoded bytes do not start with a PNG IHDR chunk"
    );
    bytes[24]
}

/// `deep10.heic` is the corpus's 10-bit source. No output format preserves that
/// depth: PNG collapses the decoded `Rgb16` to 8-bit, JPEG is `Rgb8`, and HEIC is
/// fixed at 8-bit by the seam. This asserts each leg where it happens — the PNG
/// IHDR bit depth, the JPEG re-decode, and the HEIC container probe — instead of
/// inferring depth from dimensions.
#[test]
fn ten_bit_heic_converts_to_eight_bit_outputs() {
    let fixture = non_error_fixtures()
        .into_iter()
        .find(|fixture| fixture.file == "deep10.heic")
        .expect("the corpus must carry deep10.heic");

    assert_eq!(
        fixture.bit_depth,
        Some(10),
        "deep10.heic is the corpus's 10-bit source"
    );
    let source_info =
        heic::probe(&fixture_path(&fixture.file)).expect("deep10.heic must probe as HEIC");
    assert_eq!(
        source_info.bit_depth,
        heic::BitDepth::Ten,
        "deep10.heic must really be 10-bit at the container level"
    );
    assert_eq!(
        fixture_image(&fixture).color(),
        ColorType::Rgb16,
        "a 10-bit HEIC decodes into a 16-bit colour type, which is what makes the collapse testable"
    );

    // PNG: the documented 16 -> 8 collapse (Rgb16 -> Rgb8), and the file really
    // is 8-bit in its IHDR, not merely decoded into a downcast buffer.
    let reference = png_reference(&fixture);
    assert_eq!(
        reference.color(),
        ColorType::Rgb8,
        "the PNG reference must collapse Rgb16 to Rgb8"
    );
    let png_label = pair_label(&fixture.file, OutputFormat::Png, PNG_EXACT_PRESET);
    let png = cached_conversion(&fixture.file, OutputFormat::Png, PNG_EXACT_PRESET);
    assert_eq!(
        png.image.color(),
        ColorType::Rgb8,
        "{png_label}: 10-bit input must produce an 8-bit RGB PNG"
    );
    assert_eq!(
        (png.image.width(), png.image.height()),
        (source_info.width, source_info.height),
        "{png_label}: the collapse must not change geometry"
    );
    assert_eq!(
        png_header_bit_depth(&png.bytes),
        8,
        "{png_label}: the PNG IHDR must record 8 bits per channel"
    );
    assert_png_pixels_equal(&png_label, &reference, &png.image);

    // JPEG: the flatten step produces Rgb8 and the output re-decodes as Rgb8.
    for quality in MATRIX_PRESETS {
        let label = pair_label(&fixture.file, OutputFormat::Jpeg, quality);
        let jpeg = cached_conversion(&fixture.file, OutputFormat::Jpeg, quality);
        assert_eq!(
            jpeg.image.color(),
            ColorType::Rgb8,
            "{label}: a 10-bit input must produce an 8-bit RGB JPEG"
        );
    }

    // HEIC: 8-bit at the seam and 8-bit on re-decode, with the source geometry.
    for quality in MATRIX_PRESETS {
        let label = pair_label(&fixture.file, OutputFormat::Heic, quality);
        let heic_output = cached_conversion(&fixture.file, OutputFormat::Heic, quality);
        assert_eq!(
            heic_output.image.color(),
            ColorType::Rgb8,
            "{label}: a 10-bit input must re-decode as 8-bit RGB HEIC"
        );
        let info = probe_encoded_heic(&heic_output.bytes, &label);
        assert_eq!(
            info.bit_depth,
            heic::BitDepth::Eight,
            "{label}: the encoded HEIC must record 8-bit depth, never 10-bit"
        );
        assert_eq!(
            (info.width, info.height),
            (source_info.width, source_info.height),
            "{label}: depth collapse must not change geometry"
        );
    }
}

/// The partially transparent pixel that makes the strongest assertion: among
/// the pixels with `0 < alpha < 255`, the one closest to half opacity (ties
/// resolved by lowest y, then x), so the white-composited value sits as far from
/// both the source colour and white as the fixture allows.
fn partial_alpha_probe(rgba: &image::RgbaImage) -> Option<(u32, u32, [u8; 4])> {
    rgba.enumerate_pixels()
        .filter(|(_, _, pixel)| pixel[3] > 0 && pixel[3] < 255)
        .min_by_key(|(x, y, pixel)| (u32::from(pixel[3]).abs_diff(128), *y, *x))
        .map(|(x, y, pixel)| (x, y, pixel.0))
}

/// PNG carries alpha through; JPEG and HEIC carry none. The lossy paths composite
/// onto white, which is proven on both fixtures: every fully transparent corner
/// must come out white within the frozen probe tolerance, and a partially
/// transparent edge must land between its source colour and white, closer to the
/// white-composited value than to the source. `alpha.png` has binary alpha (a
/// fully transparent 20x15 block from (20,15), so its bottom-right corner is
/// transparent and the other three are opaque); `mix-10-menu.png` is antialiased
/// with all four corners transparent and 148 partially transparent edge pixels.
#[test]
fn alpha_survives_png_and_lands_on_white_in_lossy_outputs() {
    let fixtures = non_error_fixtures();
    let alpha = fixtures
        .iter()
        .find(|fixture| fixture.file == "alpha.png")
        .expect("the corpus must carry alpha.png");
    let menu = fixtures
        .iter()
        .find(|fixture| fixture.file == "mix-10-menu.png")
        .expect("the corpus must carry mix-10-menu.png");

    // Which corners are actually transparent, pinned from the source so the
    // white-compositing assertion below has a real target.
    let alpha_corners = sample_corners(&fixture_image(alpha));
    assert_eq!(
        alpha_corners[3],
        [0, 0, 0, 0],
        "alpha.png bottom-right corner must be fully transparent black"
    );
    for (index, corner) in alpha_corners.iter().take(3).enumerate() {
        assert_eq!(
            corner[3], 255,
            "alpha.png corner {index} must stay opaque so the test covers both cases"
        );
    }
    let menu_corners = sample_corners(&fixture_image(menu));
    for (index, corner) in menu_corners.iter().enumerate() {
        assert_eq!(
            corner[3], 0,
            "mix-10-menu.png corner {index} must be fully transparent"
        );
    }

    // PNG keeps an alpha colour type and every alpha value exactly. The matrix's
    // exact-pixel test already compares whole pixels; this asserts the alpha
    // promise by name, on both an Rgba8 source and every pixel of it.
    for fixture in [alpha, menu] {
        let reference = png_reference(fixture);
        let label = pair_label(&fixture.file, OutputFormat::Png, PNG_EXACT_PRESET);
        let png = cached_conversion(&fixture.file, OutputFormat::Png, PNG_EXACT_PRESET);
        assert!(
            png.image.color().has_alpha(),
            "{label}: PNG output colour type {:?} carries no alpha",
            png.image.color()
        );
        assert!(
            matches!(png.image.color(), ColorType::Rgba8 | ColorType::La8),
            "{label}: PNG output must keep an 8-bit alpha colour type, found {:?}",
            png.image.color()
        );
        assert_eq!(
            color_debug_name(png.image.color()),
            color_debug_name(reference.color()),
            "{label}: PNG output colour type must follow the reference"
        );

        let reference_rgba = reference.to_rgba8();
        let output_rgba = png.image.to_rgba8();
        for (index, (want, got)) in reference_rgba
            .pixels()
            .zip(output_rgba.pixels())
            .enumerate()
        {
            assert_eq!(
                got[3], want[3],
                "{label}: alpha at pixel {index} is {} but the reference alpha is {}",
                got[3], want[3]
            );
        }
    }

    // The fully transparent pixel, named: alpha carries 0 exactly, not 0-ish.
    let alpha_png = cached_conversion("alpha.png", OutputFormat::Png, PNG_EXACT_PRESET);
    assert_eq!(
        alpha_png.image.to_rgba8().get_pixel(39, 29).0,
        [0, 0, 0, 0],
        "alpha.png's transparent bottom-right pixel must survive PNG with alpha 0"
    );

    // A partially transparent edge is the interesting case: it proves the lossy
    // path composited rather than dropped the alpha.
    let menu_source = fixture_image(menu).to_rgba8();
    let (px, py, source_pixel) = partial_alpha_probe(&menu_source)
        .expect("mix-10-menu.png must carry a partially transparent pixel for the edge assertion");
    let alpha_value = u32::from(source_pixel[3]);
    let composited = |channel: u8| -> u8 {
        ((u32::from(channel) * alpha_value + 255 * (255 - alpha_value)) / 255) as u8
    };
    let white_composite = [
        composited(source_pixel[0]),
        composited(source_pixel[1]),
        composited(source_pixel[2]),
    ];
    for channel in 0..3 {
        assert!(
            white_composite[channel] > source_pixel[channel] && white_composite[channel] < 255,
            "mix-10-menu.png pixel ({px}, {py}) channel {channel} composites to {} from {}, \
             which is not strictly between the source colour and white; the assertion below \
             would prove nothing",
            white_composite[channel],
            source_pixel[channel]
        );
    }
    let menu_png = cached_conversion("mix-10-menu.png", OutputFormat::Png, PNG_EXACT_PRESET);
    assert_eq!(
        menu_png.image.to_rgba8().get_pixel(px, py).0[3],
        source_pixel[3],
        "mix-10-menu.png pixel ({px}, {py}) must keep its partial alpha {} in PNG output",
        source_pixel[3]
    );

    for fixture in [alpha, menu] {
        let reference = lossy_reference(fixture);
        let source_corners = sample_corners(&fixture_image(fixture));

        for format in [OutputFormat::Jpeg, OutputFormat::Heic] {
            for quality in MATRIX_PRESETS {
                let label = pair_label(&fixture.file, format, quality);
                let tolerance = match format {
                    OutputFormat::Jpeg => jpeg_tolerance(quality).probe,
                    OutputFormat::Heic => heic_tolerance(quality).probe,
                    OutputFormat::Png => unreachable!("the loop names only the lossy formats"),
                };
                let cached = cached_conversion(&fixture.file, format, quality);

                assert!(
                    !cached.image.color().has_alpha(),
                    "{label}: lossy output must not carry an alpha channel, found {:?}",
                    cached.image.color()
                );
                assert_eq!(
                    cached.image.color(),
                    ColorType::Rgb8,
                    "{label}: lossy output must be Rgb8"
                );

                // The full corner comparison: all four corners within the frozen
                // probe, including the three opaque corners of alpha.png.
                lossy_probes_within(&reference, &cached.image, tolerance, &label)
                    .unwrap_or_else(|err| panic!("{err}"));

                // And the white claim stated directly: a fully transparent source
                // corner must come back white, not merely near its reference.
                let actual_corners = sample_rgb_corners(&cached.image);
                for (index, (source_corner, actual_corner)) in
                    source_corners.iter().zip(&actual_corners).enumerate()
                {
                    if source_corner[3] != 0 {
                        continue;
                    }
                    for channel in 0..3 {
                        assert!(
                            actual_corner[channel].abs_diff(255) <= tolerance,
                            "{label}: fully transparent corner {index} composed to \
                             {actual_corner:?}, not white within tolerance {}",
                            tolerance
                        );
                    }
                }

                // The partial edge moved toward white and landed closer to the
                // white-composited value than to its source colour.
                if fixture.file == "mix-10-menu.png" {
                    let actual_pixel = cached.image.to_rgb8().get_pixel(px, py).0;
                    for channel in 0..3 {
                        let to_composite = actual_pixel[channel].abs_diff(white_composite[channel]);
                        let to_source = actual_pixel[channel].abs_diff(source_pixel[channel]);
                        assert!(
                            actual_pixel[channel] > source_pixel[channel],
                            "{label}: partial-alpha pixel ({px}, {py}) channel {channel} is {} \
                             and did not move toward white from the source colour {}",
                            actual_pixel[channel],
                            source_pixel[channel]
                        );
                        assert!(
                            to_composite < to_source,
                            "{label}: partial-alpha pixel ({px}, {py}) channel {channel} is {} \
                             which is closer to the source colour {} than to the white-composited {}",
                            actual_pixel[channel],
                            source_pixel[channel],
                            white_composite[channel]
                        );
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Multi-frame policy (Task 5; PM decision, 2026-11-20)
// ---------------------------------------------------------------------------

/// Decode the **second page** of the multi-page TIFF at `path` with the `image`
/// crate. `image`'s TIFF decoder exposes no paging API (it reads IFD 0 and
/// stops), so this walks the little-endian IFD chain itself and copies the
/// second IFD block over the first slot in an in-memory copy of the file: the
/// header already points at that slot, every strip offset and out-of-line value
/// in the second IFD is absolute and unchanged, and the copied block's
/// next-IFD pointer is zero because it is the last page. The committed fixture
/// is only read; nothing on disk is modified.
///
/// The structure is asserted rather than assumed, so the evidence fails loudly
/// if `multipage.tiff` ever stops being a two-page file.
fn tiff_second_page(path: &Path) -> DynamicImage {
    fn u16_at(bytes: &[u8], at: usize, context: &str) -> u16 {
        let slice = bytes
            .get(at..at + 2)
            .unwrap_or_else(|| panic!("{context}: the TIFF is truncated at byte {at}"));
        u16::from_le_bytes([slice[0], slice[1]])
    }
    fn u32_at(bytes: &[u8], at: usize, context: &str) -> u32 {
        let slice = bytes
            .get(at..at + 4)
            .unwrap_or_else(|| panic!("{context}: the TIFF is truncated at byte {at}"));
        u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
    }

    let context = path.display().to_string();
    let bytes = std::fs::read(path)
        .unwrap_or_else(|err| panic!("{context}: could not read the TIFF: {err}"));
    assert!(
        bytes.len() >= 8 && &bytes[0..2] == b"II",
        "{context}: the second-page helper assumes a little-endian TIFF"
    );
    assert_eq!(
        u16_at(&bytes, 2, &context),
        42,
        "{context}: the TIFF magic number is missing"
    );

    let ifd0 = u32_at(&bytes, 4, &context) as usize;
    let entries0 = u16_at(&bytes, ifd0, &context) as usize;
    let ifd1 = u32_at(&bytes, ifd0 + 2 + 12 * entries0, &context) as usize;
    assert_ne!(
        ifd1, 0,
        "{context}: the TIFF must carry a second page for the first-frame policy to be testable"
    );
    let entries1 = u16_at(&bytes, ifd1, &context) as usize;
    assert_eq!(
        entries1, entries0,
        "{context}: the in-place page copy needs both IFDs to have the same entry count"
    );

    let block = 2 + 12 * entries1 + 4;
    assert!(
        ifd0 + block <= ifd1,
        "{context}: the second IFD overlaps the slot the copy targets"
    );
    assert!(
        ifd1 + block <= bytes.len(),
        "{context}: the second IFD runs past the end of the file"
    );

    let mut patched = bytes;
    patched.copy_within(ifd1..ifd1 + block, ifd0);
    image::load_from_memory_with_format(&patched, image::ImageFormat::Tiff).unwrap_or_else(|err| {
        panic!("{context}: the patched second-page TIFF does not decode: {err}")
    })
}

/// Multi-frame inputs convert their first frame/page and succeed, and the facts
/// asserted are ones only the kept frame can produce: page 1 of the two-page
/// TIFF is red while page 2 (decoded here) is blue, frame 1 of the GIF is red
/// while frames 2 and 3 are green and blue, and the burst HEIC's output is the
/// 40x30 primary image rather than its 20x15 auxiliary.
///
/// Determinism is proven separately from the cache: a second `cached_conversion`
/// lookup returns the same `Arc`, so this test calls `convert::encode_bytes`
/// directly twice per fixture — the one documented exception to the matrix's
/// single-encode-site rule — and asserts the bytes repeat.
#[test]
fn multi_frame_inputs_convert_their_first_frame() {
    let fixtures = non_error_fixtures();
    let fixture = |file: &str| -> &Fixture {
        fixtures
            .iter()
            .find(|fixture| fixture.file == file)
            .unwrap_or_else(|| panic!("the corpus must carry {file}"))
    };

    // Success first, on the same PNG/Balanced pair test 1 compares: a rejected
    // multi-frame file would panic inside `cached_conversion`.
    for (file, dims) in MULTI_FRAME_FIXTURES {
        let label = pair_label(file, OutputFormat::Png, PNG_EXACT_PRESET);
        let cached = cached_conversion(file, OutputFormat::Png, PNG_EXACT_PRESET);
        assert_eq!(
            (cached.image.width(), cached.image.height()),
            dims,
            "{label}: the kept frame must convert at its recorded geometry"
        );
        assert!(
            !cached.bytes.is_empty(),
            "{label}: a successful conversion must produce bytes"
        );
    }

    // --- multipage.tiff: page 1 is red, page 2 is blue ---
    let tiff = fixture("multipage.tiff");
    let page_one = fixture_image(tiff);
    assert_eq!(
        (page_one.width(), page_one.height()),
        MULTI_FRAME_FIXTURES[0].1,
        "multipage.tiff: the app's decode must be page 1 at the recorded geometry"
    );
    let page_two = tiff_second_page(&fixture_path("multipage.tiff"));
    assert_eq!(
        (page_two.width(), page_two.height()),
        MULTI_FRAME_FIXTURES[0].1,
        "multipage.tiff: page 2 must be the same 160x120 geometry, so the colour is the only difference"
    );

    let page_one_corners = sample_rgb_corners(&page_one);
    let page_two_corners = sample_rgb_corners(&page_two);
    for (index, corner) in page_one_corners.iter().enumerate() {
        assert_eq!(
            *corner, FIRST_FRAME_RED,
            "multipage.tiff: page 1 corner {index} must be palette red {FIRST_FRAME_RED:?}"
        );
    }
    for (index, corner) in page_two_corners.iter().enumerate() {
        assert_eq!(
            *corner, LATER_FRAME_BLUE,
            "multipage.tiff: page 2 corner {index} must be palette blue {LATER_FRAME_BLUE:?}"
        );
    }

    let tiff_label = pair_label("multipage.tiff", OutputFormat::Png, PNG_EXACT_PRESET);
    let tiff_output = cached_conversion("multipage.tiff", OutputFormat::Png, PNG_EXACT_PRESET);
    let tiff_output_corners = sample_rgb_corners(&tiff_output.image);
    for (index, corner) in tiff_output_corners.iter().enumerate() {
        assert_eq!(
            *corner,
            page_one_corners[index],
            "{tiff_label}: corner {index} is {corner:?}, which is not page 1's red; \
             page 2's corner is {page_two_corners:?}",
            page_two_corners = page_two_corners[index]
        );
        assert_ne!(
            *corner, page_two_corners[index],
            "{tiff_label}: corner {index} matches page 2's blue, so the app converted the wrong page"
        );
    }

    // --- anim.gif: frame 1 is red, frames 2 and 3 are green and blue ---
    let gif_path = fixture_path("anim.gif");
    let gif_file = File::open(&gif_path)
        .unwrap_or_else(|err| panic!("{}: could not open: {err}", gif_path.display()));
    let decoder = image::codecs::gif::GifDecoder::new(BufReader::new(gif_file))
        .unwrap_or_else(|err| panic!("anim.gif: not a decodable GIF: {err}"));
    let frames = decoder
        .into_frames()
        .collect_frames()
        .unwrap_or_else(|err| panic!("anim.gif: frames do not decode: {err}"));
    assert_eq!(
        frames.len(),
        3,
        "anim.gif must keep three frames, or frame 1's redness proves nothing about the others"
    );
    let frame_corners: Vec<[u8; 3]> = frames
        .iter()
        .map(|frame| sample_rgb_corners(&DynamicImage::ImageRgba8(frame.buffer().clone()))[0])
        .collect();
    assert_eq!(
        frame_corners,
        vec![FIRST_FRAME_RED, SECOND_FRAME_GREEN, LATER_FRAME_BLUE],
        "anim.gif must stay the red/green/blue animation the frame-1 assertion depends on"
    );
    for (index, frame) in frames.iter().enumerate().skip(1) {
        assert_ne!(
            frame.buffer().as_raw(),
            frames[0].buffer().as_raw(),
            "anim.gif: frame {} must differ from frame 1 in pixels, not just metadata",
            index + 1
        );
    }

    let gif_label = pair_label("anim.gif", OutputFormat::Png, PNG_EXACT_PRESET);
    let gif_output = cached_conversion("anim.gif", OutputFormat::Png, PNG_EXACT_PRESET);
    let frame_one = DynamicImage::ImageRgba8(frames[0].buffer().clone());
    assert_eq!(
        color_debug_name(gif_output.image.color()),
        color_debug_name(frame_one.color()),
        "{gif_label}: PNG output must keep frame 1's colour type"
    );
    assert_png_pixels_equal(&gif_label, &frame_one, &gif_output.image);

    // --- burst.heic: the 40x30 primary image, never the 20x15 auxiliary ---
    let burst = fixture("burst.heic");
    let primary = fixture_image(burst);
    assert_eq!(
        (primary.width(), primary.height()),
        MULTI_FRAME_FIXTURES[2].1,
        "burst.heic: heic::decode must honour the container's primary-image handle"
    );
    assert_ne!(
        (primary.width(), primary.height()),
        BURST_AUXILIARY_DIMS,
        "burst.heic: the app decoded the auxiliary image instead of the primary"
    );

    let burst_label = pair_label("burst.heic", OutputFormat::Png, PNG_EXACT_PRESET);
    let burst_output = cached_conversion("burst.heic", OutputFormat::Png, PNG_EXACT_PRESET);
    assert_eq!(
        (burst_output.image.width(), burst_output.image.height()),
        MULTI_FRAME_FIXTURES[2].1,
        "{burst_label}: the conversion output must be the 40x30 primary image"
    );
    assert_ne!(
        (burst_output.image.width(), burst_output.image.height()),
        BURST_AUXILIARY_DIMS,
        "{burst_label}: a 20x15 output would mean the auxiliary image was converted"
    );
    let primary_corners: [[u8; 3]; 4] =
        [[224, 32, 32], [32, 192, 32], [32, 64, 224], [240, 240, 240]];
    let burst_corners = sample_rgb_corners(&burst_output.image);
    // The HEVC seam is lossy at 8-bit, so the primary's corners are within the
    // corpus tolerance rather than exact; the 20x15 auxiliary is uniformly
    // black, hundreds of levels away from every corner here.
    rgb_corners_match(&burst_corners, &primary_corners, EXPECTED_CORNER_TOLERANCE).unwrap_or_else(
        |detail| {
            panic!(
                "{burst_label}: the corners are not the primary image's quadrant colours, which \
                 the 20x15 black auxiliary could never produce: {detail}"
            )
        },
    );
    for (index, corner) in burst_corners.iter().enumerate() {
        assert!(
            corner.iter().any(|channel| *channel > 32),
            "{burst_label}: corner {index} is {corner:?}, indistinguishable from the auxiliary's \
             uniform black"
        );
    }

    // Determinism: the same fixture converted twice must emit the same bytes.
    // Documented direct encode calls, because a keyed cache hit cannot prove it.
    for (file, _dims) in MULTI_FRAME_FIXTURES {
        let path = fixture_path(file);
        let settings = matrix_settings(OutputFormat::Png, PNG_EXACT_PRESET);
        let first = convert::encode_bytes(&path, &settings)
            .unwrap_or_else(|err| panic!("{file}: the first direct encode failed: {err}"))
            .0;
        let second = convert::encode_bytes(&path, &settings)
            .unwrap_or_else(|err| panic!("{file}: the second direct encode failed: {err}"))
            .0;
        assert_eq!(
            first, second,
            "{file}: two conversions of the same multi-frame input produced different bytes; \
             the first-frame selection must be deterministic"
        );
        assert_eq!(
            first,
            cached_conversion(file, OutputFormat::Png, PNG_EXACT_PRESET).bytes,
            "{file}: the direct encode must match the cached matrix output"
        );
    }

    println!(
        "multi-frame: multipage.tiff page 1 red vs decoded page 2 blue; anim.gif frame 1 red vs \
         green/blue frames; burst.heic primary 40x30 vs 20x15 auxiliary; all three encoded twice \
         byte-identically"
    );
}

/// The corpus must not claim a defect this feature owns. The PM decision of
/// 2026-11-20 withdrew the per-file failure for multi-frame input, so
/// `multipage.tiff`'s `defect` block is deleted. Feature 03 then resolved the
/// corpus's last declared gap: `exif-orientation.heic` now decodes upright, so
/// no fixture carries an `expected` or `defect` block. This guard keeps every
/// owner inside `STAGE_02_FEATURES` and pins the resolved, defect-free corpus;
/// the corpus-wide no-open-defect invariant lives in
/// `fixture_corpus::no_fixture_declares_an_open_defect`.
#[test]
fn no_fixture_claims_a_defect_owned_by_this_feature() {
    const THIS_FEATURE: &str = "stage-02/feature-02-golden-format-matrix";

    assert!(
        STAGE_02_FEATURES.contains(&THIS_FEATURE),
        "the guard must name this feature with its exact stage-02 id; {THIS_FEATURE:?} is not in \
         {STAGE_02_FEATURES:?}"
    );

    let manifest = load_manifest();
    let mut claimed: Vec<&str> = Vec::new();
    let mut remaining: Vec<(&str, &str)> = Vec::new();
    for fixture in &manifest.fixtures {
        let Some(defect) = &fixture.defect else {
            continue;
        };
        assert!(
            STAGE_02_FEATURES.contains(&defect.owning.as_str()),
            "{}: defect owner {:?} is not one of the stage-02 feature ids {STAGE_02_FEATURES:?}",
            fixture.file,
            defect.owning
        );
        if defect.owning == THIS_FEATURE {
            claimed.push(fixture.file.as_str());
        }
        remaining.push((fixture.file.as_str(), defect.owning.as_str()));
    }

    assert!(
        claimed.is_empty(),
        "no fixture may still claim a defect owned by {THIS_FEATURE}, but {claimed:?} do; the \
         multi-frame policy decision resolved that gap"
    );

    let multipage = manifest
        .fixtures
        .iter()
        .find(|fixture| fixture.file == "multipage.tiff")
        .unwrap_or_else(|| panic!("the corpus must carry multipage.tiff"));
    assert!(
        multipage.defect.is_none(),
        "multipage.tiff still records a defect; the PM decision withdrew the per-file failure and \
         the first-frame policy is proven by multi_frame_inputs_convert_their_first_frame"
    );

    for (file, owner) in &remaining {
        assert_ne!(
            *owner, THIS_FEATURE,
            "{file}: this feature owns the defect, which the multi-frame decision resolved"
        );
    }

    // Feature 03 resolved the last declared gap: `exif-orientation.heic` now
    // decodes upright, so no fixture may carry an `expected`/`defect` pair. The
    // corpus-wide no-open-defect invariant is
    // `fixture_corpus::no_fixture_declares_an_open_defect`; a future defect must
    // be declared deliberately and this guard updated alongside it.
    assert!(
        remaining.is_empty(),
        "no fixture may declare an open defect: feature 03 resolved the last gap \
         (`exif-orientation.heic` now decodes upright) and the corpus-wide no-open-defect invariant \
         lives in `fixture_corpus::no_fixture_declares_an_open_defect`; any future defect must be \
         declared deliberately and this guard updated with it. Found {remaining:?}"
    );

    println!(
        "defect guard: multipage.tiff resolved and deleted; feature 03 resolved \
         exif-orientation.heic; no declared defects remain"
    );
}

// ---------------------------------------------------------------------------
// Metadata walks (Task 6)
// ---------------------------------------------------------------------------

/// The 8-byte signature every PNG stream begins with.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// PNG ancillary chunks that carry textual metadata the policy forbids. `eXIf`
/// and `iCCP` are kept metadata: the walks ignore them and the positive readers
/// below extract them.
const PNG_FORBIDDEN_CHUNKS: [&[u8; 4]; 4] = [b"tEXt", b"zTXt", b"iTXt", b"tIME"];

/// A parsed PNG chunk's type and payload bounds. The CRC is validated during the
/// parse, not stored.
struct PngChunk {
    kind: [u8; 4],
    start: usize,
    length: usize,
}

fn read_be_u16(bytes: &[u8], at: usize) -> Result<u16, String> {
    let slice = bytes
        .get(at..at + 2)
        .ok_or_else(|| format!("truncated 16-bit field at byte {at}"))?;
    Ok(u16::from_be_bytes([slice[0], slice[1]]))
}

fn read_be_u32(bytes: &[u8], at: usize) -> Result<u32, String> {
    let slice = bytes
        .get(at..at + 4)
        .ok_or_else(|| format!("truncated 32-bit field at byte {at}"))?;
    Ok(u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn read_be_u64(bytes: &[u8], at: usize) -> Result<u64, String> {
    let slice = bytes
        .get(at..at + 8)
        .ok_or_else(|| format!("truncated 64-bit field at byte {at}"))?;
    let mut value = [0u8; 8];
    value.copy_from_slice(slice);
    Ok(u64::from_be_bytes(value))
}

/// CRC-32/ISO-HDLC (the PNG polynomial), computed bitwise so the walk needs no
/// dependency. A PNG whose stored CRCs do not match cannot parse, which is part
/// of what makes the positive walk non-vacuous.
fn crc32(bytes: &[u8]) -> u32 {
    const POLYNOMIAL: u32 = 0xEDB8_8320;
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (POLYNOMIAL & mask);
        }
    }
    !crc
}

fn fourcc(kind: &[u8; 4]) -> String {
    String::from_utf8_lossy(kind).into_owned()
}

/// Parse a PNG chunk stream: signature, length/type/data/CRC per chunk, stopping
/// at `IEND`. Every structural fact the metadata claim depends on is asserted
/// here, so an empty or partial walk cannot pass for a clean one.
fn parse_png_chunks(bytes: &[u8]) -> Result<Vec<PngChunk>, String> {
    if !bytes.starts_with(&PNG_SIGNATURE) {
        return Err("missing the 8-byte PNG signature".to_string());
    }

    let mut chunks = Vec::new();
    let mut pos = PNG_SIGNATURE.len();
    loop {
        if bytes.len().saturating_sub(pos) < 12 {
            return Err(format!("truncated chunk header at byte {pos}"));
        }
        let length = read_be_u32(bytes, pos)? as usize;
        let kind: [u8; 4] = bytes[pos + 4..pos + 8]
            .try_into()
            .expect("a PNG chunk type is exactly four bytes");
        let data_start = pos + 8;
        let crc_start = data_start
            .checked_add(length)
            .ok_or_else(|| format!("{} chunk length overflows at byte {pos}", fourcc(&kind)))?;
        if crc_start + 4 > bytes.len() {
            return Err(format!(
                "{} chunk at byte {pos} runs past the end of the stream",
                fourcc(&kind)
            ));
        }
        let stored_crc = read_be_u32(bytes, crc_start)?;
        let computed_crc = crc32(&bytes[pos + 4..crc_start]);
        if stored_crc != computed_crc {
            return Err(format!(
                "{} chunk at byte {pos} records CRC {stored_crc:#010x}, computed {computed_crc:#010x}",
                fourcc(&kind)
            ));
        }
        chunks.push(PngChunk {
            kind,
            start: data_start,
            length,
        });
        pos = crc_start + 4;
        if &kind == b"IEND" {
            break;
        }
    }

    let first = chunks
        .first()
        .ok_or_else(|| "the PNG stream carries no chunks".to_string())?;
    if &first.kind != b"IHDR" || first.length != 13 {
        return Err(format!(
            "the PNG stream must start with a 13-byte IHDR chunk, found {} ({})",
            fourcc(&first.kind),
            first.length
        ));
    }
    let last = chunks
        .last()
        .ok_or_else(|| "the PNG stream carries no chunks".to_string())?;
    if &last.kind != b"IEND" || last.length != 0 {
        return Err(format!(
            "the PNG stream must end with an empty IEND chunk, found {} ({})",
            fourcc(&last.kind),
            last.length
        ));
    }
    if pos != bytes.len() {
        return Err(format!(
            "{} trailing byte(s) follow the IEND chunk",
            bytes.len() - pos
        ));
    }
    Ok(chunks)
}

/// Metadata findings in a PNG stream: any forbidden chunk, named with its byte
/// offset. A parse failure is an error, never an empty finding list.
fn png_metadata_findings(bytes: &[u8]) -> Result<Vec<String>, String> {
    let chunks = parse_png_chunks(bytes)?;
    let mut findings = Vec::new();
    for chunk in &chunks {
        if PNG_FORBIDDEN_CHUNKS
            .iter()
            .any(|forbidden| *forbidden == &chunk.kind)
        {
            findings.push(format!(
                "{} chunk ({} data byte(s)) at byte {}",
                fourcc(&chunk.kind),
                chunk.length,
                chunk.start - 8
            ));
        }
    }
    Ok(findings)
}

/// The payload of the first chunk of `kind` in a PNG stream, or `None`.
///
/// The whole stream is parsed first, so the same signature, length, CRC-32,
/// `IHDR`/`IEND`, and trailing-byte checks that gate a finding also gate a
/// positive read. Returning `Some` therefore proves the stream is structurally
/// sound and the chunk is really there.
fn png_chunk(bytes: &[u8], kind: &[u8; 4]) -> Result<Option<Vec<u8>>, String> {
    let chunks = parse_png_chunks(bytes)?;
    Ok(chunks
        .iter()
        .find(|chunk| &chunk.kind == kind)
        .map(|chunk| bytes[chunk.start..chunk.start + chunk.length].to_vec()))
}

/// The APP1 namespace that identifies an XMP packet. XMP is textual metadata
/// whatever the payload after the namespace; the `Exif\0\0` namespace is
/// checked separately.
const JPEG_XMP_NAMESPACE: &[u8] = b"http://ns.adobe.com/xap/1.0/";
/// The APP1 namespace that frames a JPEG's bare TIFF/EXIF block.
const JPEG_EXIF_NAMESPACE: &[u8] = b"Exif\0\0";
/// The APP2 namespace that frames an ICC profile fragment, followed by one
/// sequence byte and one total-count byte before the fragment bytes.
const JPEG_ICC_NAMESPACE: &[u8] = b"ICC_PROFILE\0";
/// The APP13 namespace that frames a Photoshop image resource block (IRB). The
/// IPTC-IIM caption, keyword, and byline records ride inside it as an `8BIM`
/// resource with resource id 0x0404, which is why an APP13 with this header is
/// the IPTC carrier the policy forbids.
const JPEG_PHOTOSHOP_IRB_NAMESPACE: &[u8] = b"Photoshop 3.0\0";
/// The `8BIM` resource signature followed by the IPTC-IIM resource id 0x0404.
const JPEG_IPTC_IIM_RESOURCE: &[u8] = b"8BIM\x04\x04";

/// One JPEG marker segment before the scan: its marker, the byte offset of the
/// marker itself, and its payload (the bytes after the two-byte length field).
/// Standalone markers (SOI, TEM, RSTn) carry an empty payload.
struct JpegSegment<'a> {
    marker: u8,
    offset: usize,
    payload: &'a [u8],
}

/// Walk JPEG marker segments from SOI to the start of scan. The walk fails
/// unless it really started at `SOI` and reached `SOS`, so a non-JPEG cannot
/// parse as a JPEG with no findings. The entropy-coded bytes after `SOS` are
/// skipped, because no metadata segment can follow them.
fn jpeg_segments(bytes: &[u8]) -> Result<Vec<JpegSegment<'_>>, String> {
    if bytes.len() < 2 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err("missing the JPEG SOI marker (FF D8)".to_string());
    }

    let mut segments = Vec::new();
    let mut pos = 2usize;
    let mut saw_sos = false;

    while pos < bytes.len() {
        if bytes[pos] != 0xFF {
            return Err(format!(
                "expected a marker at byte {pos}, found {:#04x}",
                bytes[pos]
            ));
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            return Err("the JPEG stream ends inside a marker".to_string());
        }
        let marker = bytes[pos];
        pos += 1;
        let offset = pos - 1;
        match marker {
            0x00 => {
                return Err(format!(
                    "unexpected stuffed byte before the start of scan at byte {offset}"
                ));
            }
            0xD8 => {
                segments.push(JpegSegment {
                    marker,
                    offset,
                    payload: &[],
                });
                continue;
            }
            0xD9 => return Err("reached EOI before any start-of-scan segment".to_string()),
            0x01 | 0xD0..=0xD7 => {
                segments.push(JpegSegment {
                    marker,
                    offset,
                    payload: &[],
                });
                continue;
            }
            0xDA => {
                // The scan segment's own length header must be present; the
                // entropy-coded bytes after it are not metadata and are skipped.
                read_be_u16(bytes, pos)
                    .map_err(|_| format!("truncated start-of-scan header at byte {pos}"))?;
                saw_sos = true;
                break;
            }
            _ => {
                let segment_length = read_be_u16(bytes, pos).map_err(|_| {
                    format!("truncated length for marker {marker:#04x} at byte {pos}")
                })? as usize;
                if segment_length < 2 {
                    return Err(format!(
                        "marker {marker:#04x} at byte {offset} has invalid length \
                         {segment_length}"
                    ));
                }
                let data_start = pos + 2;
                let segment_end = pos + segment_length;
                if segment_end > bytes.len() {
                    return Err(format!(
                        "marker {marker:#04x} at byte {offset} runs past the end of the \
                         stream"
                    ));
                }
                segments.push(JpegSegment {
                    marker,
                    offset,
                    payload: &bytes[data_start..segment_end],
                });
                pos = segment_end;
            }
        }
    }

    if !saw_sos {
        return Err("the JPEG marker walk never reached a start-of-scan segment".to_string());
    }
    if segments.is_empty() {
        return Err("the JPEG marker walk found no marker segments".to_string());
    }
    Ok(segments)
}

/// Walk JPEG marker segments up to the start of scan and report only the
/// textual metadata the policy forbids: an APP1 segment beginning the XMP
/// namespace, an APP13 segment beginning the Photoshop 3.0 IRB header (the
/// IPTC-IIM carrier), and any COM (`0xFFFE`) comment segment. APP0/JFIF and the
/// other APPn segments are allowed; APP1 `Exif` and APP2 `ICC_PROFILE` are kept
/// metadata and are read positively by [`jpeg_app_segment`] instead.
fn jpeg_metadata_findings(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut findings = Vec::new();
    for segment in jpeg_segments(bytes)? {
        let payload = segment.payload;
        if segment.marker == 0xE1 && payload.starts_with(JPEG_XMP_NAMESPACE) {
            findings.push(format!(
                "APP1 XMP segment ({} data byte(s)) at byte {}",
                payload.len(),
                segment.offset
            ));
        }
        if segment.marker == 0xED && payload.starts_with(JPEG_PHOTOSHOP_IRB_NAMESPACE) {
            findings.push(format!(
                "APP13 Photoshop IRB/IPTC segment ({} data byte(s)) at byte {}",
                payload.len(),
                segment.offset
            ));
        }
        if segment.marker == 0xFE {
            findings.push(format!(
                "COM comment segment ({} data byte(s)) at byte {}",
                payload.len(),
                segment.offset
            ));
        }
    }
    Ok(findings)
}

/// The Photoshop IRB payload carried by the first APP13 segment, or `None`.
///
/// The namespace is stripped, so the returned bytes are the resource blocks
/// themselves. A real IPTC carrier begins with [`JPEG_IPTC_IIM_RESOURCE`].
fn jpeg_photoshop_irb(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    jpeg_app_segment(bytes, 0xED, JPEG_PHOTOSHOP_IRB_NAMESPACE)
}

/// The payload after `namespace` from the first APPn segment with `marker`, or
/// `None`.
///
/// The whole stream is walked first, so the same SOI/SOS and length checks that
/// gate a finding also gate a positive read. When `marker` is APP2 (`0xE2`) and
/// `namespace` is [`JPEG_ICC_NAMESPACE`], every fragment is collected and
/// reassembled in sequence order; the count byte must agree across fragments,
/// every sequence `1..=count` must appear exactly once, and no fragment may be
/// missing. That is the only way to recover the profile the encoder split.
fn jpeg_app_segment(bytes: &[u8], marker: u8, namespace: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let matching: Vec<&[u8]> = jpeg_segments(bytes)?
        .into_iter()
        .filter(|segment| segment.marker == marker && segment.payload.starts_with(namespace))
        .map(|segment| segment.payload)
        .collect();

    if marker == 0xE2 && namespace == JPEG_ICC_NAMESPACE {
        return reassemble_jpeg_icc(&matching);
    }
    if matching.len() > 1 {
        return Err(format!(
            "more than one APPn segment with marker {marker:#04x} starts with the requested \
             namespace"
        ));
    }
    Ok(matching
        .first()
        .map(|payload| payload[namespace.len()..].to_vec()))
}

/// Concatenate APP2 `ICC_PROFILE` fragments in sequence order. `None` when no
/// fragment matches; an error when the sequence/count header is missing,
/// duplicated, inconsistent, or incomplete.
fn reassemble_jpeg_icc(payloads: &[&[u8]]) -> Result<Option<Vec<u8>>, String> {
    if payloads.is_empty() {
        return Ok(None);
    }

    let mut declared_count: Option<usize> = None;
    let mut fragments: Vec<Option<&[u8]>> = Vec::new();
    for payload in payloads {
        let header = &payload[JPEG_ICC_NAMESPACE.len()..];
        if header.len() < 2 {
            return Err(
                "an APP2 ICC_PROFILE segment is shorter than its sequence/count header".to_string(),
            );
        }
        let sequence = usize::from(header[0]);
        let count = usize::from(header[1]);
        if count == 0 || sequence == 0 || sequence > count {
            return Err(format!(
                "an APP2 ICC_PROFILE segment records sequence {sequence} of {count}"
            ));
        }
        match declared_count {
            Some(expected) if expected != count => {
                return Err(format!(
                    "APP2 ICC_PROFILE segments disagree on their total count: \
                     {expected} vs {count}"
                ));
            }
            Some(_) => {}
            None => {
                declared_count = Some(count);
                fragments.resize(count, None);
            }
        }
        if fragments[sequence - 1].replace(&header[2..]).is_some() {
            return Err(format!(
                "duplicate APP2 ICC_PROFILE segment {sequence} of {count}"
            ));
        }
    }

    let count = declared_count.expect("a non-empty fragment list declares a count");
    let mut profile = Vec::new();
    for (index, fragment) in fragments.into_iter().enumerate() {
        let fragment = fragment
            .ok_or_else(|| format!("missing APP2 ICC_PROFILE segment {} of {count}", index + 1))?;
        profile.extend_from_slice(fragment);
    }
    Ok(Some(profile))
}

/// The ICC profile `image`'s decoder reads from encoded bytes. For PNG this
/// decompresses `iCCP`; for JPEG it reassembles APP2 `ICC_PROFILE` chunks. It is
/// deliberately independent of the walks above, so a writer bug cannot agree
/// with itself.
fn decoded_icc_profile(bytes: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|err| format!("could not guess the encoded image format: {err}"))?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|err| format!("could not build an image decoder: {err}"))?;
    decoder
        .icc_profile()
        .map_err(|err| format!("could not read the encoded ICC profile: {err}"))
}

/// The single ASCII string of an EXIF field, or `None` for any other value shape.
fn exif_ascii(field: &exif::Field) -> Option<&[u8]> {
    match &field.value {
        exif::Value::Ascii(values) if values.len() == 1 => Some(&values[0]),
        _ => None,
    }
}

/// The kept capture date the manifest promises for one fixture, derived from its
/// `capture` block with the §1 selection rule. `date_time` (the modified time)
/// is never consulted, and the offset named here is always the one paired with
/// the winning date tag.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ExpectedKeptDate {
    date_tag: Tag,
    date: String,
    offset_tag: Tag,
    offset: Option<String>,
}

/// Exactly 19 bytes: `YYYY:MM:DD HH:MM:SS`. Mirrors `metadata::is_valid_date`;
/// a manifest value that fails this shape is treated as absent, exactly as the
/// extractor treats it.
fn manifest_date_is_valid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 19
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 | 13 | 16 => *byte == b':',
            10 => *byte == b' ',
            _ => byte.is_ascii_digit(),
        })
}

/// Exactly 6 bytes: `+HH:MM` or `-HH:MM`. Mirrors `metadata::is_valid_offset`.
fn manifest_offset_is_valid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 6
        && matches!(bytes[0], b'+' | b'-')
        && bytes[3] == b':'
        && [1, 2, 4, 5]
            .iter()
            .all(|&index| bytes[index].is_ascii_digit())
}

/// The kept date the fixture records, or `None` when it records no valid date.
///
/// `DateTimeOriginal` wins only when present and shape-valid; otherwise
/// `DateTimeDigitized` is the fallback under its own tag. `DateTime` is never a
/// fallback. The offset comes from the tag paired with the winner and is kept
/// only when shape-valid — a malformed offset drops the offset, not the date.
fn expected_kept_date(fixture: &Fixture) -> Option<ExpectedKeptDate> {
    let capture = fixture.capture.as_ref()?;

    let (date_tag, date, offset_tag, offset) = if let Some(date) = capture
        .date_time_original
        .as_deref()
        .filter(|value| manifest_date_is_valid(value))
    {
        (
            Tag::DateTimeOriginal,
            date,
            Tag::OffsetTimeOriginal,
            capture.offset_time_original.as_deref(),
        )
    } else if let Some(date) = capture
        .date_time_digitized
        .as_deref()
        .filter(|value| manifest_date_is_valid(value))
    {
        (
            Tag::DateTimeDigitized,
            date,
            Tag::OffsetTimeDigitized,
            capture.offset_time_digitized.as_deref(),
        )
    } else {
        return None;
    };

    Some(ExpectedKeptDate {
        date_tag,
        date: date.to_string(),
        offset_tag,
        offset: offset
            .filter(|value| manifest_offset_is_valid(value))
            .map(str::to_string),
    })
}

/// The pointer tags the writer synthesizes and the container framing carries.
/// `kamadak-exif` folds them into child IFDs and does not surface them as
/// fields, but filtering them keeps the "every other field" claim explicit if
/// the parser ever changes.
fn is_synthesized_pointer(tag: Tag) -> bool {
    matches!(
        tag,
        Tag::ExifIFDPointer | Tag::GPSInfoIFDPointer | Tag::InteropIFDPointer
    )
}

/// The tag numbers of a bare TIFF block's IFD0 entries.
///
/// `kamadak-exif` folds the Exif/GPS/Interop pointers into child IFDs and does
/// not surface them as fields, so the pointer table is read directly. That is
/// the only way to prove a GPS pointer is absent even when the GPS IFD it names
/// would be empty, and it independently pins `Orientation` out of IFD0.
fn tiff_ifd0_tags(block: &[u8]) -> Result<Vec<u16>, String> {
    let little_endian = if block.starts_with(b"II*\0") {
        true
    } else if block.starts_with(b"MM\0*") {
        false
    } else {
        return Err(
            "the block does not start with a TIFF byte-order marker (II*\\0 or MM\\0*)".to_string(),
        );
    };

    let read_u16 = |at: usize| -> Result<u16, String> {
        let bytes = block
            .get(at..at + 2)
            .ok_or_else(|| format!("truncated 16-bit TIFF field at byte {at}"))?;
        Ok(if little_endian {
            u16::from_le_bytes([bytes[0], bytes[1]])
        } else {
            u16::from_be_bytes([bytes[0], bytes[1]])
        })
    };
    let read_u32 = |at: usize| -> Result<u32, String> {
        let bytes = block
            .get(at..at + 4)
            .ok_or_else(|| format!("truncated 32-bit TIFF field at byte {at}"))?;
        Ok(if little_endian {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        } else {
            u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        })
    };

    let ifd0 = read_u32(4)? as usize;
    let count = usize::from(read_u16(ifd0)?);
    let mut tags = Vec::with_capacity(count);
    for index in 0..count {
        let at = ifd0
            .checked_add(2 + index * 12)
            .ok_or_else(|| "the IFD0 entry table overflows".to_string())?;
        tags.push(read_u16(at)?);
    }
    Ok(tags)
}

/// Assert an output EXIF block carries exactly the kept date (+ its own offset)
/// under its own tag, no GPS IFD, and no `Orientation`.
///
/// The exact-set assertion is what makes the gate non-vacuous: a source carrying
/// `DateTimeOriginal` cannot pass with the digitized fallback, and the modified
/// `DateTime` or the unused tag's offset leaking into the block is a mismatch
/// rather than an unobserved extra field.
fn assert_output_exif(label: &str, block: &[u8], expected: &ExpectedKeptDate) {
    let parsed = exif::Reader::new()
        .read_raw(block.to_vec())
        .unwrap_or_else(|err| panic!("{label}: output EXIF block does not parse: {err}"));

    assert!(
        parsed.get_field(Tag::Orientation, In::PRIMARY).is_none(),
        "{label}: output EXIF carries an Orientation tag; the pixels are already upright"
    );

    if let Some(field) = parsed
        .fields()
        .find(|field| field.tag.context() == Context::Gps)
    {
        panic!(
            "{label}: output EXIF carries a GPS field {:?}; the GPS IFD must be absent",
            field.tag
        );
    }

    let ifd0_tags = tiff_ifd0_tags(block)
        .unwrap_or_else(|err| panic!("{label}: output EXIF block is not a bare TIFF block: {err}"));
    assert!(
        !ifd0_tags.contains(&Tag::GPSInfoIFDPointer.number()),
        "{label}: output EXIF IFD0 points at a GPS IFD; the pointer must be absent"
    );
    assert!(
        !ifd0_tags.contains(&Tag::Orientation.number()),
        "{label}: output EXIF IFD0 carries an Orientation entry; the pixels are already upright"
    );

    let mut actual: Vec<(Tag, Option<Vec<u8>>)> = parsed
        .fields()
        .filter(|field| !is_synthesized_pointer(field.tag))
        .map(|field| (field.tag, exif_ascii(field).map(|bytes| bytes.to_vec())))
        .collect();
    actual.sort_by_key(|(tag, _)| tag.number());

    let mut wanted: Vec<(Tag, Option<Vec<u8>>)> =
        vec![(expected.date_tag, Some(expected.date.as_bytes().to_vec()))];
    if let Some(offset) = &expected.offset {
        wanted.push((expected.offset_tag, Some(offset.as_bytes().to_vec())));
    }
    wanted.sort_by_key(|(tag, _)| tag.number());

    assert_eq!(
        actual, wanted,
        "{label}: output EXIF fields must be exactly the kept date ({:?} = {:?}) plus its own \
         offset pair ({:?} = {:?}); found {:?}",
        expected.date_tag, expected.date, expected.offset_tag, expected.offset, actual
    );
}

/// Assert the output's EXIF container is present exactly when the fixture
/// records a kept capture date, and that a present block is exactly the policy
/// fields.
fn assert_exif_block_presence(
    label: &str,
    container: &str,
    block: Option<&[u8]>,
    expected: Option<&ExpectedKeptDate>,
) {
    match (block, expected) {
        (Some(block), Some(expected)) => assert_output_exif(label, block, expected),
        (None, Some(expected)) => panic!(
            "{label}: expected the kept {:?} date but the output has no {container}",
            expected.date_tag
        ),
        (Some(_), None) => panic!(
            "{label}: the fixture records no kept capture date, so the output must carry no \
             {container}"
        ),
        (None, None) => {}
    }
}

/// Assert the decoded ICC profile is present exactly when the fixture records
/// `icc_profile`, and that a present profile is byte-equal to the committed asset.
fn assert_icc_presence(
    label: &str,
    container: &str,
    expected: bool,
    decoded: Option<&[u8]>,
    asset: &[u8],
) {
    match (expected, decoded) {
        (true, Some(profile)) => assert_eq!(
            profile, asset,
            "{label}: the decoded {container} profile must equal the committed sP3 asset"
        ),
        (true, None) => panic!(
            "{label}: the fixture records an ICC profile but the output has no decodable \
             {container}"
        ),
        (false, Some(_)) => panic!(
            "{label}: the fixture records no ICC profile but the output carries a {container}"
        ),
        (false, None) => {}
    }
}

/// What a HEIC box walk found: the forbidden boxes by path, plus the structural
/// boxes the walk must have reached for the positive result to mean anything.
#[derive(Debug, Default)]
struct HeicBoxWalk {
    forbidden: Vec<String>,
    found_ftyp: usize,
    found_meta: usize,
    nclx_colr: usize,
    boxes: usize,
}

/// Bound the box recursion so a pathological container fails the walk instead
/// of exhausting the stack. Real HEIC trees are fewer than twenty deep.
const MAX_HEIC_BOX_DEPTH: usize = 64;

/// Box types that carry text rather than binary data when they appear directly
/// under `udta` or `ilst`. Every QuickTime metadata atom uses a `0xA9` (©)
/// prefix; the rest are the ISO/QuickTime text atoms this walk knows.
fn is_text_metadata_box(kind: &[u8; 4]) -> bool {
    kind[0] == 0xA9
        || matches!(
            kind,
            b"name"
                | b"titl"
                | b"cprt"
                | b"dscp"
                | b"auth"
                | b"perf"
                | b"gnre"
                | b"albm"
                | b"yrrc"
                | b"loci"
                | b"kywd"
                | b"text"
        )
}

/// Read a version 2/3 `infe` far enough to name its item type. Returns the
/// offset just past the four-byte type and the type itself; version 0/1 has no
/// item type and is left to the older walk's silence.
fn infe_item_type(bytes: &[u8], payload: usize, box_end: usize) -> Option<(usize, [u8; 4])> {
    let version = *bytes.get(payload)?;
    if version < 2 {
        return None;
    }
    let id_width = if version == 3 { 4 } else { 2 };
    let type_start = payload.checked_add(4 + id_width + 2)?;
    let type_end = type_start.checked_add(4)?;
    if type_end > box_end {
        return None;
    }
    let item_type: [u8; 4] = bytes.get(type_start..type_end)?.try_into().ok()?;
    Some((type_end, item_type))
}

/// The `content_type` string of a `mime` `infe`, after its null-terminated
/// `item_name`. A missing terminator safely yields the rest of the box.
fn infe_content_type(bytes: &[u8], after_type: usize, box_end: usize) -> Option<&[u8]> {
    let name_and_type = bytes.get(after_type..box_end)?;
    let name_end = name_and_type.iter().position(|byte| *byte == 0)?;
    let content_type = &name_and_type[name_end + 1..];
    let end = content_type
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(content_type.len());
    Some(&content_type[..end])
}

fn starts_with_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.len() >= needle.len() && haystack[..needle.len()].eq_ignore_ascii_case(needle)
}

/// A `mime` item whose content type is text is textual metadata, the standard
/// way HEIF carries XMP (`application/rdf+xml`) or plain text.
fn is_textual_content_type(content_type: &[u8]) -> bool {
    let base = content_type
        .split(|byte| *byte == b';')
        .next()
        .unwrap_or(content_type);
    starts_with_ignore_ascii_case(base, b"text/")
        || base.eq_ignore_ascii_case(b"application/xml")
        || base.eq_ignore_ascii_case(b"application/rdf+xml")
        || base.eq_ignore_ascii_case(b"application/xhtml+xml")
        || base.eq_ignore_ascii_case(b"application/json")
}

/// Walk an ISO-BMFF box tree and report `Exif`, `prof`, and ICC-carrying `colr`
/// boxes, textual boxes directly under `udta` or `ilst`, and `infe` items that
/// name text (`xml `/`xmp ` or a textual `mime` content type). `meta`, `iinf`,
/// and `iref` are full boxes, so their children start after the version/flags
/// prefix (and `iinf`'s entry count); the container boxes this walk needs to
/// reach are recursed. A malformed tree is an error.
fn heic_metadata_findings(bytes: &[u8]) -> Result<HeicBoxWalk, String> {
    let mut walk = HeicBoxWalk::default();
    walk_heic_boxes(bytes, 0, bytes.len(), &mut walk, false, 0)?;
    Ok(walk)
}

fn walk_heic_boxes(
    bytes: &[u8],
    start: usize,
    end: usize,
    report: &mut HeicBoxWalk,
    in_text_container: bool,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_HEIC_BOX_DEPTH {
        return Err(format!(
            "ISO-BMFF boxes nest deeper than {MAX_HEIC_BOX_DEPTH} levels at byte {start}"
        ));
    }
    let mut pos = start;
    while pos < end {
        if end.saturating_sub(pos) < 8 {
            return Err(format!("truncated ISO-BMFF box header at byte {pos}"));
        }
        let size32 = read_be_u32(bytes, pos)? as usize;
        let kind: [u8; 4] = bytes[pos + 4..pos + 8]
            .try_into()
            .expect("an ISO-BMFF box type is exactly four bytes");
        let (size, header) = match size32 {
            0 => (end - pos, 8),
            1 => {
                if end.saturating_sub(pos) < 16 {
                    return Err(format!(
                        "{} box at byte {pos} is too short for its 64-bit size",
                        fourcc(&kind)
                    ));
                }
                let size = usize::try_from(read_be_u64(bytes, pos + 8)?).map_err(|_| {
                    format!(
                        "{} box at byte {pos} has a size that does not fit a usize",
                        fourcc(&kind)
                    )
                })?;
                (size, 16)
            }
            size => (size, 8),
        };
        if size < header {
            return Err(format!(
                "{} box at byte {pos} has size {size}, below its {header}-byte header",
                fourcc(&kind)
            ));
        }
        let box_end = pos
            .checked_add(size)
            .filter(|candidate| *candidate <= end)
            .ok_or_else(|| {
                format!(
                    "{} box at byte {pos} runs past its parent container",
                    fourcc(&kind)
                )
            })?;
        let payload = pos + header;
        report.boxes += 1;

        if in_text_container && is_text_metadata_box(&kind) {
            report
                .forbidden
                .push(format!("text metadata box {} at byte {pos}", fourcc(&kind)));
        }

        match &kind {
            b"ftyp" => report.found_ftyp += 1,
            b"meta" => report.found_meta += 1,
            b"Exif" => report.forbidden.push(format!("Exif box at byte {pos}")),
            b"prof" => report
                .forbidden
                .push(format!("prof (ICC profile) box at byte {pos}")),
            b"colr" => {
                if payload.saturating_add(4) > box_end {
                    return Err(format!(
                        "colr box at byte {pos} is shorter than its colour type"
                    ));
                }
                match &bytes[payload..payload + 4] {
                    b"prof" => report.forbidden.push(format!(
                        "colr box carrying an ICC ('prof') profile at byte {pos}"
                    )),
                    b"nclx" => report.nclx_colr += 1,
                    other => {
                        return Err(format!(
                            "colr box at byte {pos} has unknown colour type {}",
                            fourcc(&other.try_into().expect("a colour type is four bytes"))
                        ));
                    }
                }
            }
            b"infe" => {
                // Full box: version/flags, item_ID, protection index, item_type.
                // `Exif` is an item type in HEIF as well as a legacy box name.
                if let Some((after_type, item_type)) = infe_item_type(bytes, payload, box_end) {
                    match &item_type {
                        b"Exif" => report
                            .forbidden
                            .push(format!("infe item of type Exif at byte {pos}")),
                        b"xml " | b"xmp " => report.forbidden.push(format!(
                            "infe item of text type {} at byte {pos}",
                            fourcc(&item_type)
                        )),
                        b"mime" => {
                            if let Some(content_type) =
                                infe_content_type(bytes, after_type, box_end)
                            {
                                if is_textual_content_type(content_type) {
                                    report.forbidden.push(format!(
                                        "infe item of type mime with text content type {:?} at \
                                         byte {pos}",
                                        String::from_utf8_lossy(content_type)
                                    ));
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }

        let child_prefix = match &kind {
            b"meta" => 4,
            b"iinf" => 6,
            b"iref" => 4,
            b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"dinf" | b"iprp" | b"ipco"
            | b"mvex" | b"edts" | b"udta" | b"ilst" => 0,
            _ => {
                pos = box_end;
                continue;
            }
        };
        let child_start = payload + child_prefix;
        if child_start > box_end {
            return Err(format!(
                "{} box at byte {pos} is too short for its child boxes",
                fourcc(&kind)
            ));
        }
        let text_container = in_text_container || matches!(&kind, b"udta" | b"ilst");
        walk_heic_boxes(
            bytes,
            child_start,
            box_end,
            report,
            text_container,
            depth + 1,
        )?;
        pos = box_end;
    }

    if pos != end {
        return Err(format!(
            "{} unparsed byte(s) at the end of an ISO-BMFF container",
            end - pos
        ));
    }
    Ok(())
}

// The synthetic helpers below build containers for the negative controls only:
// a forbidden chunk/segment/box with a valid surrounding structure, so a walk
// that silently skipped its input would fail instead of passing.
fn synthetic_png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::with_capacity(12 + data.len());
    chunk.extend_from_slice(
        &u32::try_from(data.len())
            .expect("synthetic PNG chunk fits u32")
            .to_be_bytes(),
    );
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    let crc = crc32(&chunk[4..]);
    chunk.extend_from_slice(&crc.to_be_bytes());
    chunk
}

fn synthetic_heic_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(
        &u32::try_from(8 + payload.len())
            .expect("synthetic HEIC box fits u32")
            .to_be_bytes(),
    );
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

/// The policy gate: every output the matrix already encoded is judged field by
/// field against the metadata rule, consuming the cache so it adds no encode.
///
/// For PNG and JPEG the expected kept date comes from the manifest `capture`
/// block (`DateTimeOriginal` when present and shape-valid, else
/// `DateTimeDigitized`; `DateTime` is never a fallback), and the output's
/// `eXIf` / APP1 `Exif` block must parse back to exactly that date under its own
/// tag plus its own offset — no GPS IFD, no `Orientation`, no other field. An
/// EXIF container is present exactly when the fixture records a kept date, and
/// `iCCP` / APP2 `ICC_PROFILE` exactly when it records `icc_profile`, byte-equal
/// to the committed sP3 asset. HEIC output carries neither, and a source with no
/// recorded metadata produces no EXIF and no ICC in any output. The forbidden
/// text rule stays asserted on the same outputs: PNG `tEXt`/`zTXt`/`iTXt`/`tIME`
/// (an IPTC payload in PNG would ride an `iTXt` chunk), JPEG APP1 XMP / APP13
/// Photoshop IRB (the IPTC-IIM carrier) / COM, and HEIC `Exif`/`prof`/text.
/// HEIC has no IPTC container through the pinned seam, so there is nothing to
/// carry.
#[test]
fn outputs_carry_exactly_the_kept_metadata() {
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );
    assert_eq!(
        fixtures.len(),
        NON_ERROR_FIXTURES,
        "the documented corpus is {NON_ERROR_FIXTURES} non-error fixtures"
    );

    // The same selection the comparison tests use: Balanced and High for the
    // in-budget corpus, High only for the documented 12 MP exception. That is
    // 42 x 2 + 1 = 85 fixture/preset pairs per output format, 255 in total.
    let expected: usize = fixtures
        .iter()
        .map(|fixture| {
            if runs_at_balanced(fixture) {
                MATRIX_PRESETS.len()
            } else {
                1
            }
        })
        .sum::<usize>()
        * ALL_OUTPUT_FORMATS.len();
    assert_eq!(
        expected, MATRIX_OUTPUTS,
        "the documented matrix is {MATRIX_OUTPUTS} outputs"
    );

    // The committed sP3 profile every kept ICC copy must equal.
    let icc_asset_path = fixture_path("icc/sP3-display-p3.icc");
    let icc_asset = std::fs::read(&icc_asset_path).unwrap_or_else(|err| {
        panic!(
            "could not read the committed ICC asset {}: {err}",
            icc_asset_path.display()
        )
    });
    assert_eq!(
        icc_asset.len(),
        480,
        "the committed sP3 profile is 480 bytes"
    );

    let mut checked = 0usize;
    let mut dated_rows = 0usize;
    let mut icc_rows = 0usize;
    let mut clean_rows = 0usize;
    let mut heic_rows = 0usize;

    for fixture in &fixtures {
        let expected_date = expected_kept_date(fixture);
        let expects_icc = fixture.icc_profile.is_some();

        for format in ALL_OUTPUT_FORMATS {
            for quality in MATRIX_PRESETS {
                if quality == Quality::Balanced && !runs_at_balanced(fixture) {
                    continue;
                }
                let label = pair_label(&fixture.file, format, quality);
                let cached = cached_conversion(&fixture.file, format, quality);

                match format {
                    OutputFormat::Png => {
                        if expected_date.is_some() {
                            dated_rows += 1;
                        }
                        if expects_icc {
                            icc_rows += 1;
                        }
                        if expected_date.is_none() && !expects_icc {
                            clean_rows += 1;
                        }

                        let findings = png_metadata_findings(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: PNG walk failed: {err}"));
                        assert!(
                            findings.is_empty(),
                            "{label}: PNG output carries forbidden text metadata: {}",
                            findings.join("; ")
                        );
                        // IPTC in a PNG rides an `iTXt` chunk, which the walk
                        // already forbids; this names the IPTC-bearing shape
                        // explicitly so the rule cannot be narrowed silently.
                        let iptc_text = png_chunk(&cached.bytes, b"iTXt")
                            .unwrap_or_else(|err| panic!("{label}: PNG iTXt reader failed: {err}"));
                        assert!(
                            iptc_text.is_none(),
                            "{label}: PNG output carries an iTXt chunk, the container IPTC would use"
                        );

                        let exif_chunk = png_chunk(&cached.bytes, b"eXIf")
                            .unwrap_or_else(|err| panic!("{label}: PNG eXIf reader failed: {err}"));
                        assert_exif_block_presence(
                            &label,
                            "eXIf chunk",
                            exif_chunk.as_deref(),
                            expected_date.as_ref(),
                        );

                        let icc_chunk = png_chunk(&cached.bytes, b"iCCP")
                            .unwrap_or_else(|err| panic!("{label}: PNG iCCP reader failed: {err}"));
                        assert_eq!(
                            icc_chunk.is_some(),
                            expects_icc,
                            "{label}: an iCCP chunk must be present exactly when the fixture \
                             records an ICC profile"
                        );
                        let decoded_icc = decoded_icc_profile(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: PNG ICC decode failed: {err}"));
                        assert_icc_presence(
                            &label,
                            "iCCP",
                            expects_icc,
                            decoded_icc.as_deref(),
                            &icc_asset,
                        );
                    }
                    OutputFormat::Jpeg => {
                        if expected_date.is_some() {
                            dated_rows += 1;
                        }
                        if expects_icc {
                            icc_rows += 1;
                        }
                        if expected_date.is_none() && !expects_icc {
                            clean_rows += 1;
                        }

                        let findings = jpeg_metadata_findings(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: JPEG walk failed: {err}"));
                        assert!(
                            findings.is_empty(),
                            "{label}: JPEG output carries forbidden metadata: {}",
                            findings.join("; ")
                        );
                        let iptc_irb = jpeg_photoshop_irb(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: APP13 reader failed: {err}"));
                        assert!(
                            iptc_irb.is_none(),
                            "{label}: JPEG output carries an APP13 Photoshop IRB/IPTC segment: {:?}",
                            iptc_irb.as_deref().map(String::from_utf8_lossy)
                        );

                        let exif_block = jpeg_app_segment(&cached.bytes, 0xE1, JPEG_EXIF_NAMESPACE)
                            .unwrap_or_else(|err| {
                                panic!("{label}: JPEG Exif reader failed: {err}")
                            });
                        assert_exif_block_presence(
                            &label,
                            "APP1 Exif segment",
                            exif_block.as_deref(),
                            expected_date.as_ref(),
                        );

                        let icc_segment = jpeg_app_segment(&cached.bytes, 0xE2, JPEG_ICC_NAMESPACE)
                            .unwrap_or_else(|err| panic!("{label}: JPEG ICC reader failed: {err}"));
                        assert_eq!(
                            icc_segment.is_some(),
                            expects_icc,
                            "{label}: an APP2 ICC_PROFILE segment must be present exactly when \
                             the fixture records an ICC profile"
                        );
                        let decoded_icc = decoded_icc_profile(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: JPEG ICC decode failed: {err}"));
                        assert_icc_presence(
                            &label,
                            "APP2 ICC_PROFILE",
                            expects_icc,
                            decoded_icc.as_deref(),
                            &icc_asset,
                        );
                    }
                    OutputFormat::Heic => {
                        heic_rows += 1;

                        // The HEIC rule is unchanged: no `Exif`, no `prof`/`colr`
                        // ICC box, no text. The walk is the proof that HEIC
                        // output carries neither the date nor the profile. IPTC
                        // has no box type in this ISO-BMFF seam and the walk
                        // forbids every text/`Exif` carrier, so HEIC output
                        // cannot carry it (stated in the BEHAVIOR per-format
                        // table rather than implying a separate check).
                        let walk = heic_metadata_findings(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: HEIC walk failed: {err}"));
                        assert!(
                            walk.forbidden.is_empty(),
                            "{label}: HEIC output carries metadata: {}",
                            walk.forbidden.join("; ")
                        );
                        assert!(
                            walk.found_ftyp >= 1 && walk.found_meta >= 1,
                            "{label}: the HEIC walk did not reach ftyp/meta ({} boxes seen)",
                            walk.boxes
                        );
                        assert!(
                            walk.boxes > walk.found_ftyp + walk.found_meta,
                            "{label}: the HEIC walk saw no nested boxes under meta, so the \
                             metadata boxes could have been skipped ({} boxes seen)",
                            walk.boxes
                        );
                    }
                }
                checked += 1;
            }
        }
    }

    assert_eq!(
        checked, expected,
        "the metadata test must cover every matrix output"
    );
    assert_eq!(
        checked, MATRIX_OUTPUTS,
        "the documented matrix is {NON_ERROR_FIXTURES} non-error fixtures: 42 at Balanced and \
         High plus {FULLRES_FIXTURE} at High, x 3 output formats = {MATRIX_OUTPUTS} outputs"
    );
    assert!(
        dated_rows > 0 && icc_rows > 0 && clean_rows > 0 && heic_rows > 0,
        "the gate must exercise dated, ICC-bearing, metadata-free, and HEIC outputs; saw \
         {dated_rows} dated, {icc_rows} ICC, {clean_rows} metadata-free, {heic_rows} HEIC"
    );
    println!(
        "metadata policy gate: {checked}/{MATRIX_OUTPUTS} matrix output(s) over \
         {NON_ERROR_FIXTURES} non-error fixture(s) carry exactly the kept metadata — \
         PNG/JPEG keep the capture date (DateTimeOriginal, else \
         DateTimeDigitized) and its own offset in eXIf/APP1 Exif, and the source ICC profile in \
         iCCP/APP2 ICC_PROFILE; HEIC output and every metadata-free source carry neither; \
         forbidden text (PNG tEXt/zTXt/iTXt/tIME, JPEG XMP/APP13 IPTC/COM, HEIC Exif/prof/text) \
         is absent; {dated_rows} dated row(s), {icc_rows} ICC row(s), \
         {clean_rows} metadata-free row(s), {heic_rows} HEIC row(s)"
    );

    // --- Live positive controls: the committed inputs really carry the kept
    // metadata, and the readers really find it. A reader that answered empty
    // would fail here even when every output walk passed.

    // PNG: the profile lives in iCCP and the chunk reader must extract it; the
    // decompressed profile from `image` must be the committed asset byte for
    // byte. wide-gamut.png also carries a zTXt text chunk, which the walk must
    // still report now that eXIf and iCCP are no longer findings.
    let png_input =
        std::fs::read(fixture_path("wide-gamut.png")).expect("wide-gamut.png is readable");
    let png_icc_chunk = png_chunk(&png_input, b"iCCP")
        .expect("wide-gamut.png parses as a PNG stream")
        .expect("wide-gamut.png must carry an iCCP chunk");
    assert!(
        !png_icc_chunk.is_empty(),
        "the iCCP chunk reader must return the chunk payload"
    );
    let png_profile = decoded_icc_profile(&png_input)
        .expect("image decodes wide-gamut.png's ICC profile")
        .expect("wide-gamut.png must carry a decodable ICC profile");
    assert_eq!(
        png_profile, icc_asset,
        "wide-gamut.png's decompressed iCCP profile must be the committed sP3 asset"
    );
    let png_input_findings =
        png_metadata_findings(&png_input).expect("wide-gamut.png parses as a PNG stream");
    assert!(
        png_input_findings
            .iter()
            .any(|finding| finding.contains("zTXt")),
        "wide-gamut.png carries a zTXt text chunk, but the PNG walk found \
         {png_input_findings:?}"
    );

    // JPEG: metadata.jpg's APP1 Exif block must parse to the kept date and its
    // offset, and its APP2 ICC_PROFILE fragments must reassemble to the asset.
    let jpeg_input = std::fs::read(fixture_path("metadata.jpg")).expect("metadata.jpg is readable");
    let jpeg_exif = jpeg_app_segment(&jpeg_input, 0xE1, JPEG_EXIF_NAMESPACE)
        .expect("metadata.jpg parses as a JPEG stream")
        .expect("metadata.jpg must carry an APP1 Exif segment");
    let jpeg_exif = exif::Reader::new()
        .read_raw(jpeg_exif)
        .expect("metadata.jpg's APP1 Exif payload must be a TIFF block");
    let original = jpeg_exif
        .get_field(Tag::DateTimeOriginal, In::PRIMARY)
        .expect("metadata.jpg must carry DateTimeOriginal");
    assert_eq!(
        exif_ascii(original),
        Some("2024:03:15 14:30:45".as_bytes()),
        "the APP1 reader must find metadata.jpg's DateTimeOriginal"
    );
    let offset = jpeg_exif
        .get_field(Tag::OffsetTimeOriginal, In::PRIMARY)
        .expect("metadata.jpg must carry OffsetTimeOriginal");
    assert_eq!(
        exif_ascii(offset),
        Some("-05:00".as_bytes()),
        "the APP1 reader must find metadata.jpg's OffsetTimeOriginal"
    );
    let jpeg_profile = jpeg_app_segment(&jpeg_input, 0xE2, JPEG_ICC_NAMESPACE)
        .expect("metadata.jpg parses as a JPEG stream")
        .expect("metadata.jpg must carry APP2 ICC_PROFILE segments");
    assert_eq!(
        jpeg_profile.len(),
        480,
        "metadata.jpg's reassembled ICC profile must be 480 bytes"
    );
    assert_eq!(
        jpeg_profile, icc_asset,
        "metadata.jpg's reassembled APP2 ICC profile must be the committed sP3 asset"
    );
    let jpeg_decoded_profile = decoded_icc_profile(&jpeg_input)
        .expect("image decodes metadata.jpg's ICC profile")
        .expect("metadata.jpg must carry a decodable ICC profile");
    assert_eq!(
        jpeg_decoded_profile, icc_asset,
        "ImageDecoder must decompress/reassemble metadata.jpg's ICC profile to the asset"
    );
    // IPTC: metadata.jpg carries classic IPTC-IIM (caption, keywords, byline)
    // inside an APP13 Photoshop IRB. The walk must report it and the reader must
    // return the resource blocks; that positive control is what makes "no APP13
    // in any output" a real check rather than a walk that never looks.
    let jpeg_irb = jpeg_photoshop_irb(&jpeg_input)
        .expect("metadata.jpg parses as a JPEG stream")
        .expect("metadata.jpg must carry the APP13 Photoshop IRB that holds its IPTC fields");
    assert!(
        jpeg_irb.starts_with(JPEG_IPTC_IIM_RESOURCE),
        "metadata.jpg's APP13 payload must begin with the 8BIM IPTC-IIM resource 0x0404, got {:?}",
        String::from_utf8_lossy(&jpeg_irb[..jpeg_irb.len().min(16)])
    );
    let jpeg_input_findings =
        jpeg_metadata_findings(&jpeg_input).expect("metadata.jpg parses as a JPEG stream");
    assert_eq!(
        jpeg_input_findings.len(),
        1,
        "metadata.jpg carries exactly one forbidden metadata segment (its APP13 IPTC); the walk \
         found {jpeg_input_findings:?}"
    );
    assert!(
        jpeg_input_findings[0].contains("APP13") && jpeg_input_findings[0].contains("IPTC"),
        "the JPEG walk must report metadata.jpg's APP13/IPTC segment: {jpeg_input_findings:?}"
    );

    // HEIC: the walk still names the profile in wide-gamut.heic and the Exif
    // item in metadata.heic, proving the HEIC output rule stays live.
    let heic_input =
        std::fs::read(fixture_path("wide-gamut.heic")).expect("wide-gamut.heic is readable");
    let heic_input_walk =
        heic_metadata_findings(&heic_input).expect("wide-gamut.heic parses as ISO-BMFF");
    assert!(
        heic_input_walk
            .forbidden
            .iter()
            .any(|finding| finding.contains("prof")),
        "wide-gamut.heic carries an ICC colr/prof profile, but the HEIC walk found {:?}",
        heic_input_walk.forbidden
    );
    let metadata_heic_input =
        std::fs::read(fixture_path("metadata.heic")).expect("metadata.heic is readable");
    let metadata_heic_walk =
        heic_metadata_findings(&metadata_heic_input).expect("metadata.heic parses as ISO-BMFF");
    assert!(
        metadata_heic_walk
            .forbidden
            .iter()
            .any(|finding| finding.contains("Exif")),
        "metadata.heic carries an Exif item, but the HEIC walk found {:?}",
        metadata_heic_walk.forbidden
    );
    assert!(
        metadata_heic_walk
            .forbidden
            .iter()
            .any(|finding| finding.contains("prof")),
        "metadata.heic carries an ICC colr/prof profile, but the HEIC walk found {:?}",
        metadata_heic_walk.forbidden
    );

    // --- Synthetic controls for the remaining code paths.

    // PNG: `eXIf` is kept metadata now, so the walk must not report it and the
    // positive reader must return the whole chunk payload.
    let mut synthetic_png = PNG_SIGNATURE.to_vec();
    synthetic_png.extend_from_slice(&synthetic_png_chunk(b"IHDR", &[0u8; 13]));
    synthetic_png.extend_from_slice(&synthetic_png_chunk(b"eXIf", b"Exif\0\0synthetic"));
    synthetic_png.extend_from_slice(&synthetic_png_chunk(b"IEND", b""));
    let synthetic_png_findings =
        png_metadata_findings(&synthetic_png).expect("the synthetic PNG must parse");
    assert!(
        synthetic_png_findings.is_empty(),
        "an eXIf chunk is kept metadata, not a finding: {synthetic_png_findings:?}"
    );
    assert_eq!(
        png_chunk(&synthetic_png, b"eXIf").expect("the synthetic PNG must parse"),
        Some(b"Exif\0\0synthetic".to_vec()),
        "the PNG chunk reader must return the exact eXIf payload"
    );

    // PNG: every text chunk the policy forbids stays a negative control, so the
    // walk cannot have gone blind when eXIf and iCCP left the forbidden set.
    let time_payload: [u8; 7] = [0x07, 0xE8, 11, 25, 12, 0, 0];
    let forbidden_text_controls: [(&[u8; 4], &[u8]); 4] = [
        (b"tEXt", b"Comment\0synthetic"),
        (b"zTXt", b"Comment\0\0synthetic"),
        (b"iTXt", b"Comment\0\0\0\0\0synthetic"),
        (b"tIME", &time_payload),
    ];
    for (kind, payload) in forbidden_text_controls {
        let mut png = PNG_SIGNATURE.to_vec();
        png.extend_from_slice(&synthetic_png_chunk(b"IHDR", &[0u8; 13]));
        png.extend_from_slice(&synthetic_png_chunk(kind, payload));
        png.extend_from_slice(&synthetic_png_chunk(b"IEND", b""));
        let findings = png_metadata_findings(&png)
            .unwrap_or_else(|err| panic!("the synthetic {} PNG must parse: {err}", fourcc(kind)));
        assert_eq!(
            findings.len(),
            1,
            "the synthetic {} PNG must produce exactly one finding, got {findings:?}",
            fourcc(kind)
        );
        assert!(
            findings[0].contains(&fourcc(kind)),
            "the PNG walk must name the {} chunk: {findings:?}",
            fourcc(kind)
        );
    }

    // JPEG: APP1 `Exif` and APP2 `ICC_PROFILE` are kept metadata now, so the walk
    // must report neither, and the readers must return the Exif payload and the
    // reassembled ICC payload. A JFIF APP0 segment proves other APPn segments
    // stay allowed.
    let mut synthetic_jpeg = vec![0xFF, 0xD8];
    let jfif_payload = b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0";
    synthetic_jpeg.extend_from_slice(&[0xFF, 0xE0]);
    synthetic_jpeg.extend_from_slice(&((jfif_payload.len() + 2) as u16).to_be_bytes());
    synthetic_jpeg.extend_from_slice(jfif_payload);
    let exif_payload = b"Exif\0\0MM\0*";
    synthetic_jpeg.extend_from_slice(&[0xFF, 0xE1]);
    synthetic_jpeg.extend_from_slice(&((exif_payload.len() + 2) as u16).to_be_bytes());
    synthetic_jpeg.extend_from_slice(exif_payload);
    // Two ICC fragments, out of order on purpose: only the reader's
    // sequence/count reassembly can produce `fake`.
    let icc_second = b"ICC_PROFILE\0\x02\x02ke";
    synthetic_jpeg.extend_from_slice(&[0xFF, 0xE2]);
    synthetic_jpeg.extend_from_slice(&((icc_second.len() + 2) as u16).to_be_bytes());
    synthetic_jpeg.extend_from_slice(icc_second);
    let icc_first = b"ICC_PROFILE\0\x01\x02fa";
    synthetic_jpeg.extend_from_slice(&[0xFF, 0xE2]);
    synthetic_jpeg.extend_from_slice(&((icc_first.len() + 2) as u16).to_be_bytes());
    synthetic_jpeg.extend_from_slice(icc_first);
    synthetic_jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02]);
    synthetic_jpeg.extend_from_slice(&[0xFF, 0xD9]);
    let synthetic_jpeg_findings =
        jpeg_metadata_findings(&synthetic_jpeg).expect("the synthetic JPEG must parse");
    assert!(
        synthetic_jpeg_findings.is_empty(),
        "APP1 Exif, APP2 ICC_PROFILE, and JFIF are not findings: {synthetic_jpeg_findings:?}"
    );
    assert_eq!(
        jpeg_app_segment(&synthetic_jpeg, 0xE1, JPEG_EXIF_NAMESPACE)
            .expect("the synthetic JPEG must parse"),
        Some(b"MM\0*".to_vec()),
        "the APP1 reader must return the payload after the Exif namespace"
    );
    assert_eq!(
        jpeg_app_segment(&synthetic_jpeg, 0xE2, JPEG_ICC_NAMESPACE)
            .expect("the synthetic JPEG must parse"),
        Some(b"fake".to_vec()),
        "the APP2 reader must reassemble ICC fragments in sequence order"
    );

    // JPEG: a COM (0xFFFE) comment segment is textual metadata even when no
    // APPn segment is present.
    let mut synthetic_jpeg_com = vec![0xFF, 0xD8];
    let com_payload = b"synthetic comment";
    synthetic_jpeg_com.extend_from_slice(&[0xFF, 0xFE]);
    synthetic_jpeg_com.extend_from_slice(&((com_payload.len() + 2) as u16).to_be_bytes());
    synthetic_jpeg_com.extend_from_slice(com_payload);
    synthetic_jpeg_com.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02]);
    synthetic_jpeg_com.extend_from_slice(&[0xFF, 0xD9]);
    let synthetic_jpeg_com_findings =
        jpeg_metadata_findings(&synthetic_jpeg_com).expect("the synthetic COM JPEG must parse");
    assert_eq!(
        synthetic_jpeg_com_findings.len(),
        1,
        "the synthetic COM JPEG must produce exactly the COM finding, got \
         {synthetic_jpeg_com_findings:?}"
    );
    assert!(
        synthetic_jpeg_com_findings[0].contains("COM comment segment"),
        "the JPEG walk must name the COM comment segment: {synthetic_jpeg_com_findings:?}"
    );

    // JPEG: an APP1 segment beginning the XMP namespace is textual metadata.
    let mut synthetic_jpeg_xmp = vec![0xFF, 0xD8];
    let mut xmp_payload = JPEG_XMP_NAMESPACE.to_vec();
    xmp_payload.extend_from_slice(b"\0<x:xmpmeta/>");
    synthetic_jpeg_xmp.extend_from_slice(&[0xFF, 0xE1]);
    synthetic_jpeg_xmp.extend_from_slice(&((xmp_payload.len() + 2) as u16).to_be_bytes());
    synthetic_jpeg_xmp.extend_from_slice(&xmp_payload);
    synthetic_jpeg_xmp.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02]);
    synthetic_jpeg_xmp.extend_from_slice(&[0xFF, 0xD9]);
    let synthetic_jpeg_xmp_findings =
        jpeg_metadata_findings(&synthetic_jpeg_xmp).expect("the synthetic XMP JPEG must parse");
    assert_eq!(
        synthetic_jpeg_xmp_findings.len(),
        1,
        "the synthetic XMP JPEG must produce exactly the XMP finding, got \
         {synthetic_jpeg_xmp_findings:?}"
    );
    assert!(
        synthetic_jpeg_xmp_findings[0].contains("APP1 XMP"),
        "the JPEG walk must name the APP1 XMP segment: {synthetic_jpeg_xmp_findings:?}"
    );

    // HEIC: a ftyp plus a meta whose nested iprp/ipco holds a valid nclx `colr`
    // (the allowed box) alongside an ICC `prof` box and a `colr`/`prof`, plus an
    // `Exif` box directly under meta. The walk must reach all of them.
    let mut ipco = Vec::new();
    ipco.extend_from_slice(&synthetic_heic_box(b"colr", b"nclx\0\0\0\0\0\0\0"));
    ipco.extend_from_slice(&synthetic_heic_box(b"prof", b"icc"));
    ipco.extend_from_slice(&synthetic_heic_box(b"colr", b"prof\0\0\0\0"));
    let iprp = synthetic_heic_box(b"iprp", &synthetic_heic_box(b"ipco", &ipco));
    let mut iinf_payload = vec![0u8; 6];
    iinf_payload[5] = 1; // entry_count
    let mut infe_payload = vec![2u8, 0, 0, 0]; // version 2, flags 0
    infe_payload.extend_from_slice(&1u16.to_be_bytes()); // item_ID
    infe_payload.extend_from_slice(&0u16.to_be_bytes()); // protection index
    infe_payload.extend_from_slice(b"Exif"); // item_type
    infe_payload.push(0); // item_name
    iinf_payload.extend_from_slice(&synthetic_heic_box(b"infe", &infe_payload));
    let mut meta_payload = vec![0u8; 4];
    meta_payload.extend_from_slice(&synthetic_heic_box(b"Exif", b"exif"));
    meta_payload.extend_from_slice(&synthetic_heic_box(b"iinf", &iinf_payload));
    meta_payload.extend_from_slice(&iprp);
    let mut synthetic_heic = synthetic_heic_box(b"ftyp", b"heic\0\0\0\0heic");
    synthetic_heic.extend_from_slice(&synthetic_heic_box(b"meta", &meta_payload));
    let synthetic_heic_walk =
        heic_metadata_findings(&synthetic_heic).expect("the synthetic HEIC must parse");
    assert_eq!(
        (
            synthetic_heic_walk.found_ftyp,
            synthetic_heic_walk.found_meta
        ),
        (1, 1),
        "the synthetic HEIC must reach ftyp and meta"
    );
    assert_eq!(
        synthetic_heic_walk.nclx_colr, 1,
        "the synthetic HEIC carries one allowed colr/nclx box"
    );
    assert_eq!(
        synthetic_heic_walk
            .forbidden
            .iter()
            .filter(|finding| finding.contains("Exif"))
            .count(),
        2,
        "the HEIC walk must name both the Exif box and the infe Exif item: {:?}",
        synthetic_heic_walk.forbidden
    );
    assert_eq!(
        synthetic_heic_walk
            .forbidden
            .iter()
            .filter(|finding| finding.contains("prof"))
            .count(),
        2,
        "the HEIC walk must name both the prof box and the colr/prof box: {:?}",
        synthetic_heic_walk.forbidden
    );

    // HEIC: a text atom directly under `udta` is textual metadata.
    let text_box = synthetic_heic_box(&[0xA9, b'x', b'y', b'z'], b"2026-11-25T00:00:00Z");
    let udta = synthetic_heic_box(b"udta", &text_box);
    let mut udta_meta_payload = vec![0u8; 4];
    udta_meta_payload.extend_from_slice(&udta);
    let mut synthetic_udta = synthetic_heic_box(b"ftyp", b"heic\0\0\0\0heic");
    synthetic_udta.extend_from_slice(&synthetic_heic_box(b"meta", &udta_meta_payload));
    let synthetic_udta_walk =
        heic_metadata_findings(&synthetic_udta).expect("the synthetic udta HEIC must parse");
    assert_eq!(
        synthetic_udta_walk.forbidden.len(),
        1,
        "the synthetic HEIC must produce exactly the udta text finding, got {:?}",
        synthetic_udta_walk.forbidden
    );
    assert!(
        synthetic_udta_walk.forbidden[0].contains("text metadata box"),
        "the HEIC walk must name the udta text box: {:?}",
        synthetic_udta_walk.forbidden
    );

    // HEIC: a text atom under `meta/ilst` and a `mime` `infe` naming a text
    // content type are both textual metadata.
    let mut ilst_payload = Vec::new();
    ilst_payload.extend_from_slice(&synthetic_heic_box(&[0xA9, b'n', b'a', b'm'], b"name"));
    let ilst = synthetic_heic_box(b"ilst", &ilst_payload);
    let mut text_iinf_payload = vec![0u8; 6];
    text_iinf_payload[5] = 1; // entry_count
    let mut text_infe_payload = vec![2u8, 0, 0, 0]; // version 2, flags 0
    text_infe_payload.extend_from_slice(&1u16.to_be_bytes()); // item_ID
    text_infe_payload.extend_from_slice(&0u16.to_be_bytes()); // protection index
    text_infe_payload.extend_from_slice(b"mime"); // item_type
    text_infe_payload.push(0); // item_name
    text_infe_payload.extend_from_slice(b"application/rdf+xml");
    text_infe_payload.push(0); // content_type
    text_iinf_payload.extend_from_slice(&synthetic_heic_box(b"infe", &text_infe_payload));
    let mut text_meta_payload = vec![0u8; 4];
    text_meta_payload.extend_from_slice(&ilst);
    text_meta_payload.extend_from_slice(&synthetic_heic_box(b"iinf", &text_iinf_payload));
    let mut synthetic_text_meta = synthetic_heic_box(b"ftyp", b"heic\0\0\0\0heic");
    synthetic_text_meta.extend_from_slice(&synthetic_heic_box(b"meta", &text_meta_payload));
    let synthetic_text_meta_walk = heic_metadata_findings(&synthetic_text_meta)
        .expect("the synthetic text-metadata HEIC must parse");
    assert_eq!(
        synthetic_text_meta_walk.forbidden.len(),
        2,
        "the synthetic HEIC must produce the ilst text and infe text findings, got {:?}",
        synthetic_text_meta_walk.forbidden
    );
    assert!(
        synthetic_text_meta_walk
            .forbidden
            .iter()
            .any(|finding| finding.contains("text metadata box")),
        "the HEIC walk must name the ilst text box: {:?}",
        synthetic_text_meta_walk.forbidden
    );
    assert!(
        synthetic_text_meta_walk.forbidden.iter().any(|finding| {
            finding.contains("infe item of type mime with text content type")
                && finding.contains("application/rdf+xml")
        }),
        "the HEIC walk must name the textual mime infe item: {:?}",
        synthetic_text_meta_walk.forbidden
    );
}

/// Every JPEG/PNG/HEIC output of the two metadata fixtures is free of IPTC.
/// `metadata.jpg` is the positive witness: it carries classic IPTC-IIM
/// (caption, keywords, byline) in an APP13 Photoshop IRB, which the source
/// control in `outputs_carry_exactly_the_kept_metadata` proves from the fixture
/// bytes. The output checks are structural per format: JPEG APP13 with the
/// `Photoshop 3.0\0` header, PNG `iTXt` (the chunk an IPTC payload would use),
/// and the HEIC walk's `Exif`/`prof`/text rule. HEIC has no IPTC container
/// through this pinned seam, so there is nothing for it to carry.
#[test]
fn metadata_fixture_outputs_carry_no_iptc() {
    let mut checked = 0usize;
    for file in ["metadata.jpg", "metadata.heic"] {
        for format in ALL_OUTPUT_FORMATS {
            for quality in MATRIX_PRESETS {
                let label = pair_label(file, format, quality);
                let cached = cached_conversion(file, format, quality);
                match format {
                    OutputFormat::Jpeg => {
                        let irb = jpeg_photoshop_irb(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: APP13 reader failed: {err}"));
                        assert!(
                            irb.is_none(),
                            "{label}: JPEG output of an IPTC-bearing fixture carries an APP13 \
                             Photoshop IRB/IPTC segment: {:?}",
                            irb.as_deref().map(String::from_utf8_lossy)
                        );
                        let findings = jpeg_metadata_findings(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: JPEG walk failed: {err}"));
                        assert!(
                            !findings.iter().any(|finding| finding.contains("APP13")),
                            "{label}: the JPEG walk names an APP13 segment in the output: \
                             {findings:?}"
                        );
                    }
                    OutputFormat::Png => {
                        // IPTC in a PNG rides a text chunk; none may appear.
                        for kind in [b"iTXt", b"zTXt", b"tEXt"] {
                            let chunk = png_chunk(&cached.bytes, kind).unwrap_or_else(|err| {
                                panic!("{label}: PNG {} reader failed: {err}", fourcc(kind))
                            });
                            assert!(
                                chunk.is_none(),
                                "{label}: PNG output carries a {} chunk, which could frame IPTC",
                                fourcc(kind)
                            );
                        }
                    }
                    OutputFormat::Heic => {
                        let walk = heic_metadata_findings(&cached.bytes)
                            .unwrap_or_else(|err| panic!("{label}: HEIC walk failed: {err}"));
                        assert!(
                            walk.forbidden.is_empty(),
                            "{label}: HEIC output carries metadata ({}); IPTC has no box type in \
                             this seam, and every text/Exif carrier is forbidden",
                            walk.forbidden.join("; ")
                        );
                        assert!(
                            walk.found_ftyp >= 1 && walk.found_meta >= 1,
                            "{label}: the HEIC walk did not reach ftyp/meta ({} boxes seen)",
                            walk.boxes
                        );
                    }
                }
                checked += 1;
            }
        }
    }
    assert_eq!(
        checked, 12,
        "the IPTC check must cover both metadata fixtures x 3 formats x 2 presets"
    );
    println!(
        "IPTC gate: {checked} JPEG/PNG/HEIC output(s) of metadata.jpg and metadata.heic carry no \
         APP13/Photoshop-IRB, text-chunk, or HEIC text/Exif carrier"
    );
}

/// A synthetic APP13 segment carrying the Photoshop 3.0 IRB header is an IPTC
/// carrier: the walk must report it and the reader must return the resource
/// blocks. This control fails before the APP13 branch exists, which is what
/// makes the walk's silence on real outputs meaningful. An APP13 segment with a
/// different vendor header stays allowed, so the rule is IPTC-specific rather
/// than "reject every APP13".
#[test]
fn synthetic_app13_photoshop_irb_is_reported_as_iptc() {
    let mut irb_payload = JPEG_PHOTOSHOP_IRB_NAMESPACE.to_vec();
    irb_payload.extend_from_slice(JPEG_IPTC_IIM_RESOURCE);
    irb_payload.extend_from_slice(b"\0\0\0\x10synthetic-iim-record");

    let mut jpeg = vec![0xFF, 0xD8];
    jpeg.extend_from_slice(&[0xFF, 0xED]);
    jpeg.extend_from_slice(&((irb_payload.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(&irb_payload);
    jpeg.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02]);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);

    let findings =
        jpeg_metadata_findings(&jpeg).expect("the synthetic APP13/Photoshop JPEG must parse");
    assert_eq!(
        findings.len(),
        1,
        "a synthetic JPEG carrying an APP13 Photoshop IRB must produce exactly one IPTC finding, \
         got {findings:?}"
    );
    assert!(
        findings[0].contains("APP13") && findings[0].contains("IPTC"),
        "the JPEG walk must name the APP13/IPTC segment: {findings:?}"
    );

    let irb = jpeg_photoshop_irb(&jpeg)
        .expect("the synthetic APP13 JPEG must parse")
        .expect("the APP13 reader must find the Photoshop IRB payload");
    assert!(
        irb.starts_with(JPEG_IPTC_IIM_RESOURCE),
        "the APP13 reader must return the resource blocks after the Photoshop header, got {:?}",
        String::from_utf8_lossy(&irb)
    );

    // A different vendor's APP13 is not an IPTC carrier and must stay allowed,
    // so the branch cannot be satisfied by rejecting every APP13 segment.
    let other_payload = b"Vendor 1.0\0not photoshop".to_vec();
    let mut other = vec![0xFF, 0xD8];
    other.extend_from_slice(&[0xFF, 0xED]);
    other.extend_from_slice(&((other_payload.len() + 2) as u16).to_be_bytes());
    other.extend_from_slice(&other_payload);
    other.extend_from_slice(&[0xFF, 0xDA, 0x00, 0x02]);
    other.extend_from_slice(&[0xFF, 0xD9]);
    let other_findings =
        jpeg_metadata_findings(&other).expect("the synthetic vendor APP13 JPEG must parse");
    assert!(
        other_findings.is_empty(),
        "a non-Photoshop APP13 segment is not an IPTC carrier: {other_findings:?}"
    );
}

/// A 40x30 synthetic RGB image with well-separated channels and no value at 255,
/// so a +1 shift is a measurable, uniform drift.
fn synthetic_rgb() -> RgbImage {
    RgbImage::from_fn(40, 30, |x, y| {
        image::Rgb([(x * 6) as u8, (y * 8) as u8, (200 - x) as u8])
    })
}

/// Negative controls: the lossy comparison must reject a one-level global drift
/// under an exact tolerance, and a gross red/blue channel swap even under a
/// tolerance as loose as the matrix's hard ceilings.
#[test]
fn lossy_comparison_detects_a_one_level_drift() {
    let reference_rgb = synthetic_rgb();
    let reference = DynamicImage::ImageRgb8(reference_rgb.clone());
    let tight = LossyTolerance {
        mae: 0.0,
        p99: 0,
        probe: 0,
    };

    // Control A: +1 on every channel. The comparator must see it.
    let drifted = RgbImage::from_fn(40, 30, |x, y| {
        let pixel = reference_rgb.get_pixel(x, y).0;
        image::Rgb([
            pixel[0].saturating_add(1),
            pixel[1].saturating_add(1),
            pixel[2].saturating_add(1),
        ])
    });
    assert_eq!(
        mae(&reference_rgb, &drifted),
        1.0,
        "a one-level drift on every channel must measure as mae 1.0"
    );
    assert_eq!(
        p99(&reference_rgb, &drifted),
        1,
        "a one-level drift on every pixel must measure as p99 1"
    );
    let drifted = DynamicImage::ImageRgb8(drifted);
    assert!(
        lossy_within("synthetic one-level drift", &reference, &drifted, tight).is_err(),
        "an exact tolerance must reject a one-level drift"
    );

    // The same comparison accepts the reference against itself, so the failure
    // above is the drift, not a comparator that always fails.
    assert!(
        lossy_within("synthetic identical", &reference, &reference, tight).is_ok(),
        "the exact tolerance must accept an identical image"
    );

    // Control B: a gross channel swap, judged by a tolerance as loose as the
    // matrix's hard ceilings, must still fail.
    let plausible = LossyTolerance {
        mae: 12.0,
        p99: 56,
        probe: 20,
    };
    let swapped = RgbImage::from_fn(40, 30, |x, y| {
        let pixel = reference_rgb.get_pixel(x, y).0;
        image::Rgb([pixel[2], pixel[1], pixel[0]])
    });
    assert!(
        mae(&reference_rgb, &swapped) > 0.0,
        "the swapped pair must produce a real measurement"
    );
    assert!(
        lossy_within(
            "synthetic channel swap",
            &reference,
            &DynamicImage::ImageRgb8(swapped),
            plausible
        )
        .is_err(),
        "a gross red/blue channel swap must fail even the loosest plausible tolerance"
    );
    assert!(
        lossy_within("synthetic identical", &reference, &reference, plausible).is_ok(),
        "the plausible tolerance must accept an identical image"
    );

    // `rgb_corners_match` is the probe layer's engine; assert it rejects a
    // swapped corner directly too.
    let reference_corners = sample_rgb_corners(&reference);
    let swapped_corners: Vec<[u8; 3]> = reference_corners
        .iter()
        .map(|[red, green, blue]| [*blue, *green, *red])
        .collect();
    assert!(
        rgb_corners_match(&swapped_corners, &reference_corners, plausible.probe).is_err(),
        "the probe layer must reject a swapped corner"
    );
}

/// Metric-branch negative control. The corner probes are the comparison's most
/// obvious gate, so this proves the whole-image branch behind them is reachable
/// and fails for the field it names: the synthetic actual copies the border (and
/// therefore every corner) unchanged and shifts only the interior by one level.
/// The second half proves the structure layer's colour-type half too.
#[test]
fn lossy_metrics_reject_a_matching_corner_with_a_drifting_interior() {
    let reference_rgb = synthetic_rgb();
    let reference = DynamicImage::ImageRgb8(reference_rgb.clone());
    let (width, height) = reference_rgb.dimensions();

    let actual_rgb = RgbImage::from_fn(width, height, |x, y| {
        let pixel = reference_rgb.get_pixel(x, y).0;
        let on_border = x == 0 || y == 0 || x == width - 1 || y == height - 1;
        let shift = u8::from(!on_border);
        image::Rgb([
            pixel[0].saturating_add(shift),
            pixel[1].saturating_add(shift),
            pixel[2].saturating_add(shift),
        ])
    });
    let actual = DynamicImage::ImageRgb8(actual_rgb);

    assert_eq!(
        sample_rgb_corners(&reference),
        sample_rgb_corners(&actual),
        "the control must leave every corner unchanged, so the probe layer passes"
    );

    let measurement = measure_lossy(&reference, &actual);
    assert_eq!(measurement.worst_probe, 0, "corners are unchanged");
    assert_eq!(
        measurement.p99, 1,
        "the interior drift must register at p99 1"
    );
    assert!(
        measurement.mae < 1.0,
        "an interior-only one-level drift is a small mae, measured {}",
        measurement.mae
    );

    // Loose on mae and the probes, impossible on p99: the failure must come from
    // the p99 branch and name it.
    let p99_only = LossyTolerance {
        mae: 12.0,
        p99: 0,
        probe: 0,
    };
    let error = lossy_within("synthetic interior drift", &reference, &actual, p99_only)
        .expect_err("a matching-corner interior drift must fail the metric layer");
    assert!(
        error.contains("p99"),
        "the failure must be the p99 gate: {error}"
    );
    assert!(
        !error.contains("mae"),
        "the failure must not be the mae gate: {error}"
    );

    // Raise p99 to the measured value and the same pair passes, so the failure
    // above was the p99 field and nothing else in the comparison.
    let p99_raised = LossyTolerance {
        mae: 12.0,
        p99: measurement.p99,
        probe: 0,
    };
    assert!(
        lossy_within("synthetic interior drift", &reference, &actual, p99_raised).is_ok(),
        "the same pair must pass once p99 allows the measured drift"
    );

    // Structure layer, colour-type half: same dimensions, same pixels, but a
    // grayscale output must fail and name the mismatch. Without this check
    // `to_rgb8` would replicate the gray channel and the metrics would pass.
    let grayscale = DynamicImage::ImageLuma8(reference.to_luma8());
    let error = lossy_within(
        "synthetic grayscale output",
        &reference,
        &grayscale,
        p99_only,
    )
    .expect_err("a colour-type mismatch must fail the structure layer");
    assert!(
        error.contains("colour type") && error.contains("L8") && error.contains("Rgb8"),
        "the failure must name both colour types: {error}"
    );
}

/// Every format × output × preset combination is proven, at all four presets,
/// by the seven 40x30 proxy fixtures. The table must cover every `InputKind`
/// variant exactly once: the rank map is an exhaustive `match` (compile-time
/// pressure), and this test checks the table's ranks are exactly `0..7` and that
/// each named fixture really is the kind it claims.
///
/// Every pair goes through the same helpers the corpus matrix uses: PNG exact
/// pixels against the collapsed reference, JPEG through `lossy_within` with the
/// frozen three-field tolerance, HEIC through `heic_within` with the frozen
/// `mae` + `probe` tolerance (never `p99`). Every lossy pair also asserts
/// `mae > 0`, so a reference accidentally derived from the output cannot pass.
#[test]
fn every_format_output_preset_combination_is_proven() {
    let started = std::time::Instant::now();
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );

    // Exhaustiveness: one rank per enum variant, so a table that repeats a kind
    // or omits one cannot produce the sequence `0, 1, ..., 6`.
    let mut ranks: Vec<u8> = PROXY_FIXTURES
        .iter()
        .map(|(kind, _file)| input_kind_rank(*kind))
        .collect();
    ranks.sort_unstable();
    assert_eq!(
        ranks,
        (0..PROXY_FIXTURES.len() as u8).collect::<Vec<_>>(),
        "the proxy table must cover every InputKind variant exactly once, but {} entries ranked as {ranks:?}",
        PROXY_FIXTURES.len()
    );

    let mut proven = 0usize;

    for (kind, file) in PROXY_FIXTURES {
        let fixture = fixtures
            .iter()
            .find(|fixture| fixture.file == file)
            .unwrap_or_else(|| {
                panic!(
                    "the proxy table names {file}, which the manifest does not list as a \
                     decodable fixture"
                )
            });

        let path = fixture_path(file);
        assert_eq!(
            InputKind::from_path(&path),
            Some(kind),
            "{file}: the proxy table says {kind:?} but the fixture's extension says otherwise"
        );

        // The documented source facts, so a proxy cannot silently change shape
        // and leave the 84-combination claim describing something else.
        let decoded = fixture
            .decoded
            .as_ref()
            .unwrap_or_else(|| panic!("{file}: every proxy fixture must record decoded facts"));
        assert_eq!(
            (decoded.width, decoded.height),
            PROXY_DIMS,
            "{file}: the proxy fixtures are documented as 40x30 but the manifest records {}x{}",
            decoded.width,
            decoded.height
        );
        let source = fixture_image(fixture);
        assert_eq!(
            (source.width(), source.height()),
            PROXY_DIMS,
            "{file}: the proxy fixture no longer decodes at its documented 40x30 geometry"
        );
        assert_eq!(
            color_debug_name(source.color()),
            decoded.color,
            "{file}: the decoded colour type changed from the manifest's {}",
            decoded.color
        );

        let png_reference_image = png_reference(fixture);
        let lossy_reference_image = lossy_reference(fixture);

        for format in ALL_OUTPUT_FORMATS {
            for quality in ALL_PRESETS {
                let label = pair_label(file, format, quality);
                let cached = cached_conversion(file, format, quality);

                match format {
                    OutputFormat::Png => {
                        // PNG is exact at every preset: the same reference rule
                        // test 1 applies to the full corpus.
                        assert_eq!(
                            (cached.image.width(), cached.image.height()),
                            (png_reference_image.width(), png_reference_image.height()),
                            "{label}: PNG output geometry differs from the reference"
                        );
                        assert_eq!(
                            color_debug_name(cached.image.color()),
                            color_debug_name(png_reference_image.color()),
                            "{label}: PNG output colour type differs from the reference"
                        );
                        assert_png_pixels_equal(&label, &png_reference_image, &cached.image);
                    }
                    OutputFormat::Jpeg => {
                        let measurement = measure_lossy(&lossy_reference_image, &cached.image);
                        assert!(
                            measurement.mae > 0.0,
                            "{label}: measured mae is 0, so this pair proves nothing; the \
                             reference must not be derived from the output"
                        );
                        lossy_within(
                            &label,
                            &lossy_reference_image,
                            &cached.image,
                            jpeg_tolerance(quality),
                        )
                        .unwrap_or_else(|err| panic!("{err}"));
                    }
                    OutputFormat::Heic => {
                        let measurement = measure_lossy(&lossy_reference_image, &cached.image);
                        assert!(
                            measurement.mae > 0.0,
                            "{label}: measured mae is 0, so this pair proves nothing; the \
                             reference must not be derived from the output"
                        );
                        // `heic_within` gates `mae` and `probe` only: p99 is
                        // reported by the calibration test, never gated here.
                        heic_within(
                            &label,
                            &lossy_reference_image,
                            &cached.image,
                            heic_tolerance(quality),
                        )
                        .unwrap_or_else(|err| panic!("{err}"));
                    }
                }

                proven += 1;
            }
        }
    }

    let expected = PROXY_FIXTURES.len() * ALL_OUTPUT_FORMATS.len() * ALL_PRESETS.len();
    assert_eq!(
        expected, 84,
        "the documented matrix is 7 input kinds x 3 output formats x 4 presets = 84 combinations"
    );
    assert_eq!(
        proven, expected,
        "the coverage loop proved {proven} combinations, not the documented {expected}"
    );
    println!(
        "format matrix: {proven} format x output x preset combinations proven in {:.1} s",
        started.elapsed().as_secs_f64()
    );
}

/// The 12 MP exception is exact, not incidental. Exactly one non-error fixture is
/// at or above `BALANCED_MAX_PIXELS`, it is `mix-13-fullres.png` at the recorded
/// 4032x3024 (12,192,768 px), and `runs_at_balanced` — the predicate tests 1, 3,
/// and 4 use to route the Balanced pass — is false for it and true for every
/// other non-error fixture.
///
/// High-only is a proof, not a skip, so the guard also pins the exact-pixel
/// routing: `png_quality_for` must return `HIGH_ONLY_PRESET` (High) for the
/// fullres fixture and `PNG_EXACT_PRESET` (Balanced) for every other one. The
/// 12 MP pixel comparison itself stays in test 1, which asserts the printed split
/// is exactly 42 + 1; repeating the reference decode and full-frame walk here
/// would add cost without adding coverage. This is its own test rather than an
/// assertion in the coverage test: it guards a different claim (matrix scope), so
/// a regression in either one fails under its own name instead of hiding behind
/// 84 encodes.
#[test]
fn only_the_fullres_fixture_is_excluded_from_the_balanced_pass() {
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );

    let area = |fixture: &Fixture| -> u64 {
        fixture.decoded.as_ref().map_or(0, |decoded| {
            u64::from(decoded.width) * u64::from(decoded.height)
        })
    };

    let over_budget: Vec<&str> = fixtures
        .iter()
        .filter(|fixture| area(fixture) >= BALANCED_MAX_PIXELS)
        .map(|fixture| fixture.file.as_str())
        .collect();
    assert_eq!(
        over_budget,
        vec![FULLRES_FIXTURE],
        "exactly one non-error fixture may be at or above {BALANCED_MAX_PIXELS} px; found {over_budget:?}"
    );

    let fullres = fixtures
        .iter()
        .find(|fixture| fixture.file == FULLRES_FIXTURE)
        .unwrap_or_else(|| panic!("the corpus must carry {FULLRES_FIXTURE}"));
    let decoded = fullres
        .decoded
        .as_ref()
        .expect("mix-13-fullres.png must record decoded facts");
    assert_eq!(
        (decoded.width, decoded.height),
        FULLRES_DIMS,
        "{FULLRES_FIXTURE}: the scope guard pins the recorded geometry"
    );
    assert_eq!(
        area(fullres),
        12_192_768,
        "{FULLRES_FIXTURE}: 4032x3024 must stay the corpus's only 12 MP fixture"
    );
    assert!(
        !runs_at_balanced(fullres),
        "{FULLRES_FIXTURE} must be the fixture excluded from the Balanced pass"
    );

    // The truth table of the predicate the matrix tests call: false for the one
    // 12 MP fixture, true for every other decodable fixture.
    for fixture in &fixtures {
        assert_eq!(
            runs_at_balanced(fixture),
            fixture.file != FULLRES_FIXTURE,
            "{}: only {FULLRES_FIXTURE} may be excluded from the Balanced pass, but \
             runs_at_balanced returned {}",
            fixture.file,
            runs_at_balanced(fixture)
        );
    }

    // Stronger claim: the exclusion is a High-only proof, not a skip. The exact
    // PNG pass dispatches on `png_quality_for`, so it must send this fixture to
    // High and every other fixture to the Balanced exact preset. Test 1 carries
    // the 12 MP pixel comparison (and asserts the 42 + 1 split); this keeps the
    // guard cheap while proving the routing test 1 relies on.
    assert!(
        MATRIX_PRESETS.contains(&HIGH_ONLY_PRESET),
        "{HIGH_ONLY_PRESET:?} must be one of the matrix presets, or the exact PNG pass \
         would compare the fullres fixture at a preset the rest of the matrix never runs"
    );
    assert_eq!(
        png_quality_for(fullres),
        HIGH_ONLY_PRESET,
        "{FULLRES_FIXTURE} must be pixel-compared at {HIGH_ONLY_PRESET:?}, never skipped"
    );
    for fixture in &fixtures {
        let expected = if fixture.file == FULLRES_FIXTURE {
            HIGH_ONLY_PRESET
        } else {
            PNG_EXACT_PRESET
        };
        assert_eq!(
            png_quality_for(fixture),
            expected,
            "{}: the PNG exact-pixel pass must run at {expected:?}",
            fixture.file
        );
    }
}

/// One preset's measured maxima across the corpus, with the fixture(s) that
/// produced each, so a frozen constant is traceable to a named pair.
struct PresetMaxima {
    mae: f32,
    mae_file: String,
    p99: u8,
    p99_file: String,
    worst_probe: u8,
    worst_probe_files: Vec<String>,
}

impl PresetMaxima {
    fn new() -> Self {
        Self {
            mae: 0.0,
            mae_file: String::new(),
            p99: 0,
            p99_file: String::new(),
            worst_probe: 0,
            worst_probe_files: Vec::new(),
        }
    }

    fn observe(&mut self, file: &str, measurement: &LossyMeasurement) {
        if measurement.mae > self.mae {
            self.mae = measurement.mae;
            self.mae_file = file.to_string();
        }
        if measurement.p99 > self.p99 {
            self.p99 = measurement.p99;
            self.p99_file = file.to_string();
        }
        if measurement.worst_probe > self.worst_probe {
            self.worst_probe = measurement.worst_probe;
            self.worst_probe_files.clear();
            self.worst_probe_files.push(file.to_string());
        } else if measurement.worst_probe == self.worst_probe {
            self.worst_probe_files.push(file.to_string());
        }
    }

    /// How many fixtures share the worst probe, naming the fixture when it is a
    /// single one.
    fn probe_files(&self) -> String {
        match self.worst_probe_files.len() {
            1 => self.worst_probe_files[0].clone(),
            count => format!("{count} fixtures"),
        }
    }
}

/// The frozen table a calibration run checks itself against.
#[derive(Clone, Copy)]
enum FrozenTable {
    Jpeg([LossyTolerance; 4]),
    Heic([HeicTolerance; 4]),
}

/// One preset's hard ceilings. `p99` is `None` for HEIC, whose `p99` is measured
/// and reported but not gated (2026-11-23 amendment).
#[derive(Clone, Copy)]
struct PresetCeilings {
    mae: f32,
    p99: Option<u8>,
    probe: u8,
}

/// A frozen field set normalized for the shared ceiling and ordering checks.
/// `p99` is `None` for HEIC.
#[derive(Clone, Copy, Debug)]
struct FrozenFields {
    mae: f32,
    p99: Option<u8>,
    probe: u8,
}

/// Calibration report and derivation check for one lossy format: every non-error
/// fixture against every preset, printing both whole-image metrics and the worst
/// corner probe with the format prefixed on every row (both legs share stdout, so
/// an unprefixed row would be ambiguous). It asserts each frozen field still
/// covers measured × 1.25; for the probe, coverage (`frozen >= measured`) is the
/// hard requirement and `+ 3` is only the freeze-time derivation target, so a
/// shortfall is printed rather than absorbed. Every frozen field must sit within
/// its hard ceiling and never loosen as quality rises. HEIC carries no `p99`
/// ceiling: its `p99` is printed and left unasserted by design.
fn report_lossy_calibration(
    format: OutputFormat,
    format_label: &str,
    table: FrozenTable,
    ceilings: [PresetCeilings; 4],
) {
    let fixtures = non_error_fixtures();
    assert!(
        !fixtures.is_empty(),
        "the manifest lists no fixtures that decode"
    );

    let csv_label = format_label.to_ascii_lowercase();
    println!(
        "# {format_label}: {} fixtures x {} presets",
        fixtures.len(),
        ALL_PRESETS.len()
    );
    println!("format,fixture,preset,mae,p99,worst_probe");

    let mut maxima: BTreeMap<u8, PresetMaxima> = BTreeMap::new();
    let mut pairs = 0usize;

    for fixture in &fixtures {
        let reference = lossy_reference(fixture);
        for quality in ALL_PRESETS {
            let label = pair_label(&fixture.file, format, quality);
            let cached = cached_conversion(&fixture.file, format, quality);
            let measurement = measure_lossy(&reference, &cached.image);

            assert!(
                measurement.mae > 0.0,
                "{label}: measured mae is 0, so this pair cannot be judged by a \
                 degraded-output comparison"
            );

            println!(
                "{csv_label},{},{:?},{:.4},{},{}",
                fixture.file, quality, measurement.mae, measurement.p99, measurement.worst_probe
            );

            maxima
                .entry(quality_rank(quality))
                .or_insert_with(PresetMaxima::new)
                .observe(&fixture.file, &measurement);
            pairs += 1;
        }
    }

    println!(
        "# {format_label}: maxima over {} fixtures, {} pairs",
        fixtures.len(),
        pairs
    );

    let mut previous: Option<(Quality, FrozenFields)> = None;
    for (rank, maxima) in &maxima {
        let index = *rank as usize;
        let quality = ALL_PRESETS[index];
        let ceiling = ceilings[index];

        // Print the maxima, the frozen fields, and the ceiling; the format name
        // on every line keeps the two legs readable in one interleaved stream.
        let frozen = match table {
            FrozenTable::Jpeg(tolerances) => {
                let frozen = tolerances[index];
                println!(
                    "# {format_label} max preset_rank={rank} ({quality:?}) mae={:.4} ({}) \
                     p99={} ({}) worst_probe={} ({}) -> frozen {:.1}/{}/{}, ceiling \
                     {}/{}/{}",
                    maxima.mae,
                    maxima.mae_file,
                    maxima.p99,
                    maxima.p99_file,
                    maxima.worst_probe,
                    maxima.probe_files(),
                    frozen.mae,
                    frozen.p99,
                    frozen.probe,
                    ceiling.mae,
                    ceiling
                        .p99
                        .expect("the JPEG calibration must carry a p99 ceiling"),
                    ceiling.probe
                );
                FrozenFields {
                    mae: frozen.mae,
                    p99: Some(frozen.p99),
                    probe: frozen.probe,
                }
            }
            FrozenTable::Heic(tolerances) => {
                let frozen = tolerances[index];
                println!(
                    "# {format_label} max preset_rank={rank} ({quality:?}) mae={:.4} ({}) \
                     p99={} ({}, reported only) worst_probe={} ({}) -> frozen {:.1}/-/{}, \
                     ceiling {}/-/{}, p99 not gated",
                    maxima.mae,
                    maxima.mae_file,
                    maxima.p99,
                    maxima.p99_file,
                    maxima.worst_probe,
                    maxima.probe_files(),
                    frozen.mae,
                    frozen.probe,
                    ceiling.mae,
                    ceiling.probe
                );
                assert!(
                    ceiling.p99.is_none(),
                    "{format_label} {quality:?}: HEIC p99 must not carry a ceiling; it is a \
                     reporting value under the 2026-11-23 amendment"
                );
                FrozenFields {
                    mae: frozen.mae,
                    p99: None,
                    probe: frozen.probe,
                }
            }
        };

        // A measurement above a ceiling is reported, never absorbed.
        assert!(
            maxima.mae <= ceiling.mae,
            "{format_label} {quality:?}: measured max mae {:.4} exceeds the hard ceiling {ceiling_mae}",
            maxima.mae,
            ceiling_mae = ceiling.mae
        );
        assert!(
            maxima.worst_probe <= ceiling.probe,
            "{format_label} {quality:?}: measured worst probe {} exceeds the hard ceiling {}",
            maxima.worst_probe,
            ceiling.probe
        );
        if let Some(ceiling_p99) = ceiling.p99 {
            assert!(
                maxima.p99 <= ceiling_p99,
                "{format_label} {quality:?}: measured max p99 {} exceeds the hard ceiling {ceiling_p99}",
                maxima.p99
            );
        }

        // The frozen constant must still cover the documented derivation, so the
        // table cannot silently drift away from the measurements.
        assert!(
            frozen.mae >= maxima.mae * 1.25,
            "{format_label} {quality:?}: frozen mae {} is below measured {:.4} × 1.25",
            frozen.mae,
            maxima.mae
        );
        // Probe has two policies pulling in opposite directions. Coverage is the
        // product requirement: the frozen gate must accept every measured corner
        // probe, or it is rejecting a legitimate output. The `+ 3` headroom is
        // only the freeze-time derivation target, and feature 02's "tolerances
        // may only tighten later" rule forbids adding headroom after a corpus
        // addition. So coverage is a hard assert and a shortfall against the + 3
        // target is reported: the number stays in the calibration output instead
        // of being absorbed.
        assert!(
            frozen.probe >= maxima.worst_probe,
            "{format_label} {quality:?}: frozen probe {} does not cover the measured \
             worst corner probe {}; the gate must accept every measured corner probe",
            frozen.probe,
            maxima.worst_probe
        );
        let probe_margin = frozen.probe - maxima.worst_probe;
        if probe_margin < 3 {
            println!(
                "# {format_label} note ({quality:?}): frozen probe {} vs measured {} leaves \
                 a margin of {} (freeze-time target 3); feature 02's \"may only tighten\" rule \
                 forbids widening the gate after a corpus addition, and the gate still covers \
                 the measurement",
                frozen.probe, maxima.worst_probe, probe_margin
            );
        }
        if let Some(frozen_p99) = frozen.p99 {
            assert!(
                u32::from(frozen_p99) >= (f32::from(maxima.p99) * 1.25).ceil() as u32,
                "{format_label} {quality:?}: frozen p99 {frozen_p99} is below ceil(measured {} × 1.25)",
                maxima.p99
            );
        }

        // And every frozen field must be at or below its ceiling.
        assert!(
            frozen.mae <= ceiling.mae && frozen.probe <= ceiling.probe,
            "{format_label} {quality:?}: frozen tolerance {frozen:?} is above its hard ceiling"
        );
        if let (Some(frozen_p99), Some(ceiling_p99)) = (frozen.p99, ceiling.p99) {
            assert!(
                frozen_p99 <= ceiling_p99,
                "{format_label} {quality:?}: frozen p99 {frozen_p99} is above its hard ceiling {ceiling_p99}"
            );
        }

        // Tighter as quality rises; the comparison must never loosen upward.
        if let Some((previous_quality, previous)) = previous {
            assert!(
                frozen.mae <= previous.mae && frozen.probe <= previous.probe,
                "{format_label} {quality:?} tolerance {frozen:?} is looser than \
                 {previous_quality:?} {previous:?}"
            );
            if let (Some(current_p99), Some(previous_p99)) = (frozen.p99, previous.p99) {
                assert!(
                    current_p99 <= previous_p99,
                    "{format_label} {quality:?} p99 {current_p99} is looser than \
                     {previous_quality:?} p99 {previous_p99}"
                );
            }
        }
        previous = Some((quality, frozen));
    }

    println!(
        "# {format_label} frozen tolerances are within ceilings and non-increasing with quality"
    );
    match table {
        FrozenTable::Jpeg(_) => println!("# {format_label} gates mae, p99, and probe"),
        FrozenTable::Heic(_) => {
            println!("# {format_label} gates mae and probe; p99 is reported, not gated")
        }
    }
}

/// The traceable report behind both frozen lossy tables. `#[ignore]`d so it never
/// slows the normal run; `cargo test --locked format_matrix -- --ignored
/// --nocapture` prints the per-pair measurements and re-proves the derivation,
/// the hard ceilings, and the non-increasing order recorded in the module doc
/// comment and `docs/BEHAVIOR.md`. The JPEG leg keeps the full three-field gate;
/// the HEIC leg gates `mae` and `probe` and reports `p99` without gating it.
#[test]
#[ignore = "calibration report: prints the lossy metrics the frozen tolerances are derived from"]
fn measure_lossy_metrics_for_every_fixture_and_preset() {
    // The feature spec's hard ceilings, in `Quality` order. A measured maximum
    // above one is a quality finding for the handoff, never a reason to widen a
    // frozen constant. HEIC carries no p99 ceiling: the 2026-11-23 amendment
    // measures and reports it instead of gating it. The HEIC mae ceilings are the
    // amended 15.0/10.0/8.0/7.0.
    const JPEG_CEILINGS: [PresetCeilings; 4] = [
        PresetCeilings {
            mae: 12.0,
            p99: Some(56),
            probe: 20,
        },
        PresetCeilings {
            mae: 8.0,
            p99: Some(40),
            probe: 12,
        },
        PresetCeilings {
            mae: 6.0,
            p99: Some(32),
            probe: 12,
        },
        PresetCeilings {
            mae: 5.0,
            p99: Some(28),
            probe: 12,
        },
    ];
    const HEIC_CEILINGS: [PresetCeilings; 4] = [
        PresetCeilings {
            mae: 15.0,
            p99: None,
            probe: 20,
        },
        PresetCeilings {
            mae: 10.0,
            p99: None,
            probe: 12,
        },
        PresetCeilings {
            mae: 8.0,
            p99: None,
            probe: 12,
        },
        PresetCeilings {
            mae: 7.0,
            p99: None,
            probe: 12,
        },
    ];

    report_lossy_calibration(
        OutputFormat::Jpeg,
        "JPEG",
        FrozenTable::Jpeg(JPEG_TOLERANCES),
        JPEG_CEILINGS,
    );
    report_lossy_calibration(
        OutputFormat::Heic,
        "HEIC",
        FrozenTable::Heic(HEIC_TOLERANCES),
        HEIC_CEILINGS,
    );
}
