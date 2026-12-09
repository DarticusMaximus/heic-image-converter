# Architecture

> Status: as-built description of the prototype. This is *review input* for an
> SSC adoption pass, not an SSC artifact. Claims here were checked against the
> code and the notes in `BEHAVIOR.md`; anything not actually exercised is
> marked as such there.

## Snapshot

| | |
|---|---|
| Product name | HEIC Image Converter |
| Version | 0.1.0 (implementation commit `3077fb1`) |
| Bundle identifier | `io.darticus.heicconverter` |
| License | GPL-3.0-or-later (forced by bundled x265) |
| Shell | Tauri v2 (2.12.6) |
| Frontend | React 19.3.1 + TypeScript 6.0.3 + Vite 8.3.8 |
| Backend | Rust 2024 edition |
| Image decode | `image` 0.25.10 (JPEG/PNG/WebP/TIFF/BMP/GIF) and `heif-rs` 26.10.3 (HEIC/HEIF, exact pin, vendored and patched) |
| Codec payload | statically linked libheif 1.23.6 + libde265 + x265, pinned by a committed manifest and checksum-verified before extraction |
| Test count | Whatever `cargo test` (in `src-tauri`) and `npm test` report; this table does not restate a total that would drift |
| Source size | ~34,200 lines (26,564 Rust in `src-tauri/src`, 6,422 TypeScript in `src/` including 711 in `App.tsx`, 1,194 CSS) |

## Shape

```
┌──────────────────────────────────────────────────────────────────┐
│ WebView (React 19)                                               │
│  machine.ts         reducer: state, phases, transitions           │
│  App.tsx            wiring: effects, handlers, keyboard           │
│  components/        DropZone, FileList, SettingsRail, Summary     │
│  api.ts             typed wrappers over Tauri invoke/listen       │
└───────────────┬──────────────────────────────────────────────────┘
                │ invoke()                         ▲ events
                ▼                                  │ convert-progress,
┌──────────────────────────────────────────────────┴──────────────┐
│ Tauri commands (src-tauri/src/lib.rs)                            │
│  scan_paths, load_thumbnail, estimate_size, convert_files,       │
│  cancel_conversion, reveal_path, startup_paths,                  │
│  take_pending_paths, load_settings_file, save_settings_file      │
│  single-instance is a signal; the window drains the paths        │
└───┬───────────────┬───────────────┬──────────────────────────────┘
    │               │               │
    ▼               ▼               ▼
 scan.rs         decode.rs       convert.rs          estimate.rs
 walk + probe    HEIC / image    resize + encode     sample encode
 + thumbnails    + EXIF orient   + path planning     + extrapolation
                      │               │
                      ▼               ▼
             heic.rs (decode,     formats.rs (settings,
             dimensions, encode,  quality → heic preset)
             test-only probe)
```

Every HEIC call — decode, dimension probe, encode, the test-only header probe
— goes through `heic.rs`. It is the only module that names the HEIC crate.

Everything runs in one process. There is no sidecar, no helper binary, no
network call at runtime. A second launch is handed to the running process by
the single-instance plugin and exits before Tauri setup.

## Rust modules

### `src-tauri/src/lib.rs` (231 lines)

Owns the Tauri builder, plugins, and command surface.

- `ConversionState { running: Arc<AtomicBool>, cancel: Arc<AtomicBool> }` is
  managed state. `running` is acquired with `compare_exchange` so a second
  conversion invocation returns an error instead of interleaving.
- `EstimateState { generation: Arc<AtomicU64> }` is managed state for the
  estimator's cooperative cancellation. Each `estimate_size` invocation claims
  the next generation and passes a check into `estimate::estimate_with`; a
  newer request bumps the cell, so the older walk stops before its next sample
  encode. The command still returns the ordinary result, which the frontend
  drops by input key — the IPC contract is unchanged.
- Heavy commands (`scan_paths`, `load_thumbnail`, `estimate_size`,
  `convert_files`) are `async` and push blocking work onto
  `tauri::async_runtime::spawn_blocking`.
- `startup_paths()` keeps the first process's own command-line paths and now
  resolves them through `single_instance::paths_from_args` against
  `std::env::current_dir()`, so a relative first-launch argument works too.
- `take_pending_paths()` drains the two-launch buffer exactly once.
- `reveal_path()` uses the opener plugin: a directory is opened, a file is
  revealed in the file manager.
- Plugins, in registration order: `tauri_plugin_single_instance` (first, so a
  second process is stopped before the rest of setup), `tauri_plugin_opener`,
  `tauri_plugin_dialog`.
- Managed state also includes `single_instance::PendingPaths::default()`.

### `src-tauri/src/single_instance.rs` (242 lines)

Path intake and window activation for the one-process rule. The plugin itself
(`tauri-plugin-single-instance` 2.5.5) uses DBus on Linux, a named mutex on
Windows, and a Unix socket on macOS; this module owns everything around it that
the app can test.

- `SINGLE_INSTANCE_EVENT = "single-instance"` is a **signal only**. The event
  carries no paths, so a second launch that lands before the webview has
  registered its listener is not lost.
- `paths_from_args(args, base)` drops any arg starting with `-`, joins a
  relative arg with `base` (an absolute arg wins in `Path::join`), keeps the
  result only when it exists, and returns it in order as a lossy string. The
  base is the *launching* process's cwd, so a second launch from another
  directory with `ui/photo.heic` resolves correctly.
- `PendingPaths(Mutex<Vec<String>>)` buffers second-launch paths until the
  frontend drains them. `push` skips a path already buffered and recovers a
  poisoned mutex with `into_inner` rather than panicking; `take` drains the
  whole vector with `std::mem::take`. `push_pending` / `take_pending` are the
  `AppHandle` wrappers the plugin callback and the command call, which keeps
  the buffer unit-testable without a Tauri runtime.
- `activate_main_window` looks up the `main` webview window and calls `show()`,
  `unminimize()`, `set_focus()` in that order. Every error is discarded: a
  compositor may refuse focus, and that must not abort the handoff.

The plugin callback filters `argv` against the second process's `cwd`, buffers
non-empty results, activates the window, and emits the signal. Registration
happens first on the builder (`.plugin(tauri_plugin_single_instance::init(…))`
before the opener and dialog plugins) because plugins run in registration order
and a second process must be stopped before the rest of setup runs.

### `src-tauri/src/formats.rs` (242 lines)

The settings vocabulary and the friendly-to-codec mapping.

| Setting | Values |
|---|---|
| output format | `png`, `jpeg`, `heic` |
| quality | `smallest`, `balanced`, `high`, `maximum` |
| max dimension | `null` (original) or ≥ 16 px, UI offers 4096/2560/1920/1280/1080 |
| output dir | `null` (next to source) or absolute path |
| overwrite | boolean (default false) |

| Quality | JPEG q | HEIC q | x265 preset |
|---|---|---|---|
| Smallest | 60 | 30 | fast |
| Balanced | 78 | 50 | fast |
| High | 88 | 68 | medium |
| Maximum | 95 | 82 | slow |

