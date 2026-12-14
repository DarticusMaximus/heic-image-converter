# Decision log

> Decisions made while building the prototype, with the reasoning and what each
> one costs. Written for a review pass: challenge any of these, but do it with
> the consequences in view.

---

## D1 — Tauri v2 with React, TypeScript, Vite

**Context.** Requirement: one app, installable on Windows, macOS, and Linux,
with a GUI simple enough for someone who does not use a terminal.

**Decision.** Tauri v2 shell; React 19 + TypeScript + Vite frontend. The PM
picked React over Svelte and vanilla TS when asked.

**Consequences.** ~6 MB Linux installers, native webview instead of a bundled
Chromium. Rust owns all image work. React adds a dependency tree and a build
step but keeps the UI state predictable and the ecosystem familiar.

**Alternatives.** Electron (ship 100 MB+, simpler to hire for), Flutter
(excellent UI, weaker native file/drag-drop ergonomics on Linux), native Qt
(more work for the same result).

**Revisit if.** Webview inconsistencies across platforms become a real support
burden, or the UI grows enough to justify a component library.

---

## D2 — `heif-rs` with statically linked libheif/libde265/x265

> **Superseded by Update 2026-11-18.**

**Context.** HEIC is the whole point. The Rust ecosystem has no mature pure-Rust
HEVC codec. Options: bind to system libheif, shell out to a CLI, bundle a
sidecar, or use a WASM decoder in the webview.

**Decision.** `heif-rs` 26.10.3, which downloads prebuilt **static** libheif +
libde265 + x265 at build time and links them into the binary. No runtime
dependency, no sidecar, identical code path on all platforms.

**Consequences.** Cross-compilation-independent: the crate publishes archives
for Linux, macOS, Windows, x64 and arm64, and MSVC vs MinGW. First build needs
network access; offline builds use `HEIF_BINARIES_DIR`. The crate is young
(one maintainer, small download count, versioning by date) — a supply-chain and
longevity risk worth watching. The prebuilt x265 is 8-bit, so HEIC output is
8-bit (fine for this product).

**Alternatives.** `libheif-rs` + system libheif (users would need codecs
installed, a dealbreaker on Windows); bundling ImageMagick or `heif-convert`
(huge, awkward, license murk); `libheif-js`/WASM in the webview (slow for
multi-megapixel photos, memory pressure).

**Revisit if.** We need 10/12-bit HEIC output, the crate stops being
maintained, or we want permissive licensing (then the encoder has to go).

**Update 2026-11-18.** The build-time download described above no longer
happens. `heif-rs` 26.10.3 is vendored at `src-tauri/vendor/heif-rs` and pinned
exactly, and the codec archives are pinned by the committed
`src-tauri/vendor/heif-bundles/manifest.json`, which records each archive's
length and SHA-256 and makes the build refuse a mismatch. Four archives ship in
the repository, so an offline build uses those committed bytes through
`scripts/ci.sh offline`; `HEIF_BINARIES_DIR` survives only as a local override
for a custom codec build. The crate is still young — one maintainer, small
download count, versioning by date — so the longevity risk stands. What changed
is that the bytes are pinned and the code has been read:
`docs/HEIC-SOURCE-REVIEW.md` is the current record of that reading and of which
risks are accepted, watched, or owed to stage 04.

---

## D3 — GPL-3.0-or-later for the whole app

> **Superseded by Update 2026-11-18.**

**Context.** x265 is GPLv2-or-later. Statically linking it into a distributed
binary makes the combined work GPL.

**Decision.** License the application GPL-3.0-or-later. The PM explicitly chose
this over shipping a permissive-license app with a GPL codec (legally gray) or
dropping HEIC encoding.

**Consequences.** Anyone distributing binaries must provide source under GPL.
This is compatible with the "free and open source" goal, but it blocks App
Store distribution without extra work and makes some corporate adoption harder.
A permissive build would need HEIC encoding removed or swapped for a
BSD-licensed encoder (e.g. kvazaar) with its own quality tradeoffs.

**Revisit if.** Store distribution or permissive licensing becomes a
requirement.

**Update 2026-11-18.** The identifiers are now pinned precisely. libheif 1.23.6
and libde265 1.1.3 are `LGPL-3.0-or-later` and are statically linked into the
executable, so the application's GPL-3.0-or-later does not absorb their duty: a
redistributor inherits the LGPL-3.0 §4 relink obligation — the effective means
to relink the application against a modified library, not just a source URL.
x265 is `GPL-2.0-or-later` rather than plain "GPLv2", and it is what makes the
combined work GPL-3.0-or-later. The linked libheif, libde265, and x265 are
symbol-renamed modified builds, so each one's corresponding source — the
upstream version plus the renaming patch — has to travel with any binary.
`THIRD-PARTY-NOTICES.md` is the authoritative record of all of this, including
the honest limit that this repository cannot satisfy the relink and
modified-source duties on its own until the archive's build recipe or patch is
obtained; that gap blocks a public binary release and belongs to stage 04.

---

## D4 — Name: "HEIC Image Converter"

**Context.** The PM dislikes naming and rejected vague options ("Image
Converter") and cute options ("Shrinkwrap", "HEICster").

**Decision.** Literal and searchable: HEIC Image Converter. Identifier
`io.darticus.heicconverter`.

**Consequences.** Excellent discoverability for the core problem, weak brand
and awkward once HEIC becomes one format among many. Renaming later means
changing the bundle identifier (and losing stored settings) — do it before any
public release if it is going to change.

**Revisit if.** The product scope widens beyond HEIC or a brand is desired.

---

## D5 — Four named quality levels instead of a numeric control

**Context.** Requirement: "simplistic quality settings that are easy to
understand." A 0–100 slider is meaningless to most users and maps differently
per codec.

**Decision.** Four presets with plain-language labels and tooltips, mapped
internally to JPEG quality and HEIC quality/preset. PNG hides the control.

**Consequences.** Less control for experts; a single mapping for every kind of
content. The UI never shows a raw codec number. Adding a "custom" escape hatch
later is easy.

**Alternatives.** A slider (precise, confusing), per-format labels (clearer but
inconsistent), bitrate/target-size mode (a bigger feature).

**Revisit if.** Users ask for target file size ("make this under 2 MB") — that
is the more useful form of control and would be a separate mode.

---

## D6 — Estimate by encoding real samples, not a heuristic

**Context.** Users want to know the result size before committing. A static
bits-per-pixel table is fast and often wrong; re-encoding every file just to
estimate defeats the purpose.

**Decision.** Encode up to 3 actual images from the batch at the chosen
settings, compute bytes-per-pixel, extrapolate over the batch's target pixel
count. Show `≈`, state how many images were sampled, and compare to the input
total. Reconcile with exact numbers after conversion.

**Consequences.** Costs 1–3 seconds on settings changes (debounced; a newer
request supersedes an older one, which stops at its next sample encode, and a
result is shown only for the input set it was computed for). Accuracy is good
for JPEG/HEIC photo mixes, weaker for PNG where content dominates size. Sampling
3 spread images avoids estimating from near-identical files.

**Alternatives.** A table (instant, unreliable), a dry-run of every file (too
slow for hundreds of images), no estimate (fails the requirement).

**Revisit if.** Estimating becomes a perceived performance problem on large
batches — a hybrid (sample plus cheap content heuristic) or a target-size mode
may fit better.

**Revision 2026-11-24.** The single global bytes-per-pixel extrapolation above
is superseded. A positional 3-sample global BPP missed a realistic 13-file mix
by up to 70–88% in a prototype, because the samples rarely represent the strata
that dominate the total. The shipped model is a **stratified output/input byte
ratio**:

- An item's stratum is input kind × source-pixel size class (fixed absolute
  thresholds: <500k, <2M, <5M, <10M, ≥10M) × whether the resize cap actually
  shrinks it. Source size carries content information for free, and the cap
  flag keeps a squeezed 12 MP photo from sharing a ratio with a native 1920 px
  image.
- Strata are ordered by total source input bytes, ties by `(kind, size,
  capped)`; each contributes at most one accepted sample, starting at the
  median candidate within the stratum and wrapping on failure. The walk stops
  after **6 accepted samples** (`MAX_SAMPLES = 6`), and each eligible item is
  statted exactly once.
- An unsampled item uses the capped or uncapped pool ratio by its own cap flag,
  then the global sample ratio; measured bytes-per-output-pixel is the
  fallback for zero-byte inputs. The estimator still encodes real samples at
  the chosen settings, so the original "measure, do not guess" decision holds.
- **Rows are the estimator's own per-item predictions and sum exactly to the
  headline total.** The total is the integer sum of the per-item estimates,
  never a re-multiplied batch average, so a row cannot disagree with the card
  above it.
- **Accuracy bars.** 20% (`|estimate − actual| / actual`) applies to both the
  mixed batch and single-format batches (all-JPEG, all-HEIC). 30% applies when
  at least 75% of source pixels come from PNG input, which covers 8-bit PNG
  with or without alpha; 16-bit PNG is outside the bar's evidence because the
  corpus's only 16-bit PNG is a 40×30 depth fixture. Measured worst cases on
  the 13-file mixed corpus are 5.16% mixed, 14.41% JPEG-only, 6.64% HEIC-only,
  and 0.18% on a 90.68%-PNG batch.
