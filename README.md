# HEIC Image Converter

> **AI-built:** apart from its third-party libraries, this project is AI-coded.

A clean, fast, offline desktop app for converting images — built because
converting HEIC photos should not require uploading your camera roll to a
website that swears it only touches them "client side".

HEIC ⇄ JPEG ⇄ PNG. One file, a shortlist, or an entire folder tree. No
accounts, no cloud, no telemetry.

![Screenshot](docs/screenshot.png)

## Why this exists

- **HEIC is everywhere and nothing opens it.** Free GUI converters either
  don't exist, are Windows-only, or are buried in a shareware installer.
- **Online converters want your files.** Even the "client-side" ones are a
  promise you cannot verify. This app has no upload path: nothing is ever sent
  anywhere.
- **CLI tools are fine if you already live in a terminal.** Most people don't.

## Features

- Convert **HEIC/HEIF to JPEG or PNG**, and **JPEG/PNG/WebP/TIFF/BMP/GIF to
  HEIC** (or to each other).
- Drop **single files, a selection, or whole folders** — subfolders are walked
  recursively and the folder structure is mirrored on output.
- **Quality in plain language**: Smallest, Balanced, High, Maximum. The codec
  number is an implementation detail; you pick the trade-off.
- **Honest size estimates**: the app actually encodes up to six of *your*
  images — one per stratum of format, source size, and resize — and applies a
  stratified output/input byte ratio to every item, summing the per-file
  estimates into the headline total. Shown before you commit, with the exact
  size after.
- Optional **resize** (longest edge), preserve-subfolders output, and safe
  naming — it never silently clobbers an existing file.
- **EXIF orientation is respected**, so portrait phone photos don't come out
  sideways.
- **Verified on Linux** — one machine, dated runs recorded in
  [docs/BEHAVIOR.md](docs/BEHAVIOR.md) and `docs/verification/`: the 2026-11-18
  baseline, the 2026-11-24/25 scale and estimate runs, and the 2026-12-04
  picker and single-instance observations. Not a general Linux guarantee. Same
  Rust pipeline, no ImageMagick, no Homebrew, no "install these 4 codecs
  first". Windows and macOS builds are configured but have never been run —
  stages 05 and 06 own those platforms.

## Install

No release has been published yet: the release workflow is configured but has
not been exercised end-to-end, so there are no downloadable builds.

Handing this to IT? Start with [IT-ONE-PAGER.md](IT-ONE-PAGER.md) — one page for
this department's IT staff covering what the app does, where it writes, the
no-network proof, the licence position, and how to run and check the file.

Build from source with `npm run tauri build` (see below); on Arch you can also
wrap the result in a PKGBUILD.

## Build from source

Prerequisites: [Rust](https://rustup.rs), Node 20.19+ or 22.12+ (Vite 8's
engine range), and the [Tauri v2 system
dependencies](https://v2.tauri.app/start/prerequisites/) for your platform (on
Arch: `webkit2gtk-4.1 libsoup3 gtk3 librsvg`).

```bash
npm install
npm run tauri dev       # development window with hot reload
npm run tauri build     # installers in src-tauri/target/release/bundle
```

The codec archives are pinned by a committed manifest
(`src-tauri/vendor/heif-bundles/manifest.json`) and checksum-verified before
extraction. Four ship in the repo — Linux x64, macOS x64, macOS arm64, and
Windows x64 — so a clean checkout has the codec locally for every shipping
target. The other four are hash-pinned and fetched on demand with
`scripts/heif-artifacts.sh fetch <archive>`.
`HEIF_BINARIES_DIR=/path/to/extracted` still overrides the artifact for a local
or custom codec build.