HEIC is always 4:2:0, 8-bit output, RGB (alpha flattened onto white). The HEIC
preset column comes from `Quality::heic_preset()`, which returns the seam's
`Preset` type. PNG ignores quality entirely (lossless).
`ConvertSettings::sanitized()` clamps `max_dimension < 16` to `None` and trims
empty output paths.

### `src-tauri/src/settings.rs` (292 lines)

Durable settings bytes, and nothing else.

- `settings_path(app)` joins Tauri's `app_config_dir()` with `settings.json`;
  that directory is the platform config directory plus the bundle identifier
  `io.darticus.heicconverter`, never the product name.
- `read_settings(path)` returns the file text, or `None` when it does not exist
  yet; any other I/O error is returned to the caller.
- `write_settings(path, contents)` creates the parent directory, writes a
  per-process `.tmp` sibling, then renames it over the target, so a reader sees
  the old document or the whole new one. A failed rename removes the temp.

JSON semantics — parsing, validation, defaults, serialisation, and the
legacy-key migration — live in `src/settings.ts`. Rust only moves text.

### `src-tauri/src/scan.rs` (216 lines)

Input expansion and list metadata.

- Accepts a mix of files and directories. Directories are walked with
  `walkdir`, symlinks not followed, entries sorted by file name.
- Supported input extensions: `heic/heif/hif`, `jpg/jpeg/jpe/jfif`, `png`,
  `webp`, `tif/tiff`, `bmp`, `gif` (case-insensitive).
- Hidden files/dirs (leading `.`), `Thumbs.db`, and `desktop.ini` are skipped.
  The *root* of a dropped folder is exempt (dropping `~/.photos` works).
- `MAX_FILES = 20_000`; exceeding it stops the scan and sets `truncated`.
  `scan` delegates to `scan_with_limit(paths, max_files)`, so tests can prove
  truncation without creating 20,000 files.
- Each accepted file records its canonical path, size, dimensions, plus the
  dropped folder (`root`) and the path relative to it (`relative`). Paths are
  deduplicated by canonical path.
- Dimensions are probed in parallel with Rayon through `decode::dimensions`.
  For HEIC that calls `heic::dimensions`, which has to read the file because
  the wrapper drains the reader, but skips the pixel decode; other formats read
  headers only.
- `thumbnail(path, max=128)` decodes, downscales (never upscales),
  composites alpha onto white, and returns a `data:image/jpeg;base64,...` at
  quality 74. Downscaling uses the triangle filter.

Skipped files are returned with a reason only for explicitly dropped paths.
Unsupported files discovered *inside* a folder are ignored silently.

### `src-tauri/src/decode.rs` (571 lines)

- HEIC: `heic::decode` → `DynamicImage`, with its size probe served by
  `heic::dimensions`. libheif applies container transformations (`irot`/`imir`),
  which is verified by committed fixtures.
- Everything else: `image::ImageReader::with_guessed_format().decode()`.
- For a HEIC input the primary item's container transform wins: `load` applies
  the EXIF orientation only when `heic::has_container_transform` reports no
  non-identity `irot`/`imir` on the primary, and every non-HEIC image still gets
  EXIF orientation applied unconditionally (2–8, including the mirrored cases).
  The EXIF item is not even parsed for a transformed HEIC, so no file is ever
  double-rotated.
- `has_container_transform` is a seek-based ISO-BMFF walk in the seam: it reads
  `pitm` for the primary item id, `iprp` → `ipco` for the property list, `ipma`
  for the item-to-property associations, and the one-byte `irot`/`imir` payload.
  A transform counts only when it is associated with the primary and changes the
  geometry: `irot` angle 0 is the identity and `imir` always mirrors. It skips
  `mdat`, caps `meta` at 1 MiB, and answers `false` on anything it cannot parse,
  so an auxiliary item's transform, an identity rotation, or an unreadable
  association table hands the file back to EXIF. The remaining exposure is the
  reverse of the old one — a parseable-by-libheif container whose `meta` the walk
  cannot read could be double-rotated — and is named in `BEHAVIOR.md`.
- `dimensions()` reports post-rotation sizes for both paths so the list matches
  what conversion will produce; for HEIC the seam's post-container-transform
  size is swapped only when the primary has no transform and the EXIF tag is
  5..=8.
- `flatten_to_rgb()` alpha-composites onto white for JPEG/HEIC output.

### `src-tauri/src/metadata.rs`

The metadata policy in code. `KeptMetadata { exif, icc }` holds the two blocks
the encoder may attach; `extract(path, kind)` builds them best-effort, so an
unreadable file, absent EXIF, or a writer failure yields `None` for that
component and never fails a conversion.

- **EXIF.** The block is a bare TIFF block (`II*\0`/`MM\0*`) written by
  `exif::experimental::Writer` from a local field list. It selects
  `DateTimeOriginal` + `OffsetTimeOriginal`, else `DateTimeDigitized` +
  `OffsetTimeDigitized`, and never falls back to `DateTime`. Values are
  validated on their raw ASCII bytes: a date must be exactly
  `YYYY:MM:DD HH:MM:SS`, an offset `±HH:MM`; anything else is dropped with no
  error. No GPS field and no `Orientation` is pushed.
- **ICC.** The source profile comes from `heic::color_profile` for HEIC and from
  the `image` decoder's `icc_profile()` otherwise.
- **Attach.** `convert::encode` attaches both through
  `ImageEncoder::set_exif_metadata` / `set_icc_profile` for PNG and JPEG; HEIC
  output ignores them.

The matrix gate `outputs_carry_exactly_the_kept_metadata` parses every output
back and requires exactly the kept date (+ offset), no GPS IFD and no
`Orientation`, and a byte-equal profile where the source recorded one, so the
policy is enforced rather than assumed.

### `src-tauri/src/convert.rs` (2,584 lines)

The pipeline and the only place files are written.

1. Plan every target first, sequentially, reserving names in a `HashSet`
   (`plan_targets`), so parallel workers can never race for a file name. Both
   the reserved set and the `SourceSet` hold `path_key` values — the path with
   Unicode simple case folding applied over every component — so `A.PNG` and
   `a.png` cannot both plan on a case-insensitive filesystem. The planner treats
   every queued item's source as taken:
   `plan_targets` builds one batch-wide `SourceSet` from the raw and
   canonicalized source paths and passes it to `unique_path`, whose single
   `available` check rejects a candidate for the base name, every numbered
   suffix, and the `overwrite` shortcut alike. A target can therefore never be
   the source of the item being converted or of any other item in the batch.
   Planning yields `Option<PathBuf>` per item: `unique_path` tries `name (1)`
   through `name (10_000)` (`MAX_COLLISION_SUFFIX`) and then gives up, which
   becomes the per-file error `could not find a free output name`. There is no
   fallback past the loop, so planning can never hand back a source as a target.