- **Per-row deviation is reported, not asserted (2026-11-25).** The harness
  prints every accuracy configuration's worst row — path, estimate, actual,
  `|estimate − actual| / actual` — plus its judged and un-estimated row counts;
  only the batch total is held to a bar. Feature 05's Intent promised "every
  row and the batch total", and the stage-02 review (`N1-20261125`) asked for
  that row bar. It was measured and is unreachable at this model: eight strata
  share six sample slots, so at least two strata always fall back to the pooled
  ratio, and rows inside a sampled stratum inherit one ratio while their
  content differs. On the committed corpus 24 of 24 mixed configurations
  exceeded a 35% row bar, the worst row was 105.88% (`mix-04-wide.heic`), and
  47 of 48 pooled-fallback measurements were 35–89% off. Bounding a row means
  encoding that row — the per-file dry run already rejected above, which would
  double a 1,000-image batch. PM decision (Plan decision log, 2026-11-25): rows
  are reported, not bounded; the row clause of feature 05's Intent is
  superseded for stage 02. The 20%/30% total bar is unchanged.
- **Estimate lifecycle (2026-11-25, `U1`/`P2`).** A result is stored with the
  input key it was computed for — queue identity (path, dimensions, input bytes)
  plus output format, quality, and resize cap — and the card renders it only
  when that key matches the current one; otherwise it shows the loading state
  and is marked `aria-busy`. The request sequence is bumped on every input-set
  change, including Clear all, so a job that finishes after the queue empties
  cannot repopulate it. On the Rust side a generation counter in shared state
  gives each `estimate_size` invocation its number, and a newer invocation
  supersedes older ones: the sampling walk checks the token before every sample
  encode and stops at the next boundary. A superseded job still returns the
  ordinary result (or the ordinary no-sample error when it stopped before its
  first encode), which the frontend drops by key; no IPC field or error variant
  was added. Measured on the mixed batch at a 1920 px cap on an idle 8-core
  machine: one request is 7.83 s in the debug test build and 0.28 s in release
  (6 samples). Two overlapping requests in the pre-fix shape both completed
  (12 sample encodes); the newest finished 0.27 s later than alone in debug
  (+0.00 s in release) while the superseded one kept running. With the
  cooperative stop the older walk spent 1 sample and 0.16 s (debug) / 0.06 s
  (release), and the newest matched its alone time. `cargo test --locked
  estimate_overlap_cost -- --ignored --nocapture` reproduces the measurement in
  either profile (`--release` is the shipped build).

**Revision consequences.** A settings change now costs up to six sample
encodes, measured at 1.8–3.4 s uncapped and 7.5–9.1 s at a 1920 px cap on the
debug test build (13-file batch, 12 configurations). Cost is bounded by the
6-sample cap rather than batch length, apart from one stat per item. The
per-file payload (`items`) replaces frontend pixel math. Feature 06 owns
whether that cost fits the 1,000-image budget.

---

## D7 — Mirror dropped-folder structure; never overwrite the source

**Context.** Folder conversion of photos from different trips/cameras produces
colliding names. Losing an original is unacceptable. Overwriting an unrelated
file by accident is also unacceptable.

**Decision.** For a dropped folder `X`, output to `<out>/X/<relative path>`.
Single files go flat into `<out>`. Collisions get ` (n)`. The source path is
never a legal target, even with overwrite enabled.

**Consequences.** Predictable, safe, reversible. Duplicate root folder names
from different locations merge into one output tree, with ` (n)` suffixes —
rare, but a known edge.

**Alternatives.** Flat output with suffixes (simpler, messy), prompt per
collision (interrupts batches), always overwrite (dangerous).

**Revisit if.** Users convert two folders with identical names and expect them
kept apart.

---

## D8 — Strip metadata

> **Superseded by Update 2026-11-30.**