On the Rust side, `scripts/ci.sh offline` proves the test gate builds and tests a
`git clone` of HEAD with no route to the network; `npm ci`, Vite, and the Tauri
release build are outside that claim ([details](docs/BUILD.md#offline-builds)).

The one Linux file that is meant to be handed out is built by
`scripts/ci.sh package`: a pinned Ubuntu 24.04 container for a glibc 2.39 floor,
an artifact check, then a launch as an unprivileged user in a stock-desktop
container. It is not part of `all`, needs a container engine and about 12 GiB of
scratch space, and only runs on a committed tree
([details](docs/BUILD.md#the-distributable-appimage)).

### Windows and macOS

Cross-compiling a Tauri app from Linux is not practical (WebView2, signing,
platform SDKs). Push a tag and let
[`.github/workflows/release.yml`](.github/workflows/release.yml) build all
three platforms on GitHub's runners, or build natively on the target OS.

## How it works

```
React + TypeScript (Vite)  ──invoke──▶  Rust / Tauri commands
                                            │
                              image crate ──┤  JPEG, PNG, WebP, TIFF, BMP, GIF
                              heif-rs ──────┘  HEIC/HEIF via libheif + libde265/x265
```

- `src-tauri/src/scan.rs` expands drops, filters hidden files, probes
  dimensions, and renders 128 px thumbnails.
- `src-tauri/src/decode.rs` decodes HEIC (libheif) or anything else (`image`)
  and applies EXIF orientation where the container doesn't already have it.
- `src-tauri/src/convert.rs` resizes, encodes, picks a collision-free output
  path, and reports progress per file over a Tauri event. PNG output is always
  8-bit, so a 10-bit HEIC does not silently double its file size.
- `src-tauri/src/estimate.rs` sample-encodes at most six images — one per
  stratum of format, source size class, and resize state — and applies a
  stratified output/input byte ratio; each item's estimate is summed into the
  batch total.
- Settings persist in a human-readable `settings.json` in the platform config
  directory; [Behavior](docs/BEHAVIOR.md#2-choose-output-settings) lists the
  exact paths for Linux, macOS, and Windows.
- Conversion runs on a bounded thread pool sized per output format; HEIC gets
  fewer workers because x265 already uses every core. Dimensions are probed in
  parallel during a scan.

## Documentation

The [docs](docs/) folder is the project's review trail:

- [Architecture](docs/ARCHITECTURE.md) — modules, IPC, threading, output rules.
- [Behavior](docs/BEHAVIOR.md) — user-facing behavior and a verification matrix
  that is explicit about what has and has not been tested.
- [Decisions](docs/DECISIONS.md) — why it is built this way, and the cost of
  each choice.
- [Build](docs/BUILD.md) — prerequisites, packaging, CI, troubleshooting.
- [HEIC source review](docs/HEIC-SOURCE-REVIEW.md) — what was read in the
  vendored wrapper and codec archive, the unsafe sites, and the accepted risks.
- [HEIC upgrade runbook](docs/UPGRADE-HEIC.md) — when and how to bump the
  wrapper and codec archive, with rollback.
- [SSC handoff](docs/SSC-HANDOFF.md) — the historical pre-SSC briefing; the
  live map is `.ssc/BASELINE.md` and `.ssc/Plan.md`.

## Privacy

All processing is local. The app ships under a production Content Security
Policy that permits its own assets and Tauri's IPC and names no development
origin; the Vite origins used for hot reload (`ws://localhost:1420` and
`http://localhost:1420`) live in a separate development-only `devCsp` that
`tauri dev` selects. The policy is pinned by
`cargo test --locked production_csp`, and the packaged executable is checked
for it. The no-network property is measured on the packaged Linux artifact:
`scripts/ci.sh package` converts a folder inside a container with the network
removed and audits the whole process tree's syscall trace, which must show zero
IP sockets, and requires an injected network call to fail the same audit. The
static scan in `cargo test --locked` is a tripwire, not the proof, and the run
speaks for one artifact on Linux. The record and its limits are in
[docs/verification/2026-12-08/NETWORK.md](docs/verification/2026-12-08/NETWORK.md).
It never copies GPS location or any metadata other than the capture date and
colour profile: JPEG and PNG output keep those two, while HEIC output keeps
neither. Original images are never modified.

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).

The bundled codec stack and its license obligations are recorded in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md). The packaged Linux AppImage
carries that notice, the GPL-3.0 `LICENSE`, the texts under `licenses/`, and
`THIRD-PARTY-DEPENDENCIES.md` — an inventory of the bundled Rust and npm
components, with a licence and source for each — under
`/usr/share/doc/heic-image-converter/` inside the file. Extract it with
`--appimage-extract`; see
[docs/BUILD.md](docs/BUILD.md#licences-inside-the-appimage).

This alpha ships on a recorded decision rather than a clearance: the
`Alpha position` line in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) §7
names who accepted F01–F03 and for what scope, and the upstream `binaries-heif`
`26.10.1` build recipe is vendored as reference text at
`src-tauri/vendor/heif-bundles/recipe/`, which the build never reads.

The strong copyleft is a direct consequence of the bundled codec archive,
which merges **x265** (GPL-licensed) with libheif and libde265 into one static
library. Removing the `Heic` output variant does not remove x265: the archive
links it regardless of which output paths the app calls. A permissively
licensed build needs a different HEIC codec stack.