2. Encode in parallel on a Rayon pool: `worker_count(format, cores)` is the one
   implementation of the pool width — `clamp(cores/6, 1, 3)` workers for HEIC
   (x265 is already multithreaded), `clamp(cores/2, 1, 6)` otherwise — and
   `convert_all` calls it. The scale driver's pinning test compares against the
   same function instead of a copied table. One task per worker slot
   claims indices from a shared cursor, so at most one encoded buffer exists per
   worker.
3. Per file, inside `catch_unwind`: validate `relative` (absolute, `RootDir`,
   `Prefix`, or a `ParentDir` component is refused), compute the source kind and
   extract the kept metadata once (`metadata::extract`, best-effort) → decode →
   optional Lanczos3 resize of the longest edge → encode with the metadata
   setters. Nothing is written here and no
   directory is created, so an item that never gets its turn leaves nothing on
   disk. A decoder panic becomes a per-file error rather than a dead worker.
   Both containment boundaries — `prepare` and `commit` — run through one
   `contain_panic(stage, path, …)` helper. On a panic it emits exactly one line
   to the seam's stderr sink carrying the cause (downcast from `&str`/`String`,
   or `<non-string panic payload>`), the stage, the item path, and the boundary's
   source location; the UI-visible error stays exactly
   `internal error while converting this file`.
4. Wait for its turn at a per-batch `CommitGate`, which holds the next index and
   a permanent `sealed` flag in a `Mutex` and wakes waiters through a `Condvar`.
   The cancel flag is set from another thread and cannot wake a condvar, so a
   blocked waiter re-checks it every 50 ms (`CANCEL_POLL_INTERVAL`). Every lock
   recovery is `unwrap_or_else(PoisonError::into_inner)`, so one panicking worker
   cannot poison the gate for the rest of the batch. `Turn::Write` creates the
   parent directories, commits through `write_atomic`, emits this item's progress
   event, then advances the gate; `Turn::Sealed` discards the encoded bytes and
   reports the item cancelled. An `AdvanceOnDrop` guard advances the index even if
   the write or the event panics, so `next` can never park.
5. Emitting before advancing is what makes prefix events arrive in queue order:
   index `i + 1` cannot pass the gate until index `i` has emitted. A per-file
   failure writes nothing but still takes its turn and advances, so failures stay
   inside the processed prefix; only cancellation truncates it. Cancelling seals
   the gate permanently, and later indices are reported cancelled without writing
   — which is what makes a cancelled batch a contiguous prefix of written-or-
   failed files with nothing partial on disk.

Writing is atomic against cancellation, not against power loss. `write_atomic`
creates a sibling temp file `.hic-<pid>-<seq>.part` with `create_new` (the
leading dot keeps a stray temp invisible to `scan.rs`), writes and flushes it,
then publishes:

- **`overwrite` on**: `std::fs::rename` replaces the target.
- **`overwrite` off**: `std::fs::hard_link(temp, target)` followed by
  `remove_file(temp)`. `link(2)` fails with `EEXIST` when the destination
  exists, so a file that appears at the target during the write window
  survives byte-identical and the item errors with
  `could not write file: <name> already exists`. With hard links available the
  publish never uses a replace-rename; the fallback below is the one documented
  exception. A fast `taken_on_disk` probe runs first
  for the friendlier error; it is not the only guard. If the link succeeds and
  the unlink fails, the error is reported and the published target is left in
  place. Where hard links are unavailable — `ErrorKind::Unsupported` or
  `PermissionDenied`, e.g. some Windows and network filesystems — the publish
  falls back to an existence check plus `rename`; that path is best-effort and
  its residual risk is named in `BEHAVIOR.md`.
- Any failure removes the temp through a drop guard, and a failed publish
  leaves `target` untouched. There is no `sync_all`, so crash durability is
  unchanged from the old rename.

The write-site existence guard uses the same `path_key` fold as the planner, so
a case-only sibling is refused there too. A target that is any queued item's
source is refused (`refusing to overwrite the source image`): the guard covers
the whole batch, not just the item being converted.

Encoders:

- PNG: `image` PNG encoder, always normalized to 8-bit (`to_eight_bit`), alpha
  preserved, grayscale preserved; the kept date goes into `eXIf` and the profile
  into `iCCP` through the encoder's metadata setters.
- JPEG: `JpegEncoder::new_with_quality`, RGB8 after flattening; the kept date
  goes into APP1 `Exif` and the profile into APP2 `ICC_PROFILE` through the same
  setters.
- HEIC: `heic::encode` after alpha is flattened onto white; the seam owns the
  quality/preset mapping, 4:2:0 chroma, and 8-bit output. It ignores
  `KeptMetadata`: HEIC output carries neither date nor profile.

**Test-only instrumentation.** `#[cfg(test)] pub(crate) mod metrics` holds
`PREPARE_NANOS`, `GATE_NANOS`, and `COMMIT_NANOS` (`AtomicU64`), `ITEMS`
(`AtomicUsize`), and `reset()`/`snapshot()`. `convert_all` resets them and adds
one elapsed span per item around prepare (validate + decode + resize + encode),
the ordered `CommitGate` wait, and commit (parent dirs + atomic write + publish,
i.e. the rename or the link+unlink).
Every hook sits inside a `#[cfg(test)]` block, so the release binary carries
neither the statics nor the `Instant` calls; `cargo build --release --locked`
is the proof. The counters are process-global, which is why the measurement
driver runs as the only test in its process.

### `src-tauri/src/heic.rs` (1,546 lines)

The single adapter between this product and the HEIC crate. It is the only file
under `src-tauri/src/` allowed to name the crate; `decode.rs`, `scan.rs`,
`convert.rs`, `formats.rs`, and the test-only fixture corpus all call the seam
instead. A test in this module walks the source tree and fails if another
module reaches for `heif::` or imports with `use heif`.

Contract:

- `Preset { Fast, Medium, Slow }` — our vocabulary for the codec's speed/size
  tradeoff. `formats::Quality::heic_preset()` produces it and `encode` maps it
  onto the crate's enum, so no caller names the crate's preset.
- `decode(path)` — decodes the primary image to a `DynamicImage`. Only the
  primary image is decoded; auxiliary images (burst frames, thumbnails, depth
  maps) are ignored. libheif applies container rotation (`irot`/`imir`), and
  the seam never applies EXIF orientation; `decode.rs` consults
  `has_container_transform` before it decides whether to.
- `has_container_transform(path)` — the seek-based `meta` → `iprp` → `ipco`
  walk described under `decode.rs`; the authority for whether EXIF may be
  applied on a HEIC.
- `dimensions(path)` — reads the header only. The wrapper drains the reader, so
  this costs one file read but no pixel decode. `scan.rs` probes every file
  through `decode::dimensions`, which lands here for HEIC.
- `encode(image, quality, preset)` — HEIC bytes at 4:2:0, 8-bit, non-lossless,
  with the quality value and preset the caller passes.
- `#[cfg(test)] probe(path)`, `ProbeInfo`, `BitDepth` — header facts for the
  fixture corpus: dimensions plus the source depth (8, 10, or 12). Test-gated,
  so a release build carries none of it.