**Context.** EXIF contains GPS. The product's pitch is privacy. Preserving EXIF
correctly across formats (and HEIC's container model) is real work.

**Decision.** Never copy EXIF/GPS/ICC/XMP. Read EXIF only to apply orientation,
then discard it.

**Consequences.** Smaller files, no accidental location leaks, and a legitimate
privacy feature to advertise. Photographers lose capture dates and camera info;
wide-gamut images lose their color profile. This is a product policy, not a
technical limitation, and should be an explicit toggle eventually.

**Alternatives.** Preserve by default (privacy risk), preserve everything
except GPS (better default for pros, more implementation work).

**Revisit if.** The target audience includes photographers/archivists.

**Update 2026-11-30.** The strip-everything rule above is superseded by the Plan
decision of 2026-11-30. Stage 02 showed that strip-all costs wide-gamut photos
their colour and leaves staff without the capture date, while GPS is the one
field privacy actually turns on. The shipped rule keeps the capture date
(`DateTimeOriginal`, else `DateTimeDigitized`, written under its own tag) with
its matching offset, and the source ICC profile, in JPEG and PNG output; it
never writes GPS, Make/Model/software/camera settings, `Orientation` (the pixels
are already upright), `DateTime`, XMP, IPTC, COM/text, PNG text chunks, or
`tIME`. HEIC output carries neither the date nor the profile through the current
seam, and the interface says so per format. Extraction is best-effort: a parse
failure yields no metadata and never fails a conversion. The old blanket
"no metadata" matrix gate is restated field by field as
`format_matrix::outputs_carry_exactly_the_kept_metadata` over 43 non-error
fixtures / 255 outputs. The privacy pitch narrows to what it always was:
location never survives.

---

## D9 — Normalize PNG output to 8-bit

**Context.** During testing, a 12-bit HEIC produced a 33 MB PNG. libheif decodes
high-bit-depth HEIC to 16-bit pixels; the PNG encoder faithfully preserved them.
No consumer screen shows the difference, and the size doubles.

**Decision.** Downshift PNG output to 8-bit (grayscale preserved, alpha
preserved). Document it.

**Consequences.** Predictable file sizes for a consumer tool. True HDR/10-bit
workflows lose precision. A future "keep 16-bit" option can be added without
changing the default.

**Alternatives.** Preserve bit depth (surprising sizes), fail on high-bit-depth
input (hostile).

---

## D10 — All pixel work in Rust, none in the webview

**Context.** Tauri makes it easy to do image work in JS/WASM. It also makes it
easy to freeze the UI.

**Decision.** The frontend only orchestrates: paths, settings, progress, and
presentation. Decoding, resizing, encoding, and estimation happen in Rust,
off the UI thread, via `spawn_blocking`.

**Consequences.** Consistent results and performance, no giant base64 payloads
(except 128 px thumbnails), testable core. The IPC boundary needs careful
typing (mirrored manually in `src/types.ts`).

**Revisit if.** We want live previews of quality settings — then a small
preview encode endpoint is the right compromise.

---

## D11 — Settings in webview localStorage

**Context.** Small set of user preferences; no accounts, no sync.

**Decision.** Persist `{format, quality, maxDimension, outputDir, overwrite}` in
`localStorage` under `heic-converter.settings.v1`.

**Consequences.** Zero backend work, survives restarts. Not portable across
machines, tied to the bundle identifier, invisible to support, and easy to
corrupt with a bad write (reads are validated with fallbacks). A JSON config
file would be more inspectable.

**Revisit if.** We add presets, CLI defaults, or enterprise deployment settings.

**Superseded** by D19 (2026-12-03).

---

## D12 — One image per HEIC container

**Context.** HEIC can hold bursts, depth maps, thumbnails, and auxiliary
images. Handling all of them is a product of its own.

**Decision.** Convert the primary image only, using the crate's default handle.

**Consequences.** Correct for the common iPhone photo case. Burst shots and
portrait depth data are silently dropped. Needs to be stated in the UI or docs
before release.

**Revisit if.** Users report missing burst frames or want depth data.

---

## D13 — No signing, notarization, or auto-update yet

**Context.** The request was to make the app cross-platform, not to run a
release pipeline.

**Decision.** Produce unsigned bundles; provide a tag-driven GitHub Actions
workflow that builds all three platforms. No updater plugin, no certificates.

**Consequences.** Windows SmartScreen and macOS Gatekeeper will warn users.
Manual downloads only. Signing/notarization is a separate, credential-heavy
workstream.

**Revisit before any public release.**

---

## D14 — Command-line paths double as "Open with" support

**Context.** Testing the UI without mouse automation needed a way to seed the
queue; users benefit from the same mechanism via file-manager "Open with".

**Decision.** `startup_paths` returns existing non-flag argv entries; the
frontend adds them on mount, deduplicated.

**Consequences.** Free integration with desktop file managers once a `.desktop`
entry associates file types. No single-instance handling: a second launch opens
a second window (two conversions could run concurrently in separate processes).

**Revisit if.** We register as the default HEIC handler — then single-instance
behavior matters.

**Superseded by D22 (2026-12-03).**

---

## D15 — Plan all output paths before the batch starts

**Context.** Parallel workers choosing collision-free names independently can
race: two files with the same target name both see it as free and write to it.

**Decision.** Resolve every target path sequentially up front, reserving names
in a set, then pass the planned path to each worker.

**Consequences.** Deterministic naming, no races, negligible cost. Adding a
file mid-conversion is blocked, which keeps the plan valid.

---

## D16 — The scale bar is absolute, measured by a local recorded benchmark with a fixed protocol

**Context.** The product promises that a staff member can point it at a few
hundred photos and walk away; stage 02's goal is a 1,000-image batch inside a
stated time and memory budget. The only large-batch number the project had was
2.05 s for 120 files, measured on a 16 GiB tmpfs with a warm cache — a real
measurement of that run, but not a disk number and not quotable as the bar. A
bar needs a machine, a protocol, a cache state, and a way to prove a run did not
silently ignore a red line.

**Decision.**

1. **The conversion bar is absolute and is enforced on the reference machine
   only:** 200 images in ≤ 60 s, 1,000 in ≤ 300 s, peak RSS ≤ 1 GiB. A run
   asserts those when `HIC_SCALE_ENFORCE=1`; otherwise it prints the verdict
   lines and asserts only the structural invariants (every item has an outcome,
   zero failures, claimed outputs exist, no `.part`). Every run prints the CPU
   model, core count, RAM, filesystem type, and disk, so a non-reference number
   is never presented as the bar. `MachineFingerprint::is_reference()` is true
   only for `Intel(R) Core(TM) Ultra 7 268V` with 8 logical CPUs.
2. **The measured protocol is JPEG output at `Balanced`, no resize cap, into a
   chosen folder on the same real disk, from a source cache measured cold at
   scan start and again immediately before `convert_all`.** That is the
   staff path (PRODUCT goal 1). HEIC output is an accepted extra and PNG output
   is slower by content design; neither is barred, neither is measured in this
   run.
3. **The 200/1,000 measurement is a local, recorded benchmark and never a CI
   job.** The hosted Rust job already takes about 22 minutes cold; a shared free
   runner cannot produce a meaningful wall clock. CI gains no timing test.
   `scripts/scale-check.sh` is the reproduction path and
   `docs/verification/<date>/SCALE.md` is the record.
4. **Queue readiness is measured apart from the conversion bar.** Readiness is
   scan plus one thumbnail per file. It has a gate of 45 s for 1,000 files (15%
   of the 300 s bar) and a separate 8 s bar for the 40-file screenful the app
   asks for when the queue opens; the screenful bar is deliberately not the
   1,000-file bar scaled down (1.8 s), because fixed per-run cost dominates at
   that size. The driver measures only the screenful, and `bar_for(files)`
   supplies the only bar valid for the count measured (8 s at 40, 45 s at
   1,000, none otherwise). The pre-fix 1,000-thumbnail phase measured 107.4 s at
   428.8 ms mean with four in flight, so the visibility-gated fix shipped; the
   enforced run then measured the screenful at 4.5 s and printed
   `not measured: full-list readiness` instead of a cross-count PASS.

**Consequences.**

- **Decision 5: the batch is synthesized at test time and lives outside the
  repository.** Seven masters are built from integer math and copied into 1,000
  named inputs (600 HEIC / 300 JPEG / 100 PNG); `batch/recipe.json` records the
  recipe and lets later runs reuse both batches without hashing. Any
  `HIC_SCALE_DIR` inside the checkout is refused, so `git status` stays free of
  generated images.
- **Decision 6: cold means `sync(2)` + `POSIX_FADV_DONTNEED`, verified with
  `mincore`.** No root is available for `drop_caches`. Each timed phase takes
  two readings: one before the scan, and one immediately before `convert_all`
  after the scan, because the scan drains every HEIC file and the pre-scan
  reading would describe a cache the conversion no longer has. Both are printed
  (scan start and conversion start); the run is labelled by the worst reading,
  and is `unknown — not proven cold` if any reading was unmeasured or any advice
  call failed. A sampled resident share above 5% labels the run `warm-partial`;
  an eviction that could not be attempted is never called cold. The 2026-11-25
  re-run's four readings were all 0.00% and the run is labelled cold.
- **Decision 7: scanning's share is 15%** — 9 s of the 60 s bar and 45 s of the
  300 s bar. The measured scans were 0.3 s of 37.0 s and 1.4 s of 193.1 s, so
  the metadata probe did not ship; `heic.rs` and `scan.rs` are untouched.
- **Decision 8: cancellation's 2 s criterion is acknowledgment, not drain.** It
  covers click → "Cancelling…" shown; the harness separately records drain (flag
  set → `convert_all` returns) and never asserts it. On the built app the
  acknowledgment was observed at +41.5 ms (+997 ms to the UI returning) from a
  ~42 fps capture; the harness drain was 0.9 s with 500 of 1,000 written.
- **Decision 9: the ordered commit's throughput cost is the gate wait.** The
  harness measures worker-seconds blocked in `wait_for` as a share of
  wall × workers: 23.32% at 200 and 22.97% at 1,000 in the 2026-11-25 enforced
  run (23.50% and 22.91% in the 2026-11-24 run). That bounds what contiguity
  costs; write time is reported apart from it.
- **Footprint.** The measured peak is ~14.4 GiB (6.54 GiB sources, ~7.85 GiB
  outputs), 2.2× the 3.0 GiB the spec guessed, so `scripts/scale-check.sh`
  requires 18 GiB free rather than the spec's 8 GiB.
- **Cost of the bar.** A full enforced run takes roughly 7 minutes plus a
  release rebuild on the reference machine, which is why it is run deliberately
  and recorded, not wired into a gate.

**Alternatives.** A slowdown factor for IT's office hardware (no such machine
has been measured, so it would be a guess); hosted-CI timing (meaningless on a
shared runner); a tmpfs run (fast, and not the disk behavior the product ships
on); measuring readiness inside the conversion bar (it would hide which path
missed).

**Revisit if.** IT supplies its actual office hardware — then record its
fingerprint and number as a second, labelled data point rather than replacing
the reference bar — or the 1,000-image ceiling grows enough that the ~7-minute
run stops being comfortable.

---

## D17 — Publishing an output never clobbers a file that appears mid-write

**Context.** `write_atomic` checked `target.exists()` before writing the temp and
then published with `std::fs::rename`, which replaces an existing destination. A
file created at the target during the write window was destroyed silently — the
one place the "no silent overwrite" invariant could still break (review finding
`C1-20261125`). The planner also reserved names by exact `PathBuf`, so on a
case-insensitive filesystem two items differing only by case could plan the same
entry (`C2-20261125`).

**Decision.** With `overwrite` off, the publish is `std::fs::hard_link(temp,
target)` followed by `std::fs::remove_file(temp)`. `link(2)` fails with `EEXIST`
when the destination exists, so the publish itself cannot replace a file; the
`exists()` probe stays only as a fast pre-filter for a friendlier error.
`overwrite` on keeps plain `rename`. Where hard links are unavailable
(`ErrorKind::Unsupported`/`PermissionDenied` — some Windows and network
filesystems — and, as D34 adds, Windows raw error 1 on FAT32/exFAT), the
publish falls back to check-then-rename and the residual race
is named in `BEHAVIOR.md` §2. One `path_key` function — Unicode simple case
folding over the whole path — is used for the planner's reserved set, the
`SourceSet`, and the write-site existence guard, so the three cannot drift.

**Consequences.** A mid-write creator survives byte-identical and the item fails
with `already exists`; a failed link leaves the target untouched and the temp is
removed by the drop guard. Over-folding can cost an extra ` (n)` suffix on a
case-sensitive filesystem; user-visible names for non-colliding files are
unchanged. Crash durability is unchanged (still no `sync_all`). Windows and
macOS are not platform-verified; the code must only compile there.

**Revisit if.** A filesystem where hard links are the norm for publishing becomes
a support problem, or Windows verification (stage 05) shows the fallback in
practice.

---

## D18 — The scale harness owns its root, and a run that is not the bar fails

**Context.** `ensure_batch` and `reset_output` recursively deleted `batch/`,
`batch-200/`, and `out-*` under any accepted root, and a failed run left those
trees behind (`S1`, `X1`). `HIC_SCALE_ENFORCE=1` panicked only on over-bar
values, so a reduced or tmpfs run exited zero (`N3`), and the readiness verdict
compared a 40-file screenful against the 1,000-file bar with a hardcoded
constant (`N4`).

**Decision.** The harness creates and removes `batch/`, `batch-200/`, and
`out-*` only under a directory whose leaf name is `hic-scale` and that carries a
`.hic-scale-root` sentinel written on first creation; the driver and
`scripts/scale-check.sh` both refuse anything else before deleting a byte or
checking free space. The script's `EXIT` trap removes `out-*` and `.part` files
on any failure unless `HIC_SCALE_KEEP=1`, printing each removed path with its
size. `enforce(run, verdicts)` fails independently when the count is not the
recipe's 1,000, the root is tmpfs, the machine is not the reference, or a
verdict is over its bar. `bar_for(files)` supplies the only bar valid for a
readiness count — 8 s at 40, 45 s at 1,000, none otherwise — and the driver
prints `not measured: full-list readiness` instead of a cross-count PASS. The
cache eviction and `mincore` probe moved to immediately before `convert_all`,
after the scan.

**Consequences.** A mistyped `HIC_SCALE_DIR` can no longer lose a directory that
happens to hold `batch/` or `out-*`, and a smoke run cannot be quoted as the
bar. A root created before the sentinel existed must be marked once by hand
(`touch <root>/.hic-scale-root`). Full-list (1,000-thumbnail) readiness is no
longer measured by the driver; its previously recorded 107.4 s stands only as
the pre-fix number.

