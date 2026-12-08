# AppImage packaging gate — 2026-12-08 (feature 01, Task 7)

Recorded end-to-end run of the packaging gate and the three existing gates for
stage 04's one-file AppImage. Every command below ran in
`/home/darticus/Code/work/image-converter` against a clean tree at `HEAD`
`e78ea5ec77b36e61ad2cbac97edb7051297b7f36` (commit "Document the AppImage
packaging gate and record D26"); `git status --porcelain` was empty before the
first command and printed nothing between the gates. Raw output was captured to
`/tmp/opencode/appimage-evidence/` (scratch, outside the repository); every value
below is from that output. The evidence file was written **after** the package
run and committed as a separate bookkeeping commit, so the certified tree is
`e78ea5e`, not the commit that carries this record.

No product source, UI, settings, metadata, or IPC behavior changed in this
feature. The notice/licence assertion belongs to feature 04 and the network
capture to feature 03; neither is exercised here.

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs` |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **153 tests passed**; `tsc && vite build` transformed 35 modules |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **291 tests, 286 passed, 0 failed, 5 ignored**, finished in 313.20 s |
| Package | `CI_PACKAGE_DIR=/var/tmp/heic-evidence ./scripts/ci.sh package` | **PASS** (exit 0) — build, artifact checks, and clean-box conversion all green |

`/var/tmp/heic-evidence` was absent before the run; `ci.sh package` checked the
tree was clean, exported `HEAD` with `git archive`, reused the already-built
`heic-appimage-build:168a88cc61bd` image (it was present from the earlier task
runs, so no `==> Building image` line appears), and built inside it. The gate
wrote 84,920,824 bytes of artifact and left the three product gates untouched.

## Verbatim gate summaries

Trust:

```
==> Summary
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
trust gate: PASS
```

Frontend:

```
 Test Files  6 passed (6)
      Tests  153 passed (153)
```

```
✓ 35 modules transformed.
dist/index.html                   0.52 kB │ gzip:  0.32 kB
dist/assets/index-CrbbC-Ij.css   15.52 kB │ gzip:  3.91 kB
dist/assets/index-56VitffL.js   278.21 kB │ gzip: 84.51 kB
✓ built in 91ms
```

Rust (`cargo fmt --check` printed nothing):

```
running 291 tests
test result: ok. 286 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 313.20s
```

## Toolchain and images

Host: Arch Linux, Node `v26.13.1`, npm `11.20.0`, cargo/rustc `1.100.1`
(Arch package `1:1.100.1-1`), glibc `2.44`. The host toolchain is not used for
the artifact; it only ran the frontend and Rust gates.

| Item | Value |
|---|---|
| Container engine | Docker `29.10.1`, build `c48360f51c`; server `29.10.1` (linux/amd64) |
| Base image digest | `sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391` (Ubuntu 24.04.5, glibc 2.39) |
| Build image | `heic-appimage-build:168a88cc61bd` — id `sha256:9412631c7272f883fcf720704c1d49e0d86506e89eec8b388dac5334cda3c828` |
| Clean image | `heic-appimage-clean:168a88cc61bd` — id `sha256:ffd60a4283bf85d18eb5af4147cda8b6cd526336471e3e7250870b588ee3f5a2` |
| Rust (in build image) | `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Node / npm (in build image) | `v22.23.5` / `10.9.9` |
| WebKitGTK 4.1 | `2.52.6` (`pkg-config --modversion webkit2gtk-4.1`) |
| libclang | `libclang-18.so.18` |
| Clean image desktop set | `ubuntu-desktop-minimal 1.539.2`, `fuse3 3.14.0-5build1`, `xvfb 2:21.1.12-1ubuntu1.9`, `xdotool 1:3.20160805.1-5build1` |
| Tauri bundle command | `npm run tauri -- build --bundles appimage -- --locked` (as root, `/src` clone, `/out` mount) |
| AppImage runtime | `AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5` |

## Artifact

| Field | Value |
|---|---|
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,920,824` bytes (81.0 MiB) |
| SHA-256 (this run) | `b8d563f059743fc9c4f045833b5ac0ef13823318662b449ecfd7d47fd7346280` |
| Sidecar | `<artifact>.sha256`, re-verified with `sha256sum -c`: `OK` |
| Certified HEAD | `e78ea5ec77b36e61ad2cbac97edb7051297b7f36` |
| `file` | `ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped` |
| `readelf -d` NEEDED | none (no `libfuse.so.2`, no dynamic host libraries on the runtime) |

The artifact that this run replaced was recorded before the gate overwrote it:
`6d9d5a6c4167de10fc84c8ec861d03b68c99320d755b2ea7eb0441162f610016`,
`84,920,824` bytes — the second of the two `c60f963` runs cited under
"Repeatable, not bit-identical" below.

### Downloaded bundler tools

The bundler fetched these at build time (unpinned by Tauri); both the cached
downloads and their extracted copies were hashed:

| SHA-256 | File |
|---|---|
| `bd9521cd5ff3ca351fecb78cd9b236a4e37b3621014ac05cac0c2d767ffa0474` | `/root/.cache/tauri/linuxdeploy-07333c6-x86_64.AppImage` |
| `31e9f25d8f6169cd27cf443facf36232f95a47dd890b007adcda375cacc1b098` | `/root/.cache/tauri/linuxdeploy-plugin-appimage.AppImage` |
| `2a15ce9da8de6e20159e1ab27861a7a5ef8758c81a6278ba4ab30cefa1d74c9f` | `/root/.cache/tauri/linuxdeploy-plugin-gstreamer.sh` |
| `ef6b9a980417243bc62e0241b51dc49876032afd1bab9b4762389f961b406d9b` | `/root/.cache/tauri/linuxdeploy-plugin-gtk.sh` |
| `195fbb526f4bac8b2d896c9c0bd6a6b7b26152c1f34b12a9bf1ea68ca82ac8bc` | extracted `…/plugins/linuxdeploy-plugin-appimage/usr/bin/linuxdeploy-plugin-appimage` |
| `0067332eba591aa8dffed6fabf95dcdcedc762597b8fc2ea022e326abb995029` | extracted `…/usr/bin/linuxdeploy` |
| `828065977f45d995442281edcf0f7eca2612f552672f8415bf1a2ef31cdfb2a3` | extracted `…/usr/bin/linuxdeploy-plugin-appimage` (plugin AppImage's own copy) |

The extracted copies differ from the cached AppImages because they are the
`--appimage-extract-and-run` unpacking of the same download.

## Artifact checks (`scripts/appimage/check.sh`)

```
selftest: rejected GLIBC_2.43 GLIBC_2.44 against ceiling GLIBC_2.39
selftest: accepted /home/darticus/Code/work/image-converter/scripts/appimage/tests/glibc-2.39.txt (largest GLIBC_2.39)
selftest: numeric order GLIBC_2.4 < GLIBC_2.39
selftest: PASS
check: file: ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped
check: needed: none
check: runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
check: size: 84920824 bytes (81.0 MiB)
check: version: heic-image-converter-0.1.0-x86_64.AppImage contains 0.1.0
check: desktop: Name=HEIC Image Converter Terminal=false Categories=Utility; Exec=heic-image-converter Icon=heic-image-converter
check: icon: PNG at AppDir root
check: glibc: 176 ELFs inspected, ceiling GLIBC_2.39, largest GLIBC_2.39
check: PASS (artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

The glibc sweep inspected **176 ELFs** under `usr/` and found **`GLIBC_2.39`**
as the largest required symbol. The selftest rejects the committed
`GLIBC_2.43`/`GLIBC_2.44` capture, accepts the 2.39 capture, and orders
`GLIBC_2.4` below `GLIBC_2.39` numerically.

## Clean-box run (`scripts/appimage/clean-run.sh`)

```
clean: user: tester (uid=1000, gid=1000)
clean: fusermount3: /usr/bin/fusermount3
clean: staged artifact and 3 fixtures under /home/tester
clean: Xvfb :99 ready
clean: launched from / as pid 21 with /home/tester/photos
clean: window appeared: "HEIC Image Converter" after 0.3s
clean: focused window 2097155 (windowfocus confirmed by getwindowfocus)
clean: sent ctrl+Return (attempt 1) to window 2097155
clean: converted 3 fixtures to JPEGs in 2.3s after 1 ctrl+Return send(s)
```

```
==> Clean-box summary
artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage
sha256: b8d563f059743fc9c4f045833b5ac0ef13823318662b449ecfd7d47fd7346280
image: heic-appimage-clean:168a88cc61bd
image id: sha256:ffd60a4283bf85d18eb5af4147cda8b6cd526336471e3e7250870b588ee3f5a2
base image digest: sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
user: tester (uid 1000, non-root)
fusermount3: /usr/bin/fusermount3
window: "HEIC Image Converter"
window wait: 0.3s
focus: windowfocus (getwindowfocus matched)
ctrl+Return sends: 1
conversion time: 2.3s
outputs: 3
  photo.jpg 975 bytes ff-d8-ff
  rotated.jpg 1946 bytes ff-d8-ff
  mix-08-screenshot.jpg 40363 bytes ff-d8-ff
sources unchanged
alive: yes
clean-run: PASS (window "HEIC Image Converter" after 0.3s, 3 JPEGs in 2.3s, sources untouched, app alive as uid 1000)
```

`/usr/bin/fusermount3` in the clean image is `-rwsr-xr-x root:root` — setuid
root, which is how an unprivileged mount succeeds. The app was launched from
`/`, not from the photos directory, and the three fixtures were copied with
`tester` ownership before the run; their SHA-256 values were unchanged after
conversion. WebKit's sandbox was left enabled:
`WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS` was never set.

## Container runtime flags

The clean run used exactly:

```sh
docker run --user 1000:1000 --device /dev/fuse --cap-add SYS_ADMIN \
  -e HOME=/home/tester -e XDG_RUNTIME_DIR=/run/user/1000 -e DISPLAY=:99 \
  -v <artifact>:/mnt/artifact:ro -v <fixtures>:/mnt/fixtures:ro \
  heic-appimage-clean:168a88cc61bd bash -c '<run script>'
```

`SYS_ADMIN` is there for the setuid `fusermount3` FUSE mount, not for the app.
Measured inside that container as uid 1000 (`/proc/self/status`):

```
Uid: 1000 1000 1000 1000
CapInh: 0000000000000000
CapPrm: 0000000000000000
CapEff: 0000000000000000
CapBnd: 00000000a82425fb
CapAmb: 0000000000000000
Seccomp: 2
Seccomp_filters: 1
```

The bounding set carries the added capability; the process has **zero
effective, permitted, inheritable, and ambient caps**. Seccomp mode 2 is
Docker's default profile (one filter), not an unconfined run.

## glibc floor — measured

| Where | Command | glibc |
|---|---|---|
| This host (Arch) | `ldd --version` | **2.44** |
| Build image | `docker run --rm heic-appimage-build:168a88cc61bd ldd --version` | **2.39** (`Ubuntu GLIBC 2.39-0ubuntu8.12`) |
| Clean image | `docker run --rm heic-appimage-clean:168a88cc61bd ldd --version` | 2.39 (`Ubuntu GLIBC 2.39-0ubuntu8.12`) |
| Artifact | `check.sh` glibc sweep, 176 ELFs | largest required symbol **`GLIBC_2.39`** |

The artifact needs 2.39, not this host's 2.44, so it runs on a stock Ubuntu
24.04 desktop. A host-built AppImage on this machine carries 2.44 and is not
handed out; `docs/BUILD.md` says so.

## Repeatable, not bit-identical

The artifact is reproducible from the pinned base digest, Rust and Node pins,
and the committed tree, but the bytes differ between runs. Observed on this
machine, all at `84,920,824` bytes:

| Commit | SHA-256 |
|---|---|
| `c60f963` | `0e16c819…` (truncated as recorded during feature work) |
| `c60f963` | `6d9d5a6c4167de10fc84c8ec861d03b68c99320d755b2ea7eb0441162f610016` |
| `e78ea5e` (this run) | `b8d563f059743fc9c4f045833b5ac0ef13823318662b449ecfd7d47fd7346280` |

Two independent runs at the same commit `c60f963` produced different bytes at
an identical size, and this run at `e78ea5e` again matched the size but not the
bytes. The cause is recorded: `linuxdeploy` and the AppImage output plugin are
downloaded at build time and not pinned by Tauri, so the tool bytes can change
between runs. The three hashes above make that visible; the tool hashes in this
record name what actually ran.

## What this run proves, and what it does not

- Proves: the four gates pass on `e78ea5e`; the packaging gate builds one
  AppImage from `HEAD` inside the pinned 24.04 image, checks its shape, desktop
  entry, icon, runtime, size, and a 2.39 glibc ceiling across 176 ELFs, and
  launches it as uid 1000 in the stock-desktop clean image where it converts
  three fixtures to three valid JPEGs with the sources unchanged and the app
  still alive.
- Does not prove: the third-party notice assertion (feature 04) or the network
  capture during conversion (feature 03); neither exists yet in this tree.
- A host-built AppImage from this machine is not distributable: it needs glibc
  2.44 and aborts on a stock 24.04 desktop.