Failure taxonomy — `HeicError` and when each variant is raised:

| Variant | Raised when |
|---|---|
| `CorruptContainer` | the container cannot be read or has no primary image handle |
| `Decode` | the container parsed but pixel decoding failed |
| `EncoderUnavailable` | libheif could not initialise an HEVC encoder |
| `Encode` | any other encode failure |
| `Panic { stage }` | a panic escaped the decoder (`"decoder"`) or encoder (`"encoder"`) |
| `Io` | the file could not be read |

`EncoderUnavailable` is decided by matching the crate's rendered
`HeifError::EncoderInit` prefix (`encoder initialization failed`), so the
classification is deliberately coupled to that message. A reworded dependency
silently widens it to `Encode`, which a unit test catches on the bump.

Panic containment lives here too: every entry point runs its work through a
private `guard(stage, f)` built on `catch_unwind`, so an escaped libheif panic
becomes `HeicError::Panic` instead of unwinding through a Rayon worker. The
guard also downcasts the panic payload and emits one line carrying the cause
and its source location, so support can see why a file was rejected; the
returned error still renders as before.
`convert::convert_all` keeps its own `catch_unwind` as the backstop for
non-HEIC decode panics and for writes, and reports through `contain_panic`
(the one-line diagnostic described under `convert.rs`). `HeicError` never
leaves the Rust core:
`decode.rs` renders it with `Display` into the `String` its callers already
return.

### `src-tauri/src/estimate.rs` (2,587 lines)

- Groups every eligible item (known input kind, both dimensions present) into
  one stratum: `kind` (the `InputKind::label()` string) × source-pixel size
  class × `capped` (whether the resize cap actually shrinks the image). The
  size classes are fixed absolute thresholds: Tiny <500k, Small <2M, Medium
  <5M, Large <10M, Huge ≥10M source pixels.
- Stats each eligible item once with `std::fs::metadata` before grouping. The
  same stat supplies the stratum weight and the item's own estimate input; no
  pixels are read here.
- Orders strata by total source input bytes descending (ties by
  `(kind, size, capped)`) and stores each stratum's candidates median-first:
  sorted by `(target_pixels, path)`, starting at `len / 2` and wrapping. For
  five candidates the order is `[2, 3, 4, 0, 1]`.
- Walks the strata until it has `MAX_SAMPLES = 6` accepted samples, one per
  stratum. A candidate is accepted only when its encode succeeds and its input
  stat is non-zero; a zero stat is skipped without encoding, and a stratum with
  no accepted candidate stays unsampled and consumes no budget.
- Encodes each accepted sample fully (decode + resize + encode, no write) via
  `convert::encode_bytes`.
- Computes one output/input byte ratio per sampled stratum, plus a capped pool,
  an uncapped pool, and a global pool over the accepted samples. An unsampled
  item uses the pool matching its `capped` flag, then the global ratio. An item
  with zero input bytes (or a batch whose samples all had zero input) uses the
  measured global bytes-per-output-pixel × its target pixels.
- Returns `bytes_per_pixel` (the measured global fallback and the diagnostics
  number), `estimated_total_bytes`, `total_pixels`, `sampled`, `samples`, and
  `items` — one `{path, estimatedBytes}` per eligible item in input order. The
  total is the integer sum of the per-item estimates, so rows and headline
  always agree; the frontend renders the rows from that map rather than
  multiplying a global BPP.
- `estimate_with(items, settings, is_current)` is the same walk with a
  cancellation check called before each sample encode; the command calls it with
  a generation check from `lib.rs`. A superseded request stops at its next
  boundary and still returns the ordinary result shape (or the ordinary
  no-sample error), which the frontend discards by input key.
- Accuracy is measured, not assumed: the mixed and single-format batches are
  held to 20%, a batch at ≥75% PNG source pixels to 30%, and a separate 3/6/9 MP
  capped-photo batch sweeps `{1280, 1920, 2560}` at all presets and output
  formats against 20%, in the co-located `mod tests`.
- Rows are reported, never bounded. Every accuracy configuration prints its
  worst row (path, estimate, actual, `|estimate − actual| / actual`) and its
  judged/un-estimated counts, and a configuration that judges zero rows fails.
  The measured 35% row bar was unreachable — 24 of 24 mixed configurations
  exceeded it, worst 105.88% — so the batch total is the only asserted value
  (PM decision 2026-11-25, `BEHAVIOR.md` §3 and `DECISIONS.md` D6).
- The accuracy tests are integration-style, read the committed corpus, and add
  the bulk of the suite's wall time; the estimator's own cost and its
  overlapping-request cost are separate ignored tests.

### `src-tauri/src/scale_bench.rs` (4,947 lines, test-only)

Declared as `#[cfg(test)] mod scale_bench;`, so it ships in no build. It is the
measurement harness behind `scripts/scale-check.sh`: the bars, the verdict math,
the machine fingerprint, the deterministic 1,000-slot batch, the cold-cache
helpers, the readiness pump, and the ignored driver. It is the one file in the
crate where `unsafe` is permitted, and every block carries a safety comment.

- Constants: `BAR_200 = 60 s`, `BAR_1000 = 300 s`, `MEM_BAR = 1 GiB`,
  `READINESS_BAR = 45 s` for 1,000 files, `SCREENFUL_BAR = 8 s` for the 40-file
  screenful, `ACK_BAR = 2 s`, `SCAN_SHARE = 0.15` (so
  `scan_budget(200) = 9 s` and `scan_budget(1000) = 45 s`),
  `REFERENCE_MODEL = "Intel(R) Core(TM) Ultra 7 268V"`, `REFERENCE_CORES = 8`.
  `bar_verdict` is a pure function; `is_reference()` gates "the bar" on the
  fingerprint rather than on a flag. `bar_for(files)` returns the only bar valid
  for a readiness count — 8 s at 40, 45 s at 1,000, `None` for anything else —
  so a verdict can never quote a bar for a different count than it measured.
  The driver no longer measures 1,000 thumbnails; it prints
  `not measured: full-list readiness` instead of a cross-count PASS.
- `MachineFingerprint::read(root)` parses `/proc/cpuinfo`, `nproc`, and
  `/proc/meminfo`, and resolves the scale root's filesystem through the longest
  matching `/proc/mounts` entry. `describe()` prints model, cores, RAM, and
  filesystem on every run.
- `ScalePaths::resolve()` picks `HIC_SCALE_DIR` → `$XDG_CACHE_HOME/hic-scale` →
  `$HOME/.cache/hic-scale`, then refuses a relative root, a root inside the
  checkout (anchored on the nearest `.git` ancestor), a tmpfs/ramfs root unless
  `HIC_SCALE_ALLOW_TMPFS=1`, and a root whose leaf name is not `hic-scale`.
  Resolved paths are compared, so a symlink cannot slip past a guard.