---

## D19 — Settings in a human-readable file under the app config directory

**Context.** D11 kept settings in webview localStorage: invisible to
support, tied to the webview profile, and lost if the identifier changes.

**Decision.** Settings persist in `settings.json` under Tauri's app config
directory (`app_config_dir()` joins the platform config directory with the
bundle identifier `io.darticus.heicconverter`): `$XDG_CONFIG_HOME`/`~/.config`
on Linux, `~/Library/Application Support` on macOS, `%APPDATA%` on Windows.
The file is pretty-printed JSON with the five existing keys. Missing,
empty, or corrupt files fall back to the defaults and are rewritten on the
next launch or settings change; the old `heic-converter.settings.v1`
localStorage key is read once and removed. Rust only moves bytes; parsing,
validation, and defaults live in `src/settings.ts`.

**Consequences.** Support can inspect, edit, and reset settings; upgrades
and display-name changes keep them because the path uses the identifier,
not `productName`. Changing the bundle identifier still moves the file, so
it is a data migration. Writes are atomic (temp file then rename). Save
failures stay silent, as before.

---

## D20 — Staff-facing failures are translated in the UI

**Context.** Backend error strings are written for whoever debugs the
conversion — `could not write file: …`, `HEIC decode failed: …`, `invalid
output path: …` — and the app showed them verbatim as the message. A staff
member reading "refusing to overwrite the source image" has no next step and no
way to tell a corrupt file from a permissions problem.

**Decision.** The wire keeps the technical text unchanged: Rust, the IPC
payloads, `FileOutcome.error`, `ScanResult.skipped[].reason`, and the Tauri
command rejections are untouched. A pure frontend module, `src/errors.ts`,
owns the presentation. It classifies each string into a `FailureKind`, supplies
a pinned plain-language sentence and a concrete next step, and keeps the raw
text as `detail` behind a `Details` disclosure. Rows, the banner's per-cause
line, and the error toast all render that shape; error toasts do not
auto-expire, so their Details stay readable. An unknown message falls back to
the generic "Something went wrong." copy with its raw text in Details.

**Consequences.** Staff never see raw internals as the message. No Rust, IPC,
or fixture string changes, so the backend and the Rust tests are untouched. A
new backend message needs a copy entry and a classification branch; until it
has one it falls back to the generic copy rather than blocking the build. The
translation is one more place to update when backend wording changes.

---

## D21 — The staff path is tested through the rendered window

**Context.** The frontend suite tested the pure helpers — formatting, estimate
math, the state machine, row mapping, settings, and error copy — while the window
staff actually use rendered in no test. Two defects lived in that untested
layer: Clear all left the thumbnail seen-set populated, so a re-added file never
got a picture again, and a row could be removed mid-conversion. Rebuilding the
state layer without a rendered test would have moved that risk instead of
removing it.

**Decision.** Component tests use React Testing Library with user-event and
jest-dom under the existing Vitest/jsdom setup (`src/App.test.tsx`, `src/test/`).
Each test renders the real `App`; only the boundary is faked — `src/api.ts`
(automocked), `@tauri-apps/api/event`, `@tauri-apps/api/webview`, and
`@tauri-apps/plugin-dialog`. Conversion is a deferred the test resolves, progress
events are emitted through the recorded listener, and `tabTo` proves keyboard
reachability with Tab. Timers are real: the one wait is the 450 ms estimate
debounce. Assertions are made by role and accessible name, never by component
internals, class names beyond the thumbnail image, or reducer state.

**Consequences.** The five staff flows — add → estimate → convert → finish →
reveal; cancel; one bad file among good; Clear → re-add; keyboard-only — run in
`npm test` with no browser, Tauri process, network, or real filesystem. Tauri
command shapes are faked at the seam, so Rust behavior stays covered by the Rust
suite rather than these tests. A new visible string or accessible role is now a
test-maintenance point, and a behavior change in the window has to be reflected
there.

---

## D22 — One process: a second launch adopts its files in the running window

**Context.** D14 accepted no single-instance handling: a second launch opened a
second window, and two processes could convert at once. That contradicts the
stage 03 goal that a second launch cannot start a competing conversion, and it
loses the files a file manager handed to the second launch. Users expect "Open
with" to put the photo in the window they already have.

**Decision.** Add `tauri-plugin-single-instance` 2.5.5 and register it as the
first plugin on the builder, before the opener and dialog plugins. The plugin's
callback filters the second process's `argv` against its own `cwd`
(`single_instance::paths_from_args`), buffers non-empty results in
`PendingPaths`, shows/unminimizes/focuses the `main` window, and emits a
`single-instance` event. The event is a signal only: `src/App.tsx` runs one
mount-only adopt-paths effect that registers the listener first, reads the
first process's `startup_paths()`, then drains through the `take_pending_paths`
command, so a launch that beats the listener is not lost. Every result goes
through the current `addPaths`, so the existing converting guard and dedupe
still apply. Registration is first because plugins run in registration order
and a second process must be stopped before the rest of setup runs.

