# Behavior and verification

> What the prototype actually does, and what has actually been checked. This
> separates "works" from "was never tried" — the second list is the useful one
> for an SSC review.

## Last verification run

| Field | Value |
|---|---|
| Run date | 2026-11-18 |
| Machine / session | Omarchy 4.5.0 on Linux 7.2.15-1-omarchy x86_64; Hyprland 0.56.2; WebKitGTK `webkit2gtk-4.1 2.54.1-1` |
| Commit | `972c3d9` **plus 47 uncommitted entries** at run time; committed afterwards as `469b77d` (see the dirty-tree note below) |
| Binary | `src-tauri/target/release/heic-image-converter`, 15,093,664 bytes |
| Binary SHA-256 | `a7168d4b7dd5109e26c39810802ce96f4d331c0ee8ada75a61753613f8035bd3` |
| `npm test` | 2 test files passed, 37 tests passed |
| `cargo test` | 42 passed, 0 failed, 1 ignored |
| `scripts/ci.sh all` | exit code 0, 122.2 s wall clock |
| Hosted CI | [run 44364382930](https://github.com/DarticusMaximus/heic-image-converter/actions/runs/44364382930) at `469b77d` — Frontend 12 s, Release build 6 m 16 s, Rust 22 m 32 s cold; all three jobs green |
| Screenshot directory | `docs/verification/2026-11-18/` — seven app-window PNGs: `M2-drag`, `M3-quality-note`, `M4-settings`, `M5-results`, `M7-errors`, `M9-estimate`, `M10-cancel` |
| Deferred rows | Windows build (stage 05), macOS build (stage 06), `.deb`/`.rpm`/AppImage launch (stage 04) |

The table above records the 2026-11-18 manual run. The current automated
frontend suite (2026-12-07, after the stage-03 hardening pass) is **153 tests
passed in 6 files**, including the rendered staff path; the Rust section below
holds the recorded full run. See [Automated tests](#automated-tests).

**Dirty-tree note.** The run tested `HEAD` `972c3d9` plus 47 uncommitted entries:
that commit did **not** contain the code under test, because features 01–04 of
stage 00 were left uncommitted at the PM's direction. The tested tree was
committed afterwards as `469b77d` ("Add the stage 00 test baseline and
verification pass"), so that commit — not `972c3d9` — is the reproducing
reference. The 47 entries were: the modified CI workflow, docs, `package.json`
and its lockfile, `Cargo.toml` and `Cargo.lock`,
`src-tauri/src/{convert,lib,scan}.rs`, `src/App.tsx`, `tsconfig.node.json`, the
new `scripts/manual-check.sh`, and the new test and fixture files
(`backend_integration.rs`, `fixture_corpus.rs`, `src/format.test.ts`,
`src/rows.test.ts`, `src/rows.ts`, `vitest.config.ts`,
`src-tauri/tests/fixtures/*`). The commit alone is not a reproducing reference
for this run. The dated record for the matrix's manual observations and the
suite summaries is `docs/verification/2026-11-18/OBSERVATIONS.md`.

## Core flows

### 1. Build a queue

- Empty window: full-window drop zone with "Choose images" and "Choose folder".
- Add by dragging files or folders anywhere in the window (native Tauri
  drag-drop), by the native pickers, or from command-line arguments.
- A second launch of the app hands its files to the running window and exits;
  it never starts a second process. The files join the queue when idle, or are
  refused with "Let the current conversion finish first." while a conversion
  runs. Relative paths resolve against the second launch's working directory,
  and a path that arrives before the window is listening is buffered and
  drained, not lost. The handoff also asks the compositor to raise the window,
  but on Wayland that request is denied (7 of 8 measured launches on
  2026-12-08), so the running window may stay behind whatever was focused; the
  files are still adopted. The Wayland raise is a stage-04 feature —
  `docs/verification/2026-12-08/FINDING-single-instance-raise.md`.
- Anything supported can be mixed: HEIC, HEIF, JPEG, PNG, WebP, TIFF, BMP, GIF.
- Dropping a folder walks it recursively. Dropping several folders keeps each
  one's structure.
- Duplicate paths (same canonical file) are only added once.
- Unsupported files inside folders are ignored without noise. An explicitly
  dropped unsupported file produces "Nothing to add: this file type isn't supported."
- Files with readable headers show name, type, dimensions, size. A file whose
  header cannot be parsed is still listed (dimensions show "unknown size") and
  fails at conversion time with a readable error.
- Scan is capped at 20,000 images; the UI says so if it truncates.
- Adding, removing a row, and Clear are disabled while a conversion runs.
- Clear empties the queue and forgets cached thumbnails, so a file added again shows its picture again.
- Clear during a scan closes that scan: it stops saying "Reading folder…" and the scan's result is discarded when it lands instead of repopulating the queue. A scan started after Clear adds normally.

### 2. Choose output settings

- **Format**: PNG, JPEG, HEIC. A one-line hint explains the tradeoff.
- **Quality**: Smallest / Balanced / High / Maximum. PNG replaces the grid with
  a note that PNG is lossless and quality does not apply.
- **Resize**: keep original, or cap the longest edge at 4096/2560/1920/1280/1080.
  Downscale only; smaller images are left alone.
- **Save to**: "Next to the originals" (default) or a chosen folder. When a
  folder is chosen, dropped-folder structure is mirrored under
  `<output>/<dropped folder name>/<relative path>`. An item whose relative path
  is absolute or contains `..` is refused per file with
  `invalid output path: "<relative>" leaves the output folder`; nothing is
  written outside the chosen folder.
- **Overwrite**: off by default. Off means a collision becomes `name (1).ext`,
  numbered up to 10,000 and then failing with `could not find a free output
  name`. On means an existing target is replaced. Either way no source image is
  written: a target that resolves to the source of any file in the current queue
  — not just the file being converted — is refused with
  `refusing to overwrite the source image`.
- **Case in collision identity**: names are compared with Unicode simple case
  folding over the whole path — lowercase, then the complete C/S exception
  table from Unicode 17.0.0 `CaseFolding.txt` — so `A.PNG` and `a.png` are one
  name on every platform, as are `Σ.png`, `σ.png`, and `ς.png`, and the
  Cherokee capital/lowercase pairs (a case-sensitive filesystem may therefore
  cost an extra ` (1)` suffix), while output names keep the case the source gave
  them. The only over-fold is lossy decoding of invalid UTF-8 names and
  multi-character lowercase expansions such as `İ`.
- **Collisions that appear after planning**: names are reserved before the batch
  starts, but a file that shows up between planning and the write is not
  clobbered. With overwrite off the temp file is hard-linked to the target,
  which fails if the name already exists; the row fails with `could not write
  file: <name> already exists` and the existing file keeps its bytes. Where
  hard links are unavailable — `ErrorKind::Unsupported` or `PermissionDenied`,
  permission-restricted mounts, and on Windows raw OS error 1
  (`ERROR_INVALID_FUNCTION`, which FAT32 and exFAT return from
  `CreateHardLinkW`) — the publish falls back to an existence check (using the
  planner's case-folded `path_key`) followed by `std::fs::rename`, so the
  mid-write guarantee is best-effort there: a file created in the window
  between that check and the rename can still be replaced. Any other link
  failure reports `could not write file: <err>`.
- Settings persist in a human-readable `settings.json` in the platform
  config directory for `io.darticus.heicconverter`:
  `${XDG_CONFIG_HOME:-~/.config}/io.darticus.heicconverter/settings.json`
  on Linux, `~/Library/Application Support/io.darticus.heicconverter/settings.json`
  on macOS, and `%APPDATA%\io.darticus.heicconverter\settings.json` on
  Windows. The file is pretty-printed JSON with five keys: `format`,
  `quality`, `maxDimension`, `outputDir`, `overwrite`. Support can read,
  edit, or delete it; a missing, empty, or corrupt file restores the
  defaults and is rewritten on the next launch or settings change. The old
  webview settings key `heic-converter.settings.v1` is read once and
  removed. The fresh profile is JPEG / High / original size / next to the
  originals / overwrite off, the same on every platform.
- Changing a setting resets per-file results, because old results no longer
  correspond to the current settings.

### 3. Size estimate

- On any change of files/format/quality/resize, after a 450 ms pause, the app
  encodes up to 6 samples of the user's own images at the chosen settings and
  extrapolates a stratified output/input byte ratio across the batch.
- **Strata.** Every eligible item (known input kind, both dimensions present)
  gets one stratum: input kind (`heic`, `jpeg`, `png`, `webp`, `tiff`, `bmp`,
  `gif`) × source-pixel size class × whether the resize cap actually shrinks
  it. The size classes are fixed absolute thresholds — under 500k, under 2M,
  under 5M, under 10M, and 10M or more source pixels — so adding or removing
  files never silently re-buckets a batch. The cap flag separates a 12 MP photo
  squeezed to 1920 px from a native 1920 px image: their output/input ratios
  differ by the resize scale and must not share one.
- **Ordering and candidates.** The estimator stats every eligible item once
  (no pixel reads) and orders strata by total source input bytes descending,
  ties by `(kind, size, capped)`. Within a stratum it sorts candidates by
  `(target pixels, path)` and starts at the median, wrapping to the front if
  that candidate fails to encode. Sampling is independent of queue order: the
  same set of files always yields the same samples.
- **The walk.** Strata are walked in that order; each contributes at most one
  accepted sample, and the walk stops after 6. A candidate is accepted only
  when its encode succeeds and its source stat is non-zero — a zero stat is
  discarded rather than becoming an infinite ratio. A stratum with no accepted
  candidate is unsampled, costs no budget, and is estimated from a pooled
  ratio: the capped pool for capped items, the uncapped pool for uncapped
  items, then the global sample ratio if that pool is empty. An item with no
  input bytes, or a batch whose samples all had empty input, falls back to the
  measured global bytes-per-output-pixel.
- **Rows and total agree.** Each pending row shows the estimator's own
  prediction for that file (`≈ <size>`), and the per-file estimates are summed
  exactly to produce the headline total — a row can never disagree with the
  card above it. The rail also shows how many images were sampled and a
  "N% smaller" / "N× larger" comparison against the input total. Rows are not
  a re-multiplied batch average.
- While sampling, the card shows a shimmer and "Sampling a few images…".
- Estimate is skipped while converting and while showing results.
- Accuracy is measured against independent encodes of every item, not assumed.
  The **batch total** is the only value asserted: the 20% bar
  (`|estimate − actual| / actual`) applies to the mixed batch and to
  single-format batches (all-JPEG and all-HEIC), across every preset, every
  output format, and with and without the 1920 px cap. A 30% bar applies when
  at least 75% of the batch's source pixels come from PNG input; that evidence
  covers 8-bit PNG with and without alpha. The corpus's only 16-bit PNG is a
  40×30 depth fixture, not a photo, so 16-bit PNG is outside the bar's
  evidence. The estimate is still explicitly labelled `≈`.
- **Per-row deviation is reported, not asserted** (revised 2026-11-25). Every
  accuracy configuration prints its worst row — path, estimate, actual, and
  `|estimate − actual| / actual` — plus how many rows were judged and how many
  had no estimate (`unestimated=`). No row carries a bar. A 35% row bar was
  measured and rejected as unreachable at this sampling model: eight strata
  compete for six sample slots, so at least two strata are always filled from
  the pooled ratio, and rows inside a sampled stratum inherit one ratio while
  their content differs. Bounding a row at any realistic bar means encoding
  that row — a dry run that doubles a 1,000-image batch (D6). Rows without an
  estimate are counted and never judged; a configuration that judges zero rows
  fails, so a reduced run cannot pass vacuously.

Measured on 2026-11-24 with the committed 13-file `mixed-batch` corpus:

| Batch | Worst configuration | Estimate | Actual | Deviation | Samples |
|---|---|---|---:|---:|---:|---:|
| Mixed, 13 files, 24 configurations | `format=jpeg preset=Smallest cap=1920px` | 1,064,329 | 1,122,286 | 5.16% | 6 |
| JPEG-only subset, 3 files, 24 configurations | `format=heic preset=Smallest cap=none` | 131,856 | 154,064 | 14.41% | 2 |
| HEIC-only subset, 4 files, 24 configurations | `format=heic preset=Smallest cap=none` | 250,360 | 234,776 | 6.64% | 1 |
| PNG-heavy, 6 items (90.68% PNG source pixels), 24 configurations | `format=heic preset=Maximum cap=1920px` | 6,142,127 | 6,130,899 | 0.18% | 5 |

All 24 configurations pass under the applicable total bar. The mixed
batch has 8 strata and samples 6; the `webp`/Tiny and `png`/Tiny strata go
unsampled, so the capped/uncapped pool fallback is exercised at `cap=1920`.
The PNG-heavy batch's 5 strata are all sampled, so no pool fallback runs there.
The single-format JPEG subset is the tightest measured case at 14.41%, which
shows why homogeneity is not treated as a reason to relax the 20% bar.

The per-row report from the same sweep (2026-11-25), printed by every
configuration and asserted by none:

| Batch | Worst row | Configuration | Row deviation | Rows judged |
|---|---|---|---:|---:|
| Mixed, 13 files | `mix-04-wide.heic` | `format=heic preset=Smallest cap=none` | 105.88% | 13 |
| JPEG-only, 3 files | `mix-05-phone.jpg` | `format=heic preset=Smallest cap=none` | 30.63% | 3 |
| HEIC-only, 4 files | `mix-04-wide.heic` | `format=heic preset=Smallest cap=none` | 105.88% | 4 |
| PNG-heavy, 6 items | `png-dense-a.png` | `format=heic preset=Maximum cap=none` | 0.45% | 6 |

The two rows the mixed batch fills from a pooled fallback — `mix-10-menu.png`
(`png`/Tiny) and `mix-11-illustration.webp` (`webp`/Tiny), the two strata that
miss the six-sample budget — measure 34.2–89.2% off across the 24
configurations, and 47 of those 48 measurements exceed 35%, while the mixed
batch total stays inside 20% (worst 5.16%) because their errors partly cancel.
That gap is why the row clause of feature 05's Intent is total-only for stage
02 (Plan decision log, 2026-11-25; review finding `N1-20261125`).

**Capped-photo coverage** (2026-11-25, review finding `T4-20261125`). The sweep
above caps only `mix-13-fullres.png`, a flat 12 MP panel, so a separate batch
measures capped lossy photos. It synthesizes three photo-like JPEGs from a
fixed seed — 2121×1414 (≈3 MP), 3000×2000 (6 MP), and 3674×2449 (≈9 MP) — and
sweeps `{1280, 1920, 2560}` × all four presets × all three output formats (36
configurations) against the 20% total bar. Under the fixed size thresholds the
three photos do **not** all share one class: 3 MP is `Medium`, while 6 and
9 MP are both `Large`. The 6 and 9 MP photos therefore share one capped
stratum at every cap, and the test asserts that a capped stratum contains two
different source sizes in every configuration.

Five small witness items (longest edge 2561 px, so capped at all three caps)
make the batch's stratum count exceed the six-sample budget: a smooth-gradient
2561×96 JPEG, 2561×96 PNG/BMP/TIFF photos, and a 2561×480 JPEG. Their strata
are `jpeg`/Tiny, `png`/Tiny, `bmp`/Tiny, `tiff`/Tiny, and `jpeg`/Small; with
the photos there are seven strata for six slots, so exactly one is unsampled.
The gradient JPEG is an order of magnitude lighter than every other item, so
the unsampled stratum is `jpeg`/Tiny/capped in every configuration. The test
asserts, for all 36 configurations, that this stratum's rows equal
`input_bytes × capped_pool_ratio`, i.e. the capped-pool fallback ran. In the 12
`cap=2560` configurations the 3 MP photo is uncapped and sampled, so the capped
and global pools are numerically different and the assertion distinguishes the
capped-pool branch from the global fallback; at 1280/1920 every sample is capped
and the two pools coincide by construction. The estimator's sampling strategy
and `MAX_SAMPLES` are unchanged.

Measured 2026-11-25 in the debug test profile
(`cargo test --locked estimate_is_within_twenty_percent_on_capped_photos -- --nocapture`):
all 36 configurations are inside the bar; the worst is
`format=jpeg preset=Maximum cap=2560px`, estimate 4,189,714 vs actual
3,547,453 (18.10%), samples 6. The worst row is the gradient witness at
208.98% (`format=heic preset=Maximum cap=2560px`), reported and not asserted,
as for every other batch. The independent configurations are measured in
parallel because a debug-profile encode of a 9 MP photo takes seconds; the
test still runs all 36 and prints the worst configuration. The four PNG preset
labels share one encoded measurement because PNG output ignores the quality
preset, so the 36 labels are 27 unique encodes, all reported and asserted.

**Residual capped coverage.** The batch does not claim capped accuracy for:
`1080` and `4096` (UI options outside the spec's sweep); capped lossy
*inputs* other than JPEG (all three *output* formats are covered, but the three
capped source photos are JPEG); real camera JPEG or HEIC/WebP lossy inputs (the
fixtures are synthetic); or the 3 MP photo at `2560` (its 2121 px longest edge
is uncapped there, so the 2560 capped evidence is the 6 and 9 MP pair). The
witness stratum is a thin native panorama, not a photo, and exists to exercise
the pool fallback, not to measure photo accuracy.

**Manual UI check, 2026-11-24.** Dropping copies of the 13 `mixed-batch`
fixtures into the freshly built release binary at JPEG/High with "Keep original
size" showed 2.2 MB on the card ("for 13 images · sampled 6 of 13") and
`≈ <size>` on every one of the 13 rows; the displayed row values summed to
2,251.9 KB, consistent with the card at display rounding. After Convert, the
banner read "13 images converted, 2.2 MB written · from 2.5 MB", the rail
Result showed 2.2 MB, and all 13 rows were green. The 13 on-disk JPEGs totalled
2,332,304 bytes (three got ` (1)` because the sources were already `.jpg`),
against an estimate of 2,305,597 bytes — a **1.15%** deviation, inside the 20%
bar, and the actual total matches the automated `jpeg`/`High`/no-cap ground
truth exactly. Every source copy stayed byte-identical to its committed fixture
(`cmp`). Screenshots are in the repo:
`docs/verification/2026-11-24/M9-estimate-13-mixed-jpeg-high.png` and
`docs/verification/2026-11-24/M9-result-13-mixed-jpeg-high.png`. The earlier
2026-11-18 M9 run (2% on a homogeneous seven-image batch) stands as its own
dated result.

The estimator's own wall time, measured by the ignored
`estimate::tests::estimate_cost_on_the_mixed_batch` (debug test profile,
`cargo test --locked estimate_cost_on_the_mixed_batch -- --ignored --nocapture`):

| Output | Preset | Cap | Wall (ms) | Samples |
|---|---|---|---:|---:|
| jpeg | Smallest | none | 2,645.4 | 6 |
| jpeg | Smallest | 1920 px | 7,635.0 | 6 |
| png | Smallest | none | 1,814.0 | 6 |
| png | Smallest | 1920 px | 7,532.3 | 6 |
| heic | Smallest | none | 2,479.3 | 6 |
| heic | Smallest | 1920 px | 7,674.4 | 6 |
| jpeg | Maximum | none | 2,654.5 | 6 |
| jpeg | Maximum | 1920 px | 7,655.0 | 6 |
| png | Maximum | none | 1,807.3 | 6 |
| png | Maximum | 1920 px | 9,102.6 | 6 |
| heic | Maximum | none | 3,382.3 | 6 |
| heic | Maximum | 1920 px | 8,827.6 | 6 |

Twelve rows, 63,209.8 ms total, mean 5,267.5 ms per estimate on that debug
build. The cost is dominated by the six sample encodes: a capped run decodes,
resizes, and re-encodes up to six 12 MP sources, which is why every `1920 px`
row is several seconds. Everything outside the samples is one stat per item
plus arithmetic, so the 6-sample cap is what bounds a settings change; feature
06 measures the same path inside the 1,000-image budget.

### 4. Convert

- Button shows the count ("Convert 7 images"); Ctrl/Cmd+Enter does the same.
- Top progress bar plus rail progress (`completed / total`) and Cancel.
- Per row: spinner "Converting", then a check and the exact output size, or
  "Failed" plus a plain-language reason and next step; the technical text is
  behind Details, or "Skipped" after cancellation.
- Done rows get a reveal button ("Show in folder"). A row's remove button is disabled while a conversion runs.
- On completion, a banner reports converted/failed counts, output bytes and
  input bytes, with "Show results" and dismiss.
- "Result" in the rail shows the measured total, not the estimate.
- Cancelling keeps a contiguous prefix of processed files — written or failed —
  in queue order, and marks every later queued file cancelled. A file whose
  encode has not yet written is discarded without writing; an encode already
  publishing finishes (one rename with overwrite on, one link plus unlink with
  it off). No partial file survives (a published file whose temp unlink fails
  can leave an inert hidden temp behind — see Supported conversions), and
  the files on disk are exactly the rows that claim an output. A per-file failure
  is part of that prefix and never truncates it; only cancellation truncates. The
  rail says "Cancelling…" while the request is being acknowledged.
- A second conversion cannot start while one is running (three layers: the
  frontend `convertingRef` latch, the single-instance handoff that keeps the
  app to one process, and the Rust atomic flag).

**Failure messages.** Every failure is translated in the UI, never on the wire.
Rows, the banner, and error toasts show a plain-language sentence plus a
concrete next step, and the raw backend string appears only behind a `Details`
disclosure. The categories are damaged/unreadable, unsupported, item kind,
existing output, leftover temp, save failed, encode failed, output folder,
source guard, no free name, HEIC encode, crashed, busy, file chooser, reveal,
add failed, estimate, nothing to convert, and a generic unknown fallback. An
error toast stays until dismissed so its `Details` can be read; info and
warning notices still expire after 8 s. A partly failed batch also gets a
per-cause line in the banner — for example, "3 images could not be converted
(already existing: 2 · damaged or unreadable: 1)." — and that line carries the
largest cause's next step.

### 5. Window behavior

- 1100×780 default, 860×620 minimum, centered, native decorations.
- Empty state collapses the settings rail; populated state is a two-column
  layout (scrollable list, fixed-width rail with a pinned action area).
- Respects system dark/light preference.
- **One process, one window.** A second launch hands its files to the running
  window and exits before Tauri setup; it asks the compositor to raise the
  window (`show`, `unminimize`, `set_focus`), and on Wayland that request is
  currently denied (7 of 8 measured launches on 2026-12-08), so the queue
  changes but the window may not come forward. A launch that carries files
  while idle adopts them into the queue; a launch during a conversion is
  refused with "Let the current conversion finish first." and adds nothing.
- **Escape ladder.** A native picker owns the keyboard while it is open, so
  Escape belongs to the dialog; on Linux the picker is the XDG-portal dialog,
  which owns Escape (manual confirmation: M1). With no picker open, Escape
  cancels an in-progress conversion; otherwise it dismisses a visible notice;
  otherwise it does nothing. Converting wins over a visible notice.
- **One primary action.** At most one control per state carries the semantic
  attribute `data-primary="true"` (the CSS class only controls how it looks):
  "Choose images" in the empty window, "Convert" in a ready queue, "Show
  results" after a successful non-cancelled batch with an output, and "Convert"
  again once the banner is dismissed. A cancelled batch and an all-failed batch
  keep "Convert" primary because `showResultsPrimary` is false, and a running
  conversion has no primary action.
- **Focus follows the primary action.** One previous-state effect implements
  exactly these transitions, first matching row wins; every other render moves
  nothing:

  | Transition | Focus target |
  |---|---|
  | queue `0 → >0` (first add, including a second-launch add) | `Convert` |
  | queue `>0 → 0` while a scan is reading | the drop zone container (`Choose images` is disabled) |
  | queue `>0 → 0` otherwise | `Choose images` |
  | phase `≠ converting → converting` | `Cancel` |
  | phase `converting → finished` with a primary `Show results` | `Show results` |
  | phase `converting → finished` otherwise | `Convert` |
  | phase `converting → idle` or `estimating` (a failed conversion) | `Convert` |
  | summary `present → null` while `finished` (banner dismissed) | `Convert` |

  A null or disabled target makes `.focus()` a no-op, never an error. No
  control has a positive `tabindex`; the drop zone carries `tabIndex={-1}` only
  so it can receive programmatic focus when both pickers are disabled, and it
  stays out of the Tab order.
- **Every disabled control says why.** During a conversion the rail shows the
  note "Settings are locked while converting." and `Add images`, `Add folder`,
  `Clear`, and every row remove button carry the title "Wait for the conversion
  to finish". While a scan is reading, both empty-state pickers are disabled
  with the title "Wait for the files to finish reading".

## Supported conversions

| Input | PNG | JPEG | HEIC |
|---|---|---|---|
| HEIC / HEIF / HIF | yes | yes | yes (re-encode) |
| JPEG / JFIF | yes | yes | yes |
| PNG | yes | yes | yes |
| WebP | yes | yes | yes |
| TIFF | yes | yes | yes |
| BMP | yes | yes | yes |
| GIF (first frame) | yes | yes | yes |

Output details:

- PNG: lossless, 8-bit, alpha preserved, grayscale stays grayscale.
- JPEG: 8-bit RGB, no chroma subsampling (4:4:4), alpha composited onto white.
- HEIC: 8-bit, 4:2:0, alpha composited onto white, x265.
- **Atomic writes.** No file is ever written under its final name. Each output
  goes to a sibling temp file named `.hic-<pid>-<seq>.part`, is written and
  flushed there, then published. With overwrite on, that publish is
  `std::fs::rename`, which replaces the target. With overwrite off it is
  `std::fs::hard_link` followed by `std::fs::remove_file` of the temp:
  `link(2)` fails when the destination exists, so a file that appears at the
  target during the write survives byte-identical and the row reports
  `could not write file: <name> already exists`. When hard links are
  unavailable — `ErrorKind::Unsupported` or `PermissionDenied`, or on Windows
  raw OS error 1 (`ERROR_INVALID_FUNCTION`, returned by FAT32 and exFAT) — the
  publish instead checks for an existing target under the planner's case-folded
  key and renames the temp, which is best-effort against a file created between
  that check and the rename. If the link succeeds but the temp unlink fails,
  the publish still succeeds: the file is complete at its target, the unlink is
  attempted once and its failure is ignored. The hidden temp stays on disk in
  that case and is inert: the scan skips hidden entries, the next write uses a
  new temp name, and the cleanup guard is disarmed on success so it does not
  delete the temp later. The temp is removed on any failure — refused
  overwrite, short write, failed publish, or a panic between create and publish
  — so no partial file survives. This is cancellation safety, not crash
  durability: there is no `sync_all`, so a power loss can still lose a file the
  run reported as written.

### Orientation precedence

For a HEIC input the primary item's container transform is authoritative.
libheif applies the primary's `irot`/`imir` during decode, so the EXIF
orientation is applied **only** when the primary item carries no non-identity
transform. Every non-HEIC input keeps the old behaviour: its EXIF orientation is
applied unconditionally.

The binding is exact. `heic::has_container_transform` reads `pitm` for the
primary item id and `ipma` for the item-to-property associations, then inspects
the one-byte `irot`/`imir` payload. A transform counts only when it is associated
with the primary and changes the geometry: `irot` angle 0 is the identity, and
`imir` always mirrors. A transform on an auxiliary item (a thumbnail), an
identity rotation, and any container the walk cannot parse (missing
`pitm`/`ipma`, a malformed box, or a `meta` over 1 MiB) all answer "no
transform", so the file's EXIF tag is applied instead of being suppressed.

The remaining exposure is the opposite of the old one: if the walk cannot parse
a `meta` that libheif *can* decode, the file is treated as EXIF-oriented and a
real container rotation could be applied twice. That is the direction C6 chose
deliberately — an unreadable association table is not evidence of a transform,
and a container whose primary relies on EXIF is the case that silently converted
sideways. Every encoder path measured here writes a parseable `pitm`/`ipma`, and
a file with no EXIF tag is unaffected because applying orientation 1 is a
no-op.

The rule is not cosmetic. `heif-enc` — libheif's own CLI — writes **both** the
container transform **and** the source EXIF tag when it encodes an EXIF-tagged
JPEG: verified for orientations 2, 3, 5, 6, 7, and 8 with libheif 1.23.6 on
this machine. Orientations 2 and 3 keep the same 40x30 dimensions, so a
detection scheme that only compared `ispe` dimensions with libheif's displayed
dimensions could not see them and would double-flip or double-rotate real
files. The HEIF standard's own position is that EXIF metadata is descriptive
and `irot`/`imir` drive presentation; a positive primary transform winning is
the reading that survives contact with the encoder.

#### The eight EXIF orientations

The pure transform is pinned against a literal spec matrix in CI with no decoder
in the loop: `decode::tests::the_eight_exif_orientations_match_the_spec_matrix`
builds a 3x2 image holding `1 2 3 / 4 5 6` and asserts the eight outputs below,
written from the EXIF 2.32 orientation table rather than from any decoder.
Values outside 2..=8 pass through unchanged.

| EXIF | Result (rows separated by `/`) |
|---|---|
| 1 | `1 2 3` / `4 5 6` |
| 2 | `3 2 1` / `6 5 4` |
| 3 | `6 5 4` / `3 2 1` |
| 4 | `4 5 6` / `1 2 3` |
| 5 | `1 4` / `2 5` / `3 6` |
| 6 | `4 1` / `5 2` / `6 3` |
| 7 | `6 3` / `5 2` / `4 1` |
| 8 | `3 6` / `2 5` / `1 4` |

`decode::tests::orientation_preserves_a_sixteen_bit_image` runs the same
transforms on an `Rgb16` image and asserts the colour type and sample values
survive, so orientation can never quietly truncate a 16-bit source.

#### The orientation fixtures

| Fixture | Transform in the file | Decoded |
|---|---|---|
| `exif-orientation.heic` | EXIF 6 only, no container transform | 30x40 upright, `Rgb8`, corners blue/red/white/green |
| `container-exif-rotate.heic` | `irot` 270° ccw on the primary **and** EXIF 6 | 30x40 upright, `Rgb8`, corners blue/red/white/green |
| `container-exif-mirror.heic` | `imir` horizontal on the primary **and** EXIF 2 | 40x30 mirrored, `Rgb8`, corners green/red/white/blue |
| `aux-transform-exif.heic` | EXIF 6; `irot` 270° ccw on the 14x20 thumbnail only | 30x40 upright, `Rgb8`, corners blue/red/white/green |
| `identity-irot-exif.heic` | EXIF 6; identity `irot` (angle 0) on the primary | 30x40 upright, `Rgb8`, corners blue/red/white/green |
| `deep10-rotated.heic` | `irot` 270° ccw, 10-bit | 30x40 upright, `Rgb16`, corners blue/red/white/green |
| `rotated.heic` | `irot`, 8-bit | 120x160 upright |

`exif-orientation.heic` is the file the precedence rule changes: it carries EXIF
Orientation 6 and no container transform (`heif-enc` would have written the
rotate, so the tag is patched in after encoding), and it decodes 30x40 upright.
`container-exif-rotate.heic` and `container-exif-mirror.heic` are the
precedence pair: each carries a primary-item container transform and the
matching EXIF tag, and the container's answer is already upright, so applying
EXIF on top would rotate or mirror a second time. `aux-transform-exif.heic` and
`identity-irot-exif.heic` are the C6 counterexamples: the first parks
`irot` 270° ccw on a thumbnail while the primary relies on EXIF 6, the second
gives the primary an identity `irot` alongside EXIF 6. Both must apply the tag;
a detector that counted any `irot` in `ipco` would leave them 40x30. Asserts
`an_exif_only_heic_decodes_upright`, `a_container_rotation_wins_over_exif`,
`a_container_mirror_wins_over_exif`,
`an_auxiliary_item_transform_does_not_suppress_exif_rotation`,
`an_identity_container_rotation_does_not_suppress_exif_rotation`, and
`a_ten_bit_container_rotation_stays_sixteen_bit`. `deep10-rotated.heic` proves
the 10-bit path keeps its 16-bit colour type through a container rotation; the
wrapper decodes 10-bit HEVC to `Rgb16` and rotating it does not truncate
samples.

#### The dimension probe

The scan list must show the size the conversion will produce, and for HEIC that
seam (`heic::dimensions`) reports post-container-transform geometry. The probe
therefore swaps width and height only when the primary item carries no
non-identity transform **and** the EXIF value is 5..=8 — the short-circuit means
a transformed HEIC never pays for an EXIF parse.
`decode::tests::heic_dimension_probe_matches_the_upright_decode` asserts
`decode::dimensions` equals the decoded dimensions for `photo.heic`,
`rotated.heic`, `deep12.heic`, `burst.heic`, `deep10.heic`,
`deep10-rotated.heic`, `exif-orientation.heic`, `container-exif-rotate.heic`,
`container-exif-mirror.heic`, `aux-transform-exif.heic`, and
`identity-irot-exif.heic`, and
`backend_integration::scan_reports_post_rotation_dimensions` covers the
EXIF-only HEIC through the real scan path at 30x40.

#### The 9- and 11-bit limitation

The wrapper collapses 9- and 11-bit HEICs to `Eight`. Neither depth is testable
end to end because the pinned encoder produces neither, so this is stated rather
than faked with a fixture: `deep10.heic` and `deep10-rotated.heic` are the 10-bit
cases that exist, and `deep12.heic` is the 12-bit one.

#### The local cross-check and its scope

`scripts/verify-orientation.sh` is a local-only check (never wired into CI) that
prints 13 `PASS` lines; its recorded run and narration are under
`docs/verification/2026-11-23/`. It reads the manifest at run time and needs
`magick`, `heif-convert`, and `python3`. Its honest scope:

- **JPEG.** The `decoded` facts were recorded by the app; ImageMagick's explicit
  operation for each tag (`identity`, `-flop`, `-rotate 180`, `-flip`,
  `-transpose`, `-rotate 90`, `-transverse`, `-rotate 270`) corroborates them.
  That is a second implementation of the rotations, not an independent source of
  truth. The independent truth for the eight EXIF values is the literal matrix
  above, which involves no decoder at all. `-auto-orient` is deliberately unused:
  it is wrong for orientation 7 on this machine.
- **HEIC.** `heif-convert` shares libheif with the app, so those checks verify
  the reference CLI's behaviour and the container/EXIF composition, **not** a
  second HEIC codec. The independent HEIC evidence is the container structure
  itself: the `ipco` walk, the `heif-info` reports, and the two precedence
  fixtures, where double-applying EXIF is directly observable.

### Lossy tolerances in the golden format matrix

Lossy output cannot be judged pixel for pixel, so the test-only golden matrix
(`src-tauri/src/format_matrix.rs`) judges JPEG with two whole-image metrics on
8-bit channel values. `mae` is the mean absolute per-channel error, an `f32` in
`0..=255`. `p99` is the nearest-rank 99th percentile of each pixel's
maximum-channel absolute error: the per-pixel maxima are sorted ascending and the
element at `ceil(0.99 * n) - 1` is taken, with no interpolation, so the printed
measurement reproduces on any machine. The corner probes are a third, separate
gate: the four corner samples must sit within the frozen `probe` tolerance, which
is what proves alpha landed on white and that no channel was swapped or dropped.

JPEG gates on all three fields. HEIC gates on `mae` and `probe` only: its fixed
4:2:0 seam makes `p99` a property of the pinned codec, so it is measured,
printed, and recorded here but not compared to a ceiling (PM amendment,
2026-11-23).

The frozen JPEG tolerances come from measurement, not from a guess. At each preset
the suite encodes every non-error fixture (43 of them, 172 pairs) at all four presets and
measures every pair; `mae` is frozen at the measured maximum × 1.25 rounded up to
one decimal, `p99` at `ceil(measured maximum × 1.25)` as an integer, and `probe`
at the measured worst corner deviation + 3. A frozen field may never exceed the
feature's hard ceiling and may never increase as quality rises:

| Preset | Measured max `mae` | Measured max `p99` | Worst probe | Frozen `mae` | Frozen `p99` | Frozen probe |
|---|---|---|---|---|---|---|
| Smallest | 6.1915 | 37 | 3 | 7.8 | 47 | 6 |
| Balanced | 4.2463 | 28 | 1 | 5.4 | 35 | 4 |
| High | 3.1194 | 15 | 1 | 3.9 | 19 | 4 |
| Maximum | 1.9105 | 8 | 1 | 2.4 | 10 | 4 |

Stage 03's two metadata fixtures enlarge the 2026-11-30 run to 43 non-error
fixtures / 172 pairs and change no measured maximum; the only table movement is
the number of fixtures sharing the worst probe (22 of 43 at Balanced, High, and
Maximum, up from 21 of 41).

No measured maximum reached its hard ceiling (12.0/56/20, 8.0/40/12,
6.0/32/12, 5.0/28/12 for Smallest/Balanced/High/Maximum). JPEG does no chroma
subsampling: `image` 0.25.10's encoder writes every component with horizontal and
vertical sampling factor 1 (`h: 1, v: 1`, i.e. 4:4:4). The low JPEG `p99` is
full-resolution chroma plus per-block DCT quantization, not a subsampling
allowance. Every compared pair is also asserted to have `mae > 0`, so a reference
accidentally derived from the output cannot pass, and a negative control proves
the `p99` gate rejects an image whose corners match while its interior drifts by
one level. Reproduce the per-pair measurements for both formats with
`cargo test --locked format_matrix -- --ignored --nocapture`; every printed row
is prefixed `jpeg,` or `heic,`.

#### HEIC tolerances — frozen under the 2026-11-23 amendment

HEIC is gated on structure (dimensions and `Rgb8` colour type), a frozen
`HeicTolerance { mae, probe }`, and `mae > 0`. `p99` is still measured by the
same 43-fixture × 4-preset run (172 pairs), printed by the calibration test, and
recorded here as a reporting value, but it does not gate.

The seam is fixed at 8-bit **4:2:0** (`heic.rs` sets `Chroma::Yuv420`), so HEVC
averages chroma over 2×2 blocks. On a saturated boundary one side's pixels are
reconstructed with the neighbour's chroma — pure blue `(0, 0, 255)` comes back as
about `(103, 0, 103)` — and the nearest-rank 99th percentile falls inside that
boundary band. The effect stays in a narrow band because 4:2:0 is fixed: the
measured maximum is 155 at Smallest and still 152 at Maximum. A `p99` ceiling
would document
the pinned codec rather than test the conversion, so the PM raised the HEIC `mae`
ceilings to 15.0/10.0/8.0/7.0 and made `p99` a reporting value. Changing the seam
to 4:2:2 or 4:4:4 is a product decision that belongs to its own feature.

| Preset | Measured max `mae` | Measured max `p99` (reporting) | Worst probe | Frozen `mae` | Frozen `probe` |
|---|---|---|---|---|---|
| Smallest | 7.4469 | 155 | 12 | 9.4 | 15 |
| Balanced | 6.0236 | 154 | 5 | 7.6 | 7 |
| High | 5.4128 | 152 | 2 | 6.8 | 5 |
| Maximum | 5.2033 | 152 | 1 | 6.6 | 4 |

The 43-fixture run leaves every HEIC maximum unchanged; the only table movement
is the Maximum shared-probe count, 24 of 43 fixtures (up from 23 of 41).

The Balanced worst corner probe is now 5, so the frozen probe of 7 still covers
it with a margin of 2. That is a coverage limit, not a fault: the freeze-time
derivation target was measured + 3, feature 02 allows tolerances only to
tighten, and the calibration run prints the shortfall rather than adding
headroom. Coverage (`frozen >= measured`) is the hard assert; the gate itself is
unchanged.

Neither gated field reached its amended ceiling (15.0/10.0/8.0/7.0 `mae`,
20/12/12/12 `probe`), and both tighten monotonically as quality rises. The
high-`p99` band is exactly the 4:2:0 boundary: the saturated synthetic fixtures
(`alpha.png`, `deep16.png`, `photo.png`, `photo.bmp`, `photo.tiff`,
`orientation-1.jpg` … `orientation-8.jpg`) measure 101–120 and `wide-gamut.png`
measures 152–155. Their lossy siblings already carry smoothing in their
committed bytes — `photo.heic` through the same 4:2:0 seam, `photo.webp`
through WebP's own lossy chroma — and measure at most 37.
`mix-11-illustration.webp` measures 26/27/27/27 from the large saturated
background and shape edges of its flat 800×600 illustration (it carries no
16-pixel border: the `mixed_texture` masters carry an opaque 16-pixel
registration border, and `mix-10-menu.png` a transparent one); the other
photographic fixtures stay at or below 27 (`mix-05-phone.jpg` 26 at Smallest, 3
at Maximum, and `exif-orientation.heic` 26 at Smallest) and
`mix-13-fullres.png` measures 2/1/1/1.

#### Depth, alpha, and odd-dimension geometry

- **No output format preserves 10-bit.** `deep10.heic` is 10-bit at the container
  (`heic::probe` reports `Ten`) and decodes to `Rgb16`; PNG output is 8-bit
  (`IHDR` bit depth 8) with colour type `Rgb8`, JPEG re-decodes as `Rgb8`, and
  HEIC probes as 8-bit and re-decodes as `Rgb8`. All three outputs are 8-bit.
- **PNG keeps alpha; JPEG and HEIC never carry it.** PNG output keeps an 8-bit
  alpha colour type (`Rgba8`/`La8`) and every alpha value exactly. `alpha.png`'s
  fully transparent 20x15 block from (20, 15) survives as `(0, 0, 0, 0)` at its
  bottom-right pixel; `mix-10-menu.png` (148 partially transparent edge pixels,
  all four corners transparent) keeps its partial alpha. Fully transparent
  corners composite onto white: they measure exactly 255/255/255 through JPEG and
  HEIC at all four presets on this pinned codec build. The test gates them at the
  two matrix presets, Balanced and High, within the frozen probe tolerance (HEIC
  7/5, JPEG 4/4); Smallest and Maximum are calibrated by the measurement run but
  not gated there. The partial pixel (68, 80) — RGBA
  `(30, 36, 48, 114)` — composites to `(154, 157, 162)` and lands between its
  source colour and white in every lossy output.
- **No odd-dimension adjustment.** `mix-05-phone.jpg` is 900×675 (odd height);
  its HEIC output re-decodes and probes at 900×675 at Balanced and High. The seam
  neither crops to 674 nor pads to 676.

## Metadata policy

Settled 2026-11-30 (Plan decision log; supersedes `DECISIONS.md` D8). Output
keeps the capture date and the source colour profile, drops GPS and every other
field, and applies orientation to the pixels exactly once.

| Field | Source | JPEG output | PNG output | HEIC output |
|---|---|---|---|---|
| Capture date | `DateTimeOriginal`, else `DateTimeDigitized` | kept, under its own tag | kept, in `eXIf` | not written |
| Capture offset | `OffsetTimeOriginal`, else `OffsetTimeDigitized` | kept with the date | kept with the date | not written |
| ICC colour profile | embedded profile | kept, APP2 `ICC_PROFILE` | kept, `iCCP` | not written |
| GPS | any `GPSInfo` IFD | never | never | never |
| Make, Model, software, camera settings | any EXIF tag | never | never | never |
| Orientation | EXIF 0x0112 | never (pixels are upright) | never | never |
| Modified time (`DateTime`, 0x0132) | IFD0 | never | never | never |
| XMP, IPTC/Photoshop IRB (APP13), COM/text, PNG text chunks, `tIME` | any container | never (APP1 XMP, APP13 IRB, and COM are walked) | never (all text chunks are walked, including an IPTC `iTXt`) | never (no IPTC container exists through the pinned seam; text and `Exif` are walked) |

- **Date selection.** Prefer `DateTimeOriginal`; use `DateTimeDigitized` only
  when `DateTimeOriginal` is absent or malformed. Never fall back to
  `DateTime`. The kept date is written under its own tag (a digitized fallback
  stays `DateTimeDigitized`), so the output never claims a scan was taken at the
  wrong time. Only the offset belonging to the chosen tag is kept.
- **Validation.** A date is kept only when its ASCII value is exactly
  `YYYY:MM:DD HH:MM:SS`; an offset only when it is `±HH:MM`. A value that fails
  validation is dropped with no error.
- **Colour.** The pipeline never transforms pixel samples, so the source profile
  stays truthful when embedded; no colour-space conversion is added.
- **Orientation.** Decoding already applies orientation to the pixels (stage
  02), so the output carries no `Orientation` tag — an `Orientation` value of 1
  is omitted too. It is applied exactly once.
- **IPTC.** IPTC-IIM rides a JPEG APP13 segment beginning the Photoshop IRB
  header (`Photoshop 3.0\0`). The matrix walks APP13 and reports it;
  `metadata.jpg` carries a caption, keywords, and byline as the positive witness,
  and every JPEG/PNG/HEIC output of the metadata fixtures is asserted free of
  it. A synthetic APP13 control proves the walk reports IPTC, and a non-Photoshop
  APP13 stays allowed. HEIC cannot carry IPTC through the pinned seam, so its
  cell says so instead of implying a separate check.
- **HEIC output.** HEIC output carries neither date nor profile through the
  current seam; no vendored codec or trust-gate change was made, and the
  interface says so per format. The HEIC colour walk is over-approximate in the
  same way as the transform walk: `ipco` holds properties for every item, so an
  auxiliary item's profile can be preferred when the primary has none. That
  direction cannot rotate or corrupt a picture.
- **Best-effort.** Extraction never turns a convertible image into a failure; a
  source with no readable metadata produces an output with no EXIF and no ICC.

**The matrix gate.** `format_matrix::outputs_carry_exactly_the_kept_metadata`
runs over 43 non-error fixtures / 255 outputs (42 at Balanced and High plus
`mix-13-fullres.png` at High, across three output formats). Per output it
asserts:

- **PNG/JPEG**: text, COM, XMP, APP13/IPTC, and `tIME` are forbidden. An `eXIf` chunk / APP1
  `Exif` block is present exactly when the source records a capture date, and
  its non-pointer fields are exactly the kept date (+ offset), with no GPS IFD
  and no `Orientation`. `iCCP` / APP2 `ICC_PROFILE` is present exactly when the
  source records `icc_profile`, and its bytes equal the committed
  `icc/sP3-display-p3.icc` (480 bytes).
- **HEIC**: no `Exif`, no `prof`, no text; the box walk is unchanged.
- **Sources with no recorded metadata**: no EXIF and no ICC in any output.

`PNG_FORBIDDEN_CHUNKS` is exactly `tEXt`, `zTXt`, `iTXt`, `tIME`; the JPEG walk
reports COM, the XMP APP1 namespace, and an APP13 segment beginning
`Photoshop 3.0\0` (the IPTC-IIM carrier), and allows APP1 `Exif` and APP2
`ICC_PROFILE`. Positive readers extract the payloads independently of the walks
(`png_chunk`, `jpeg_app_segment`, `jpeg_photoshop_irb`, and
`ImageDecoder::icc_profile()` over the encoded bytes), so the kept metadata is
proven present rather than merely not-forbidden. The four fixtures recording
`icc_profile: "sP3"` are exactly `wide-gamut.png`, `wide-gamut.heic`,
`metadata.jpg`, and `metadata.heic`; each source really carries the profile
(`iCCP`, `colr`/`prof`, APP2, `colr`/`prof`), JPEG and PNG conversion output
carries the same 480 bytes, and HEIC output carries none.
`fixture_corpus::icc_profile_fixtures_and_outputs_agree` pins that set.
`format_matrix::metadata_fixture_outputs_carry_no_iptc` separately converts both
metadata fixtures to all three formats at both matrix presets and asserts no
APP13/Photoshop IRB, PNG text chunk, or HEIC text/`Exif` carrier appears; a
synthetic in-test APP13 control proves the walk reports IPTC.

**Cost.** Test 15 (`metadata_adds_at_most_a_kilobyte_to_a_small_output`)
measures `metadata.jpg` at JPEG High: 1,613 B with metadata against 1,022 B
without, a **591 B** delta — an 83 B EXIF block and a 480 B ICC profile, plus
28 B of container framing (10 B APP1 `Exif` marker/header and 18 B APP2
`ICC_PROFILE` marker/header). The estimator samples the same `encode_bytes`
path, so its output bytes already include the blocks and the 20%/30% total bars
are unaffected; the estimate suite stays green.

**Interface copy.** `src/format.ts` states the per-format support: PNG and JPEG
show "Keeps the capture date and colour profile. Location is removed."; HEIC
shows "HEIC output keeps neither the capture date nor the colour profile." The
rail's footnote reads "Originals are never modified · GPS location is always
removed". No setting, toggle, or IPC field is added.

## Explicit non-goals / current limitations

- **Multi-frame inputs keep their first frame.** Multi-page TIFF converts page 1,
  animated GIF converts frame 1, and multi-image HEIC (bursts, depth maps)
  converts the primary image; depth/auxiliary images are ignored. All three
  succeed deterministically rather than failing per file, and none produces a
  multi-page or multi-frame output. Asserted by
  `format_matrix::multi_frame_inputs_convert_their_first_frame`: the TIFF output
  is page 1's red while the test decodes page 2's blue, the GIF output is
  pixel-identical to frame 1 while frames 2 and 3 differ, and the burst output is
  the 40×30 primary rather than the 20×15 auxiliary.
- No WebP or AVIF output.
- No presets/profiles, no resumable queue, no job history.
- No auto-update, code signing, or notarization.
- No localization; English only.
- No accessibility audit (aria-labels and focus-visible styles exist, but
  nothing has been tested with a screen reader).
- No installer metadata beyond Tauri defaults (no homepage, no screenshots in
  the bundle).
- No drag-and-drop *out* of the app.

## Scale measurements

The 2026-11-25 enforced re-run on the named reference machine (Intel Core Ultra
7 268V, 8 logical CPUs, 30.9 GiB RAM, btrfs) is the current record behind the
scale bar. It converts the synthesized staff batch — 1,000 files / 5,556.4 MiB,
600 HEIC / 300 JPEG / 100 PNG — with **JPEG output at `Balanced`, no resize cap,
overwrite off, into a folder on the same real disk, from a source cache measured
cold at scan start and again immediately before the conversion**, and runs with
`HIC_SCALE_ENFORCE=1` so any `FAIL`, reduced count, tmpfs root, or non-reference
machine panics. The scan drains every HEIC file in full, so the second reading —
taken after the scan, immediately before `convert_all` — is the one that
describes the conversion's cache state; the transcript prints both readings and
an ordering row with timestamps. The full transcript, per-phase tables, machine
fingerprint, and verdict lines are in `docs/verification/2026-11-25/SCALE.md`;
the pre-hardening 2026-11-24 transcript is kept unchanged. Reproduce it with
`scripts/scale-check.sh`.

The harness owns its root: it creates and deletes `batch/`, `batch-200/`, and
`out-*` only under a directory named `hic-scale` that carries a
`.hic-scale-root` sentinel, and both the driver and the script refuse anything
else before deleting a byte. A failed run's `out-*` trees and `.part` files are
removed by the script's `EXIT` trap unless `HIC_SCALE_KEEP=1`; the sources stay
for reuse. Under enforcement a reduced `HIC_SCALE_TOTAL`, a tmpfs root, or a
non-reference machine fails the run on its own line, so a smoke run can never
be quoted as the bar.

| Measurement | Enforced run | Bar |
|---|---:|---:|
| 200-image wall clock | **37.0 s** | ≤ 60 s |
| 1,000-image wall clock | **193.1 s** | ≤ 300 s |
| Peak RSS, 200 | 466.7 MiB | — |
| Peak RSS, 1,000 | **581.4 MiB** | ≤ 1 GiB |
| Scan, 200 | 0.3 s | ≤ 9 s (15%) |
| Scan, 1,000 | 1.4 s | ≤ 45 s (15%) |
| Readiness, first 40 files | **4.5 s** | ≤ 8 s (screenful) |
| Cancellation acknowledgment | **+41.5 ms** (2026-11-24 UI capture) | ≤ 2 s |
| Cancellation drain (harness) | 0.9 s | recorded, not asserted |
| Estimate, 1,000 items (warm) | 1.9 s | not part of the bar |

Per-phase detail at 1,000: prepare 587.8 s sum / 587.8 ms mean; gate wait 177.5
worker-seconds (22.97% of 772.6); commit 1.1 s / 1.1 ms; concurrency 3.97×
(99.2% of four workers busy). Each timed phase took two cache readings (`sync` +
`POSIX_FADV_DONTNEED`, then `mincore` over 20 sampled sources): one at scan start
and one immediately before `convert_all`, after the scan. All four readings were
`0.00%` resident (`failed 0`), so the run's cache line is **cold**; a share above
5% would have labelled it `warm-partial`. The harness wrote a contiguous prefix
of 500 files before its half-batch cancel and left no `.part`.

The run varies between executions: the same batch, pool width, and real disk
produced 189.4 s (run 3), 228.8 s (2026-11-24) and 193.1 s (2026-11-25) at
1,000. The 2026-11-24 run used the pre-hardening single-eviction protocol, so
its conversion read pages the scan had just pulled in; this run evicts again
after the scan and its conversion is genuinely cold. It is still 35.7 s faster,
so the 2026-11-24 wall is machine variance rather than a protocol effect. The
cause was not measured. The bar's evidence quotes the enforced cold run.

The 18 GiB disk floor in `scripts/scale-check.sh` is measured, not guessed: the
peak footprint is ~14.4 GiB (6.54 GiB of sources plus ~7.85 GiB of outputs),
2.2× the 3.0 GiB source estimate the spec started from.

**Not measured by this run:** HEIC output, PNG output, Windows, macOS, and any
non-reference machine. Those remain outside the bar and are named as such in
`SCALE.md`.

## Verification matrix

Legend:

- Auto — a named test in `cargo test` or `npm test` exercises the claim.
- Auto + Manual — a named test covers the core path and a dated manual step
  confirms it through the built UI.
- Manual — exercised through the built UI in the 2026-11-18 run; the step is
  named in Evidence and recorded in `docs/verification/2026-11-18/OBSERVATIONS.md`.
- Manual/local — a local-only check (a script or tool run) whose recorded output
  lives under `docs/verification/`; never wired into CI.
- By inspection — read from the code; the code path and the reason no test
  covers it are stated.
- By inspection + Manual — a named code fact (the inspected feature or
  constant is named) plus a dated manual run recorded in the cited
  `docs/verification/` file; no automated test asserts the end-to-end
  behaviour.
- Deferred — not verified yet; the owning stage and the reason are stated.

| Claim | Status | Evidence |
|---|---|---|
| PNG → HEIC → PNG/JPEG round trip, dimensions intact | Auto | `convert::tests::converts_png_to_heic_and_back` |
| HEIC output is standard-compliant | Auto + Manual | `convert::tests::converts_png_to_heic_and_back`; M8 external decode (one libheif CLI accepts the file — not a conformance suite) |
| HEIC container rotation (`irot`) applied | Auto + Manual | `decode::tests::applies_heic_container_rotation`; M5 `rotated.png` 1200×1600 corners B R / W G |
| EXIF JPEG orientation applied | Auto + Manual | `decode::tests::the_eight_exif_orientations_match_the_spec_matrix`, `fixture_corpus::decoded_fixtures_match_recorded_facts`; M5 `portrait.png` 1600×1200 corners B R / W G |
| The eight EXIF orientations match the spec matrix | Auto | `decode::tests::the_eight_exif_orientations_match_the_spec_matrix` — a literal table written from the EXIF spec, no decoder in the loop; 0, 1, and out-of-range pass through |
| Orientation preserves a 16-bit image's colour type | Auto | `decode::tests::orientation_preserves_a_sixteen_bit_image` |
| A HEIC container rotation wins over the EXIF tag | Auto | `decode::tests::a_container_rotation_wins_over_exif` — `container-exif-rotate.heic` is 30x40 upright with EXIF 6 present, so applying EXIF would have rotated it again |
| A HEIC container mirror wins over the EXIF tag | Auto | `decode::tests::a_container_mirror_wins_over_exif` — `container-exif-mirror.heic` is 40x30 with the mirrored corners; a double flip would restore the source layout |
| An EXIF-only HEIC decodes upright | Auto | `decode::tests::an_exif_only_heic_decodes_upright` — `exif-orientation.heic` is 30x40 with the orientation-6 corners and its tag reads 6 |
| A 10-bit container rotation stays 16-bit | Auto | `decode::tests::a_ten_bit_container_rotation_stays_sixteen_bit` — `deep10-rotated.heic` is 30x40 `Rgb16` |
| HEIC dimension probe equals the upright decode | Auto | `decode::tests::heic_dimension_probe_matches_the_upright_decode` over nine HEIC fixtures |
| Scan reports post-rotation HEIC dimensions | Auto | `backend_integration::scan_reports_post_rotation_dimensions` — now covers the EXIF-only HEIC at 30x40 through the real scan path |
| Container-transform detection is exact on fixtures, conservative on garbage | Auto | `heic::tests::container_transform_detection_is_exact_on_fixtures_and_conservative_on_garbage` — four true, four false, truncated bytes and an ASCII `.heic` also true |
| Orientation cross-check against a reference CLI | Manual/local (recorded) | `scripts/verify-orientation.sh` — 13 `PASS` lines, run `docs/verification/2026-11-23/orientation.{md,txt}`; JPEG facts corroborated by ImageMagick, HEIC by `heif-convert` (same libheif, so not a second codec) |
| 12-bit HEIC input does not produce 16-bit PNG | Auto | `fixture_corpus::conversion_outputs_match_recorded_facts`, `convert::tests::png_output_is_always_eight_bit` |
| Golden matrix: every non-error fixture to PNG, JPEG, and HEIC at Balanced/High | Auto | `format_matrix::png_output_is_lossless_against_the_reference_for_every_fixture` (PNG exact), `format_matrix::jpeg_output_is_within_the_frozen_tolerance_for_every_fixture` (JPEG `mae`/`p99`/`probe`), `format_matrix::heic_output_is_within_the_frozen_tolerance_for_every_fixture` (HEIC `mae`/`probe`, `p99` reported) |
| All 84 format × output × preset combinations | Auto | `format_matrix::every_format_output_preset_combination_is_proven` — seven 40×30 proxies, all four presets, same comparison helpers |
| PNG output bytes are preset-independent | Auto | `format_matrix::png_output_is_byte_identical_across_every_quality_preset` |
| 10-bit HEIC converts to 8-bit PNG/JPEG/HEIC | Auto | `format_matrix::ten_bit_heic_converts_to_eight_bit_outputs` — PNG `IHDR` depth, JPEG re-decode, HEIC container probe |
| Alpha preserved in PNG and composited onto white in JPEG/HEIC | Auto | `format_matrix::alpha_survives_png_and_lands_on_white_in_lossy_outputs` |
| Outputs carry exactly the kept metadata | Auto | `format_matrix::outputs_carry_exactly_the_kept_metadata` — 43 non-error fixtures / 255 outputs. PNG/JPEG outputs parse back exactly the kept capture date (+ its offset), no GPS IFD, no `Orientation`, and a byte-equal ICC profile wherever the source recorded one; no `tEXt`/`zTXt`/`iTXt`/`tIME`, COM, or XMP. HEIC outputs carry neither date nor profile; metadata-free sources carry neither. Positive readers (`png_chunk`, `jpeg_app_segment`, `ImageDecoder::icc_profile()`) prove the kept payloads are really present, and the four sP3 fixtures carry the committed 480-byte profile |
| Multi-frame inputs convert their first frame | Auto | `format_matrix::multi_frame_inputs_convert_their_first_frame` — multi-page TIFF page 1, animated GIF frame 1, burst HEIC primary image |
| Per-file failure isolation across PNG, JPEG, and HEIC | Auto | `backend_integration::batch_isolates_corrupt_and_multi_frame_inputs_across_output_formats` |
| Resize caps the longest edge | Auto + Manual | `convert::tests::resize_caps_the_longest_edge`; M5 `big (1).png` 1920×1280 |
| Folder structure mirrored on output | Auto | `backend_integration::batch_converts_a_mixed_tree_and_mirrors_structure` |
| No collision with an existing name | Auto + Manual | `backend_integration::batch_avoids_collisions_between_duplicate_names`, `convert::tests::duplicate_names_get_distinct_targets`; M5 `alpha (1).png`. A target that appears after planning is refused, not replaced: `convert::tests::atomic_write_refuses_an_existing_target_when_overwrite_is_off` (`overwrite` off) and `atomic_write_replaces_the_target_when_overwrite_is_on` (`overwrite` on). A file created mid-write survives byte-identical and a two-writer race has exactly one winner: `atomic_write_does_not_clobber_a_file_created_during_the_write`, `atomic_write_race_has_exactly_one_winner` |
| Case-only names cannot share one on-disk target | Auto | `convert::tests::path_key_folds_case_over_the_whole_path` (a case-different directory component collides too), `path_key_folds_all_three_sigmas`, `path_key_folds_simple_case_exceptions`, `path_key_folds_cyrillic_and_greek_simple_folds`, `path_key_folds_both_cherokee_blocks`, `simple_fold_table_entries_are_consistent`; `case_only_collision_gets_distinct_planned_paths` proves the fold without a case-insensitive filesystem, and `case_folding_leaves_non_colliding_names_alone` pins that user-visible names do not change |
| Source never overwritten in place | Auto + Manual | Batch-wide: no output may be any queued item's source. `backend_integration::batch_never_overwrites_the_source`, `convert::tests::same_name_and_format_never_overwrites_the_source`, `convert::tests::a_target_that_is_another_items_source_is_refused` — with `a.jpg` and `a.png` both queued, the `a.jpg` → `a.png` target is stepped over to `a (1).png` and `a.png` survives the batch byte for byte; M10/M11 `sha256sum -c` |
| A target that resolves to any queued item's source is refused | Auto | `convert::tests::commit_refuses_to_write_over_the_source` — the source stays byte-identical; `convert::tests::commit_refuses_a_target_that_is_another_items_source` — handed another item's source, the write is refused with the same message and that file stays byte-identical; `convert::tests::unique_path_gives_up_instead_of_returning_the_source` — planning returns no target rather than falling back to a source; `convert::tests::source_set_matches_a_symlinked_spelling_of_a_source` — a source spelled through a symlinked parent still matches the set |
| An output path that escapes the folder is refused | Auto | `convert::tests::output_relative_rejects_escaping_paths` (`../x.png`, `a/../../x.png`, absolute); `backend_integration::batch_outputs_never_escape_the_output_folder` — a `../` item and an absolute item aimed at a writable path outside the folder both fail per file, and that file is not created |
| An atomic write leaves no partial or temp file | Auto | `convert::tests::atomic_write_never_leaves_a_temp_file` (the publish fails and no `.part` remains), `atomic_write_refuses_an_existing_target_when_overwrite_is_off`, `atomic_write_replaces_the_target_when_overwrite_is_on`, `atomic_write_does_not_clobber_a_file_created_during_the_write`, `atomic_write_race_has_exactly_one_winner` |
| A contained panic emits one diagnostic line | Auto | `convert::tests::contain_panic_reports_cause_stage_and_path` (one line with cause, `prepare`, the item path, and the boundary call site), `contain_panic_reports_a_non_string_payload` (`<non-string panic payload>`), `contain_panic_keeps_the_user_facing_message` (the UI string is unchanged) |
| Pool width has one implementation | Auto | `convert::worker_count` is the only copy of the clamps (`(cores / 6).clamp(1, 3)` for HEIC, `(cores / 2).clamp(1, 6)` otherwise); `scale_bench::tests::scale_conversion_workers_match_the_convert_pool` fails if the driver's arithmetic diverges. The HEIC branch itself is not exercised end to end: the scale run measures the JPEG pool (4 workers on 8 CPUs) only, and HEIC output is outside the scale bar |
| Size estimate math | Auto | `estimate::tests::target_pixels_respects_the_cap`, `estimate_strata_split_by_kind_size_and_resize`, `estimate_strata_are_ordered_by_input_mass_with_stable_ties`, `estimate_candidates_start_at_the_median_and_cover_the_stratum`, `estimate_samples_at_most_six_strata`, `estimate_unsampled_strata_use_the_pooled_ratio`, `estimate_samples_with_zero_input_bytes_are_discarded`, `estimate_zero_byte_inputs_fall_back_to_pixels`, `item_estimates_sum_to_the_total`; `src/format.test.ts` `targetPixels` and `estimateIndex` cases |
| A superseded estimate stops cooperatively | Auto | `estimate::tests::a_superseded_estimate_stops_before_the_next_encode`, `a_superseded_estimate_does_not_encode_before_its_first_boundary`, `a_current_estimate_token_completes_the_walk`, `estimate_with_a_current_token_matches_estimate`; `ignored` cost report `estimate_overlap_cost_on_the_mixed_batch` (two overlapping requests, recorded in `DECISIONS.md` D6) |
| A settings or queue change never shows a stale estimate | Auto | `src/format.test.ts` `estimate lifecycle`: `keys the estimate by the queue and the three settings that change size`, `renders no estimate after a settings change: the new key has no result yet`, `does not render a superseded result computed for a different key`, `clearAll invalidates an in-flight result by bumping the sequence`; the rendered suite proves the busy/stale state in `src/App.test.tsx` `changing_a_setting_re_estimates_and_persists`: pressing `PNG` makes the estimate card busy (`Estimating`) and removes the finished `2.0 MB` before the new `1.2 MB` settles |
| Estimate accuracy on real photos | Manual | **2026-11-24, release binary, copies of the 13 `mixed-batch` fixtures, JPEG/High, "Keep original size", overwrite off:** estimate 2,305,597 bytes (card 2.2 MB, "for 13 images · sampled 6 of 13"; all 13 rows showed `≈ <size>`, and the displayed row values summed to 2,251.9 KB, consistent with the card at display rounding). Convert wrote 13 JPEGs totalling 2,332,304 bytes (three got ` (1)` because the sources were already `.jpg`), matching the automated `jpeg`/`High`/no-cap ground truth exactly: deviation **1.15%**, inside the 20% bar. Banner "13 images converted, 2.2 MB written · from 2.5 MB", rail Result 2.2 MB, all rows green, and all 13 source copies stayed byte-identical to the committed fixtures (`cmp`). Screenshots: `docs/verification/2026-11-24/M9-estimate-13-mixed-jpeg-high.png`, `docs/verification/2026-11-24/M9-result-13-mixed-jpeg-high.png`. Earlier 2026-11-18 M9: 3.2 MB estimated vs 3,293,212 bytes actual (1.89% → 2%) on a homogeneous seven-image batch |
| Estimate accuracy harness against independent encodes | Auto | `estimate::tests::estimate_is_within_twenty_percent_on_the_mixed_batch` (worst 5.16%), `estimate_is_within_twenty_percent_on_single_format_batches` (worst 14.41% JPEG-only, 6.64% HEIC-only), `estimate_is_within_thirty_percent_on_a_png_heavy_batch` (worst 0.18% at 90.68% PNG source pixels), `estimate_is_within_twenty_percent_on_capped_photos` (36 configurations at 1280/1920/2560, worst 18.10%); the 20% bar covers mixed and single-format batches, the 30% bar applies at ≥75% PNG source pixels; every configuration also prints its worst per-row deviation and judged/un-estimated row counts, which is reported and not asserted (2026-11-25). `the_worst_row_line_names_the_path_and_all_three_numbers`, `rows_without_an_estimate_are_counted_but_never_judged`, `a_configuration_that_judges_no_row_fails`, and `a_row_with_no_actual_bytes_cannot_hide_behind_the_guard` pin the reporting itself |
| Corpus assets are pinned and complete | Auto | `fixture_corpus::assets_are_pinned_and_licensed` requires exactly the one CC0 `icc/sP3-display-p3.icc` (hash, size, role and licence checked); `empty_assets_fails_the_asset_pin` rejects an empty asset list; `unreferenced_icc_file_fails_the_asset_pin` fails on a stray file under `icc/` |
| Scale root ownership and failed-run cleanup | Auto | `scale_bench::tests::scale_root_refuses_foreign_batch_and_output_without_the_sentinel`, `scale_root_refuses_a_leaf_name_that_is_not_the_harness_directory`, `scale_root_is_claimed_on_first_use_and_reused_afterwards`, `scale_output_reset_refuses_a_root_without_the_sentinel`, `scale_end_of_run_cleanup_wiring_removes_outputs_under_a_marked_root`. The shell counterpart (`scripts/scale-check.sh`) is checked by inspection and `bash -n`; its refusal was exercised by hand on 2026-11-25 — an unmarked root holding `batch/keepme` was refused with exit 1 and the file survived, but that check is recorded in the feature handoff rather than a dated evidence file |
| The enforce gate fails closed | Auto | `scale_bench::tests::scale_enforce_refuses_a_reduced_count_independently`, `scale_enforce_refuses_a_tmpfs_root_independently`, `scale_enforce_refuses_a_non_reference_machine_independently`, `scale_enforce_reports_every_failure_at_once`, `scale_enforce_accepts_a_full_reference_disk_run`, `scale_enforce_keeps_failing_over_bar_verdicts`; `scale_bar_for_matches_the_count_it_measured` (8 s at 40, 45 s at 1,000, none otherwise) and `scale_source_holds_no_recorded_measurement_constant` |
| The phase eviction is taken after the scan | Auto + Manual/local | `scale_bench::tests::scale_phase_order_puts_the_probe_between_scan_and_conversion`, `scale_cache_summary_reads_cold_only_when_every_reading_is_cold`, `scale_cache_share_above_the_threshold_reads_warm_partial`, `scale_cache_summary_is_unknown_when_any_reading_was_not_measured`; the 2026-11-25 ordering row in `SCALE.md` shows scan → probe → `convert_all` |
| Add → estimate → convert → finish → reveal | Auto | `src/App.test.tsx` `the_staff_path_adds_estimates_converts_finishes_and_reveals` — dialog add, both thumbnails, the `1.2 MB` estimate, the `convertFiles` call shape, per-row results, the banner, and `Show results` → `revealPath` |
| Cancel keeps the written prefix and explains the rest | Auto | `src/App.test.tsx` `escape_cancels_a_running_batch_and_keeps_what_was_written` — Escape calls `cancelConversion`, shows `Cancelling…`, then `Cancelled after 1 image` and a `Skipped` row |
| One bad file among good ones is explained per row and in the summary | Auto | `src/App.test.tsx` `a_bad_file_is_explained_while_the_good_files_finish` — banner `1 converted, 1 failed`, plain message and advice in the row, raw string only in `Details` |
| Clear all → re-add fetches the thumbnail again | Auto | `src/App.test.tsx` `clear_all_then_re_adding_the_same_file_shows_its_thumbnail_again` — a second `loadThumbnail` call for the same path and the image returns |
| Keyboard-only add → convert → reveal | Auto | `src/App.test.tsx` `a_keyboard_only_run_adds_converts_and_reveals` — Ctrl+O, Ctrl+Enter, Tab to `Show results`, Enter; no pointer event |
| A second launch adopts its files in the running window | Auto + Manual | `src/App.test.tsx` `a_second_launch_adds_its_files_to_the_running_window`; `single_instance::tests::paths_from_args_keeps_existing_paths_in_order`, `paths_from_args_resolves_relative_paths_against_the_given_directory`, `pending_paths_are_drained_once`. 2026-12-08 (shipped tree, release binary): eight valid handoffs on Hyprland/Wayland, every one exited in 47–70 ms with one window and an unchanged PID, and the handed path joined the queue (some repeats were deduped because the file was already queued). Screenshots `docs/verification/2026-12-08/m12-b-absolute-adopted.png`, `m12-c-relative-attempt1.png`, `m12-raise-failure-alpha-adopted.png`; record `docs/verification/2026-12-08/FINDING-single-instance-raise.md`. The earlier 2026-12-04 M12 run (`active-before-focus` `HEIC Image Converter`) started with the app already active, so it never demonstrated a raise. |
| A second launch during a conversion is refused with the busy notice | Auto + Manual | `src/App.test.tsx` `a_second_launch_during_a_conversion_is_refused_with_the_busy_notice`. 2026-12-04 M12: with 123 images converting (35/123 at capture), `second ui/nested/photo.png` exited in 102 ms with one window and the same PID 11861; the toast read exactly `Let the current conversion finish first.`, the queue stayed 123 with no `photo.png` row, and Add images/Add folder/Clear were disabled. `docs/verification/2026-12-04/OBSERVATIONS.md` §M12 |
| One process: a second launch exits and hands off | Auto + Manual | `single_instance::tests::the_single_instance_plugin_is_registered_before_the_other_plugins`, `the_single_instance_crate_is_a_dependency`, `take_pending_paths_is_registered`. 2026-12-04 M12: the second launch exited in 68/47/50/102 ms in the four scenarios, with exactly one `HEIC Image Converter` window and an unchanged PID 11861 every time. 2026-12-08: eight further handoffs, 47–70 ms, one window and the same PID each time. `docs/verification/2026-12-04/OBSERVATIONS.md` §M12; `docs/verification/2026-12-08/FINDING-single-instance-raise.md` |
| A second launch raises the running window | Manual — **fails on Wayland, accepted as best-effort** | 2026-12-08, shipped tree: the raise succeeded in 1 of 8 valid handoffs, with two different focused baselines (another workspace and the app's own workspace); a 10 s poll never saw the late raise. The compositor can focus the app on request (`scripts/manual-check.sh focus` succeeds), so the denial is specific to the app's own activation request: Wayland needs an activation token the stock single-instance plugin does not forward. The urgency-hint fallback was declined by the PM. `docs/verification/2026-12-08/FINDING-single-instance-raise.md`; the raise is left to the Windows/macOS stages (`.ssc/Plan.md`, 2026-12-08) |
| Escape closes the native picker and leaves the app running | By inspection + Manual | Code (by inspection): `tauri-plugin-dialog` is built with `xdg-portal` (D23), so the portal dialog owns Escape; no automated test drives the native dialog. 2026-12-04 M1: the dialog was titled `Choose images`, class `xdg-desktop-portal-gtk`; a physical Escape closed it, the app PID 17543 was unchanged, and the app window stayed listed. Synthetic `wtype -k Escape` did not reach the GTK portal dialog (a virtual-keyboard injection limitation, not the app swallowing it). `docs/verification/2026-12-04/OBSERVATIONS.md` §M1 |
| Escape cancels a conversion, else dismisses a notice, else does nothing | Auto | `src/App.test.tsx` `escape_dismisses_a_visible_notice_without_starting_a_conversion`, `escape_cancels_a_running_batch_and_keeps_what_was_written`, `a_second_picker_is_ignored_while_one_is_open` |
| Focus follows the primary action and never drops to `<body>` | Auto | `src/App.test.tsx` `a_cancelled_picker_returns_focus_to_the_button_that_opened_it`, `a_second_add_leaves_focus_on_add_images`, `a_successful_output_pick_keeps_focus_on_the_output_button`, `adding_the_first_file_moves_focus_to_convert`, `clear_all_returns_focus_to_choose_images`, `removing_the_last_row_while_reading_focuses_the_drop_zone`, `a_conversion_moves_focus_to_cancel_then_to_show_results_and_back_to_convert`, `a_failed_conversion_returns_focus_to_convert`, `tabbing_visits_controls_in_document_order` |
| At most one primary action per state | Auto | `src/App.test.tsx` `every_state_has_at_most_one_primary_action`, `a_cancelled_batch_keeps_convert_as_the_primary_action` |
| Every disabled control explains why | Auto | `src/App.test.tsx` `every_locked_control_explains_why_while_converting`, `reading_pickers_say_why_they_are_disabled` |
| Format selection updates quality UI (PNG note) | Manual | M3 note text and screenshot |
| HEIC output through the UI | Manual | M8 output validated externally |
| Native file picker opens | Manual | 2026-12-04 M1: the XDG-portal dialog appeared with title `Choose images` and class `xdg-desktop-portal-gtk` (not the `zenity` fallback); `docs/verification/2026-12-04/m1-portal-dialog.png` |
| Reveal in file manager | Manual | M6 file-manager class |
| Cancellation leaves a contiguous prefix | Auto + Manual | `backend_integration::cancelled_batch_leaves_a_contiguous_prefix_and_matching_files` — 60 PNGs, cancel at `completed == 5`: `0 < k < 60`, everything before `k` written or failed, everything from `k` cancelled and error-free, on-disk files equal to the claimed outputs with no `.part`, every output decodes; `backend_integration::batch_can_be_cancelled_before_it_starts` covers the pre-set flag path; M10 counts (the non-contiguous set recorded there is obsolete) |
| One bad file among a thousand fails alone | Auto | `backend_integration::one_bad_file_among_a_thousand_fails_alone` — 1,003 items, corrupt files at indices 250/500/750: exactly three failures with messages, 1,000 outputs, `cancelled == false`, results in queue order |
| Drag-and-drop | Manual | M2 PM drag, five rows |
| Resize control through UI | Manual | M5 `big (1).png` |
| Settings persistence | Auto + Manual | `settings::tests::settings_file_lives_beneath_the_xdg_config_directory`, `settings::tests::save_replaces_the_file_and_leaves_no_temp`, `settings::tests::save_creates_the_config_directory`; `src/settings.test.ts` `bootstrap and migration` (`a_missing_file_migrates_the_legacy_key`, `a_corrupt_file_falls_back_without_reading_the_legacy_key`, `queued_saves_run_in_call_order`); M4 relaunch; M5 uses the persisted settings |
| Corrupt / permission-denied inputs | Auto + Manual | `fixture_corpus::corrupt_fixtures_fail_to_decode`, `backend_integration::batch_isolates_per_file_failures`; `src/errors.test.ts` `a_damaged_heic_gets_a_plain_message_and_a_next_step`, `an_unreadable_file_says_to_check_that_it_exists`, `the_technical_detail_is_preserved_and_empty_detail_is_null`; M7 plain language and Details |
| Every user-visible failure has a next step | Auto | `src/errors.test.ts` `every_kind_pins_its_exact_copy_and_no_technical_prefix_is_primary`, `an_unrecognised_message_falls_back_to_generic_copy` |
| Large batches (>100 files, >24 MP) | Manual/local (recorded) | 1,000-file enforced run, 2026-11-25: 193.1 s wall, 581.4 MiB peak, source cache cold at scan start and conversion start (both 0.00% resident); the M11 120-file tmpfs duration is retired as the large-batch number. `docs/verification/2026-11-25/SCALE.md` |
| 200 images complete in ≤ 60 s on the reference machine | Manual/local (recorded) | 2026-11-25 enforced run: **37.0 s** wall, scan 0.3 s, peak RSS 466.7 MiB, cache cold at scan and conversion start. `SCALE.md` |
| 1,000 images complete in ≤ 300 s on the reference machine | Manual/local (recorded) | 2026-11-25 enforced run: **193.1 s** wall, scan 1.4 s, prepare 587.8 s sum / 587.8 ms mean, gate wait 177.5 worker-s (22.97% of 772.6), commit 1.1 s, concurrency 3.97×. Run 3 measured 189.4 s and 2026-11-24 measured 228.8 s; the evidence quotes the enforced run. `SCALE.md` |
| Peak memory ≤ 1 GiB during the 1,000-image run | Manual/local (recorded) | **581.4 MiB** (VmRSS, 50 ms poll, seeded at 208.3 MiB); 200-image run 466.7 MiB. `SCALE.md` |
| Cancellation acknowledged within 2 s | Manual/local (recorded) | **+41.5 ms** to "Cancelling…" from a ~42 fps capture (90 frames over 2.13 s); UI returned at +997 ms. That capture is the 2026-11-24 record and was not re-observed by the 2026-11-25 harness run, which measured the drain instead: 0.9 s at k = 500, recorded and never asserted. `SCALE.md`, `SCALE-cancel-0{1,2,3,4}-*.png` |
| Scan stays inside its 15% share (9 s / 45 s) | Manual/local (recorded) | 0.3 s of 9 s at 200 and 1.4 s of 45 s at 1,000; §6a in-budget line recorded, metadata probe not required. `SCALE.md` |
| Readiness (thumbnail path): 1,000 files inside 45 s, the 40-file screenful inside 8 s | Manual/local (recorded) | Pre-§6b 1,000 thumbnails took 107.4 s (over the gate); post-fix first-40 screenful **4.5 s** (2026-11-25), four in flight, all ok. Full-list readiness is not re-measured by the driver, which prints `not measured: full-list readiness` instead of a 1,000-file PASS. Manual scroll (2026-11-24): 0 MiB read I/O in 10 idle seconds, +92/+98 MiB per `Page_Down`. `SCALE.md`, `SCALE-manual-0{1,2,3}-*.png` |
| Windows build | Deferred | stage 05; the workflow exists but no Windows build has been produced or run — the platform claim was corrected in the README during this run |
| macOS build | Deferred | stage 06; the workflow exists but no macOS build has been produced or run — the platform claim was corrected in the README during this run |
| `.deb` / `.rpm` / AppImage launched | Deferred | stage 04; bundles have been built but never launched — every manual step in this run used the unbundled release binary |
| No network at runtime | Manual/local (recorded) | A full conversion of the packaged AppImage runs with `--network none` and the process tree under `strace -f -qq -e trace=network,execve`; `scripts/appimage/network-audit.sh` requires an app and a WebKit-helper `execve` and records zero IP sockets or connections (`af_inet=0 af_inet6=0`, with non-zero `AF_UNIX`/`AF_NETLINK` counts proving real syscalls). `scripts/appimage/clean-run.sh <artifact> --inject-network` must fail the same audit after converting three fixtures, and `scripts/ci.sh package` requires both outcomes. `src-tauri/src/network_posture.rs` is the per-PR static tripwire, not the proof. Limits: one artifact at one `HEAD` and its traced process tree — not a build-time, Windows/macOS, or different-artifact claim. Record: `docs/verification/2026-12-08/NETWORK.md` |

## Automated tests

Frontend (`npm test`, Vitest under jsdom):

```
src/App.test.tsx
src/errors.test.ts
src/format.test.ts
src/machine.test.ts
src/rows.test.ts
src/settings.test.ts
→ 6 test files passed, 153 tests passed
```

The rendered suite (`src/App.test.tsx`, 34 tests) drives the real `App` against
a fake `src/api.ts`, event, webview, and dialog boundary. It covers the five
staff flows end to end: add → estimate → convert → finish → reveal; cancel with
a partly written batch; one bad file among good ones; Clear all → re-add; and a
keyboard-only add → convert → reveal. It also covers second-launch adoption and
its busy refusal, the picker latch and Escape ladder, picker focus return, the
previous-state focus table, the one-`data-primary` contract, and the disabled
reasons. Assertions are by role and accessible name; timers are real.

Rust (`cd src-tauri && cargo test --locked`, 2026-12-07):

```
running 291 tests
test result: ok. 286 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 312.27s
```

Per-module breakdown of the 286 passing tests, from
`cargo test --locked -- --list` (the authoritative list; it is not repeated here):

| Module | Passed |
|---|---:|
| `backend_integration` | 25 |
| `codec_artifacts` | 18 |
| `convert::tests` | 43 |
| `decode::tests` | 10 |
| `estimate::tests` | 25 |
| `fixture_corpus` | 18 |
| `format_matrix` | 17 |
| `formats::tests` | 5 |
| `heic::tests` | 39 |
| `metadata::tests` | 13 |
| `scale_bench::tests` | 35 |
| `settings::tests` | 9 |
| `single_instance::tests` | 10 |
| `source_review` | 11 |
| `trust_gate` | 8 |
| **Total** | **286** |

The `single_instance` module's 10 tests cover flag/missing-path filtering,
relative paths against a given base directory, non-UTF-8 `OsString` intake and
`startup_paths` handing argv through as `OsString`s, the pending buffer's dedupe
and drain-once behavior, and the structural registration order plus
`take_pending_paths` wiring.

Ignored by default (5): the format matrix's
`measure_lossy_metrics_for_every_fixture_and_preset` calibration report (it
prints the per-pair measurements the frozen tolerances are derived from),
`fixture_corpus::update_fixture_manifest` — the pinned-bytes and README-table
updater that rewrites only `bytes`/`sha256` and the generated table after a
deliberate fixture change, never authored expectations —
`estimate::tests::estimate_cost_on_the_mixed_batch`, the cost report whose
numbers are in §3, `estimate::tests::estimate_overlap_cost_on_the_mixed_batch`,
the two-overlapping-requests report quoted in `DECISIONS.md` D6, and
`scale_bench::tests::scale_measurements`, the 200/1,000
driver behind `docs/verification/2026-11-25/SCALE.md`. Run them on demand with
`cargo test --locked format_matrix -- --ignored --nocapture`,
`cargo test -- --ignored update_fixture_manifest`,
`cargo test --locked estimate_cost_on_the_mixed_batch -- --ignored --nocapture`,
`cargo test --locked estimate_overlap_cost_on_the_mixed_batch -- --ignored --nocapture`,
and `scripts/scale-check.sh`.

The format matrix (`format_matrix.rs`, 17 active tests + 1 ignored calibration)
is test-only and changes no application behavior. It computes its reference from
each fixture's own decode, encodes every non-error fixture through
`convert::encode_bytes` at the matrix presets, and judges the output by decoding
it: PNG is pixel-exact, JPEG is within its frozen `mae`/`p99`/`probe`
tolerances, and HEIC is within its frozen `mae`/`probe` tolerances with `p99`
measured and reported. A single in-run cache keyed by
`(fixture, output format, preset)` is the only encode site, so parallel tests
share one encode per key. The module doc comment records the frozen constants,
their measured maxima and derivation, the depth/alpha/odd-dimension findings,
the multi-frame policy, the metadata policy, and these reproduction commands:

```bash
cd src-tauri
cargo test --locked format_matrix -- --nocapture   # matrix summaries + 84-combination timing
cargo test --locked format_matrix -- --ignored --nocapture   # per-pair calibration rows
```

The backend integration suite (`backend_integration.rs`, 25 tests) is test-only
and drives the real `scan`, `scan_with_limit`, `thumbnail`, and `convert_all`
paths with no Tauri `AppHandle`, window, network, or external tool; every write
goes into a `tempfile::tempdir()`, and committed fixtures are copied rather than
modified. Its batch-isolation test runs a four-item batch (a good PNG,
`truncated.jpg`, `garbage.png`, and `multipage.tiff`) once per output format and
asserts two readable per-file failures, no output file for either failure, and
success for the good and multi-frame files. The same module carries the
mid-batch cancellation test (60 PNGs, flag set from the progress callback at
`completed == 5`), the output-escape test, and the 1,003-item failure-isolation
run.

The corpus integrity suite (`fixture_corpus.rs`, 18 active tests + 1 ignored
updater) is test-only and reads `src-tauri/tests/fixtures/manifest.json`; it
touches no external tool and no network. `src-tauri/tests/fixtures/README.md`
documents the corpus — 47 fixtures (45 decodable plus the two named corrupt
inputs) covering every supported format plus the awkward cases, a manifest that
pins each file's bytes and SHA-256, and the regeneration workflow.

The HEIC seam suite (`heic.rs`, 39 tests) covers the single `heif-rs` adapter:
error classification, contained panics, decode/probe/encode round trips, the
multi-image primary handle, primary-bound `irot`/`imir` detection (auxiliary,
identity, missing `pitm`/`ipma`, and oversized `meta` all defer to EXIF), and
the rule that no other module names the crate.
The trust layer (`codec_artifacts` 18, `source_review` 11, `trust_gate` 8) pins
the committed codec archives and licenses, checks the vendor review and notices,
and asserts the gate wiring in `scripts/ci.sh` and the workflows.

The frontend suite covers `formatBytes`, `targetPixels`, `estimateIndex`, the
estimate key and lifecycle, settings parsing, serialisation, first-run
migration, and durable writes (`src/settings.ts`), the window state
machine and its transitions, the per-format metadata copy, the
`toItem`/`applyOutcome` row mapping, and the plain-language failure translator,
summary, skip fragments, and expiry rule (`src/errors.ts`). The rendered suite
adds the component coverage described above; together that is 153 tests across
6 files.
`npm run build` runs `tsc` + Vite and is the frontend build gate.

Run commands:

```bash
npm test                          # Vitest, 6 files / 153 tests
cd src-tauri && cargo test --locked   # 286 passed, 0 failed, 5 ignored
scripts/ci.sh rust                # cargo fmt --check + cargo test --locked
scripts/ci.sh frontend            # npm test + npm run build
scripts/ci.sh all                 # trust + frontend + rust + release build
```

`scripts/ci.sh frontend|rust|build` runs one gate; `all` runs the sequence in
that order and stops at the first failure. The script dispatches on `$1`, so
`scripts/ci.sh frontend rust` runs only the frontend gate and ignores the extra
word; run the two gates separately when both are wanted. CI delegates to the
same script.

Measured on 2026-11-23, with the matrix in the suite: `scripts/ci.sh rust` took
**44.8 s** against the feature's pre-matrix baseline of **9.96 s**, a ~34.8 s
addition, which was inside feature 02's 5-minute allowance at the time. The
`cargo test --locked format_matrix` filter reports **43.2 s** wall clock, of
which the 84-combination test prints ~19 s with `--nocapture`.

Measured on 2026-11-25, after the hardening feature: `scripts/ci.sh rust` took
**5 m 47 s** (347 s) end to end — `cargo fmt --check` plus the suite — and
`scripts/ci.sh frontend` took **1.5 s** (44 tests in 2 files, then `tsc` +
Vite). The full `cargo test --locked` reports **359.5 s** (223 passed, 5
ignored) on a standalone run and **346.6 s** inside the gate; the suite with
`--skip estimate_is_within` reports **47.6 s** (219 passed, 5 ignored, 4
filtered). The ~312 s delta is the four accuracy tests' independent
ground-truth encodes at every swept configuration — the 36-configuration
capped-photo sweep alone printed 269.0 s — the price of measuring the
estimator instead of trusting it. That is past the 5-minute rust-gate allowance
feature 02 set for the golden matrix, so the allowance no longer describes this
suite; the operative budget remains the CI Rust job's 40-minute timeout, and no
scope cut is proposed.

## Reproducing the manual run

Prerequisites are the local tools already used for manual verification:
`magick`, `exiv2`, `heif-enc`, `heif-info`, `heif-convert`, `hyprctl`, `jq`,
`grim`, `wtype`. The harness never runs in CI, installs nothing, and needs no
network. It asks for roughly 3 GB free under the scratch parent. On Linux the
native picker is the desktop's XDG-portal dialog (D23), so a running portal
backend and `zenity` are also required for M1.

```bash
scripts/manual-check.sh sample            # corpus, sources.sha256, EXPECTED.md
scripts/manual-check.sh launch [path...]  # start, wait for the window, focus
scripts/manual-check.sh shot <name>       # app-window-only PNG into the dated dir
scripts/manual-check.sh close             # terminate the recorded PID
scripts/manual-check.sh cleanup           # restore mode 644, remove the scratch dir
```

The scratch directory defaults to `/tmp/heic-manual` (`MANUAL_DIR`) and must
hold a `.heic-manual` marker before `sample` or `cleanup` will touch it.
Screenshots go to `SHOT_DIR`, defaulting to `docs/verification/<ISO date>/`.

**Keyboard rules.** `launch` focuses the window. Move focus with
`wtype -k Tab` (reverse with `wtype -M shift -k Tab -m shift`); activate
buttons with `wtype -k space`; choose select entries with `wtype -k Home`,
`wtype -k Down`, or a digit key; toggle a checkbox with `wtype -k space`;
Ctrl+Enter is `wtype -M ctrl -k Return -m ctrl`; Escape is `wtype -k Escape`.
Pointer synthesis is not available, so Tab is the supported path. Tab counts
are recorded below because the per-row remove buttons are focusable and sit
between the action buttons and the format buttons.

Steps 2–11 below are the sequence the 2026-11-18 run executed; that run's
observations are in `docs/verification/2026-11-18/OBSERVATIONS.md`. Step 1 (M1)
and step 12 (M12) were executed on 2026-12-04 for feature 06, and their
observations are in `docs/verification/2026-12-04/OBSERVATIONS.md`.

1. **M1 Picker.** `scripts/manual-check.sh launch` (no arguments);
   `wtype -M ctrl -k o -m ctrl`; poll
   `hyprctl clients -j | jq -r '.[] | "\(.title) :: class=\(.class)"'` until a
   new client appears, then record the dialog title and class. On Linux it is
   the desktop's XDG-portal dialog (or the `zenity` fallback); record which one
   appeared. With the dialog focused, press Escape **on the physical keyboard**:
   on 2026-12-04 a synthetic `wtype -k Escape` (and Tab/Down) did not reach the
   GTK portal dialog — a virtual-keyboard injection limitation, not the app
   swallowing the key — so a synthetic key is valid only after focusing the
   dialog client by address (`hyprctl dispatch focuswindow address:<dialog>`).
   Confirm the dialog client is gone, the `HEIC Image Converter` window is still
   listed, `scripts/manual-check.sh focus` still finds it, and the PID in
   `<scratch>/app.pid` is unchanged. No screenshot via `shot`: the dialog is a
   separate window and `shot` captures only the app; use `grim -g` if the dialog
   itself is wanted. `scripts/manual-check.sh close`. 2026-12-04: title
   `Choose images`, class
   `xdg-desktop-portal-gtk`; physical Escape closed it; app PID 17543 unchanged —
   `docs/verification/2026-12-04/OBSERVATIONS.md` §M1.
2. **M2 Drag-and-drop (requires the PM).** The PM dragged
   `/tmp/heic-manual/ui` from the file manager into the focused window; five
   rows appeared. Record the names and dimensions (1600×1200, 1200×1600,
   900×600, 6000×4000, 900×600); `scripts/manual-check.sh shot M2-drag`.
3. **M3 PNG note.** From an unfocused window, `Tab` 9 times — 1 `Add images`,
   2 `Add folder`, 3 `Clear`, 4–8 the five row remove buttons, 9 `PNG` — then
   `wtype -k space`. Record the exact note text and the repainted format hint;
   `scripts/manual-check.sh shot M3-quality-note`.
4. **M4 Settings persistence.** From `PNG` (Tab 9), `Tab` 3 more times to the
   `Resize` select (Tab 12; the quality grid is absent under PNG), then
   `wtype -k Down` three times (`Keep original size` → 4096 → 2560 → 1920).
   `scripts/manual-check.sh close`; `scripts/manual-check.sh launch
   /tmp/heic-manual/ui`; confirm `PNG` is still pressed and the select shows
   `Longest edge 1920 px`; `scripts/manual-check.sh shot M4-settings`;
   `scripts/manual-check.sh close`.
5. **M5 Queue conversion.** `scripts/manual-check.sh launch
   /tmp/heic-manual/ui` (PNG and 1920 persisted from M4);
   `wtype -M ctrl -k Return -m ctrl`; wait for the summary;
   `scripts/manual-check.sh shot M5-results`. Check each output with
   `magick identify` and the four corners with
   `magick identify -format '%[pixel:p{4,4}] %[pixel:p{W-5,4}] %[pixel:p{4,H-5}] %[pixel:p{W-5,H-5}]'`
   in TL / TR / BL / BR order.
6. **M6 Reveal.** From the completed run, `Tab` once to `Show results` (the
   results banner precedes the file list in the DOM), `wtype -k space`; record
   `hyprctl clients -j | jq -r '.[].class' | sort -u` and the file-manager
   class; close the file manager (`hyprctl dispatch "hl.dsp.window.close()"` on
   Hyprland 0.56.2); `scripts/manual-check.sh close`.
7. **M7 Corrupt and permission-denied.** `scripts/manual-check.sh launch
   /tmp/heic-manual/edge`; `wtype -M ctrl -k Return -m ctrl`; record both
   error strings verbatim and the zero-output count
   (`find /tmp/heic-manual/edge -name '*.png' ! -name 'garbage.png' ! -name 'denied.png' | wc -l`);
   `scripts/manual-check.sh shot M7-errors`; `scripts/manual-check.sh close`.
8. **M8 HEIC output.** `scripts/manual-check.sh launch
   /tmp/heic-manual/heic/source.png`; with one queue row, `Tab` 7 times — 1
   `Add images`, 2 `Add folder`, 3 `Clear`, 4 the row remove button, 5 `PNG`,
   6 `JPEG`, 7 `HEIC` — then `wtype -k space`; `wtype -M ctrl -k Return -m
   ctrl`; record `heif-info` fields, `heif-convert` exit status and decoded
   dimensions, and both tool versions; `scripts/manual-check.sh close`.
9. **M9 Estimate accuracy.** `scripts/manual-check.sh launch
   /tmp/heic-manual/estimate`; with seven queue rows, `Tab` 12 times to `JPEG`
   — 1–3 the action buttons, 4–10 the seven row remove buttons, 11 `PNG`,
   12 `JPEG` — then `wtype -k space`; `Tab` 6 more times to the `Resize` select
   (13 `HEIC`, 14–17 the four quality buttons, 18 `Resize`); `wtype -k Home`
   for `Keep original size`; wait for the 450 ms debounce and the sample;
   `scripts/manual-check.sh shot M9-estimate`; `wtype -M ctrl -k Return -m
   ctrl`; record the seven output lengths and compute
   `deviation = |estimated − actual| / actual × 100`.
10. **M10 Cancellation.** `scripts/manual-check.sh launch
    /tmp/heic-manual/batch-cancel`; with 120 queue rows, `Tab` 124 times to
    `PNG` — 1–3 the action buttons, 4–123 the 120 row remove buttons, 124
    `PNG` — then `wtype -k space`; `wtype -M ctrl -k Return -m ctrl`; poll
    until at least five outputs exist on disk, then `wtype -k Escape`; record
    the banner counts and the output count; `scripts/manual-check.sh shot
    M10-cancel`; `cd "$MANUAL_DIR" && sha256sum -c sources.sha256`;
    `scripts/manual-check.sh close`.
11. **M11 Large batch.** `scripts/manual-check.sh launch /tmp/heic-manual/batch`
    (PNG and `Keep original size` persisted from M10); time `wtype -M ctrl -k
    Return -m ctrl` until the summary; record the duration, that 120 outputs
    exist (`img-*.png` + `big-*.png`), sampled dimensions from `magick
    identify`, and `sha256sum -c` again; `scripts/manual-check.sh close`.
12. **M12 Single instance.** `scripts/manual-check.sh launch
    /tmp/heic-manual/ui/portrait.jpg` (one row; record the single window and
    PID). Run `scripts/manual-check.sh second /tmp/heic-manual/ui/alpha.png`
    (absolute path); record the exit time (before the 10 s timeout), one window
    with the same PID, the active window read before `second` focuses it, and
    two adopted rows. Still idle, from `$MANUAL_DIR` run
    `scripts/manual-check.sh second ui/big.png`; record the same one-window /
    same-PID / active-window facts and three rows. Start a conversion
    (Ctrl+Enter; use `$MANUAL_DIR/batch` if the three `ui` rows finish too
    fast) and, before it ends, run
    `scripts/manual-check.sh second ui/nested/photo.png`; record that it still
    exits in time with one window and the same PID, that the toast reads exactly
    `Let the current conversion finish first.`, and that the row count did not
    grow (no `photo.png` row). Let the conversion finish, close, and
    `cd "$MANUAL_DIR" && sha256sum -c sources.sha256`. 2026-12-04: second
    launches exited in 68/47/50/102 ms with one window and PID 11861 each time;
    the queue went 1 → 2 → 3 → 123 images; the busy toast and disabled controls
    were observed; 254/254 hashed sources were OK —
    `docs/verification/2026-12-04/OBSERVATIONS.md` §M12.

Each run's evidence belongs in `docs/verification/<run-date>/`: the written
observations in `OBSERVATIONS.md` and exactly the seven screenshots above, all
app-window-only. The 2026-11-18 record is `docs/verification/2026-11-18/`; the
2026-12-04 feature-06 record is `docs/verification/2026-12-04/` (seven PNGs: the
portal dialog plus six M12 states).

## Findings from this run

Every item below was observed on 2026-11-18 unless the item says otherwise, and
is recorded with its disposition. The owning stage is named for each; items 1,
2, 3, and 5 are fixed — item 1 was confirmed manually on 2026-12-04 — and item
4 stands as observed.

1. **FIXED (feature 06, D23) — the picker dialog ignored Escape sent to the
   app.** The 2026-11-18 observation: `wtype -k Escape`
   did not dismiss `Choose images`; `hyprctl clients
   -j` still listed the dialog afterwards, and it disappeared only when the app
   was closed (pid gone in 112 ms). The dialog was a separate client whose
   class is `heic-image-converter`, not a GTK dialog class, so the keystroke
   went to the app surface instead of the dialog. The Linux picker is now the
   desktop's XDG-portal dialog (`tauri-plugin-dialog` built with
   `xdg-portal`), which owns focus and Escape like every other portal picker.
   The 2026-12-04 manual confirmation: the dialog was titled `Choose images`,
   class `xdg-desktop-portal-gtk` (not the `zenity` fallback); a physical
   Escape closed it, the app stayed running, and the app PID 17543 was
   unchanged. Synthetic `wtype -k Escape` did not reach the GTK portal dialog —
   a virtual-keyboard injection limitation, not the app swallowing the key — so
   the pass rests on the physical key.
   Evidence: OBSERVATIONS.md §M1 (2026-12-04) and §M1 (2026-11-18, historical).
   Owning stage: 03.

2. **FIXED — cancellation leaves a contiguous prefix, not a scattered set.**
   M10's banner reported 15 images written and 15 `shot-*.png` files existed, but
   the completed set was `shot-001..004`, `shot-061..063`, `shot-091..094`,
   `shot-106..109` — the membership followed bounded worker scheduling, not queue
   order. Encoding
   is still parallel, but writes now pass an ordered `CommitGate`, so a cancelled
   batch keeps a contiguous prefix of processed files (written or failed), marks
   the rest cancelled, discards encodings that had not written, and leaves no
   partial file; the reported count and the folder agree. Asserted by
   `backend_integration::cancelled_batch_leaves_a_contiguous_prefix_and_matching_files`.
   The M10 observation above is obsolete. Feature 06 records the at-scale
   cancellation latency. Evidence: OBSERVATIONS.md §M10. Owning stage: 02
   (closed by feature 04).

3. **FIXED — the 120-file duration is retired as the large-batch number.**
   M11's 2.05 s for 120 files stays a real measurement of that run, but it wrote
   1.0 GB to `/tmp` (a 16 GiB tmpfs on this machine) with warm caches and PNG on
   four workers, so it was never a cold-cache or disk-throughput result and is no
   longer quoted as the large-batch evidence. The 2026-11-25 enforced run
   measured 1,000 files / 5,556.4 MiB on btrfs from a source cache measured cold
   at scan start and again at conversion start (0.00% sampled resident in all
   four readings) at **193.1 s** wall, 581.4 MiB peak, with 200 files at 37.0 s
   — inside the 60 s / 300 s / 1 GiB bar. Method, per-phase tables, and the
   manual cancellation and scroll checks are in
   `docs/verification/2026-11-25/SCALE.md` (the 2026-11-24 transcript is kept as
   the pre-hardening record); reproduce with
   `scripts/scale-check.sh`. Evidence: OBSERVATIONS.md §M5, §M11 (historical);
   `SCALE.md` (current). Owning stage: 02 (closed by feature 06).

4. **The estimate was accurate on a homogeneous batch only.** M9 estimated
   3.2 MB against an actual 3,293,212 bytes (3.141 MiB), a 1.89 % → 2 %
   deviation, far inside the 30 % threshold. The seven plasma sources share one
   renderer and similar entropy (actual sizes 461,850–475,825 bytes), so this
   does not measure accuracy on a heterogeneous real-photo mix. This replaces
   the earlier informal "estimated 398 KB, actual 398 KB" demo. Evidence:
   OBSERVATIONS.md §M9. Owning stage: 02.

5. **FIXED (feature 05, D29) — the production CSP carried the Vite dev
   origins.** The observation: `src-tauri/tauri.conf.json` shipped
   `connect-src 'self' ipc: http://ipc.localhost ws://localhost:1420
   http://localhost:1420`. The two `localhost:1420` entries existed for Vite
   HMR in development, so the README's "only permits its own assets" sentence
   and the framing of those entries as dev-only were both incorrect for the
   built app. The policy is now split: the shipped `csp` is the five-directive
   production policy and names neither origin, while `devCsp` keeps the old
   string — `http://localhost:1420` and `ws://localhost:1420` included — for
   `tauri dev`. `src-tauri/src/production_csp.rs` pins both strings and
   `scripts/appimage/check.sh` counts them in the packaged executable.
   Separately, "no network at runtime" is a code-inspection claim: the
   application code and its normal dependency graph contain no HTTP client;
   `ureq` appears only as a build-dependency of `heif-rs` (it fetches codec
   binaries at build time), and `reqwest` appears only in Tauri's cross-target
   graph, not in the Linux build. No runtime capture has been performed.
   (superseded 2026-12-08 — see the No-network proof in docs/BUILD.md)
   Evidence: `src-tauri/tauri.conf.json`, `src-tauri/src/production_csp.rs`,
   `scripts/appimage/check.sh`, `cargo tree -i ureq`,
   `cargo tree --target all -i reqwest`, and this run's build record. Owning
   stage: 04 (closed by feature 05). Feature 06 delivered the IT one-pager,
   `IT-ONE-PAGER.md`, bundled inside the artifact at
   `/usr/share/doc/heic-image-converter/IT-ONE-PAGER.md`.

6. **"HEIC output is standard-compliant" is narrower than the words imply.**
   M8 validated one file with one external decoder: `heif-info` read it as
   1200×900, YCbCr 4:2:0, 8-bit, and `heif-convert` 1.23.6 exited 0 and wrote a
   1200×900 PNG. That is compatibility evidence, not a conformance suite, and
   the row now states the scope. The earlier Manual-only wording ("decoded our
   HEIC to PNG at correct dimensions") overstated what had been checked; the
   round-trip test now carries the automated half. Evidence: OBSERVATIONS.md
   §M8. Owning stage: 02 (moved from stage 01 when it was re-scoped to the
   trust work).

7. **"HEIC batch uses fewer workers" was mislabelled as automated.** No test
   exercises the HEIC branch of the pool-sizing formula; the previous matrix
   called it Auto (by inspection), which is self-contradictory. The row is now
   By inspection, with the formula named. Feature 06 measured the JPEG pool
   (4 workers on 8 CPUs) and left the HEIC branch unmeasured, so the row says
   so. Evidence: `src-tauri/src/convert.rs::convert_all`,
   `docs/verification/2026-11-25/SCALE.md`. Owning stage: 02.

8. **Smaller corrected observations.**
   - Reveal reuses the running file manager: `org.gnome.Nautilus` was already
     open before activation; "Show results" retitled its existing window to
     `ui` and launched no new process, so the earlier "Nautilus launched via
     'Show results'" wording is wrong. Evidence: OBSERVATIONS.md §M6. Owning
     stage: 03.
   - HEIC output through the UI was validated on one file this run (M8), not
     the six the previous matrix mentioned. Owning stage: 02 (moved from stage
     01 when it was re-scoped).
   - The matrix now cites only the fixtures and unit tests that exist in the
     executed suite; the previous scan/thumbnail rows are outside this
     26-row set and their tests remain listed under Automated tests.
     Owning stage: 00 (documentation of this pass).
   - `README.md` still says "This app never opens a socket" in "Why this
     exists". That is the same unverified runtime-network claim that was
     removed from the Privacy section, but Spec E scoped this pass to the
     Privacy sentence and forbade touching the rest of the file, so it was
     left in place rather than silently edited. It must be either backed by the
     runtime capture or softened when that work lands. Softened on 2026-11-20
     to "nothing is ever sent anywhere"; the runtime capture still belongs to
     stage 04.
   - Spec E asked the Install section to state that no release has been
     published "(the repository has no remote)". That parenthetical is false:
     `git remote -v` shows `origin` on GitHub. The verifiable part is stated
     instead — no tags, no published releases, and the tag-triggered release
     workflow has never been exercised end to end. The false parenthetical was
     not written. Owning stage: 00 (accuracy of this pass).

9. **Environment note, not a product defect.** On Hyprland 0.56.2,
   `hyprctl dispatch closewindow` is rejected and the Lua form
   `hyprctl dispatch "hl.dsp.window.close()"` works. This affects anyone
   driving the window by hand, not the app or the harness (which signals the
   app's PID). Evidence: OBSERVATIONS.md §M6. Owning stage: 00
   (harness/protocol); no product owner — `scripts/manual-check.sh` and these
   reproducing instructions are stage-00 artifacts, and stage 04 inherits the
   protocol.

10. **The suite and build timings were warm-cache.** The run block's 122.2 s is
    a single warm-cache run: the Rust test binaries were already compiled
    (`Finished test profile ... in 0.13 s`), so the 0.7 s Rust test stage is
    execution time, not a cold compile, and the release dependencies were warm
    for the same reason. No cold-cache timing on a fresh clone was measured;
    stage 00's CI gate (feature 04) runs the same gates on a fresh checkout, but
    this run did not time one. Evidence: OBSERVATIONS.md "Caveat on the fast
    Rust stage". Owning stage: 02 (performance measurement; the 200- and
    1,000-image work and any memory ceiling are stage 02's).