- **Root ownership.** `ensure_owned()` writes `.hic-scale-root` into a root on
  first creation and refuses an existing root without it. `remove_output` and
  `reset_output` re-check that sentinel immediately before `remove_dir_all` or a
  recreate, so `batch/`, `batch-200/`, and `out-*` are only ever destroyed under
  a directory the harness claimed. `cleanup_outputs` is the driver's single
  end-of-run delete path; it runs unless `HIC_SCALE_KEEP=1`. The shell wrapper
  applies the same refusal before deleting anything or checking free space, and
  its `EXIT` trap removes `out-*` and any `.part` files on a failed run,
  printing each removed path with its size.
- `Recipe`/`ensure_batch` materialize §2's seven masters from integer hash math
  (no clock, RNG, or external tool), copy them into `batch/` and `batch-200/`,
  and write `batch/recipe.json`. A matching marker plus both file counts reuses
  everything without hashing; a disagreement rebuilds from the masters.
- `RssSampler` polls `/proc/self/status` `VmRSS` every 50 ms and keeps the
  process-independent peak for the measured window; `VmHWM` is deliberately not
  used because it is process-lifetime and would include batch generation.
- `evict()` and `resident_share()` are Linux-only: one `sync()`, then
  `posix_fadvise(POSIX_FADV_DONTNEED)` per path, then `mmap` + `mincore` over a
  20-file sample. A share above 5% is `warm-partial`; an unmeasurable share is
  never called cold. Non-Unix builds compile a named Linux-only failure instead.
  Each timed phase takes two readings: one before the scan (label: scan-start)
  and one immediately before `convert_all` (label: conversion-start), because
  the scan drains every HEIC file and would otherwise warm the conversion.
  Both readings are printed in the phase row, and the ordering row shows the
  probe beginning where the scan ended; the run's cache line is the worst of
  them.
- `measure_readiness(files, 4)` runs one `scan::thumbnail(path, 128)` per file
  through an exactly-four-wide scoped pump — the app's queue build, not a Rayon
  free-for-all. The driver measures only the 40-file screenful.
- `enforce(run: RunShape, verdicts)` is the pure gate behind
  `HIC_SCALE_ENFORCE=1`. `RunShape` carries the file count, the tmpfs flag, and
  the fingerprint; the gate reports, independently, when the count is not the
  recipe's 1,000, when the root is tmpfs, when the machine is not the reference,
  and which verdict lines are over their bar. A reduced, tmpfs, or
  non-reference run therefore exits non-zero instead of passing on its numbers.
- The ignored driver `scale_measurements` runs the 200 run, the 1,000 run, the
  cancellation run at half, the 40-file readiness screenful, and the estimator
  in one process, prints Markdown tables plus `PASS`/`FAIL` verdicts, and
  asserts the structural invariants (one outcome per item, zero failures,
  claimed outputs exist and are non-empty, no `.part`) on every run.
  `HIC_SCALE_ENFORCE=1` runs `enforce` after the verdict block; `HIC_SCALE_KEEP=1`
  leaves the output folders. `HIC_SCALE_TOTAL=n` reduces every phase for a smoke
  run, which is exactly why such a run cannot pass under enforcement.

### `src-tauri/src/backend_integration.rs` (test-only)

Declared as `#[cfg(test)] mod backend_integration;`, so it ships in no build.
It drives the real `scan`, `scan_with_limit`, `thumbnail`, and `convert_all`
paths with no `AppHandle`, window, network, or external CLI. Every write goes
into a `tempfile::tempdir()`; committed fixtures are copied in, never modified.

- 8 scanning tests: recursion with `root`/`relative`, hidden and system entries,
  unsupported files inside folders, explicit skip reasons, canonical dedupe,
  mixed-root grouping, `scan_with_limit` truncation, post-rotation dimensions.
- 6 thumbnail tests: data URL shape, downscale-only, edge clamp, alpha onto
  white, HEIC input, unsupported/corrupt errors.
- 11 batch tests: mixed tree with mirrored output, source protection, collision
  naming, per-file failure isolation, per-file isolation across PNG/JPEG/HEIC
  for corrupt and multi-frame inputs, pre-set cancellation, mid-batch
  cancellation, output-path escape refusal, the 1,003-item failure-isolation run,
  one progress event per file, and the `convert-progress` camelCase payload.

Mid-batch cancellation is covered by
`cancelled_batch_leaves_a_contiguous_prefix_and_matching_files`, which flips the
flag from the progress callback and asserts the prefix shape, the exact on-disk
file set, and decodability; it never asserts a particular `k`.

## Frontend

src/machine.ts owns the window's state in one reducer.

### `src/errors.ts` (325 lines)

The staff-facing failure vocabulary, pure like `machine.ts`: no I/O, timers,
storage, or Tauri calls.

- `explainFailure(raw, context)` classifies a backend string (a picker, reveal,
  or scan context wins over any pattern) into a `FailureKind` and returns the
  pinned plain-language `message`, a concrete `advice` next step, and the
  trimmed raw `detail` — or `null` when there is no useful text.
- `toNotice` turns that into an `error` notice carrying `advice` and `detail`;
  `skipReasonFragment` turns a scan skip reason into a phrase for the
  "Nothing to add" notice before the machine composes it.
- `summarizeFailures` groups a partly failed batch by cause, counts each
  (`already existing: 2 · damaged or unreadable: 1`) and reuses the largest
  cause's advice.
- `shouldAutoExpire` is `false` for `error`, so an error toast stays until
  dismissed; info and warning notices keep the 8 s timer.

`Notice` carries the optional `advice`/`detail` fields. `FileRow` renders the
message, advice, and a `Details` disclosure; `SummaryBanner` renders the
per-cause line; the toast renders all three parts. Unknown messages fall back
to the generic copy with the raw text in `Details`.

### `src/settings.ts` (207 lines)

- `main.tsx` bootstraps it before the first render (file → legacy key →
  defaults); the App's initializer takes that result, and saves are queued in
  call order. `parseSettings` validates every field independently,
  `serializeSettings` writes the documented key order, and
  `resolveInitialSettings`/`bootstrapSettings` own the one-time migration.

### `src/machine.ts` (445 lines)

A pure module: no Tauri calls, timers, dates, randomness, or storage.
`createInitialState(settings)` builds the initial state and `reduce(state,
action)` returns a settled state without mutating its input. State is one
`MachineState`: `phase`, `files`, `settings`, `estimateKey` (the cached
`estimateKey(files, settings)`), `reading` (a counter of concurrent scans for
the current scan epoch), `scanEpoch` (the queue-clear epoch), `converting`,
`converted`, `estimate` (the current request's id, key, result, and pending
flag), `thumbs`, `thumbQueue`, `thumbInFlight`, `thumbSeen`, `progress`,
`cancelling`, `summary`, `notice`, and `dragging`.