**Consequences.** A second launch exits before Tauri setup and never creates a
second window. Its files join the queue when idle and are refused with "Let the
current conversion finish first." during a conversion. Relative paths resolve
against the second launch's working directory, so `heic-image-converter
ui/photo.heic` works from anywhere. The buffer deduplicates and drains exactly
once, and a poisoned mutex is recovered instead of taking the app down. The
plugin uses DBus on Linux, a named mutex on Windows, and a Unix socket on
macOS; a Flatpak build must grant the app's own
`io.darticus.heicconverter.SingleInstance` DBus name (stage 04). Its crate
metadata declares `rust-version = 1.90`, which raises the documented Rust
minimum from 1.85.

**Amendment (2026-12-08).** The `show`/`unminimize`/`set_focus` half does not
work under Hyprland/Wayland: the compositor denies the app's own activation
request because the second process forwards no activation token, and the PM
declined an urgency-hint fallback. One of eight measured launches raised. The
handoff, adoption, and one-process guarantees above are unaffected; the raise is
moved to stage 04 as its own feature. Evidence:
`docs/verification/2026-12-08/FINDING-single-instance-raise.md`.

**Alternatives.** Ignore a second launch (the files disappear; rejected), queue
the second launch as a separate batch (needs cross-process coordination and
still starts a competing window; rejected), or focus the window without
adopting paths (keeps the one-window rule but loses the reason for the launch;
rejected).

**Revisit if.** A CLI or mobile build needs more than one concurrent process,
or Flatpak packaging cannot grant the single-instance DBus name.

---

## D23 — The Linux picker is the desktop's XDG-portal dialog

**Context.** The 2026-11-18 M1 run recorded that `wtype -k Escape` sent to the
app surface did not dismiss the native picker. The GTK dialog was a separate
client, so the keystroke never reached it; closing the app was the only reliable
exit. The product promises that Escape closes the picker and leaves the app
running.

**Decision.** Build `tauri-plugin-dialog` 2.8.4 with
`default-features = false, features = ["xdg-portal"]`. On Linux the picker is
the desktop's XDG-portal dialog, which owns focus and Escape like every other
portal picker. Windows (`IFileDialog`) and macOS (`NSOpenPanel`) keep their
native dialogs. The frontend still holds one picker at a time through
`pickerBusy` and restores focus to the trigger in `finally`.

**Consequences.** The app needs a running XDG-portal backend and `zenity` on
Linux at runtime; stage 04 owns packaging that prerequisite. A missing
prerequisite degrades to a silent cancel (a null result, not a thrown error),
so the manual run (M1, Task 10) is what records which dialog actually appeared.
Escape behavior is now the desktop's, not a keystroke forwarded from the app
surface. No dialog IPC payload or command changed.

**Alternatives.** Keep the in-process GTK3 picker (Escape is swallowed;
rejected), forward the key to the dialog's separate client by window handle
(compositor-specific and fragile; rejected), or shell out to `zenity` (loses
filters and multi-select; rejected).

**Revisit if.** A supported Linux target cannot run a portal backend, or
packaging cannot ship the prerequisite.

---

## D24 — One primary action per state, and focus follows it

**Context.** Several controls could look like the next step at once, and focus
fell back to `<body>` after Clear, a failed conversion, or a dismissed banner.
Disabled controls said nothing about why they were disabled, so a staff member
had no way to tell "wait" from "broken".

**Decision.** Derive `showResultsPrimary` from
`phase === "finished" && summary !== null && !summary.cancelled &&
summary.firstOutput !== null`. Mark the one primary control with the semantic
attribute `data-primary="true"` — `Choose images`, `Convert`, or
`Show results` — and keep the CSS class only as presentation. One previous-state
effect implements the ordered focus table: first add → `Convert`; queue emptied
while reading → the drop-zone container; queue emptied otherwise →
`Choose images`; converting → `Cancel`; finished → `Show results` when primary,
else `Convert`; failed conversion → `Convert`; banner dismissed → `Convert`.
While converting, the rail carries the note "Settings are locked while
converting." and the queue/remove buttons carry the title "Wait for the
conversion to finish"; while reading, the empty-state pickers carry "Wait for
the files to finish reading". The drop zone gets `tabIndex={-1}` solely so it
can receive programmatic focus when both pickers are disabled.

**Consequences.** At most one `data-primary="true"` exists in every state, and
tests assert the attribute rather than a class name. A cancelled batch and an
all-failed batch keep `Convert` primary, and a running conversion has none. No
control has a positive `tabindex`; document order stays visual order. Focus
never lands on a notice, a setting change, an estimate settling, or an add to a
non-empty queue. The new visible copy is a test-maintenance point, and the
native picker's focus return is separate (capture and restore around `open`).

**Alternatives.** Use the CSS class as the test contract (couples tests to
styling; rejected), let the browser decide focus (keyboard users lose their
place; rejected), or focus the first control on every render (steals focus from
settings and progress; rejected).

**Revisit if.** Screen-reader or accessibility work (outside stage 03's
keyboard-only scope) changes the focus policy.

---

## D25 — The stage-03 hardening pass (2026-12-04)

**Context.** The 2026-12-04 stage-03 review
(`.ssc/reviews/review-stage-03-staff-facing-app-2026-12-04.md`) accepted 26
findings for a hardening feature and deferred four below-floor ones. The code
findings were real safety holes, not polish: a non-UTF-8 argv entry panicked
launch adoption, an unchecked ICC profile could turn a convertible file into a
failure, a HEIC auxiliary transform could suppress a needed EXIF rotation, Clear
during a scan was undone when the scan landed, and the settings load/range
paths could overwrite a good file or brick every invoke. Several living docs
still described stage-01/02 behaviour.

**Decision.** Land one hardening pass
(`.ssc/stages/stage-03-staff-facing-app/feature-07-hardening-review-2026-12-04.md`)
without reopening features 01–06:

- intake argv with `args_os()` so an invalid-UTF-8 path cannot panic;
- cap every extracted ICC profile at `MAX_ICC_BYTES` (1 MiB) and drop an
  oversized profile instead of failing the file;
- bind a HEIC `irot`/`imir` to the primary item via `pitm`/`ipma`, treat an
  identity transform as none, and fall back to EXIF orientation when the
  primary is not positively transformed; the two transform-precedence fixtures
  stay in `MATRIX_EXCLUDED`, so the matrix still reports 255 outputs;
- carry IPTC in `metadata.jpg`, walk JPEG APP13, and assert all 12 metadata
  outputs (two fixtures × three formats × two presets) are free of it;
- bound `maxDimension` to the backend `u32`, represent a failed settings read as
  `loadFailed` so the mount save and legacy-key removal are skipped, and run
  both settings commands off the IPC thread with an exclusive, owner-only temp
  file;
- add a scan epoch so a landing scan cannot undo Clear, with the three reducer
  tests and the transition-table note;
- prove the rendered per-format hint and all 20 failure labels, and fix the
  picker latch/focus so Escape works during a scan and focus never falls to
  `<body>`;
- guard the manual script's `close` and `second` against unrelated PIDs and
  zero-path handoffs;
- correct the fixture README, README, BUILD, BEHAVIOR, ARCHITECTURE, and this
  file so the docs state the shipped per-format metadata rule, the stratified
  six-sample estimator, the current dated runs, the Node range, the `tauri dev`
  app-argument form, and the translated skip notice.

**Consequences.** C5, T2, U3, and U4 remain deferred; features 01–06 keep their
verified status. The suite is now 286 Rust tests (5 ignored) and 153 frontend
tests, with the corpus at 47 files (45 decodable plus two corrupt). The doc
corrections are part of the change, so restoring the old profile-drop or
three-image estimator text is a regression, not a tidy-up.

**Alternatives.** Ship the code hardening without the doc pass (rejected: the
M1–M7 contradictions would invite the same defects back), or defer every
Medium (rejected: the accepted findings were cheap and user-visible).

**Revisit if.** A later stage adds a metadata toggle or a second codec seam, at
which point the per-format rule and `MAX_ICC_BYTES` need re-deriving.

---

## D26 — The Linux AppImage is built on Ubuntu 24.04, and fuse3 is a prerequisite

**Context.** A Linux binary's glibc floor is the oldest system it can run on.
The AppImage built on the development host (Arch, glibc 2.44) requires
`GLIBC_2.43`/`GLIBC_2.44` and aborts on Ubuntu 24.04 before a window appears,
so nothing a host build produces is distributable. Tauri's guidance is to build
on the oldest base that still has WebKitGTK 4.1; the PM chose Ubuntu 24.04 as the
floor, so the base is 24.04 and its glibc 2.39 is the
ceiling. Separately, the AppImage runtime is a static musl binary that mounts its
own squashfs through a `fusermount` helper on `PATH`, so FUSE is the one runtime
dependency the artifact cannot bundle. And a bare `ubuntu:24.04` container is
missing the libraries linuxdeploy deliberately leaves to the host desktop, so it
is not a fair launch test.

**Decision.** Build and test the artifact in two images pinned to digest
`ubuntu@sha256:168a88cc…c391` (24.04.5 LTS, glibc 2.39), with Rust `1.100.1`,
Node `v22.23.5` verified against its checksum, and `libclang-dev` for the
`heif-rs` bindgen step:

- **Build image** `heic-appimage-build:497da38a7313` — the Linux build
  dependencies, Rust, and Node; the tag is a content key over the base digest,
  the Dockerfile, and `pins.env`, and the artifact is built from `HEAD` with
  `git archive` while the gate refuses a dirty tree. Every run asserts the
  container's rustc, Node, and WebKitGTK versions against `pins.env`.
- **Clean-box image** `heic-appimage-clean:f49defd4eae3` — the same digest plus
  `ubuntu-desktop-minimal fuse3 xvfb xdotool fonts-dejavu-core`, no app package,
  and `tester` (uid 1000, no sudo group). Its tag is likewise a content key, over
  the base digest, the clean Dockerfile, and the injection shim. The stock desktop
  metapackage is the
  definition of "supported": it supplies GTK, WebKit, fontconfig, freetype, EGL,
  and X11, which is exactly what a real 24.04 install has.
- **`fuse3` is a documented prerequisite**, not an assumption. The clean run
  asserts `fusermount3` and a usable `/dev/fuse` as `tester` before launch, and
  the extra capability the container gets is `--cap-add SYS_ADMIN` — the one the
  setuid `fusermount3` helper needs to mount. The app itself runs as uid 1000
  with zero effective capabilities; the default seccomp profile and AppArmor are
  untouched, and `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS` is never set.

The ceiling is a checked number: `scripts/appimage/check.sh` fails any ELF under
`usr/` requiring a symbol above `GLIBC_2.39`, fails closed on an ELF it cannot
read, and runs a selftest over committed `readelf` captures on every check.

**Consequences.** The gate is `scripts/ci.sh package` — build, check, clean run,
in that order. It is not part of `all` and has no CI job, because it needs a
container engine, the network, and about 12 GiB of scratch space. The artifact is
repeatable from the pins and the committed tree, not bit-identical: `linuxdeploy`
and the AppImage output plugin are downloaded by the bundler and unpinned, so the
run records the tool versions and hashes that actually produced the bytes. The
build image tag is a content key over the base digest, the Dockerfile, and
`pins.env`, so editing any of them forces a rebuild instead of silently reusing a
stale image; `rustup-init` is verified against a committed SHA-256, the named apt
components are installed at pinned versions, and every run checks the container's
toolchain against the pins. A host build is a
smoke test at best and is never handed out. The notice assertion (feature 04,
D28), the network capture (feature 03, D27), and the production CSP split
(feature 05, D29) have since landed; this decision covers the floor, the
clean-box definition, and the FUSE prerequisite only.

**Alternatives.** Build on 22.04 for a lower glibc floor (rejected: the PM set
24.04 as the desktop the artifact has to run on), use a bare `ubuntu:24.04` as
the test image (rejected: it reports missing host libraries as an app defect),
ship `libfuse2` or an extract-and-run wrapper (rejected: the static runtime
already avoids `libfuse2`, and extract-and-run is a manual workaround, not an
install story), or run the clean box as root with a relaxed sandbox (rejected: it
would test a user nobody has).

**Revisit if.** The supported desktop floor moves, the base digest is bumped
without re-deriving the ceiling, or a 24.04 desktop stops shipping `fuse3` by
default.

---

## D27 — The no-network claim is proven by a local runtime audit, guarded by a per-PR tripwire

**Context.** The product pitch is that nothing leaves the machine, and stage 04
has to make that a property of the artifact IT runs rather than a statement in a
document. Code inspection finds no HTTP client in application code or in the
normal dependency graph — `ureq` is only a build-dependency of the vendored
`heif-rs`, where it fetches codec archives at build time — but inspection is not
measurement. A dependency, a WebView load, or an FFI call could open a socket
without a token in our sources. Measured on 2026-12-08: `docker run --network
none ubuntu:24.04` leaves `/sys/class/net` holding only `lo`
(`operstate=unknown`), an outbound probe to `1.1.1.1:443` fails with `Network is
unreachable`, and `strace -f -qq -e trace=network,execve` records the
`socket`/`connect` lines the parser matches. The recorded AppImage run also
shows `WebKitNetworkProcess` enumerating routes over `AF_NETLINK`/`NETLINK_ROUTE`:
the `recvmsg` route dump names `rtm_family=AF_INET`/`AF_INET6` and
`inet_addr("127.0.0.1")` for the loopback routes, while the trace holds zero IP
socket records.

**Decision.** Two layers, explicitly unequal:

- **Runtime audit — the proof.** `scripts/appimage/clean-run.sh` starts the
  clean-box container with `--network none`, refuses to certify unless
  `/sys/class/net` lists exactly `lo`, and probes `1.1.1.1:443`, refusing if the
  probe succeeds. The interface list, not the probe, is the binding seal; the
  probe's failure is corroboration. The artifact and its
  children run under `strace -f -qq -e trace=network,execve -o
  <work>/hic-network.trace`; after exit, `scripts/appimage/network-audit.sh`
  requires a non-empty trace, an app `execve`, a WebKit helper `execve`, and
  zero IP socket or address records, then prints the `PASS` line with
  `af_inet=0 af_inet6=0` and non-zero `AF_UNIX`/`AF_NETLINK` counts. The audit
  lives in `scripts/ci.sh package`, which also requires the injected control to
  fail and runs the parser selftest.
- **Tightened record-based rule.** A line fails on `socket(AF_INET`,
  `socket(AF_INET6`, `sa_family=AF_INET`, or `sa_family=AF_INET6` — every IP
  socket, loopback included. A loopback carve-out is refused because the
  single-instance handoff is `AF_UNIX`, so a loopback record would be a real
  finding. `AF_NETLINK` route-dump payload text (`rtm_family=…`,
  `inet_addr(…)`) is kernel route enumeration, not an IP socket, and is
  accepted. The amendment was made after the recorded run measured WebKit's
  route enumeration with zero IP sockets: a literal "no line contains
  `AF_INET`" rule failed on kernel text without detecting egress.
  `scripts/appimage/tests/trace-netlink.txt` pins the accepted case;
  `trace-socket.txt` pins an `AF_INET6` socket failing on its own.
- **Failed-connect negative control.** `clean-run.sh <artifact>
  --inject-network` sets `LD_PRELOAD` to a libc-only shim whose constructor
  opens `AF_INET` to `1.1.1.1:443`, calls `connect()`, ignores the result, and
  closes. The run must still convert the three fixtures, then the audit must
  fail on the injected line; the script exits non-zero and refuses when the shim
  is missing. Under `--network none` the connect cannot complete, so the control
  proves a failed connect is recorded, not only a successful one.
  `scripts/ci.sh package` fails if the injected run passes, if the failure is
  not the audit, if it does not name the `1.1.1.1:443` connect, or if it happens
  before `outputs: 3`.
- **Per-PR static tripwire — not the proof.** `src-tauri/src/network_posture.rs`
  is a `#[cfg(test)]` module that scans the Rust sources under `src-tauri/src/`,
  the TS/TSX sources under `src/`, the direct `[dependencies]` table of
  `src-tauri/Cargo.toml`, and the vendored `heif-rs` manifest (where `ureq` must
  stay under `[build-dependencies]`). It runs in `cargo test --locked` in
  `scripts/ci.sh rust` and the hosted `rust` job. It does not read
  `src/index.html`, CSS `url(…)`, or FFI calls (`libc::socket`,
  `getaddrinfo`) inside a dependency; it cannot certify the runtime claim, and
  the runtime audit is authoritative.
- **Extract-and-run tracing accommodation.** A setuid `fusermount3` loses its
  privilege under ptrace, so the FUSE mount fails as uid 1000 and the traced
  launch cannot use it. The traced launch sets `APPIMAGE_EXTRACT_AND_RUN=1`,
  which runs the same artifact bytes from the AppImage runtime with `--network
  none`, uid 1000, WebKit's sandbox, and the default seccomp profile unchanged.
  The accommodation is recorded in the summary and the evidence; it is not
  permission to disable the sandbox or the network block.
- **No CI job.** The runtime audit is local-only inside `package`, like the
  packaging gate itself: it needs a container engine, the network to build, and
  scratch space.

**Consequences.** No runtime, UI, settings, metadata, or IPC behavior changed;
the only Rust change is a `#[cfg(test)]` module and its `mod` line, and the
container run adds `--network none` plus a host work directory for the trace,
with the app still uid 1000 under the same sandbox and seccomp profile.
`strace`, `gcc`, and `libc6-dev` are
test tooling in the clean-box image only. The proof covers the traced process
tree of the artifact and `HEAD` it names: not a build-time claim (the `heif-rs`
build script's `ureq` runs before and outside the trace), not a Windows or
macOS claim (stages 05 and 06), and not a claim about a different artifact —
the production-CSP rebuild (D29) re-runs the audit and records its own evidence
at `docs/verification/2026-12-08/CSP.md`, and a trace from another artifact is
not evidence for this one. This closes D26's owed network capture.
`docs/BUILD.md`, `BEHAVIOR.md`, `ARCHITECTURE.md`, `README.md`, and
`SSC-HANDOFF.md` state the claim and its limits; the record is
`docs/verification/2026-12-08/NETWORK.md`.

**Alternatives.** Rely on code inspection alone (rejected: inspection cannot
see a WebView load or an FFI call); put the runtime audit in CI (rejected: it
needs a container engine, the network to build, and about 12 GiB, and the
packaging gate is local by design); ban any line containing `AF_INET`
(rejected: measured WebKit netlink route text fails it without proving egress,
so the rule bans records instead); carve out loopback (rejected: single-instance
is `AF_UNIX`, so loopback would be a real finding); trace the FUSE launch
(impossible on this image: setuid `fusermount3` under ptrace); disable the
WebKit sandbox to make tracing work (rejected: it would test a configuration
nobody runs).

**Revisit if.** A WebKit helper or a dependency starts opening real IP sockets
for an accepted reason, the single-instance handoff moves to an IP socket (it is
`AF_UNIX` now), the parser's helper liveness check needs a different binary, or
Windows/macOS delivery takes ownership of its own proof.

---

## D28 — The AppImage carries the licence set and a generated dependency inventory, and the package gate proves both

**Context.** Stage 01 left a notice set — root `LICENSE` (GPL-3.0),
`THIRD-PARTY-NOTICES.md`, and `licenses/{Apache-2.0,GPL-2.0,LGPL-3.0}.txt` with
`licenses/SHA256SUMS` and `licenses/README.md` — hash-pinned by Rust tests but
never placed in a bundle, and `THIRD-PARTY-NOTICES.md` §6 assigned the Rust and
npm dependency inventory to stage 04. The AppImage is the first artifact handed
to somebody outside the build machine, so the obligations have to be properties
of the file rather than of the repository: a recipient who never sees this tree
still gets the GPL text, the codec notice and component texts, and a list of
what else is in the binary. Leaving the texts in the repository (rejected
below) makes the promise unverifiable from the artifact.

**Decision.**

- **The set and its destination.** `bundle.linux.appimage.files` in
  `src-tauri/tauri.conf.json` maps eight files to
  `/usr/share/doc/heic-image-converter/`: `LICENSE`, `THIRD-PARTY-NOTICES.md`,
  `THIRD-PARTY-DEPENDENCIES.md`, `licenses/README.md`, `licenses/SHA256SUMS`,
  and `licenses/{Apache-2.0,GPL-2.0,LGPL-3.0}.txt`. Sources are
  `../` paths because the CLI runs from `src-tauri/`, and every destination is
  under `/usr/` because the bundler copies only the `usr/` tree of its staging
  directory and silently drops anything else. `bundle.targets` stays `"all"`;
  the deb/rpm do not carry the set, because Linux delivery is the AppImage. The
  repository remains the source of truth: the bytes are copies of committed
  files, and no packaging step fetches or reformats a licence text.
- **The inventory is generated, not hand-written.**
  `scripts/appimage/dependencies.sh --write` writes
  `THIRD-PARTY-DEPENDENCIES.md` from the Linux normal-dependency graph
  (`cargo tree --locked --target x86_64-unknown-linux-gnu -e normal`, workspace
  root excluded, build-only tools absent) and the npm production tree
  (`npm ls --omit=dev --all`), joining `cargo metadata --locked` and each
  installed package's `package.json` for a licence identifier and a source URL
  (repository, else homepage, else a registry URL). It fails closed on a
  component with no licence identifier. `--check [path]` regenerates to a
  temporary file and byte-compares it, failing with
  `THIRD-PARTY-DEPENDENCIES.md is stale; run scripts/appimage/dependencies.sh
  --write`. Output is deterministic — sorted rows, no timestamps. At the time of
  writing it holds 372 Rust and 5 npm rows.
- **The drift check sits in the package gate.**
  `scripts/appimage/build.sh` runs
  `scripts/appimage/dependencies.sh --check` inside the build container after
  `npm ci` and before `tauri build`, from the exported `HEAD` tree, so a stale
  inventory stops the build before a bundle exists.
- **The artifact check ties the copies to `HEAD`.**
  `scripts/appimage/check.sh` asserts, for each of the eight files, that it is
  present, a regular file, not a symlink, and non-empty, and that its SHA-256
  equals `git show HEAD:<path>`; that `sha256sum -c licenses/SHA256SUMS` passes
  inside the packaged directory; and that each document is the right one by
  content markers. It prints `licences: 8 files, <N> rust + <M> npm`.
  `check.sh --dir <extracted-root>` runs the same assertions without
  re-extracting, and `check.sh --selftest` stages the `HEAD` documents and fails
  four mutations — missing file, altered byte, truncated inventory, and symlink.

**Consequences.** No conversion, UI, settings, metadata, or IPC behavior changed;
no licence viewer or user-facing screen was added, and the artifact grows by the
eight files only (well under 1 MB). The check speaks only for the artifact it
extracted at the `HEAD` it names; a stale or externally built AppImage is not
evidence. The inventory is an inventory: it does **not** bundle each crate's or
package's licence text, and it does not inventory or reproduce the texts of the
GTK/WebKit runtime libraries linuxdeploy bundles, which make up most of the
artifact's size. A green `licences:` line therefore says the committed set is
present and unmodified; it does not say redistribution is fully compliant. The
codec obligations F01–F03 are neither cleared nor accepted here — they stay
exactly as `docs/HEIC-SOURCE-REVIEW.md` §12 records them, feature 07's to
settle. This closes D26's owed notice assertion. `THIRD-PARTY-NOTICES.md` §6,
`docs/BUILD.md`, `README.md`, and `docs/SSC-HANDOFF.md` state the set, the path,
and these limits.

**Alternatives.** Leave the notices in the repository and point at the repo URL
(rejected: the recipient of a single file cannot obtain them, and a promise in a
readme is not a property of the artifact); hand-copy the texts into a packaging
script (rejected: copies drift from the committed originals with nothing to
catch it); fetch licence texts at build time (rejected: the repository is the
source of truth, and a network fetch would make the artifact's contents
non-deterministic); bundle every crate's and package's licence text (rejected:
hundreds of mostly identical files for little gain, and the GTK/WebKit gap
would remain); check only that the files exist (rejected: presence without a
byte comparison to `HEAD` cannot tell an altered or truncated document from the
real one).

**Revisit if.** Feature 07 clears or records an acceptance for F01–F03; the
committed licence set changes; a release has to carry the GTK/WebKit runtime
texts too; another bundle target (deb/rpm) starts shipping documentation; or the
inventory's inputs move in a way that makes the pinned container and a host
disagree.

---

## D29 — Production and development CSPs are separate; the shipped policy carries no development origins

**Context.** `src-tauri/tauri.conf.json` shipped one `csp` string that both
production and development used, and it named the Vite HMR origins
`ws://localhost:1420` and `http://localhost:1420`. A packaged app that carries
them is a recorded defect (`docs/BEHAVIOR.md` observation 5): the shipped app
permits connections to a development server it never contacts, and the README's
"only permits its own assets" sentence was false for the built app. The app
makes no `fetch`, `XMLHttpRequest`, or `WebSocket` call and does not use the
asset protocol, so the two origins were removable without changing behavior. The
production policy also has to survive Tauri's own compile-time work: nonces and
hashes are injected into bundled assets, and the IPC and data-image sources are
required.

**Decision.** Split the policy into two plain strings under `app.security`:

- **`csp` — the production policy.** `default-src 'self'; img-src 'self' data:;
  style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ipc:
  http://ipc.localhost`. It names no development or network origin. `'self'` is
  the webview's own origin, `ipc:` and `http://ipc.localhost` are Tauri's IPC on
  Linux/macOS and Windows, and `data:` in `img-src` carries the
  `data:image/jpeg;base64,…` thumbnails from `load_thumbnail`.
- **`devCsp` — the development policy.** The production string plus
  `ws://localhost:1420` and `http://localhost:1420`, byte-identical to the
  single string that shipped before this change. Tauri's codegen selects it when
  `dev` is set (`tauri-codegen` `context.rs`:
  `if dev { dev_csp.or(csp) } else { csp }`, dev being
  `!cfg!(feature = "custom-protocol")`), so `tauri build` embeds `csp` and
  `tauri dev` embeds `devCsp`. That selection is a code-cited inference; the
  config test pins the string, not the selection, and any recorded dev launch
  says what it observed.
- **Two tests of the claim.** `src-tauri/src/production_csp.rs` (`cargo test
  --locked production_csp`) pins the exact production directive map, rejects any
  development or network origin, asserts `devCsp` is the production policy plus
  the two origins and equals the pre-change literal, and keeps asset-CSP
  injection on. `scripts/appimage/check.sh`'s `check_csp` reads both policies
  from `HEAD` and counts the literals in
  `<AppDir>/usr/bin/heic-image-converter`; the dev policy must occur once and
  the production policy twice, so a stale pre-split artifact fails with
  production count 1.

**Consequences.** The shipped app no longer permits a connection to the
development server, which it never made. No runtime code, UI, IPC, settings,
metadata, or capability changed; both policies are single strings, and the
config grows by one key. `style-src 'unsafe-inline'` and `img-src data:` stay
allowed — unchanged from the shipped build — because two progress bars set a
width through React inline styles and Tauri hashes `<style>` elements but not
style attributes, and because removing either could not be proven safe by a test
that observes the real policy (jsdom has no CSP). `script-src` stays `'self'`
with Tauri's compile-time nonces and hashes; `'unsafe-eval'`, `*`, and remote
script sources are rejected by the test. The artifact check speaks for one
artifact at the `HEAD` it reads; a count from another binary is not evidence.
The recorded run is `docs/verification/2026-12-08/CSP.md`.

**Alternatives.** Keep one policy and accept the dev origins in production
(rejected: it is a recorded defect and the app never contacts them); drop the
origins and run no HMR (rejected: development loses hot reload for no shipped
gain); write the policy in Tauri's directive-map form (rejected: the artifact
check matches the serialized string bytes, which is only well-defined for a
string policy); remove `style-src 'unsafe-inline'` now (rejected: no test
observes the real policy, so an unstyled window would be the silent failure);
add `'unsafe-eval'` to make some tooling work (rejected: the bundle does not
need it and it widens the policy for nothing).

**Revisit if.** Feature 08 removes the inline width styles, which makes the
`'unsafe-inline'` allowance stale; a dependency starts needing a real network
origin; the asset protocol is adopted, which would need `http://asset.localhost`
in `connect-src` or `asset:` in `img-src`; or a frontend test harness gains a
real CSP observer that can prove a tighter policy safe.

---

## D30 — The alpha's codec licence obligations are accepted in writing, and the upstream recipe is vendored

**Context.** F01–F03 are open obligations in `docs/HEIC-SOURCE-REVIEW.md` §12
and block any public binary release. This is the first packaged build, so the
alpha's licence posture is settled rather than inherited.

**Decision.** F01–F03 are accepted in writing by the product manager (Darticus,
2026-12-08) for this internal alpha, handed only to this department's IT staff
inside the university; the acceptance is recorded verbatim in
`THIRD-PARTY-NOTICES.md` §7 and copied by `IT-ONE-PAGER.md`. The upstream
`binaries-heif` `26.10.1` build recipe was located and vendored as reference text
at `src-tauri/vendor/heif-bundles/recipe/`; it is not built, fetched, or executed
by this repository. The vcpkg baseline is unrecorded, so the recipe does not
reproduce the committed archive and F01 is not cleared. F02's renaming mechanism
(`bundle.sh`) is in the tree but the corresponding sources still do not travel;
F03's relink means are not staged. All three stay open for any public release.

**Alternatives.** (a) Rebuild the codec stack from source — a product non-goal.
(b) Ship without recording a position — rejected: the gap would travel silently.
(c) Claim the vendored recipe clears F01 — rejected: no recorded baseline means
no reproduction.

**Revisit if.** The acceptance's scope changes (central IT, another department,
public release, distribution outside the university) or the codec stack changes;
a vcpkg baseline makes the recipe reproduce; or a later stage supplies the
corresponding sources / relink means.

---

## D31 — The IT one-pager ships inside the AppImage and states the licence position verbatim from the notices

**Context.** The page this department's IT staff read before allowing the binary
on staff machines has to answer five questions on its own: what the app does,
where it writes, what was proven about the network, what the licence position
is, and how to run and check the file. A page that lives only beside the
AppImage dies with the email attachment and the covering note; a page that lives
only inside the artifact is invisible to the reader who was handed a bare file.
The licence position is the written decision D30 records in
`THIRD-PARTY-NOTICES.md` §7 as the `Alpha position:` line, and a second copy of
that sentence is a chance to soften or drift from what the PM actually accepted.

**Decision.** `IT-ONE-PAGER.md` is delivered twice: as a file handed over beside
the AppImage, and byte-identical inside it at
`/usr/share/doc/heic-image-converter/IT-ONE-PAGER.md` through
`bundle.linux.appimage.files`. The licence section copies the `Alpha position:`
line byte-for-byte from the notices; `scripts/verify-one-pager.sh` compares the
two files and fails naming the missing marker and the file, so a reworded
acceptance cannot travel silently. That check runs in `scripts/ci.sh trust`, and
`scripts/appimage/check.sh` additionally asserts the packaged copy is
byte-identical to `git show HEAD:IT-ONE-PAGER.md`. The page is written for this
department's IT staff, not for central IT and not for staff, because that is the
scope the acceptance names; wider distribution reopens D30.

**Cost.** One more bundled file — a ninth document under the doc directory,
outside the eight-file licence set whose count stays unchanged — and two copies
of every claim instead of one. The content check is a second copy of the page's
facts, so a fact change means editing the page and the check together, and an
`Alpha position:` change means editing `THIRD-PARTY-NOTICES.md` and the page
together. A builder who edits only one of the two gets a failure from the trust
gate.

**Alternatives.** Ship the page only beside the artifact (rejected: nothing
keeps the claim with the binary it describes); ship it only inside the artifact
(rejected: the reader receives a file and a covering note, not an extraction
exercise); let the page paraphrase the licence position (rejected: a paraphrase
drifts from the decision it reports); write it for university central IT
(rejected for this alpha: the in-writing acceptance is scoped to this
department, and the page must not imply a clearance that does not exist).

**Revisit if.** The acceptance's scope widens to central IT or beyond the
university; `/usr/share/doc/heic-image-converter/` stops being the right place
for the delivered documents; or the check starts asserting prose that has to
change for a legitimate rebuild.

---

## D32 — The Windows exe links the dynamic MSVC CRT

**Context.** The committed Windows codec archive is the one prebuilt artifact
this product does not build itself, and it was built against the dynamic MSVC
runtime: `lib/heif.lib` inside
`src-tauri/vendor/heif-bundles/bundle_windows_x64.zip` carries
`/FAILIFMISMATCH:"RuntimeLibrary=MD_DynamicRelease"` and
`/DEFAULTLIB:"msvcprt"`, so its objects expect the DLL runtime and name the C++
runtime library. Tauri 2.12 defaults `build.windows.staticVCRuntime` to `true`,
which links `libcmt`/`libvcruntime` and the static C++ runtime; linking the
archive into that build fails with
`LNK2038: mismatch detected for 'RuntimeLibrary'`. The only alternative to the
dynamic CRT is rebuilding libheif, libde265, and x265 from source, which is a
product non-goal (D30's position on the codec stack is unchanged).

**Decision.** Set `"build": { "windows": { "staticVCRuntime": false } }` in
`src-tauri/tauri.conf.json` and ship the exe linked against the dynamic CRT. The
PM accepted this on 2026-12-11, with the runtime requirement below.

**Consequences.** The exe needs the Microsoft Visual C++ 2015–2022
Redistributable (x64) on the machine, and the portable zip does not ship it:
shipping the runtime is a product non-goal, and a copy beside the exe would also
be a redistribution decision this alpha has not made. Feature 03's live run is
where the university machine is checked for it; an absent runtime is a finding
for a remediation feature, not a silent sidecar. The Windows dependency inventory
excludes the runtime, because the repository does not ship it. No conversion, UI,
settings, metadata, or IPC behavior changes; this is one build setting and the
prerequisite it creates.

**Alternatives.** Rebuild the codec stack with a static CRT (a product
non-goal and a new supply chain); ship the redistributable's DLLs in the zip
(rejected: an unrecorded redistribution and a duplicate runtime); keep Tauri's
default and let the link fail (no artifact at all); switch the Windows target to
MinGW to match a different archive (rejected: MSVC is the supported Tauri
Windows toolchain and the archive is MSVC).

**Revisit if.** A rebuilt codec archive is committed with a static CRT, at which
point `staticVCRuntime` can return to Tauri's default and the prerequisite
disappears; or feature 03 finds the runtime missing on the target machine, which
reopens this as a remediation feature.

---

## D33 — The Windows zip's entry names are written, not inherited from the host

**Context.** Feature 01's spec said to zip the staged folder with
`Compress-Archive` so the archive has one top-level folder. `Compress-Archive`
takes each entry name's separator from the host: on Windows PowerShell 7 that is
`/`, and on Windows PowerShell 5.1 it is `\`. A 5.1-built archive therefore
carries entries like
`heic-image-converter-0.1.0-windows-x64\licenses\GPL-2.0.txt`, and an extractor
that splits entry names only on `/` sees one flat file name, so "one top-level
folder" holds only on the host that wrote it. The gate has to work on a plain
Windows build machine, which may have only Windows PowerShell 5.1, so inheriting
the separator would either make the archive's shape host-dependent or force the
gate to refuse 5.1.

**Decision.** `scripts/windows/package.ps1` writes the archive entry by entry
with `System.IO.Compression`, prefixing each relative path with the stage
folder's leaf name and replacing `\` with `/`. Those assemblies are already
present on 5.1 (`Add-Type -AssemblyName System.IO.Compression` and
`System.IO.Compression.FileSystem`), so this adds no dependency. The gate then
asserts that no entry name contains a backslash, extracts the zip it wrote, and
re-hashes every file against the stage.

**Consequences.** The archive has the same entry names under Windows PowerShell
5.1 and 7, and "one top-level folder" is true on any extractor. The cost is
about forty lines of archive code in the gate instead of one cmdlet call,
exercised on every `package-windows` run by the separator assertion and the
round-trip check.

**Alternatives.** Keep `Compress-Archive` and refuse Windows PowerShell 5.1
(rejected: the gate is meant to run on a plain Windows build machine);
keep it and post-process the entry names (there is no supported way to rename
entries without rewriting the archive anyway); ship the wrong-shaped zip and
tell readers to use `Expand-Archive` (rejected: the artifact leaves the machine
and must not depend on one extractor).

**Revisit if.** Windows PowerShell 5.1 is dropped as a supported host and
`Compress-Archive`'s output is proven forward-slash on the only host left, or
the packaging gate moves to a tool that owns entry naming.

---

## D34 — FAT/exFAT publishes through check-then-rename, and a complete file is never failed by temp cleanup

**Context.** Two Windows publish bugs sat outside the NTFS path the atomic-write
suite exercises. First, `publish_no_clobber` treated only
`ErrorKind::Unsupported` and `PermissionDenied` from `hard_link` as "this
volume has no hard links". FAT32 and exFAT reject `CreateHardLinkW` with
`ERROR_INVALID_FUNCTION` (raw OS error 1), which Rust maps to an uncategorized
`ErrorKind` — so on a USB stick or camera card the fallback never ran and every
output failed with `could not write file`. Second, after `hard_link` succeeded,
the temp unlink was part of the success path. If `remove_file(temp)` failed —
plausible on Windows when antivirus or the search indexer holds the freshly
written file — the row was reported as failed even though the complete file was
already published at its target and a user could open it.

**Decision.** Split publishing into `publish_via_link`, `publish_fallback`, and
`lacks_hard_links`. `lacks_hard_links` accepts `Unsupported` and
`PermissionDenied` as before and, on Windows only, raw OS error 1
(`ERROR_INVALID_FUNCTION`); those link errors fall through to an existence
check under the planner's case-folded `path_key` followed by `std::fs::rename`.
`AlreadyExists` keeps its no-clobber refusal (`could not write file: <name>
already exists`, existing bytes untouched), and any other link error still
reports `could not write file: <err>`. When the link succeeds, the unlink is
attempted once, its result is ignored, and the publish returns success.
`write_atomic` disarms its `TempCleanup` guard on success, so the remaining
hidden `.hic-<pid>-<seq>.part` is not deleted later either.

**Consequences.** Writing outputs on FAT32/exFAT works instead of failing on
every file, with the documented best-effort check-then-rename race: a file
created between the existence check and the rename can still be replaced. A
successful link with a failed unlink never reports a complete published file as
failed; the hidden temp stays on disk and is inert — `scan.rs` skips hidden
entries, the next write picks a new temp name, and the disarmed guard does not
remove it — at the cost of an occasional stray `.part` file taking space until
someone deletes it. A write that fails before a successful publish still removes
its temp through the guard. The exFAT trigger is unit-proven through the error
code because no hosted runner has a FAT/exFAT volume; the fallback body is
tested on NTFS/tmpfs.

**Alternatives.** Treat every link error as "no hard links" (rejected:
`AlreadyExists` would fall into check-then-rename and could clobber the file
that appeared); match only `Unsupported`/`PermissionDenied` (rejected: leaves
FAT32/exFAT failing on every output); fail the row when the temp unlink fails
(rejected: tells staff a complete, openable file failed); retry or delay on
unlink failure (rejected: no bound is guaranteed while another process holds
the file, and the published result is already correct); sweep stray temps on
next launch (unnecessary for correctness, since they are hidden and the temp
names are unique).

**Revisit if.** Rust later maps Windows raw error 1 to a categorized kind, so
the raw-code clause could go dead (the Windows test asserts the kind is
uncategorized, so the failure is not silent); a platform surfaces a different
error for a link-less filesystem; or stray `.part` files from unlink failures
become a support or disk-space problem that justifies a cleanup pass.

---

## Open questions for the PM

1. ~~Is metadata preservation a feature or a non-goal? (Affects D8 and the
   privacy pitch.)~~ Resolved 2026-11-30: keep the capture date and colour
   profile, drop GPS and everything else (D8 update).
2. Is HEIC *output* actually required long-term, given the GPL constraint?
3. Should the app own the `.heic` file association (D14)?
4. What is the realistic batch ceiling — 50 photos, 5,000? (Affects D6, D15,
   and whether a job queue with resume is needed.)
5. Are Windows and macOS first-class from day one, or is Linux the only target
   until the design settles?
