# Build, test, and release

## Prerequisites

- **Rust** 1.90+ (edition 2024). Verified with 1.99.1. The minimum moved
  from 1.85 because `tauri-plugin-single-instance` 2.5.5 and
  `tauri-plugin-dialog` 2.8.4 both report `rust-version = "1.90"` in
  `cargo metadata` for the locked packages; the plugin crate README's 1.94
  figure is not what the locked package declares.
- **Node** 20.19+ or 22.12+ (matching Vite 8's `engines.node`; this project
  declares the same range in `package.json`). Verified with 26.13.1.
- **Tauri v2 system dependencies** for the host OS.
- **XDG desktop portal backend plus `zenity`** on Linux for the native picker.
  `tauri-plugin-dialog` is built with the `xdg-portal` feature, so the picker
  is the desktop's portal dialog and `zenity` is the fallback. A missing
  prerequisite makes the picker cancel silently rather than throw.
- **C/C++ toolchain** for linking the static codec bundle (the normal Rust
  toolchain is enough on Linux and macOS; Windows needs the MSVC build tools).
- **Bash** — `scripts/ci.sh` and `scripts/heif-artifacts.sh` run on the bash 3.2
  that ships as macOS's `/bin/bash` as well as on newer bash; no Homebrew bash is
  required. On Windows they run under Git Bash; see
  [Windows build](#windows-build).

Linux (Arch, as used for development):

```bash
sudo pacman -S --needed webkit2gtk-4.1 libsoup3 gtk3 librsvg base-devel \
  xdg-desktop-portal xdg-desktop-portal-hyprland xdg-desktop-portal-gtk zenity
```

Use the portal backend for your compositor (`xdg-desktop-portal-hyprland` on
Hyprland, `xdg-desktop-portal-gnome` on GNOME, and so on) plus
`xdg-desktop-portal-gtk` as the general fallback; `zenity` is the dialog
fallback when the portal is unavailable.

Linux (Debian/Ubuntu, as used in CI):

```bash
sudo apt-get install -y libwebkit2gtk-4.1-dev libappindicator3-dev \
  librsvg2-dev patchelf libgtk-3-dev libsoup-3.0-dev \
  xdg-desktop-portal xdg-desktop-portal-gtk zenity
```

Windows: Windows 10/11 x64, the Microsoft Edge WebView2 Evergreen Runtime, the
Microsoft Visual C++ 2015–2022 Redistributable (x64), Visual Studio Build Tools
with the C++ workload and the Windows SDK, and Git Bash for the gates. macOS:
Xcode command line tools. The full Windows list is in
[Windows build](#windows-build).

## The codec artifact

The codec is a prebuilt **static** archive (libheif + libde265 + x265) per
target, published as release `26.10.1` of
`github.com/vegidio/binaries-heif`. The pin is
`src-tauri/vendor/heif-bundles/manifest.json`: it records all eight target
archives with the archive's byte length and SHA-256, plus the SHA-256 of the
static library inside each one. The manifest is hand-authored; no script
rewrites it.

`heif-rs` itself is vendored at `src-tauri/vendor/heif-rs/` and wired in with
`[patch.crates-io]`. Upstream's build script downloads and extracts the archive
with no checksum, and it runs before our own `build.rs`, so patching the crate is
the only place the check can sit where a plain `cargo build` cannot step around
it. `VENDORED.md` records the delta from the published 26.10.3 source. The crate
requirement is exact (`"=26.10.3"`), so the wrapper cannot resolve to another
version.

The upgrade procedure — when a bump is justified, the S0–S9 steps, verification,
and rollback — is [UPGRADE-HEIC.md](UPGRADE-HEIC.md).

What gets verified:

- **Before extraction** — the archive's SHA-256 against the manifest row. A
  mismatch fails the build with the archive name, both hashes, and the
  `scripts/heif-artifacts.sh fetch` command that re-fetches it.
- **Every time the codec build script runs** — the extracted `lib/libheif.a`
  (`lib/heif.lib` on MSVC) against the manifest's `lib_sha256`, and every file
  in the extracted `include/` tree against the same member of the archive it
  came from. `heif.h` pulls in 17 sibling headers that bindgen parses
  transitively, so all of them are codegen inputs and all of them are checked.
  That is what keeps a writable `target/` from redefining the FFI declarations
  while every library hash stays green: a poisoned header fails the build
  naming the file and the cache directory to delete, and a file the archive
  does not hold fails too. Extraction is keyed by the archive hash
  (`binaries-heif-bundle-<release>-<sha12>`), so a cache hit can only be the
  extraction of the archive that run verified. `bindings.rs` is then generated
  from that verified tree and written with a `bindings.rs.sha256` sidecar (both
  only when their bytes change); the `include/` directory and both bindings
  files are declared to cargo as inputs, so editing or deleting either forces a
  rerun instead of leaving a stale copy to be compiled.

Cargo does not re-run a build script whose inputs are unchanged;
`scripts/heif-artifacts.sh verify` is the on-demand re-check of the same
archive, library, include/ tree, and bindings checks.

Four archives are committed in the repository — the targets this product ships
and CI builds: Linux x64, macOS x64, macOS arm64, and Windows x64 (about 18 MB
total). For those, the build resolves the archive from
`src-tauri/vendor/heif-bundles/` and never reaches for the network. A missing
committed archive is a build error naming the archive, the path it belongs at,
and the `scripts/heif-artifacts.sh fetch` command that restores it; the build
does not fall back to a download. The other four (`linux_arm64`,
`windows_arm64`, and the two MinGW targets) are hash-pinned but not committed:
building for one of those targets downloads the archive from the pinned release
on first use and verifies it before extracting. MSVC targets use the `windows`
archive; GNU targets use `mingw`.

The offline claim for the Rust half of a clean checkout is stated once, in
[Offline builds](#offline-builds).

Two subcommands re-check the pin by hand:

```bash
scripts/heif-artifacts.sh verify
scripts/heif-artifacts.sh fetch bundle_linux_arm64.zip
```

`verify` checks each committed archive's byte length and SHA-256, then every
bundle it finds with a `find` over `src-tauri/target` and, when it is set,
`$CARGO_TARGET_DIR`: every `*/build/heif-rs-*/out/binaries-heif-bundle-*/`
directory in any layout cargo produces — `target/<profile>/build/…`, the
`--target` layout `target/<triple>/<profile>/build/…`, and anything deeper.
Both trees are scanned when the variable is set, so a warm default tree does not
hide the redirected one. A relative `CARGO_TARGET_DIR` is resolved against the
repository root, because this script runs from there while cargo resolves the
same value from `src-tauri`; a set value that is not a readable directory makes
`verify` exit 1 naming the variable and the path it resolved to, rather than
scanning around it. Each root is resolved through symlinks before the walk,
because `find` does not descend a symlinked starting point and a lexical root
would then report a cold cache for a tree that is right there. A root path
containing a newline or carriage return is refused by name: the script cannot
print such a path unambiguously, so it refuses rather than attesting something a
reader cannot see. A `find` that fails — an unreadable subtree, say — fails the
gate naming the root and the `find` status, so a skipped subtree can never shrink
the scan into a passing "found none". `find` output is read NUL-delimited, so a
bundle directory whose own name contains a newline is checked like any other
instead of being merged with a neighbour. Each bundle's library is checked
against the manifest, every
file in its `include/` tree against the same member of the archive that supplied
that library, and `out/bindings.rs` against its recorded `bindings.rs.sha256`.
Libraries are matched by hash, because the cache directory is named for the
codec release and the archive hash, not the target — Linux x64 and arm64 both
ship `lib/libheif.a`. A bundle directory that exists but holds none of the
manifest's libraries is a half-extracted cache and fails; so does a `heif-rs`
build's `out/` that holds no bundle directory at all, because that build ran and
left codegen inputs nothing can attest (a `HEIF_BINARIES_DIR` build leaves
exactly that shape). A bundle-named entry under `out/` that is not a directory —
a symlink or a special file — fails too, named as what it is. Only when no
`heif-rs` build output exists anywhere under the scanned trees is the cache
cold: `verify` then prints
`heif-artifacts: no extracted bundle directories found — nothing attested (cold
cache)` and passes. A `src-tauri/target` that exists but is not a directory is a
named failure, not a cold cache. The cold-cache line is distinct from the
`verified 4 committed archives, N extracted libraries` summary, which reports
the counts it actually checked and must never be read as "checked nothing, all
good". An extracted header whose archive is not committed locally (`committed:
false`) is reported as unattested instead of passing, and an extracted file or
symlink the archive does not hold, a missing extracted header, or a
`bindings.rs` without its digest sidecar all fail. `verify` exits 1 on any
mismatch, printing expected and actual values plus a `fix:` line.
`fetch <archive>` downloads one archive from the pinned release into
`src-tauri/vendor/heif-bundles/` and keeps it only if its byte length and SHA-256
match; a bad download is deleted and the script exits 1. Neither subcommand
writes the manifest.

`HEIF_BINARIES_DIR` remains the documented local/custom-build override: point it
at a directory containing `include/` and `lib/`, and the build uses it as-is,
skipping the manifest. That directory sits outside the pin — the build checks
only that `include/` and `lib/` exist, and hashes nothing under it — so point the
override only at a codec build you trust.

```bash
HEIF_BINARIES_DIR=/path/to/extracted cargo build --release
```

That build extracts nothing into `target/`, so its `heif-rs` build directory holds
an `out/` with no `binaries-heif-bundle-*` and `scripts/heif-artifacts.sh verify`
reports it as unattestable (`has no extracted bundle directory`). Delete that
`heif-rs-*` build directory before relying on the gate, or keep override builds
in their own `CARGO_TARGET_DIR`.

`scripts/ci.sh offline` refuses the override, and `CARGO_TARGET_DIR` with it: a
non-empty value of either variable makes the gate exit 1 before it measures free
space or clones, naming the variable, its value, and what a pass under it would
fail to prove. It unsets both in the child command as well, so a variable
exported after the check cannot reach the build, and it prints the effective
codec source (`src-tauri/vendor/heif-bundles/manifest.json`, the committed
archives) and target directory (`src-tauri/target` inside the clone) before the
build starts. The remedy is:

```bash
env -u HEIF_BINARIES_DIR -u CARGO_TARGET_DIR scripts/ci.sh offline
```

`trust` is unchanged by the refusal and still behaves as described above: a set
`CARGO_TARGET_DIR` is scanned alongside the default tree, and a
`HEIF_BINARIES_DIR` build's `out/` is reported as unattestable rather than
passing.

The Rust and build gates in `scripts/ci.sh` pass `--locked`
(`cargo test --locked`, and `npm run tauri -- build --no-bundle -- --locked`),
so CI resolves only what `Cargo.lock` already records: a requirement change that
would shift the lockfile fails the gate instead of re-resolving.

### Codec recipe (reference only)

`src-tauri/vendor/heif-bundles/recipe/` holds the six files of the upstream
`binaries-heif` `26.10.1` build recipe — `build.yml`, the four
`actions/{linux,macos,mingw,windows}/action.yml` files, and `bundle.sh` — copied
and hash-pinned in `recipe/SHA256SUMS`. The build never reads, fetches, or
executes it, and no CI script, Tauri config, or `heif-rs` build step names the
path. The recipe installs the codec through vcpkg with no recorded baseline, so
it does not reproduce the committed archive. The alpha's position on the
obligations that gap leaves open is in
[THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) §7.

## Develop

```bash
npm install
npm run tauri dev
```

Dev mode loads the frontend from Vite on `http://localhost:1420` with HMR. Those
origins live in `devCsp`, which `tauri dev` selects; the shipped `csp` names only
the app's own assets and Tauri IPC, and `tauri build` embeds that one. See
[Content security policy](#content-security-policy).

Seed the queue from the command line. The second `--` separates the app's
arguments from the runner's, so only what follows it reaches the app:

```bash
npm run tauri -- dev -- -- /path/to/photos
```

`tauri dev --help` states the form directly: `tauri dev -- [runnerArgs] --
[appArgs]`. Without the second `--`, the path lands in the runner's argument
list and never enters the queue.

## Test

```bash
npm test             # frontend unit tests (Vitest + jsdom)
npm run build        # tsc --noEmit equivalent + Vite production build
cd src-tauri && cargo test
```

Rust tests cover the conversion core, path planning, rotation, 8-bit PNG
normalization, estimate math, and the pinned codec manifest. They create real
HEIC/JPEG/PNG files in temporary directories. A headless backend integration
suite covers folder scanning (recursion, hidden and system entries, dedupe, the
20,000-file cap, mixed roots), thumbnail generation, batch conversion with
mirrored output, cancellation through the pre-set flag, and per-file failure
isolation — no window, network, or external tool involved. A corpus integrity
suite also replays the committed images in `src-tauri/tests/fixtures/` against
their manifest.

Frontend tests have two layers. The pure logic in `src/format.ts`,
`src/machine.ts`, `src/rows.ts`, and `src/settings.ts` is covered directly: byte
formatting, target-pixel math, the estimate key/lifecycle, settings parsing,
serialisation, first-run migration, durable writes, the window state machine,
and the outcome-to-row mapping. `src/App.test.tsx` drives the real window through
the staff path against a fake Tauri backend (dialog, events, webview, and
`src/api.ts`), and `src/test/` holds the setup, fixtures, and harness that render
it. `npm run test:watch` keeps Vitest running and re-runs on change.

The measured suite at the time of writing:

```
src/App.test.tsx
src/errors.test.ts
src/format.test.ts
src/machine.test.ts
src/rows.test.ts
src/settings.test.ts
→ 6 test files passed, 153 tests passed
```

Formatting:

```bash
cd src-tauri && cargo fmt --check
```

That check is part of the Rust gate below: unformatted code fails
`scripts/ci.sh rust` and the `rust` CI job.

### Gates

`scripts/ci.sh` is the one entry point CI and a developer machine share. It
resolves the repository root from its own path, so it runs from any directory:

```bash
scripts/ci.sh trust      # committed codec archives, extracted libraries, and the vendored heif-rs lock entry
scripts/ci.sh frontend   # npm test, then npm run build
scripts/ci.sh rust       # cargo fmt --check, then cargo test --locked (in src-tauri)
scripts/ci.sh build      # npm run tauri -- build --no-bundle -- --locked
scripts/ci.sh offline    # clone HEAD and prove the Rust gate with no route to the network (not part of `all`)
scripts/ci.sh package    # build the distributable AppImage from HEAD in a pinned 24.04 image, check it, launch it with the network removed, and prove the no-network runtime (not part of `all`)
scripts/ci.sh package-windows  # Windows only: build the release exe and write the portable zip to src-tauri/target/windows/ (not part of `all`)
scripts/ci.sh all        # trust, then frontend, then rust, then build; stops at the first failure
```

The fast gates above install nothing and delete nothing. On a fresh checkout run
`npm ci` first; the script will not do it for you. The `offline` gate is the
exception: it clones HEAD into a temporary directory and removes the clone when
it exits (see [Offline builds](#offline-builds)). It also refuses to start when
`HEIF_BINARIES_DIR` or `CARGO_TARGET_DIR` is set, because either one changes what
a pass would describe; the remedy is one line:

```bash
env -u HEIF_BINARIES_DIR -u CARGO_TARGET_DIR scripts/ci.sh offline
```

`--help` lists the subcommands; a missing or unknown one exits 2.

The gate inventory, and where each one runs:

- **Trust** — `scripts/ci.sh trust`: `scripts/heif-artifacts.sh verify` over the
  four committed archives and every already-extracted `lib/libheif.a`
  (`lib/heif.lib` on MSVC) under the default and `CARGO_TARGET_DIR` trees, then
  the `heif-rs` entry in `Cargo.lock`. It runs as
  a step in the `rust` and `build` jobs before their gates, and first in `all`.
  A `CARGO_TARGET_DIR` that is set but unreadable fails `trust`, because
  `verify` refuses rather than certifying a tree it did not scan; a
  `CARGO_TARGET_DIR` that is unset or readable changes nothing about the four
  committed archives the gate requires.
- **Frontend** — `npm test`, then `npm run build`. A failing expectation fails
  the test half; a `tsc` error fails the build half.
- **Rust** — `cargo fmt --check`, then `cargo test --locked`, both with
  `src-tauri` as the working directory. Formatting is a gate.
- **Release build** — `npm run tauri -- build --no-bundle -- --locked`. The
  binary compiles in release mode; `--no-bundle` means no `.deb`, `.rpm`, or
  AppImage is produced, which keeps the gate to the compile it is meant to
  prove.
- **Offline** — `scripts/ci.sh offline` in its own job, on pushes to `main` and
  manual dispatch but never on a pull request (see
  [Cross-platform builds](#cross-platform-builds)). It is not part of `all`, and
  it refuses to run with `HEIF_BINARIES_DIR` or `CARGO_TARGET_DIR` set (see
  [Offline builds](#offline-builds)).
- **Package** — `scripts/ci.sh package` builds the distributable AppImage from
  `HEAD` inside the pinned image, checks it, then launches it as uid 1000 in the
  clean desktop image with the network removed, audits the traced process tree,
  and requires an injected network call to fail the same audit. It is not part
  of `all` and has no CI job; see
  [The distributable AppImage](#the-distributable-appimage) and
  [No-network proof](#no-network-proof).
- **Windows package** — `scripts/ci.sh package-windows` runs on Windows under Git
  Bash or MSYS2 only. It builds the release exe from a clean `HEAD`, generates
  the Windows dependency inventory, stages the exe and nine documents, writes the
  zip and its `.sha256` to `src-tauri/target/windows/`, and extracts the zip it
  wrote to re-hash every file. It is not part of `all` and runs in CI's
  `Windows portable zip` job; see [Windows build](#windows-build).

What the trust gate asserts is deliberately narrow: it owns the committed
archives' bytes, the extracted libraries and `include/` trees, the bindings
digest the build script recorded, and the `heif-rs` lock entry
(`26.10.3`, vendored path package, no source, no checksum). It does not read
`src-tauri/Cargo.toml`, and it does not judge whether some other dependency
moved. A requirement the lock cannot satisfy is caught by `--locked` in the Rust
gate, which refuses to rewrite `Cargo.lock`. The gate is not a claim that "every
dependency" is checked; the table traces each pin to the check that asserts it:

| Pin | Value | Asserting check |
|---|---|---|
| crate requirement | `heif-rs = "=26.10.3"` | the `the_crate_pin_matches_the_vendored_copy` test in `cargo test` |
| resolved lock entry | `26.10.3`, path package, no source/checksum | `scripts/ci.sh trust` |
| archive release and per-archive hashes | `26.10.1`, eight entries | the `codec_artifacts` tests in `cargo test`, plus `trust` for the four committed archives' bytes |
| extracted library hashes | `lib_sha256` per archive | `scripts/ci.sh trust` via `scripts/heif-artifacts.sh verify` |
| extracted include/ tree | every `include/` entry of the archive | the vendored build script on every run, plus `trust` via `scripts/heif-artifacts.sh verify` |
| generated bindings | the digest in `bindings.rs.sha256` | the vendored build script on every run, plus `trust` via `scripts/heif-artifacts.sh verify` |

`cargo clippy` is not a gate. `cargo clippy --all-targets` currently reports 5
pre-existing warnings in the backend (4 `collapsible_if` in `convert.rs`, 1
`redundant_closure` in `scan.rs`) and exits 0. Those are separate cleanup work;
gating on them now would fail every change until they are fixed.

### Deliberate-break drill

On 2026-11-18 each gate was broken on purpose in a clean copy, run, then
restored. The failure lines are observed output, not predictions:

| Break | Gate | Failure signature | Restored |
|---|---|---|---|
| `format.test.ts` expectation `1.5 KB` → `1.6 KB` | frontend tests | `FAIL  src/format.test.ts > formatBytes > …`, exit 1 | exit 0 |
| new `src/ci-drill-type-error.ts` with `export const drill: number = "not a number";` | frontend build | `error TS2322: Type 'string' is not assignable to type 'number'`, exit 2 | exit 0 |
| `"png"` match arm in `formats.rs` misindented | Rust formatting | `Diff in …/src-tauri/src/formats.rs:23:`, exit 1 | exit 0 |
| `assert!` inverted in the `quality_steps_increase` test | Rust tests | `test formats::tests::quality_steps_increase ... FAILED`, exit 101 | exit 0 |

The TypeScript break was a new file under `src/`, which does not match the
Vitest include pattern: the tests still passed and only `tsc` failed, so the
build half of the frontend gate is isolated. The inverted Rust assertion was
left correctly formatted on purpose, so rustfmt passed and the failure landed on
the test gate.

`all` was checked for short-circuiting too: with a failing `src/stop.test.ts`
added, it exited 1 after `==> Frontend tests` and printed no
`==> Rust formatting` banner — no later gate ran.

The drill ran in a copy made without local build output:

```bash
clean_dir="${CI_CLEAN_DIR:-${TMPDIR:-/tmp}/heic-ci-clean}"
rm -rf "$clean_dir"
rsync -a --exclude .git --exclude node_modules --exclude dist \
  --exclude src-tauri/target ./ "$clean_dir"/
cd "$clean_dir" && npm ci && scripts/ci.sh all
```

`CI_CLEAN_DIR` had to point at a disk-backed path, because `/tmp` on the
development machine is a 16 GB tmpfs with 8.2 GB free. In that copy the gates
passed cold: frontend 1 s, Rust 67 s, release build 236 s. The release build in
the copy produced `src-tauri/target/release/heic-image-converter` (15,093,664
bytes) and no `bundle/` directory.

What that proves and what it does not:

- It proves the gates need no local build artifacts: no `node_modules`, `dist`,
  or `src-tauri/target` were copied in, and both test gates and the release
  build pass from scratch.
- The `rsync` copy alone does not prove the set of committed files is sufficient,
  because it copies untracked files too. The hosted run below does prove it.
- The three-job workflow (as it stood before the trust gate) has now run on
  GitHub. Commit `469b77d` ("Add the stage 00 test baseline and verification
  pass") was pushed to `main` on 2026-11-18 and
  [run 44364382930](https://github.com/DarticusMaximus/heic-image-converter/actions/runs/44364382930)
  went green on all three jobs from a fresh checkout: Frontend 12 s, Release
  build 6 m 16 s, Rust 22 m 32 s (cold). Before that, the previous single-job
  workflow ran once on 2026-11-17 at `972c3d9`; that run exercised the old
  workflow only.
- The release build took 236 s cold locally and 6 m 16 s on the hosted runner.
  The Rust job's cold 22 m 32 s used 56 % of the limit then in force; both jobs
  sat inside their limits. The Rust limit has since been raised for the cold
  Windows compile (see [Cross-platform builds](#cross-platform-builds)), so its
  margin is wider now, not narrower. Watch it if the suite grows.

### The trust gate's deliberate breaks

On 2026-11-19 the trust gate was broken four ways, each run recorded under
`docs/verification/2026-11-19/trust-gate/`, then restored:

| Break | Fails | Observed signature | Restored |
|---|---|---|---|
| one byte appended to `src-tauri/vendor/heif-bundles/bundle_linux_x64.zip` | `trust` | `heif-rs: bundle_linux_x64.zip has the wrong size` and `failed its checksum`, with expected and actual values and a `fix:` line; exit 1 | `git checkout --` the archive; the log confirms it is byte-identical to the committed blob and `git status` is empty (green from `trust-green.log`; no gate rerun) |
| one byte appended to an extracted `target/debug/build/heif-rs-*/out/binaries-heif-bundle-26.10.1/lib/libheif.a` | `trust` | `heif-rs: <that path> failed its checksum`, the candidate expected hashes, the actual hash, and a `fix:` line; exit 1 | delete the `heif-rs-*` build directory and rebuild; the re-extracted library hashes to the manifest value and `trust` passes |
| `Cargo.lock`'s `heif-rs` version changed to `26.10.2` | `trust` | `trust gate: heif-rs is locked to 26.10.2; expected 26.10.3`; exit 1 | `git restore -- src-tauri/Cargo.lock`; the log confirms the SHA-256 matches HEAD and `git status` is empty (green from `trust-green.log`; no gate rerun) |
| `heif-rs = "=26.10.3"` changed to `"=26.10.2"` in `src-tauri/Cargo.toml`, run as `rust` | `rust` | `error: failed to select a version for the requirement heif-rs = "=26.10.2"`, exit 101; `26.10.2` was never published, so the resolver refuses first. The same edit against the published `26.10.1` produces the `--locked` refusal: `error: cannot update the lock file … because --locked was passed`, exit 101 | `git restore -- src-tauri/Cargo.toml`; `cargo build --locked` exits 0 |

`trust-green.log` is the clean control. `tamper-archive.log` and
`tamper-library.log` hold the first two breaks, and `pin-drift.log` holds the
lock edit and the requirement edit under separate headings, each with its
restore. The failure lines above are copied from those logs, not predicted.

### Regenerating the fixture corpus

`src-tauri/tests/fixtures/` holds 47 fixtures: 45 decodable synthetic images
plus two corrupt inputs, alongside `manifest.json` (pins each fixture's bytes and
SHA-256 and the one ICC asset), `README.md` (the corpus documentation),
`generate.sh` (the generator), `patch-exif-orientation.py` (the EXIF helper), and
the `icc/` asset directory. Regenerate only when a fixture genuinely needs to
change:

```bash
(cd src-tauri/tests/fixtures && ./generate.sh)
cd src-tauri
cargo test -- --ignored update_fixture_manifest
cargo test
```

`generate.sh` needs ImageMagick 7 (`magick`), `heif-enc`, `heif-info`, `exiv2`,
and Python 3 (`python3`); it fails before drawing anything if one is missing.
Those are developer-machine tools only: CI never installs or runs them, and
`cargo test` reads the committed fixtures and manifest — no external tooling, no
network access.

The generator stages every file in a scratch directory and installs only after
all recipes and postconditions pass. It never rewrites a committed fixture
silently: when regenerated bytes differ it names the files and exits with the
`ALLOW_FIXTURE_CHANGES=1` message instead of copying anything; set that variable
only to accept a change you intended. `patch-exif-orientation.py` exists because
`heif-enc` turns a source JPEG's EXIF into container rotation and `exiv2` cannot
write BMFF, so the EXIF-only HEIC is produced by encoding and then patching the
tag in place.

The generator is deterministic: use only deterministic operators (never
`plasma:` or `+noise`, which ImageMagick seeds from the clock), always write PNGs
with `-define png:exclude-chunks=date,time`, and force `-depth 8 -type
TrueColor` before encoding. Verify with two consecutive runs in a scratch copy;
`diff -r` must be silent.

## Scale measurements

The 200- and 1,000-image conversion bar is a local, recorded benchmark and is
**never a CI job** (feature 06 decision 3): a shared runner cannot produce a
meaningful wall clock, and a full run needs roughly 7 minutes plus a release
rebuild. It is Linux-only — the harness reads `/proc/self/status`, calls
`posix_fadvise`, and uses `mincore`/`mmap` — and needs the **release profile**
(`--release --locked`); a debug build decodes and encodes roughly an order of
magnitude slower, so its numbers are not the bar.

```bash
scripts/scale-check.sh
```

The script resolves the repository from its own path, pins `HIC_SCALE_DIR`, and
refuses a root inside the checkout, a root on tmpfs/ramfs (unless opted in), and
a root whose last path component is not `hic-scale`. It then requires **18 GiB
free** and runs the ignored driver with `HIC_SCALE_ENFORCE=1`, `--test-threads=1`,
and `--nocapture`, teeing to `HIC_SCALE_LOG` when set.

**Root ownership.** The harness writes a `.hic-scale-root` sentinel into a root
on first creation; an existing root without it is refused before anything is
deleted or the free-space check runs, because `batch/`, `batch-200/`, and
`out-*` are only ever removed under a root the harness claimed. A root the
script creates is marked automatically. To adopt a directory you are sure is the
scale root, create the marker once by hand and re-run:

```bash
touch "$HOME/.cache/hic-scale/.hic-scale-root"
```

A failed run removes its `out-*` trees and any `.part` files on exit, printing
each path with its size; `HIC_SCALE_KEEP=1` keeps them. The generated sources
(`batch/`, `batch-200/`, `masters/`) always stay for reuse.

The 18 GiB floor is a measured deviation from the feature spec's 8 GiB: the
observed peak footprint is **~14.4 GiB** — sources 6.54 GiB (`batch/` 5.43 +
`batch-200/` 1.09 + `masters/` 0.03) and outputs ~7.85 GiB (`out-200/` 0.92 +
`out-1000/` 4.62 + `out-cancel/` 2.31) — 2.2× the spec's 3.0 GiB source
estimate. Budget about 18 GiB of free space on a real filesystem; the outputs
are removed after the run unless kept.

| Variable | Meaning |
|---|---|
| `HIC_SCALE_DIR` | Absolute scale root. `scripts/scale-check.sh` defaults it to `$HOME/.cache/hic-scale`; the driver itself (`cargo test … --ignored`) also honours `$XDG_CACHE_HOME`. Never inside the repository, and its last component must be `hic-scale`; an existing root must carry `.hic-scale-root`. |
| `HIC_SCALE_TOTAL` | Slot count for a reduced smoke run; default `1000`. `40` exercises every phase in a fraction of the time, and its numbers are explicitly not the bar — under `HIC_SCALE_ENFORCE=1` a reduced count **fails** the run. |
| `HIC_SCALE_ENFORCE` | `1` turns printed `FAIL` verdicts into a panic and fails the run when the count is not the recipe's 1,000, the root is tmpfs, or the machine is not the reference. `scripts/scale-check.sh` always sets it; without it a run prints the numbers and asserts only the structural invariants. |
| `HIC_SCALE_KEEP` | `1` leaves `out-200/`, `out-1000/`, and `out-cancel/` behind for inspection, including after a failure. |
| `HIC_SCALE_ALLOW_TMPFS` | `1` accepts a tmpfs/ramfs root. A tmpfs wall clock is never the real-disk bar, and the run says so; under enforcement it fails. |
| `HIC_SCALE_LOG` | Path to tee the run's output to. |

The driver prints the machine fingerprint (CPU model, logical CPUs, RAM,
filesystem), the disk, the batch size, the scan-start and conversion-start
eviction readings, a Markdown table per phase, and a `PASS`/`FAIL` verdict
block. Only the named reference machine
(`Intel(R) Core(TM) Ultra 7 268V`, 8 logical CPUs) produces the bar; every other
machine's numbers are labelled. The current evidence is
`docs/verification/2026-11-25/SCALE.md`.

Generated batches, masters, and outputs live outside the checkout, so
`git status --porcelain` stays free of them.

## Offline builds

`scripts/ci.sh offline` proves one claim: the Rust gate — `cargo fmt --check`,
then `cargo test --locked` — compiles the library, the binary, and every test
target from a `git clone` of HEAD with no route to the network. The clone is
built with `CARGO_NET_OFFLINE=true` and inside a network namespace, after a
two-sided positive control: a probe to `1.1.1.1:443` must reach the network
outside the sandbox and must fail inside it.

One online step comes first. `cargo fetch --locked` (or any prior build) fills
`$CARGO_HOME`; a bare clone with an empty cargo cache cannot build offline.

```bash
(cd src-tauri && cargo fetch --locked)
scripts/ci.sh offline
```

The gate needs about 8 GiB of free space because it pays for a cold Rust test
build. It works in `${CI_OFFLINE_DIR:-${TMPDIR:-/tmp}}`: below 8 GiB free it
refuses to start, below 12 GiB it warns, and it removes its clone on exit. Point
`CI_OFFLINE_DIR` at an existing disk-backed path when the default `/tmp` is a
small tmpfs — a missing directory is refused, not created:

```bash
mkdir -p "$HOME/.cache/offline-gate"
CI_OFFLINE_DIR=$HOME/.cache/offline-gate scripts/ci.sh offline
```

The gate refuses to certify a run whose inputs it cannot name. A non-empty
`HEIF_BINARIES_DIR` or `CARGO_TARGET_DIR` makes it exit 1 before the disk check
and the clone. The first bypasses the committed manifest and its hashes, so a
pass would not prove the committed codec bytes; the second moves the build out of
the clone, so the copy the gate proves is not the one the clone builds. It unsets
both in the child command as well, and prints the effective source and target
before the build, so a saved transcript says what a pass describes:

```
offline gate: codec source: <clone>/repo/src-tauri/vendor/heif-bundles/manifest.json (committed archives; HEIF_BINARIES_DIR unset)
offline gate: target: <clone>/repo/src-tauri/target (inside the clone; CARGO_TARGET_DIR unset)
```

On a machine that carries either variable, run the gate as:
`env -u HEIF_BINARIES_DIR -u CARGO_TARGET_DIR scripts/ci.sh offline`.

It also needs unprivileged user namespaces (`unshare -rn`) or bubblewrap. It
probes `unshare -rn true` first and then
`bwrap --unshare-net --dev-bind / / true`. Without either, the gate exits 1:

```
offline gate: no network isolation available (need unshare -rn or bwrap)
offline gate: the sandbox still reaches the network; refusing to certify
```

The first when no wrapper can be started, the second when the sandbox still
reaches the network. It never reports a pass it could not prove.

What it does not cover: `npm ci`, Vite, and the Tauri release build still need
the network on a fresh machine. The claim stops at the Rust gate and at targets
whose codec archive is committed; a build for one of the four uncommitted
archives fails inside the gate by design.

The gate proves a commit, not a working tree. The clone carries committed files
only, so a dirty tree prints a warning naming the HEAD SHA the run actually
certified.

`offline` is not part of `all`: it needs warm cargo caches and a cold build, and
the developer gate stays fast.

## Build installers

```bash
npm run tauri build
```

Outputs (Linux):

```
src-tauri/target/release/heic-image-converter                      # binary
src-tauri/target/release/bundle/deb/HEIC Image Converter_*.deb     # ~6 MB
src-tauri/target/release/bundle/rpm/HEIC Image Converter-*.rpm     # ~6 MB
src-tauri/target/release/bundle/appimage/HEIC Image Converter_*.AppImage  # ~105 MB
```

The AppImage is large because it bundles the GTK/WebKit support libraries it
needs to run on systems without them. The deb/rpm rely on system packages.

The Windows deliverable is not a bundle: `scripts/ci.sh package-windows` builds
the release exe with `--no-bundle` and writes the portable zip and its hash; see
[Windows build](#windows-build).

That host-built AppImage is not the distributable one: it carries this host's
glibc floor. See [The distributable AppImage](#the-distributable-appimage).

Bundle settings live in `src-tauri/tauri.conf.json`: product name, identifier,
window size, CSP, targets, category, license, icons. Changing the bundle
identifier moves the settings file (`settings.json` under the app config
directory) and is therefore a data migration, not a rename.

**Flatpak and packaging note (stage 04).** The single-instance plugin's Linux
handoff is a DBus name, so a Flatpak manifest must grant the app's own
`io.darticus.heicconverter.SingleInstance` name (alongside the portal
interfaces the dialog plugin already uses). Without it a second launch cannot
reach the running window. The `.deb`/`.rpm`/AppImage packages must also pull in
or document the XDG-portal backend and `zenity`; the picker is the desktop's
portal dialog, and a missing prerequisite cancels silently.

## The distributable AppImage

`scripts/ci.sh package` is the only path that produces an AppImage meant to
leave the machine. It builds from a committed tree inside a pinned Ubuntu 24.04
container, checks the artifact, then launches it as an unprivileged user in a
stock-desktop container with the network removed and converts three fixtures
under a syscall trace. It is not part of `all` and has no GitHub Actions job: it
needs a container engine, the network (the bundler downloads `linuxdeploy`), and
about 12 GiB of scratch space on every run.

### The floor: Ubuntu 24.04, glibc 2.39

glibc ties a Linux binary to the oldest system it can run on. The AppImage this
host builds with `npm run tauri build` requires `GLIBC_2.43`/`GLIBC_2.44` and
aborts on Ubuntu 24.04 (glibc 2.39) before a window appears. The desktop the
artifact has to run on is a stock Ubuntu 24.04, so it is built inside a pinned
24.04 image and the check refuses any bundled ELF that asks for a symbol above
`GLIBC_2.39`. Changing the base digest, the Rust or Node pin, the artifact's
name, or that ceiling is a decision (D26), not a tidy-up.

The pins live in `scripts/appimage/pins.env`:

| Pin | Value |
|---|---|
| base image | `ubuntu@sha256:168a88cc…c391` (24.04.5 LTS, glibc 2.39) |
| Rust | `1.100.1`, installed from `rustup-init` `1.29.3` verified against `RUSTUP_INIT_SHA256` before it runs |
| Node | `v22.23.5`, verified against `NODE_SHA256` before it is unpacked |
| WebKitGTK | `2.52.6`, asserted against `WEBKIT2GTK_VERSION` in the running container |
| apt set | each named component pinned by `name=version` in `APT_PACKAGES` |
| `libclang-dev` | in the build image; the `heif-rs` build script needs it for bindgen |

The image tag is a content key over the base digest, `scripts/appimage/Dockerfile`,
and `scripts/appimage/pins.env` — `heic-appimage-build:<first 12 hex of that
hash>`, currently `heic-appimage-build:497da38a7313`. Editing any of the three
changes the tag, so the next run builds a new image instead of reusing a stale
one. Every run also compares the container's rustc, Node, and WebKitGTK versions
to the pins before the long build and exits `51` on a mismatch. There is no
manual `docker rmi` step.

### The gate

```bash
scripts/ci.sh package
```

It requires a container engine (`HIC_CONTAINER_ENGINE`, default `docker`, else
`podman`) and the host tools `git`, `tar`, `sha256sum`, `file`, `readelf`; the
host toolchain is never used. It refuses a dirty tree (`git status --porcelain`
must print nothing) because the artifact is built from `HEAD` with `git
archive`, so uncommitted work is not certified.

`CI_PACKAGE_DIR` picks the workspace and defaults to
`${TMPDIR:-/tmp}/heic-package.XXXXXX`. It must be **outside the repository**,
empty or absent, and needs about 12 GiB free (below that it warns and the build
may run out of space). Point it at a disk-backed path when the default `/tmp`
is a small tmpfs:

```bash
CI_PACKAGE_DIR="$HOME/.cache/heic-package" scripts/ci.sh package
```

Three steps run in order, stopping at the first failure:

1. **Build** — `scripts/appimage/build.sh` exports `HEAD`, builds
   `scripts/appimage/Dockerfile` from the pins when its tag is absent, and runs
   `npm ci` then `npm run tauri -- build --bundles appimage -- --locked` as root
   in the container. Tauri runs linuxdeploy with `--appimage-extract-and-run`,
   so the tool AppImages are not FUSE-mounted. On failure the workspace is kept
   for inspection; on success the clone, the container, and the workspace are
   removed.
2. **Check** — `scripts/appimage/check.sh` over the artifact (below).
3. **Clean run** — `scripts/appimage/clean-run.sh` launches it as uid 1000 in
   the clean image (below).

The artifact is copied out of Tauri's bundle directory and renamed:

```
src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage
src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage.sha256
```

`0.1.0` is the `[package] version` in `src-tauri/Cargo.toml`, read by both the
build and the check, so a filename carrying any other version fails the gate.
The build also prints the certified `HEAD`, the base digest, the Rust, Node, and
WebKitGTK versions that ran, the AppImage runtime commit, and the SHA-256 of the
`linuxdeploy` and AppImage output-plugin files the bundler downloaded.

### What the check proves

`scripts/appimage/check.sh <path>` fails closed and names the file and the value
it is unhappy about. It asserts:

- the path is a regular, executable, non-symlink file whose name ends
  `.AppImage`;
- `file` reports a 64-bit x86-64 ELF PIE, and `readelf -d` lists no
  `libfuse.so.2` — the bundled runtime is the static musl one and needs no
  `libfuse2`; every other `NEEDED` entry is printed;
- `--appimage-version` exits 0 and prints a runtime version;
- `--appimage-extract` yields exactly one `.desktop` entry, with
  `Name=HEIC Image Converter`, `Terminal=false`, and a `Categories` list that
  contains `Utility`; `Exec` and `Icon` are non-empty, and the program named by
  `Exec` exists under `usr/bin/`;
- `usr/bin/heic-image-converter` is present and executable, and a PNG icon sits
  at the AppDir root;
- every ELF under `usr/` requires nothing above `GLIBC_2.39`, the sweep reports a
  non-zero ELF count, and an ELF that `file` or `readelf` cannot read fails the
  check instead of being skipped;
- the size is 60–250 MB (a bundle that silently dropped GTK/WebKit is ~15 MB);
- the filename carries the `Cargo.toml` package version.

The glibc sweep reads `readelf --version-info` text, so it can be exercised
without a bad artifact. `scripts/appimage/check.sh --selftest` runs it over two
committed captures in `scripts/appimage/tests/`: one with `GLIBC_2.43`/`2.44`
that must be rejected against 2.39, and one at 2.39 that must pass. It also
proves the comparison is numeric (`GLIBC_2.4` sorts below `GLIBC_2.39`), so a
string compare cannot pass by luck. The selftest runs on every check, not only
on request.

### Content security policy

The webview runs under one of two policies, both single strings under
`app.security` in `src-tauri/tauri.conf.json`. The shipped `csp`:

```
default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ipc: http://ipc.localhost
```

`devCsp` is the same policy plus the two Vite HMR origins, `ws://localhost:1420`
and `http://localhost:1420`; it is byte-identical to the single string that
shipped before the split. Tauri's codegen selects `devCsp` when `dev` is set and
`csp` otherwise (`tauri-codegen` `context.rs`:
`if dev { dev_csp.or(csp) } else { csp }`, dev being
`!cfg!(feature = "custom-protocol")`), so `tauri build` embeds the production
policy and `tauri dev` embeds the development one. The production value names no
development origin.

Two sources in the production policy are allowances that predate the split and
are unchanged. `connect-src 'self' ipc: http://ipc.localhost` is Tauri's IPC —
`ipc:` on Linux and macOS, `http://ipc.localhost` on Windows — plus the
webview's own origin, and no other outbound origin. `img-src 'self' data:`
carries thumbnails, which `load_thumbnail` returns as
`data:image/jpeg;base64,…`, and the bundled same-origin favicon. `style-src` also
keeps `'unsafe-inline'`: two progress bars set their width through React inline
styles (`src/App.tsx:611`, `src/components/SettingsRail.tsx:248`), and Tauri
hashes `<style>` elements but not style attributes. Removing it is out of scope
because no test observes the real policy — jsdom has no CSP — so a silent
unstyled UI would be the failure mode. `script-src 'self'` is the same-origin
bundle; Tauri injects nonces and hashes at compile time, and `'unsafe-eval'` is
not allowed and must not be added.

`cargo test --locked production_csp` (`src-tauri/src/production_csp.rs`) pins
the exact production directives, rejects any development or network origin,
asserts `devCsp` is the production policy plus the two Vite origins and equals
the pre-change string, and checks asset-CSP injection stays on. That `tauri dev`
selects `devCsp` is Tauri's documented code path, cited above, not something the
test executes.

`scripts/appimage/check.sh` proves the artifact, not the config. `check_csp`
reads both policies from `HEAD`, counts the production and dev literals in
`<AppDir>/usr/bin/heic-image-converter` with `grep -aoF | wc -l`, and asserts the
dev policy occurs exactly once and the production policy twice when the dev
policy begins with it (otherwise once). A stale pre-split artifact carries
only the old string, so its production count is 1 and the check fails. It runs
from the artifact path and from `--dir`, `--csp <file>` runs it alone, and
`--selftest` stages a dev-only file (must fail as stale) and a
production-plus-dev file (must pass). It prints
`csp: production x2, dev x1 embedded, no dev origins`.

A blank development window with CSP errors in the console means `devCsp` lost one
of the two Vite origins; the shipped `csp` is not the one `tauri dev` uses. The
recorded run is `docs/verification/2026-12-08/CSP.md`.

### Licences inside the AppImage

The artifact carries the licence set at
`/usr/share/doc/heic-image-converter/`: eight files, copied verbatim from the
repository root at build time.

| Path inside the AppImage | Source in the repository |
|---|---|
| `/usr/share/doc/heic-image-converter/LICENSE` | `LICENSE` |
| `/usr/share/doc/heic-image-converter/THIRD-PARTY-NOTICES.md` | `THIRD-PARTY-NOTICES.md` |
| `/usr/share/doc/heic-image-converter/THIRD-PARTY-DEPENDENCIES.md` | `THIRD-PARTY-DEPENDENCIES.md` |
| `/usr/share/doc/heic-image-converter/licenses/README.md` | `licenses/README.md` |
| `/usr/share/doc/heic-image-converter/licenses/SHA256SUMS` | `licenses/SHA256SUMS` |
| `/usr/share/doc/heic-image-converter/licenses/Apache-2.0.txt` | `licenses/Apache-2.0.txt` |
| `/usr/share/doc/heic-image-converter/licenses/GPL-2.0.txt` | `licenses/GPL-2.0.txt` |
| `/usr/share/doc/heic-image-converter/licenses/LGPL-3.0.txt` | `licenses/LGPL-3.0.txt` |

The map lives in `src-tauri/tauri.conf.json` as
`bundle.linux.appimage.files`. The Tauri CLI runs from `src-tauri/`, so each
source is a `../` path; destinations must sit under `/usr/` or the bundler
silently drops them. Only the AppImage carries this set — `bundle.targets`
stays `"all"`, and the deb/rpm do not include it.

To read the set out of a built artifact:

```bash
./heic-image-converter-0.1.0-x86_64.AppImage --appimage-extract
ls squashfs-root/usr/share/doc/heic-image-converter/
```

`--appimage-extract` writes `squashfs-root/` in the current directory;
`scripts/appimage/check.sh --dir squashfs-root` runs the licence and
desktop-entry assertions against that tree without extracting again.

**The inventory.** `THIRD-PARTY-DEPENDENCIES.md` lists every third-party
component in the Linux build with a licence identifier and a source URL: the
Rust normal-dependency graph (`cargo tree --locked --target
x86_64-unknown-linux-gnu -e normal`, 372 rows when this was written) and the npm
production tree (`npm ls --omit=dev --all`, 5 rows). Build-only tools
(`tauri-build`, the AppImage toolchain) are excluded.
`scripts/appimage/dependencies.sh --write` regenerates it;
`scripts/appimage/dependencies.sh --check [path]` regenerates to a temporary
file and byte-compares it with the committed file (or `path`), failing with
`THIRD-PARTY-DEPENDENCIES.md is stale; run scripts/appimage/dependencies.sh
--write`. Generation needs only `cargo`, `npm`, and `node`, and the output is
deterministic — sorted rows, no timestamps, no absolute paths.

**Where the drift check runs.** `scripts/appimage/build.sh` runs
`scripts/appimage/dependencies.sh --check` inside the build container after
`npm ci` and before `tauri build`, from the exported `HEAD` tree. A stale
inventory stops the build before a bundle exists, so `scripts/ci.sh package`
cannot ship an artifact that contradicts its committed inventory.

**What the gate proves.** On the extracted artifact `scripts/appimage/check.sh`
asserts that each of the eight files is present, a regular file, not a symlink,
and non-empty; that its SHA-256 equals `git show HEAD:<path>`, so the claim ties
to the committed bytes rather than whatever is in the working tree; that
`sha256sum -c licenses/SHA256SUMS` passes inside the packaged directory; and
that each document is the right one — `LICENSE` is GPL-3.0, the notice names
libheif, libde265, x265, and heif-rs, and the inventory starts with its header,
has both tables whose row counts match their headings, and gives `tauri`,
`image`, `rayon`, `heif-rs`, and `react` a non-empty licence. It prints
`licences: 8 files, <N> rust + <M> npm`. `check.sh --selftest` stages the `HEAD`
documents and fails four mutations — a missing file, an altered byte, a
truncated inventory, and a symlink — so the assertion can be proven to fail
without an artifact.

**What it does not prove.** The inventory is an inventory, not a bundle of each
crate's or package's licence text: carrying it does not discharge every
component's notice obligation. It also does not inventory or reproduce the texts
of the GTK/WebKit runtime libraries linuxdeploy bundles — most of the artifact's
size, under their own licences. And the check speaks only for the artifact it
extracted at the `HEAD` it names: it certifies presence and byte-identity, not
full redistribution compliance. The open codec obligations (F01–F03) are
untouched — see [THIRD-PARTY-NOTICES.md](../THIRD-PARTY-NOTICES.md) §3–§4 and
`docs/HEIC-SOURCE-REVIEW.md` §12.

### The IT one-pager

`IT-ONE-PAGER.md` is the document handed to this department's IT staff when the
AppImage is handed over: what the app does, where it writes, the no-network
proof, the licence position, and how to run and check the file. The same bytes
ship inside the artifact at
`/usr/share/doc/heic-image-converter/IT-ONE-PAGER.md` through the same
`bundle.linux.appimage.files` map, so the page survives the email that carried
it; `scripts/appimage/check.sh` asserts the bundled copy is byte-identical to
`git show HEAD:IT-ONE-PAGER.md`. It is not one of the eight licence files, and
that count is unchanged.

The page's text rules are checked without an artifact:

```bash
scripts/verify-one-pager.sh
scripts/verify-one-pager.sh --selftest
```

The first command fails closed, naming the rule, on a missing section heading or
a ninth `##` section, a missing required phrase, a banned pattern (a digest, a
versioned artifact filename, `sudo`, a sandbox-disabling instruction, a
placeholder contact), a backticked repository path that does not exist, a fenced
`sh` block `bash -n` rejects, or an `Alpha position:` line that does not match
`THIRD-PARTY-NOTICES.md`; on success it prints
`one-pager: 8 sections, <lines> lines, <words> words, <n> shell blocks`.
`--selftest` needs no committed page and runs one passing fixture plus seven
mutations. `scripts/ci.sh trust` runs the first command, so a drifted page fails
the trust gate.

The page and its check carry the same facts, which is the cost of the design: a
change to a claim means editing `IT-ONE-PAGER.md` and
`scripts/verify-one-pager.sh` together, and an `Alpha position:` change means
editing `THIRD-PARTY-NOTICES.md` and the page together — the check compares them
and fails on a mismatch.

### The one host prerequisite: fuse3

The artifact cannot bundle FUSE. The AppImage runtime mounts its own squashfs
through a `fusermount` helper it locates on `PATH`, so the target machine needs
the `fuse3` package — `fusermount3` on `PATH` plus a usable `/dev/fuse`. On
Ubuntu that is `sudo apt-get install fuse3`; the device is present on a normal
desktop, and a locked-down kernel or a container without `/dev/fuse` is the
exception. It does not need root to mount, `libfuse2`, or an
`--appimage-extract` workaround.

### The clean box

The clean image is a second Dockerfile on the same pinned digest:

```
scripts/appimage/clean-box.Dockerfile   # heic-appimage-clean:f49defd4eae3 (content-keyed)
```

It installs `--no-install-recommends ubuntu-desktop-minimal fuse3 xvfb xdotool
fonts-dejavu-core` and nothing app-specific, and creates `tester` (uid 1000,
home `/home/tester`, no sudo group). `ubuntu-desktop-minimal` is there because
that is the fair test: linuxdeploy deliberately leaves GTK, WebKit, fontconfig,
freetype, EGL, and X11 to the host desktop, and a bare `ubuntu:24.04` container
does not have them. A stock desktop does. Testing against a bare container would
prove a failure no real user sees.

`scripts/appimage/clean-run.sh <path>` runs that container as `--user 1000:1000`,
mounts the artifact and the three fixtures read-only, stages copies under
`/home/tester`, starts `Xvfb :99`, and launches the artifact **from /** with the
photos directory as its only argument. It then:

1. asserts, as `tester`, that `fusermount3` is on `PATH` and that `/dev/fuse`
   exists, is readable and writable, and can be opened — failing before launch
   with the missing prerequisite named;
2. waits up to 30 s for a window titled `HEIC Image Converter`, dumping the app
   log when none appears;
3. focuses the window with `xdotool windowfocus` (Xvfb runs no window manager, so
   `windowactivate` cannot work) and sends `ctrl+Return`, repeating at most
   twice while no output exists;
4. polls up to 60 s for `photo.jpg`, `rotated.jpg`, and
   `mix-08-screenshot.jpg`, asserting each is non-empty and begins with
   `FF D8 FF`;
5. asserts the three source hashes are unchanged and the app process is still
   alive.

The host needs `/dev/fuse` too, and the scripts check for it. The container gets
`--device /dev/fuse` and `--cap-add SYS_ADMIN`: the default capability set drops
the one capability the setuid `fusermount3` helper needs in order to mount. The
app itself runs as uid 1000 with zero effective capabilities, the default seccomp
profile stays in place, AppArmor is untouched, and
`WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS` is never set.

### Repeatable, not bit-identical

The bundler downloads `linuxdeploy` and the AppImage output plugin at build time
and Tauri pins neither; the apt set is pinned by version, but those two bundler
tools are not. Two runs from the same pinned
base, Rust, Node, apt set, and committed tree therefore produce an equivalent
artifact, not the same bytes. The record names what actually ran — the `HEAD`
SHA, the base digest, the tool versions, the runtime commit, and the downloaded
tools' SHA-256 — so a moved toolchain is visible instead of silent. A changed
hash is not by itself a failure; an unexplained change is.

### Do not hand out a host build

`npm run tauri build` on this Arch host still produces an AppImage, and it still
requires `GLIBC_2.43`/`GLIBC_2.44`; it aborts on Ubuntu 24.04. It is fine for a
local smoke test and must not be distributed. The container build is the only
distributable Linux artifact.

### What this feature did not cover at first

The production policy, owed by feature 05, now ships in the artifact: the
packaged build carries the production `csp` and `scripts/appimage/check.sh`
counts it and the dev policy in the executable. See
[Content security policy](#content-security-policy).

The licence set, owed by feature 04 of stage 04, now ships inside the artifact;
see [Licences inside the AppImage](#licences-inside-the-appimage).

The network proof, owed by feature 03, now ships in the clean run: see
[No-network proof](#no-network-proof).

Packaging is the whole change: no conversion, UI, settings, metadata, or IPC
behavior moves with it.

## No-network proof

The packaged app's promise that nothing leaves the machine is measured, not
asserted: a full conversion runs with the container's network removed and the
whole process tree under a syscall trace, and the run fails if anything opens or
connects an IP socket. Feature 03 of stage 04 added the proof; it changed no
conversion, UI, settings, metadata, or IPC behavior.

```bash
scripts/ci.sh package                                     # build, check, sealed traced run, audit, injected control, parser selftest
scripts/appimage/clean-run.sh <artifact>                  # one sealed traced run; prints the audit PASS and the summary
scripts/appimage/clean-run.sh <artifact> --inject-network # negative control; must fail after three outputs
scripts/appimage/network-audit.sh --selftest              # parser over seven committed captures
```

`scripts/ci.sh package` runs all of it in order and stops at the first failure.
It is local-only: no GitHub Actions job runs it, for the same reason the
packaging gate has none — it needs a container engine, the network (the bundler
downloads `linuxdeploy`), and about 12 GiB of scratch space. The runtime audit
lives inside `package`, so there is no separate network job to forget to run.

### What each layer proves

- **The seal** (`clean-run.sh`). The container is started with `--network none`.
  Before launch the script prints the `/sys/class/net` entries and refuses to
  certify unless the list is exactly `lo`; that listing is the load-bearing
  guarantee. It also runs a five-second probe of `1.1.1.1:443` and refuses to
  certify if the probe succeeds. The probe's failure is corroboration and its
  text is printed rather than asserted, because the interface list is what makes
  the seal binding.
- **The traced run** (`clean-run.sh`). The artifact and its children run under
  `strace -f -qq -e trace=network,execve -o <work>/hic-network.trace`. The app
  still has to convert the three fixtures as uid 1000 and leave the source
  hashes unchanged, so the trace is of a working app, not an idle one. A
  `^strace: ` line in the captured stderr fails the run; an attach failure must
  never look like a clean trace.
- **The audit** (`network-audit.sh <trace>`). It is a text parse and runs on the
  host after the container exits; its exit status is the run's verdict. It
  requires a non-empty trace, an `execve` of the app binary, and an `execve` of
  a WebKit helper (`WebKitNetworkProcess` or `WebKitWebProcess`) — the positive
  proof that `-f` followed children, because the AppImage runtime execs the app
  in its own pid and an app-only check would pass with no child ever traced. It
  then fails on any IP socket or address record. A pass prints
  `network audit: PASS (af_inet=0 af_inet6=0 af_unix=<n> af_netlink=<n> execve=<n> webkit_helpers=<n> lines=<n>)`;
  the non-zero `AF_UNIX`/`AF_NETLINK` counts show the trace recorded real
  syscalls rather than an empty file. The recorded run shows two WebKit helper
  `execve` lines.
- **The injected control** (`clean-run.sh <artifact> --inject-network`). The
  launch carries `LD_PRELOAD=/usr/local/lib/hic-inject-connect.so`, whose
  constructor opens an `AF_INET` socket to `1.1.1.1:443`, calls `connect()`,
  ignores the result, and closes. The three fixtures must still convert — the
  shim is benign — and then the audit must fail on the injected line. The script
  exits with the audit's non-zero status and refuses to run when the shim is
  absent, so a missing file cannot pass for a working injection. Because the
  container has no route, the injected connect cannot complete: the control also
  proves that a *failed* connect is recorded, not just a successful one.

The `package` gate requires both outcomes: the normal run must pass, the
injected run must fail *after* its output assertions, and the parser selftest
must pass. It prints `network control: the injected call was detected`; a
zero exit from the injected run fails the gate, and so does an injected run that
fails without the audit naming the `1.1.1.1:443` connect or before reporting
three outputs.

### The rule: IP socket records, not substrings

The parser fails a line containing `socket(AF_INET`, `socket(AF_INET6`,
`sa_family=AF_INET`, or `sa_family=AF_INET6`. That bans every IP socket,
loopback (`127.0.0.1`, `::1`) included: the single-instance handoff is
unix-domain, so a loopback record would be a real finding and a carve-out would
weaken the audit.

The rule is record-based on purpose. On the recorded run (2026-12-08)
`WebKitNetworkProcess` enumerated routes over `AF_NETLINK`/`NETLINK_ROUTE`, and
the `recvmsg` route dump names `rtm_family=AF_INET`/`AF_INET6` and
`inet_addr("127.0.0.1")` for the loopback routes. That is kernel route
enumeration, not an IP socket — the trace had zero IP socket records. A literal
"no line contains `AF_INET`" rule fails on that kernel text without detecting
egress, so the PM amended the rule to ban socket and address records and accept
netlink payload text. `scripts/appimage/tests/trace-netlink.txt` pins the
accepted case, `trace-socket.txt` pins an `AF_INET6` socket creation failing on
its own, and `trace-injected.txt` pins the injected connect.

### The static tripwire and its scope

`src-tauri/src/network_posture.rs` is a test-only module registered under
`#[cfg(test)]`; `cargo test --locked` therefore runs it in `scripts/ci.sh rust`
and the hosted `rust` job on every pull request. It fails when the shipped tree
carries a network primitive:

- **Rust sources** under `src-tauri/src/` (`std::net::`, `tokio::net::`,
  `TcpStream`, `UdpSocket`, `reqwest`, `ureq`, `hyper::`, and so on);
- **frontend sources** under `src/` (`fetch(`, `XMLHttpRequest`,
  `new WebSocket`, `navigator.sendBeacon`, `EventSource(`);
- the **direct `[dependencies]` table** in `src-tauri/Cargo.toml`; a missing or
  duplicated header and a `[dependencies.foo]` sub-table are named failures,
  not skips.

It also pins one vendor fact: `ureq` is a `[build-dependencies]` entry of the
vendored `heif-rs` and not a normal dependency, so the codec download runs at
build time and never links into the shipped binary.

The scope is the limit. It does not read `src/index.html`, CSS `url(…)`, or FFI
calls (`libc::socket`, `getaddrinfo`) inside a dependency. It is a cheap
regression tripwire for the common case, not certification of the runtime
claim; the runtime audit is authoritative. D27 records the same scope.

### The extract-and-run tracing accommodation

A setuid `fusermount3` loses its privilege under ptrace — the kernel suppresses
the privilege transition — so the FUSE mount fails as uid 1000 and the traced
launch cannot use it. The traced launch sets `APPIMAGE_EXTRACT_AND_RUN=1`: the
AppImage runtime extracts and runs the same artifact bytes, with `--network
none`, uid 1000, WebKit's sandbox, and the default seccomp profile unchanged.
The summary prints the accommodation. It is not permission to disable the
sandbox or the network block; a trace that cannot follow a sandboxed child fails
the run.

### Test tooling, not shipped dependencies

`strace`, `gcc`, and `libc6-dev` are in the clean-box image as test tooling
only: strace produces the trace, and gcc plus libc6-dev compile the injection
shim. Nothing the app links comes from them, and the app's dependency set is
unchanged.

### What the proof covers, and what it does not

It covers the traced process tree of the named artifact — the app and its WebKit
children — executed with no network interface (only `lo`, whose `operstate` is
`unknown`), converting three fixtures, recording zero IP socket or address
records.

It does not prove a build-time claim: the vendored `heif-rs` build script uses
`ureq` to fetch codec archives, and that runs before and outside the traced
app. It says nothing about Windows or macOS, which stages 05 and 06 own. And it
does not transfer to a different artifact: a trace names one artifact's bytes
and one `HEAD`. Re-run `scripts/ci.sh package` for a different build; the
production-CSP rebuild records its own run at
`docs/verification/2026-12-08/CSP.md`, because the audit lives inside
`clean-run.sh`.

### Evidence

`docs/verification/2026-12-08/NETWORK.md` records the run — the certified
`HEAD`, artifact SHA-256, image digests, container flags and mounts, interface
list and probe, strace command, trace SHA-256 and line count, address-family and
helper counts, the app and helper `execve` lines, the clean and injected
summaries, the parser selftest, and the tracing accommodation.
`docs/verification/2026-12-08/NETWORK-trace.txt` is the exact trace the audit
parsed.

## Windows build

The Windows deliverable is a portable zip: the x64 release exe and its licence
paperwork in one folder, no installer, no signing, run by an ordinary user.
Cross-compiling it from Linux is not practical (WebView2, the Windows SDK, and
the MSVC linker), so it is built and gated on Windows.

### Windows prerequisites

- Windows 10 or 11, x64. arm64 is not built.
- The Microsoft Edge WebView2 Evergreen Runtime. The app does not assume it is
  present: a machine without it gets a dialog naming the runtime and the
  Microsoft install link, and the app exits before a window exists. The decision
  and the copy are unit-tested; the dialog itself is not automated.
- The Microsoft Visual C++ 2015–2022 Redistributable (x64). The exe links the
  dynamic MSVC CRT, so the runtime has to be on the machine. The zip does not
  carry it; see
  [Why the VC++ Redistributable is required](#why-the-vc-redistributable-is-required).
- Visual Studio Build Tools with the C++ workload and the Windows SDK, for the
  MSVC linker and the runtime libraries the codec archive links against.
- Node 20.19+ or 22.12+ and Rust 1.90+ (the same versions as
  [Prerequisites](#prerequisites)).
- LLVM, so `libclang.dll` is available, or `LIBCLANG_PATH` pointing at a
  directory that holds it. The vendored `heif-rs` build script runs bindgen,
  which loads libclang at build time. The hosted Windows image installs LLVM
  under `C:/Program Files/LLVM` but leaves it off the Git Bash PATH, so the
  `Rust (windows-latest)` and `Windows portable zip` jobs export
  `LIBCLANG_PATH` when that directory exists.
- Git Bash, which is the shell `scripts/ci.sh` and the packaging gate run under.
  Not WSL (a different filesystem and PATH) and not PowerShell (a different
  shell). PowerShell is only the child that runs
  `scripts/windows/package.ps1`; the gate picks `pwsh` first, then
  `powershell`.

### Build and package

From a clean checkout, in Git Bash:

```bash
npm ci
./scripts/ci.sh package-windows
```

`npm ci` comes first because the gate installs nothing, and the release build
runs `npm run tauri -- build --no-bundle -- --locked`. The tree must be clean:
the artifact is built from `HEAD`, and a staged or untracked file would either
be packed by accident or silently left out. Commit or stash first.

`package-windows` is Windows-only and refuses a shell whose `uname -s` is not
`MINGW*`, `MSYS*`, or `CYGWIN*`. It generates the Windows dependency inventory
with `scripts/appimage/dependencies.sh --write-target x86_64-pc-windows-msvc`
into a throwaway directory (the committed inventory describes the Linux build),
hashes `IT-ONE-PAGER.md` with `sha256sum` in bash so the hash is taken over the
page's bytes rather than through PowerShell's text encoding, and runs
`scripts/windows/package.ps1 -Inventory <path> -OnePagerSha256 <hex>`.

The gate refuses, naming what is wrong:

- a working tree that is not clean;
- a `src-tauri/Cargo.toml` version that does not equal the `version` in
  `src-tauri/tauri.conf.json`;
- a release directory with no `heic-image-converter.exe`, or with any `.dll`
  other than `WebView2Loader.dll`;
- an inventory whose header does not name `x86_64-pc-windows-msvc`;
- a staged set with a missing or extra file, or an `IT-ONE-PAGER.md` whose
  SHA-256 is not the one the caller passed;
- a zip that does not round-trip or whose entry names are not portable: not one
  top-level folder, a different relative-path set, a different SHA-256 for any
  file, an exe without the `MZ` header, a one-pager hash that changed after
  extraction, or an entry name that uses backslashes instead of forward slashes;
- a zip whose `licenses/SHA256SUMS` does not verify after extraction, so the
  licence paperwork inside the artifact is not the bytes the sums describe.

### The artifact

The run leaves two files and nothing else:

```
src-tauri/target/windows/heic-image-converter-<version>-windows-x64.zip
src-tauri/target/windows/heic-image-converter-<version>-windows-x64.zip.sha256
```

`<version>` is the `Cargo.toml` package version. The zip has one top-level
folder, `heic-image-converter-<version>-windows-x64/`, holding
`heic-image-converter.exe`, `LICENSE`, `THIRD-PARTY-NOTICES.md`,
`THIRD-PARTY-DEPENDENCIES.md` (generated for the Windows target),
`IT-ONE-PAGER.md`, and
`licenses/{README.md,SHA256SUMS,Apache-2.0.txt,GPL-2.0.txt,LGPL-3.0.txt}`.
The directory is emptied before each run and checked afterwards, so nothing from
an earlier run survives. The gate also runs `sha256sum -c licenses/SHA256SUMS`
inside the extracted zip, so the licence checksums are verified in the artifact
rather than only copied into it. The one-pager inside the zip is still the
Linux page ("This build is Linux x86-64") until feature 03 adds the Windows
section; the gate copies the committed page byte for byte rather than rewriting
it.

The `.sha256` is one line in `sha256sum -c` format. Run the check from that
directory, because the line names the file rather than a path:

```bash
cd src-tauri/target/windows
sha256sum -c ./*.sha256
```

### Why the VC++ Redistributable is required

The committed Windows codec archive was built against the dynamic MSVC runtime:
`lib/heif.lib` in `src-tauri/vendor/heif-bundles/bundle_windows_x64.zip` carries
`/FAILIFMISMATCH:"RuntimeLibrary=MD_DynamicRelease"` and
`/DEFAULTLIB:"msvcprt"`. Tauri 2.12 defaults `build.windows.staticVCRuntime` to
`true`, which links the static CRT, and the link then fails with
`LNK2038: mismatch detected for 'RuntimeLibrary'`. The project sets
`"build": { "windows": { "staticVCRuntime": false } }` in
`src-tauri/tauri.conf.json` instead (D32), and the exe that comes out needs the
Microsoft Visual C++ 2015–2022 Redistributable (x64) on the machine.

The zip does not ship the runtime. The gate does not assume it is installed:
feature 03's live run is the check on the target machine, and an absent runtime
is a finding for a remediation feature rather than a silent sidecar.

### Why no WebView2Loader.dll

MSVC links the WebView2 loader statically (`webview2-com-sys` pulls
`WebView2LoaderStatic`), so the release build emits one exe and no
`WebView2Loader.dll`. The gate tolerates the DLL only because a future
`webview2-com` change could emit it: if it appears, it is staged beside the exe
so the package keeps working. Any other `.dll` in the release directory fails
the gate.

### Windows CI jobs

Windows runs in three jobs, none of them advisory:

- `Frontend (windows-latest)` runs `npm ci` and `./scripts/ci.sh frontend` —
  `npm test`, then `npm run build`.
- `Rust (windows-latest)` runs `./scripts/ci.sh trust`, `./scripts/ci.sh rust`
  (`cargo fmt --check`, then `cargo test --locked`), then `./scripts/ci.sh trust`
  again. The second trust run is deliberate: the first sees a cold `target`,
  and the test build extracts the codec, so the second walks the extraction path
  where a CRLF checkout or a CRLF Python row would hide. Its timeout is sized for
  that first run: with no rust-cache entry, MSVC compiles the whole tree cold.
- `Windows portable zip` runs `./scripts/ci.sh trust`, `npm ci`, and
  `./scripts/ci.sh package-windows`, then uploads the zip and its `.sha256` as
  the `windows-portable-zip` artifact.

None carries `continue-on-error` and none has an `if:` that skips it on a pull
request, so a Windows failure fails the pull request. The first
`Rust (windows-latest)` run is expected to surface platform failures — settings
under `%APPDATA%`, publish and no-clobber on NTFS, the second-launch handoff —
and those belong to feature 02. Anything that stops the job from running at all
(line endings, the Python probe, libclang) is fixed in this stage's first
feature.

## Cross-platform builds

Cross-compiling Tauri from Linux is not practical (WebView2, platform SDKs,
signing). Use the GitHub Actions workflow:

- `.github/workflows/ci.yml` — five jobs with no `needs` between them, so one
  failure does not hide the others. `frontend` and `rust` are two-OS matrices
  over `ubuntu-24.04` and `windows-latest` (`fail-fast: false`), named
  `Frontend (<os>)` and `Rust (<os>)`. `frontend` runs `npm ci` and
  `./scripts/ci.sh frontend` — `npm test`, then `npm run build` — in 10 minutes.
  `rust` runs `./scripts/ci.sh trust` before and after `./scripts/ci.sh rust`.
  The job allows 60 minutes on both legs, raised from 40 because a first Windows
  run compiles the whole tree cold with no rust-cache entry. The second trust
  run walks the codec extraction the test build just created.
  On Windows `rust` and `windows-package` export `LIBCLANG_PATH` when
  `C:/Program Files/LLVM/bin` exists, because the vendored `heif-rs` build script
  needs libclang. `windows-package` (`Windows portable zip`, 75 minutes) runs the
  trust gate, `npm ci`, and `./scripts/ci.sh package-windows`, then uploads the
  zip and its `.sha256`; see [Windows build](#windows-build). `build` (release
  build with `--no-bundle` and `--locked`, 60 min) stays Linux-only and runs
  `./scripts/ci.sh trust` after the cache restore and before `npm ci`, so a
  poisoned cache fails before the install. Each job holds its own dependencies
  and delegates the work to `./scripts/ci.sh <gate>`. `offline` (75 min) is new:
  it runs only when
  `if: github.event_name != 'pull_request'` — pushes to `main` and manual
  dispatch — because it pays for a cold debug build in a throwaway clone and
  needs a relaxed user-namespace knob that must never apply to untrusted PR
  code. It installs the toolchain with `components: rustfmt` (the clone runs
  `scripts/ci.sh rust`, which starts with `cargo fmt --check`), lifts
  `kernel.apparmor_restrict_unprivileged_userns` with
  `sudo sysctl -w …=0 || true` and sets `kernel.unprivileged_userns_clone=1`
  the same way, probes `unshare -rn true` — failing with
  `offline job: no usable network namespace; the gate cannot certify` — warms
  the cargo registry with
  `cargo fetch --locked --manifest-path src-tauri/Cargo.toml`, then runs
  `./scripts/ci.sh offline`. The warm step exists because
  `Swatinem/rust-cache` keys its cache on `Cargo.lock`: a lockfile change means
  a cold `$CARGO_HOME` with no registry index, and `cargo test --locked` under
  `CARGO_NET_OFFLINE=true` cannot resolve a single crate. The fetch runs outside
  the sandbox and only fills `$CARGO_HOME` with what the lock already records;
  the gate still builds with no network. The trust gate therefore runs on every
  pull request in three jobs — each `rust` leg runs it before and after its
  tests, and `build` and `windows-package` run it before their gates — while the
  offline property is proven off pull requests only. Two hosted runs are recorded
  on 2026-11-19: run
  [44587086777](https://github.com/DarticusMaximus/heic-image-converter/actions/runs/44587086777)
  caught `offline` failing on a cold registry cache, before any compile, which the
  warm step fixes. The rerun,
  [44591752926](https://github.com/DarticusMaximus/heic-image-converter/actions/runs/44591752926),
  is green on all four jobs. The evidence README records both. The hardening
  commit and its docs were pushed on 2026-11-20; run
  [44772304542](https://github.com/DarticusMaximus/heic-image-converter/actions/runs/44772304542)
  at `ab67952` is green on all four jobs — Frontend 24 s, Rust 3 m 35 s,
  Offline 4 m 59 s, Release build 29 m 3 s. The release job's `apt-get` step
  stalled on the runner for roughly twenty minutes before completing; the same
  step finished in seconds in the Rust job, so that time is runner noise, not
  build time.
- `.github/workflows/release.yml` — triggered by a `v*` tag or manually.
  Matrix: Ubuntu 24.04, Windows latest, macOS arm64, macOS x64. Uses
  `tauri-apps/tauri-action` to create a draft release with installers.

To cut a release:

```bash
git tag v0.1.0
git push origin v0.1.0
```

Then fill in the draft release on GitHub. Signing/notarization is not
configured (see `DECISIONS.md` D13); users will see SmartScreen/Gatekeeper
warnings until it is.

## Version pins that matter

| Component | Version | Why it matters |
|---|---|---|
| `heif-rs` | 26.10.3 (exact, `=26.10.3`) | HEIC encode/decode, young crate; vendored and patched so the codec artifact is checksum-pinned |
| libheif (bundled) | 1.23.6 | reported by `heif::libheif_version()` |
| `image` | 0.25.10 | all non-HEIC codecs |
| `tauri` | 2.12.6 | shell, capabilities, CSP |
| `tauri-plugin-single-instance` | 2.5.5 | one-process handoff; DBus on Linux, mutex on Windows, Unix socket on macOS; `rust-version = 1.90` |
| `tauri-plugin-dialog` | 2.8.4, `xdg-portal` | Linux picker is the desktop's portal dialog and needs a portal backend plus `zenity` |
| `@tauri-apps/api` / `cli` | 2.12.5 | IPC + bundler |
| React | 19.3.1 | UI |
| Vite | 8.3.8 | frontend build |

`Cargo.lock` and `package-lock.json` are committed; keep them.

## Troubleshooting

| Symptom | Likely cause |
|---|---|
| Blank window in dev, CSP errors in console | `devCsp` in `tauri.conf.json` is missing a Vite origin; it needs both `ws://localhost:1420` and `http://localhost:1420` |
| `heif-rs` fails with a checksum mismatch | A committed archive, an extracted library or `include/` tree, or a cached `bindings.rs` does not match the pin; run `scripts/heif-artifacts.sh verify` and follow its `fix:` line. A header mismatch names the cache directory to delete, after which the build re-extracts from the archive |
| `heif-rs: committed codec artifact <archive> is missing` | A committed archive is absent from `src-tauri/vendor/heif-bundles/`. The build never fetches a committed artifact; restore it with `scripts/heif-artifacts.sh fetch <archive>`, which keeps the download only if it matches the manifest |
| `heif-rs: no pinned codec artifact for target …` | The target is not one of the eight in the manifest; `HEIF_BINARIES_DIR` is the escape hatch |
| `CARGO_TARGET_DIR … is not a readable directory; refusing to report a cold cache` | `verify` (and therefore `trust`) was run with the variable pointing at a path that does not exist or cannot be read. Point it at the tree the build used, or unset it; note a relative value resolves against the repository root here, not `src-tauri` |
| `heif-rs: …/out has no extracted bundle directory` | A `heif-rs` build ran in that tree but left no extraction, usually a `HEIF_BINARIES_DIR` build. Delete that `out/` and rebuild with the manifest, or delete it after an override build before relying on `verify` |
| `offline gate: HEIF_BINARIES_DIR is set to …` or `offline gate: CARGO_TARGET_DIR is set to …` | An override inherited from the shell. The offline gate refuses rather than certify a run that used other codec bytes or another build tree; rerun with `env -u HEIF_BINARIES_DIR -u CARGO_TARGET_DIR scripts/ci.sh offline` |
| `heif-rs: …/binaries-heif-bundle-… is not a directory (symlink or special file)` | The extraction entry was replaced by a link or another non-directory. `find -type d` does not descend or match it, so the gate fails closed and says what it found; delete it and rebuild |
| `heif-artifacts: cannot scan …: find exited …` | `find` could not read part of a scanned tree, so the scan is incomplete. Fix the permissions or delete the unreadable build directory; a partial scan is never reported as a cold cache |
| `heif-artifacts: … contains a newline; cannot scan a path this script cannot represent` | `CARGO_TARGET_DIR` (or a resolved root) has a newline in its path. Rename the directory or point the variable at a path without one; the gate refuses rather than printing an ambiguous transcript |
| `webkit2gtk-4.1` not found | Install the Tauri system dependencies |
| HEIC encode fails with an encoder error | x265 build mismatch; the bundled binary is 8-bit only |
| App opens, conversions do nothing | Check the WebView console; command errors surface as toasts |
| The native picker closes immediately or never appears | No running XDG-portal backend or no `zenity` on Linux. Install the backend for the desktop plus `zenity`; a missing prerequisite is a silent cancel, not an error |
| A second launch exits but the running window does not react | The single-instance handoff could not reach the first process. On Flatpak, grant `io.darticus.heicconverter.SingleInstance`; otherwise check that the first instance is still running |
| Window opens tiled full-screen | Compositor rule, not the app; the config asks for 1100×780 |

## Repository layout

```
.
├── docs/                 architecture, behavior, decisions, build, SSC handoff
├── public/icon.svg       app mark source (favicon)
├── src/                  React frontend
├── src-tauri/
│   ├── capabilities/     Tauri permissions
│   ├── icons/            generated app icons
│   ├── src/              Rust backend
│   ├── tests/fixtures/   47 synthetic fixtures (45 non-error), manifest.json, README.md, generate.sh, patch-exif-orientation.py, icc/
│   ├── vendor/heif-rs/   vendored, patched codec wrapper
│   ├── vendor/heif-bundles/  pinned codec manifest + 4 committed archives
│   ├── Cargo.toml
│   └── tauri.conf.json
├── scripts/ci.sh         gate runner shared by local runs and CI
├── scripts/heif-artifacts.sh  verify/fetch the pinned codec artifacts
├── .github/workflows/    CI + release
├── LICENSE               GPL-3.0
└── README.md
```