Actions are grouped by transition family: `add*` (`addStarted`/
`addSucceeded`/`addFailed`), `rowRemoved`, `clearAll`, `settingsChanged`,
`estimate*` (`estimateRequested`/`estimateSucceeded`/`estimateFailed`),
`thumbnail*` (`thumbnailRequested`/`thumbnailsStarted`/`thumbnailLoaded`/
`thumbnailFailed`), `conversion*` (`conversionStarted`/`conversionProgress`/
`conversionFinished`/`conversionFailed`), `cancel*` (`cancelRequested`/
`cancelRejected`), `summaryDismissed`, `notice*` (`noticeShown`/`noticeExpired`),
and `drag*` (`dragEntered`/`dragLeft`).

Phase is derived by `settle()` from the other fields and never assigned by an
action; first match wins: `converting` → `converting`, `reading > 0` →
`reading`, `converted` → `finished`, a non-empty queue whose estimate is not
settled for `estimateKey` → `estimating`, otherwise `idle`. Every reducing
action returns `settle(next)`. Changes to files or settings refresh
`estimateKey`; every other action keeps the cached key, so thumbnail events do
not re-serialise the queue.

The two carried defects are machine rules. `clearAll` resets `thumbSeen`
together with `thumbs`, `thumbQueue`, and `thumbInFlight`, so a re-added path is
requested again. `rowRemoved`, `clearAll`, and `settingsChanged` are no-ops
while converting; `FileList` disables the remove button while busy as the
affordance.

The scan epoch closes the Clear-during-scan race. `clearAll` increments
`scanEpoch` and zeroes `reading`; `addStarted`, `addSucceeded`, and `addFailed`
carry the epoch captured when their scan began (`scanEpochRef` in `App.tsx`). An
event from an older epoch is dropped whole — no rows, estimate key, summary,
notice, or reading change — so a scan that lands after Clear cannot repopulate
the queue it was cleared for. A scan that begins after Clear carries the new
epoch and adds normally. Because cleared scans never touch `reading` again, the
counter can neither fall below zero nor release the slot of a scan that began
after Clear.

| Action | Payload | Transition |
| --- | --- | --- |
| `addStarted` | `epoch` | Epoch mismatch → unchanged. While converting → the busy warning only. Else `reading + 1`. |
| `addSucceeded` | `epoch, result` | Epoch mismatch → unchanged (the cleared scan is discarded whole). Else `reading - 1` (never below 0); while converting → the mid-conversion discard notice; else append new paths, reset `summary`/`converted`, refresh `estimateKey`. |
| `addFailed` | `epoch, notice` | Epoch mismatch → unchanged. Else `reading - 1` and the error notice. |
| `clearAll` | — | While converting → unchanged. Else empty the queue, reset `progress`/`estimate`/`converted`/`cancelling`/thumbnails, set `reading = 0` and `scanEpoch + 1`, refresh `estimateKey`. |

### `src/App.tsx` (711 lines)

Handlers dispatch actions: `addPaths` guards `phase === "converting"` before
scanning; the native pickers keep the same pre-dialog guard and dispatch
`settingsChanged` for a chosen output folder; `removeFile`, `clearAll`,
`updateSettings`, and `clearOutput` dispatch their actions; the toast dismiss
button dispatches `noticeExpired`.

One `pickerBusy` ref is a synchronous latch: `openPicker(work)` returns
immediately when it is set, otherwise sets it, captures
`document.activeElement`, awaits `work()`, and clears the latch plus restores
focus to the still-connected trigger in `finally`. All three dialog handlers
(`pickFiles`, `pickFolder`, `pickOutput`) go through it, so a second click or
Ctrl/Cmd+O lands while the first dialog is open and is ignored. Before opening
a dialog each handler checks `phase === "converting"` and dispatches the busy
warning "Let the current conversion finish first." instead, which makes the
shortcut behave like the disabled buttons.

On Linux the picker is the desktop's XDG-portal dialog: `tauri-plugin-dialog`
is built with `default-features = false, features = ["xdg-portal"]`. That
backend needs a running portal backend and `zenity` at runtime (stage 04 owns
packaging the prerequisite); Windows and macOS keep their native dialogs.

The primary-action contract is the semantic attribute `data-primary="true"`,
not a class name. `showResultsPrimary` is
`phase === "finished" && summary !== null && !summary.cancelled &&
summary.firstOutput !== null`, and exactly one control carries the marker per
state: `Choose images` (empty window), `Convert` (ready queue, and again after
the banner is dismissed, a cancelled batch, or an all-failed batch), `Show
results` (clean finished batch with an output), and none while converting.

Effects only synchronise with external systems and dispatch:

- **Settings save** — `[state.settings]` → `saveSettings`.
- **Notice timer** — an 8 s `setTimeout` that dispatches `noticeExpired`, keyed
  on `[state.notice]` and armed only when `shouldAutoExpire(notice.kind)` is
  true; error toasts stay until dismissed so their Details stay readable.
- **Drag-drop** — `getCurrentWebview().onDragDropEvent`; enter/over →
  `dragEntered`, drop → `dragLeft` plus `addPaths`, leave → `dragLeft`.
- **Adopt paths** — one mount-only effect. It registers
  `listen("single-instance")` first (the handler drains `takePendingPaths()`),
  starts `startupPaths()` alongside registration, awaits the listener, adopts
  the startup result, then drains once more for anything buffered before the
  listener existed. Every result goes through `addPathsRef.current`, so the
  converting guard reads the current phase without re-running the effect on a
  phase change. Rejections are swallowed, a `cancelled` cleanup flag stops
  adoption after unmount, and an unlisten that arrives after cleanup is called
  immediately.
- **Thumbnail pump** — `[state.thumbQueue, state.thumbInFlight]`; while the
  queue is non-empty and fewer than four are in flight, it takes
  `4 - inFlight` queued paths, dispatches `thumbnailsStarted`, then loads each
  and dispatches `thumbnailLoaded`/`thumbnailFailed`. The start action is
  idempotent, so a stale re-run cannot duplicate a fetch.
- **Estimate** — when `phase === "estimating"`, mint
  `requestId = ++estimateSeq.current`, dispatch `estimateRequested`, and after
  the 450 ms debounce call `api.estimateSize`; the reducer rejects a result
  whose request id is stale, and a key mismatch renders no estimate.
- **Convert-progress listener** — `listen("convert-progress")` dispatches
  `conversionProgress`.
- **Keyboard** — Ctrl/Cmd+O, Ctrl/Cmd+Enter, and the Escape ladder; the effect
  rebinds on `phase` and `notice`, so the ladder reads current state. A picker
  owns the keyboard while open (`pickerBusy.current`), so Escape does nothing
  and the native dialog handles it. Otherwise Escape cancels a running
  conversion, else dismisses a visible notice, else does nothing; converting
  wins over a visible notice.
- **Focus follows the primary action** — one previous-state effect keyed on
  queue length, phase, and summary moves focus at the documented transitions
  only: first add → `Convert`; queue emptied while reading → the drop-zone
  container; queue emptied otherwise → `Choose images`; converting → `Cancel`;
  finished → `Show results` when primary, else `Convert`; a failed conversion →
  `Convert`; banner dismissed while finished → `Convert`. A null or disabled
  target makes `.focus()` a no-op. No control has a positive `tabindex`; the
  drop zone's `tabIndex={-1}` is only for this programmatic focus.

Notable behavior:

- **Settings** persist to `settings.json` in the app config directory through
  `loadSettingsFile` / `saveSettingsFile`. `main.tsx` bootstraps them before the
  first render (file → legacy key → defaults); the App's initializer takes that
  result, and saves are queued in call order. Default is JPEG / High / original
  size / next to originals / no overwrite.
- **Adding**: drag-drop, native file and folder pickers, `startup_paths()` on
  mount, and the `single-instance` drain for a second launch. Files are merged
  with dedupe by path. Adding, removing a row, and Clear are blocked while
  converting; a second launch during a conversion gets the busy notice and adds
  nothing.
- **Thumbnails**: a queue with at most 4 in flight, filled only by rows that
  report themselves near the viewport (§6b). `requestThumb(path)` dispatches
  `thumbnailRequested`, which enqueues a path once (`thumbSeen`); the pump
  drains it. A 1,000-file batch therefore decodes the first screenful on open
  and fills further rows as they scroll in, instead of decoding all 1,000 up
  front. Failures free the in-flight slot, leave no image, and are not retried
  until `Clear all`.
- **Estimating**: debounced 450 ms, keyed on file list + format + quality +
  max dimension (output dir and overwrite do not trigger it). A result is
  rendered only when its key equals the current key; otherwise the card shows
  its loading state and is marked `aria-busy`, so a settings change or Clear
  all can never display an estimate computed for different inputs. Skipped
  while converting or finished.
- **Converting**: `convertingRef` blocks duplicate invocations (the Rust guard
  is the second line of defense); progress events update rows by path; the
  final outcome reconciles rows and builds the summary.
- **Keyboard**: Ctrl/Cmd+O pick files, Ctrl/Cmd+Enter convert, the Escape
  ladder (picker → conversion → notice → nothing), and Tab through document
  order.
- Changing format/quality/resize/output/overwrite resets rows to pending and
  clears the summary — the previous results no longer match the settings.

### Components

- `DropZone` — empty state, two native pickers, privacy note. `Choose images`
  carries `data-primary="true"`; both pickers are disabled with the title
  "Wait for the files to finish reading" during a scan, and the container takes
  `tabIndex={-1}` plus the focus ref.
- `FileList` / `FileRow` — 44 px thumbnail, source metadata, per-file estimate
  or result, hover tools (reveal, remove). A failed row shows the explained
  message, its next step, and a `Details` disclosure holding the raw text. Rows
  are memoized. Each `FileRow`
  runs one `IntersectionObserver` with `rootMargin: "200px 0px"`, reports its
  path through `onVisible` once, and disconnects; without an
  `IntersectionObserver` it reports immediately, so the list degrades to eager
  thumbnails rather than showing none. While busy, `Add images`, `Add folder`,
  `Clear`, and every remove button are disabled with the title "Wait for the
  conversion to finish".
- `SettingsRail` — format segment, 2×2 quality grid, resize select, output
  path button, overwrite checkbox, estimate/result card, convert/cancel.
  `Convert` takes `data-primary="true"` when `convertPrimary`; while converting
  the rail shows the note "Settings are locked while converting." above the
  scroll area (`role="note"`, `.rail-locked`) and `Cancel` is the only action.
- `SummaryBanner` — converted/failed/cancelled summary plus "Show results"
  (with `data-primary="true"` when `showResultsPrimary`); a partly failed batch
  also gets the per-cause line from `summarizeFailures`.
- `Icons` — inline SVGs; no icon dependency.

### Styling

`src/styles.css` (1,194 lines) is a hand-rolled design system: dark by default,
light via `prefers-color-scheme`, mint accent, system font stack, tabular
numerals for sizes, reduced-motion support. No CSS framework.

### Tests

`src/App.test.tsx` (1008 lines) is the rendered staff-path suite; `src/test/`
holds its support files (254 lines). The suite is 34 tests.

- `src/test/setup.ts` imports `@testing-library/jest-dom/vitest` for the
  matchers, registers an explicit `afterEach(cleanup)` (RTL auto-wires cleanup
  only when a global `afterEach` exists, and this repo runs Vitest without
  globals), and stubs `IntersectionObserver` to report intersection once, so a
  rendered row requests its thumbnail deterministically.
- `src/test/harness.tsx` fakes the whole external boundary and renders the real
  `App`: `./api` (startup, pending paths, scan, thumbnail, estimate, a deferred
  conversion, cancel, reveal, settings load/save), `@tauri-apps/api/event`
  (records the `convert-progress` and `single-instance` handlers and exposes
  `emitProgress` / `emitSecondInstance`), webview (`onDragDropEvent`), and
  `@tauri-apps/plugin-dialog` (`open`). The test file declares the four hoisted
  `vi.mock` calls. The harness also exports `tabTo`,
  which presses Tab until the target owns focus and throws after 25 presses, so
  the keyboard test proves reachability by Tab rather than calling `.focus()`.
- `src/test/fixtures.ts` builds deterministic source files, scans, estimates,
  and conversion outcomes with no filesystem, timers, or IPC.

The 34 tests in `src/App.test.tsx` cover the empty window, add → estimate →
convert → finish → reveal, progress events, one bad file among good, a rejected
conversion, a failed scan, Escape cancel, the converting guards, Clear → re-add
(including a second thumbnail fetch), a keyboard-only run, and a settings change
that re-estimates and persists. Feature 06 adds second-launch adoption and its
busy refusal, the picker latch, the Escape ladder, picker focus return, the
previous-state focus table (including a failed conversion and a queue emptied
during a scan), one `data-primary` per state, the disabled-note/title copy, and
document-order tabbing. Timers are real — the only wait is the 450 ms
estimate debounce, queried with a 3,000 ms `findBy*` timeout — and assertions use
roles and accessible names, never component internals.

## IPC contract

All payloads use `camelCase` on the wire.

```ts
scanPaths(paths: string[]) -> {
  files: SourceFile[],
  skipped: { path: string; reason: string }[],
  truncated: boolean
}

// SourceFile
{ id, path, name, kind, bytes, width|null, height|null, root|null, relative|null }

loadThumbnail(path: string, size?: number) -> string   // data URL
estimateSize(items: {path,width,height}[], settings) -> {
  bytesPerPixel: number, estimatedTotalBytes: number, totalPixels: number,
  sampled: number, samples: {name,inputBytes,outputBytes,width,height}[],
  items: {path,estimatedBytes}[]   // one per eligible item, input order; sums to estimatedTotalBytes
}
convertFiles(items: {path,root,relative}[], settings) -> {
  results: FileOutcome[], cancelled: boolean
}
// FileOutcome
{ path, outputPath|null, outputBytes|null, inputBytes, width|null,
  height|null, error|null, cancelled }

cancelConversion() -> void
revealPath(path: string) -> void
startupPaths() -> string[]
takePendingPaths() -> string[]        // drains the second-launch buffer exactly once
loadSettingsFile() -> string | null
saveSettingsFile(contents: string) -> void
```

Events: `convert-progress` with
`{ completed, total, path, outcome: FileOutcome }`, emitted once per file, and
`single-instance` with no payload — a signal only; the window calls
`takePendingPaths()` to pull the paths.

## Output path rules

Let `out = settings.output_dir`, `root` = dropped folder, `rel` = path under it.

- `out == null` → same directory as the source.
- `out != null` and `root == null` (single file) → `out/<name>.<ext>`.
- `out != null` and `root != null` → `out/<root basename>/<rel dirs>/<name>.<ext>`.
  Folder structure is mirrored per dropped root.
- Collisions append ` (1)`, ` (2)`, … up to `name (10000)`; past that the file
  fails with `could not find a free output name`. The source file itself is never
  overwritten, even with `overwrite` on: a same-name, same-format conversion gets
  a numbered sibling.
- With `overwrite` on, an existing target that is not the source is replaced.
  With it off, a target that appears after planning is refused
  (`could not write file: <name> already exists`) rather than replaced.
- A `relative` that is absolute or contains `..` is refused per file
  (`invalid output path: "<relative>" leaves the output folder`), because
  `PathBuf::push` would otherwise place the write outside the chosen folder.

## Guards and failure handling

| Failure | Behavior |
|---|---|
| Unreadable/corrupt image | Per-file `error`, batch continues |
| Decoder panic | Caught per file, reported as an internal error |
| Output write failure | Per-file error; the write goes to a sibling `.hic-<pid>-<seq>.part` temp and is published by link+unlink (`overwrite` off) or rename (`overwrite` on), so no partial file ever appears under the final name and the temp is removed |
| Source is the target | Per-file `refusing to overwrite the source image`; the source is never written, even with `overwrite` on |
| Output path escapes the folder | Per-file `invalid output path: "<relative>" leaves the output folder`; nothing is written outside the chosen folder |
| No free output name | Per-file `could not find a free output name` after 10,000 numbered collision suffixes |
| Invalid output dir | `convert_files` fails before doing work |
| Second conversion invocation | Rejected by the Rust `running` flag |
| Second launch of the app | Handed to the running process; no second window or competing conversion (D22) |
| Cancel | Remaining files marked `cancelled`; written files are kept. In-flight encodes that had not written are discarded, so the result is a contiguous prefix of written-or-failed files with no partial file |
| Scan over 20k files | Truncated flag + toast |

## Privacy and security posture

- No network call at runtime, held by two unequal checks. The **runtime audit**
  is authoritative: a full conversion of the packaged AppImage runs with the
  container's network removed and the process tree under `strace -f -qq -e
  trace=network,execve`, and the run fails on any IP socket or address record
  (`socket(AF_INET`, `socket(AF_INET6`, `sa_family=AF_INET`,
  `sa_family=AF_INET6`), loopback included. It is local-only
  (`scripts/ci.sh package`) and speaks for one artifact at one `HEAD`; the
  record is `docs/verification/2026-12-08/NETWORK.md`. The **static tripwire**
  (`src-tauri/src/network_posture.rs`, a test-only module that runs in `cargo
  test --locked`) fails when the Rust sources, the TS sources, or the direct
  `[dependencies]` table gain a network primitive. It does not read
  `index.html`, CSS `url(…)`, or FFI calls inside a dependency, so it catches
  the common regression on every pull request but does not certify the runtime
  claim; where the two disagree, the audit wins.
- Content security policy, split into a shipped value and a development one
  (D29). The production `csp` is
  `default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline';
  script-src 'self'; connect-src 'self' ipc: http://ipc.localhost` and names no
  development origin; `tauri build` embeds it. `devCsp` adds
  `ws://localhost:1420` and `http://localhost:1420` for Vite HMR, and
  `tauri dev` selects it. `connect-src` allows Tauri's IPC — `ipc:` on Linux
  and macOS, `http://ipc.localhost` on Windows — plus the webview's own origin
  and no other outbound source. `img-src` allows `data:` because thumbnails
  arrive from `load_thumbnail` as `data:image/jpeg;base64,…`, and the favicon is
  a bundled same-origin SVG. `style-src` keeps `'unsafe-inline'` because two
  progress bars set their width through React inline styles, and Tauri hashes
  `<style>` elements but not style attributes. `script-src 'self'` is the
  same-origin bundle with Tauri's compile-time nonces and hashes;
  `'unsafe-eval'` is not allowed. `cargo test --locked production_csp` pins
  both strings, and the CSP check in `scripts/appimage/check.sh` counts them in
  the packaged executable.
- Capabilities: `core:default`, `dialog:default`, `opener:default`.
- Output keeps the capture date (under its own tag) and the source colour
  profile in JPEG and PNG; it never carries GPS, Make/Model, `Orientation`,
  `DateTime`, XMP, IPTC, or text. HEIC output carries neither the date nor the
  profile. Originals are never modified. See `metadata.rs` and the metadata
  policy in `BEHAVIOR.md`.
- The only filesystem writes are output images and created output directories.

## Build and release

See `BUILD.md`. Summary: `npm run tauri build` produces a `.deb`, `.rpm`, and
AppImage on Linux; `.github/workflows/release.yml` builds Linux, Windows (MSVC
and arm64 via runner matrix), and macOS (x64 + arm64) on tag push with
`tauri-action`. `ci.yml` runs four independent jobs on `ubuntu-24.04` —
`frontend` (unit tests and production build), `rust` (`./scripts/ci.sh trust`,
then `cargo fmt --check` and `cargo test`), `build` (`./scripts/ci.sh trust`
before `npm ci`, then the release build with `--no-bundle`), and `offline` (the
same Rust gate from a `git clone` inside a network namespace with Cargo
offline) — each delegating to `./scripts/ci.sh <gate>`. The `offline` job is
guarded by `if: github.event_name != 'pull_request'`: it runs on pushes to
`main` and manual dispatch, never on a pull request, because of its cold-build
cost and the relaxed user-namespace sysctl it needs. The npm and Tauri release
builds are outside the offline claim.

## Places to change things

| Goal | Touch |
|---|---|
| Add an output format (WebP/AVIF) | `formats.rs` enum + `convert.rs::encode`, UI `FORMAT_INFO` |
| Change quality mapping | `formats.rs` only |
| Change default output/quality | `format.ts::DEFAULT_SETTINGS` |
| Alter naming/mirroring | `convert.rs::{base_target,plan_targets}` |
| Change which metadata is kept | `metadata.rs` (selection and validation) + `convert.rs::encode` |
| Change concurrency | `convert.rs::worker_count` |
| Change estimate sampling | `estimate.rs` |
| Change focus or the primary action | `src/App.tsx` focus effect and `showResultsPrimary`, the components' `data-primary`, `src/styles.css` |
| Add a command | `lib.rs` handler + `api.ts` + `types.ts` |
| Change window/CSP/permissions | `tauri.conf.json`, `capabilities/default.json` |
