# AppImage packaging gate — re-recorded 2026-12-10 (feature 09, Task 11)

Recorded end-to-end run of the packaging gate and the other four gates for
stage 04's one-file AppImage, re-recorded after the hardening feature rebuilt
the artifact. This record supersedes the 2026-12-08 entry in this directory; it
lives here because `docs/verification/2026-12-08/` is stage 04's evidence set.
Every command below ran in `/home/darticus/Code/work/image-converter` against a
clean tree at the certified `HEAD`
`c17740b1f78b34e879eaf20e8dbe410c74f0021c` ("Verify the Rust installer and pin
the apt toolchain"); `git status --porcelain` was empty before the first gate,
and the package gate independently refuses a dirty tree. Raw output was captured to
`/tmp/opencode/task11/` (scratch, outside the repository); every value below is
from that output. The evidence file was written **after** the package run and
committed as a separate bookkeeping commit, so the certified tree is `c17740b`,
not the commit that carries this record.

No product source, UI, settings, metadata, or IPC behavior changed in this task.
The notice and licence assertions belong to features 04/07, the network capture
to feature 03, and the production policy to feature 05; this task re-ran them
against the hardened artifact without changing their subject.

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0, 1 s) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs`; one-pager 8 sections / 4 shell blocks |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0, 7 s) — Vitest 6 files / **157 tests passed**; `tsc && vite build` transformed 35 modules |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0, 296 s) — `cargo fmt --check` clean; **406 tests, 401 passed, 0 failed, 5 ignored** |
| Offline | `CI_OFFLINE_DIR=/home/darticus/.cache/heic-offline-task11 scripts/ci.sh offline` | **PASS** (exit 0, 359 s) — `unshare -rn`, clone of `c17740b`, `CARGO_NET_OFFLINE=true`, 401 passed / 5 ignored |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-task11 scripts/ci.sh package` | **PASS** (exit 0, 226 s) — pre-build CSP config test, build from `HEAD`, artifact checks, sealed traced conversion, parser selftest, injected control |

Both workspaces were absent or empty before their runs; `ci.sh package` exported
`HEAD` with `git archive` and built inside the content-keyed image
`heic-appimage-build:497da38a7313` (the image was already present from the D1
task run, so no `==> Building image` line appears). The gate wrote 84,957,688
bytes of artifact.

## Verbatim gate summaries

Trust:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
==> IT one-pager content check
one-pager: 8 sections, 130 lines, 936 words, 4 shell blocks
trust gate: the one-pager matches its rules
trust gate: PASS
```

Frontend:

```
 Test Files  6 passed (6)
      Tests  157 passed (157)
```

```
✓ 35 modules transformed.
✓ built in 149ms
```

Rust (`cargo fmt --check` printed nothing):

```
running 406 tests
test result: ok. 401 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 294.59s
```

Offline:

```
offline gate: HEAD c17740b1f78b34e879eaf20e8dbe410c74f0021c
offline gate: isolation: unshare -rn
offline gate: sandbox verified unreachable (positive control)
test result: ok. 401 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 294.75s
offline gate: PASS (HEAD c17740b1f78b34e879eaf20e8dbe410c74f0021c, isolation: unshare -rn)
```

## Toolchain and images

Host: Arch Linux, kernel 7.3.6, Node `v26.13.1`, npm `11.20.0`, cargo/rustc
`1.100.1` (Arch package `1:1.100.1-1`), glibc `2.44`. The host toolchain is not
used for the artifact; it only ran the frontend and Rust gates.

| Item | Value |
|---|---|
| Container engine | Docker `29.10.1`, build `c48360f51c`; server `29.10.1` (linux/amd64) |
| Base image digest | `sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391` (Ubuntu 24.04, glibc 2.39) |
| Build image | `heic-appimage-build:497da38a7313` — content key `497da38a731348b36901ebc7b467549c295623cca0067ce76d578b688b8560e8`, id `sha256:7d9db171eb08804ada28b1b604db2eaca673b51b27f80248647548dbec544978` |
| Clean image | `heic-appimage-clean:f49defd4eae3` — id `sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975` |
| Rust (in build image) | `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Rust installer | `rustup-init` `1.29.3`, verified against `RUSTUP_INIT_SHA256` before it runs |
| Node / npm (in build image) | `v22.23.5` / `10.9.9` |
| WebKitGTK 4.1 | `2.52.6` — asserted against `WEBKIT2GTK_VERSION` |
| libclang | `libclang-18.so.18` |
| apt set | 24 named components pinned by `name=version` in `pins.env` |
| Clean image desktop set | `ubuntu-desktop-minimal 1.539.2`, `fuse3 3.14.0-5build1`, `xvfb 2:21.1.12-1ubuntu1.9`, `xdotool 1:3.20160805.1-5build1` |
| Tauri bundle command | `npm run tauri -- build --bundles appimage -- --locked` (as root, `/src` clone, `/out` mount) |
| AppImage runtime | `AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5` |

The build image tag is a content key over the base digest, the Dockerfile, and
`pins.env` (see `docs/BUILD.md` and `D26`); editing any input changes the tag
instead of reusing a stale toolchain, and every run asserts the running
versions against the pins.

## Artifact

| Field | Value |
|---|---|
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,957,688` bytes (81.0 MiB) |
| SHA-256 (this run) | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |
| Sidecar | `<artifact>.sha256`, re-verified with `sha256sum -c`: `OK` |
| Certified HEAD | `c17740b1f78b34e879eaf20e8dbe410c74f0021c` |
| `file` | `ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped` |
| `readelf -d` NEEDED | none (no `libfuse.so.2`, no dynamic host libraries on the runtime) |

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
| `31fe09b1c74f375b434d9b39e813e423c32a2b7880067d87b6565d0ff3dccd50` | extracted `…/usr/share/applications/linuxdeploy.desktop` |
| `8018a539de340f99e2d23e1974d666774fe1ab8a1d307637fc4956300f47ef95` | extracted `…/usr/share/icons/hicolor/64x64/apps/linuxdeploy.png` |
| `06552469480d42e2dec8e02aa2bf46efb0174bae351526f3ee87db941791ce40` | extracted `…/usr/share/applications/linuxdeploy-plugin-appimage.desktop` |
| `92feb5a08d153f430ad1ef791a32344f86cedbaec5cd9ddbc952edd7a16f87e7` | extracted `…/usr/share/icons/hicolor/scalable/apps/linuxdeploy-plugin-appimage.svg` |

The linuxdeploy tools are bundler-scope inputs Tauri downloads; they are
recorded, not pinned, and the artifact is therefore repeatable but not
bit-identical.

## Artifact checks (`scripts/appimage/check.sh`)

```
selftest: rejected GLIBC_2.43 GLIBC_2.44 against ceiling GLIBC_2.39
selftest: accepted /home/darticus/Code/work/image-converter/scripts/appimage/tests/glibc-2.39.txt (largest GLIBC_2.39)
selftest: numeric order GLIBC_2.4 < GLIBC_2.39
selftest: notices: accepted the staged HEAD set of 8 files
selftest: notices: all 4 mutations rejected
selftest: csp: rejected the dev-only policy as stale (production count 1, wanted 2)
selftest: csp: accepted the production-plus-dev file (production x2, dev x1)
selftest: csp: rejected connect-src http://127.0.0.1:8080, naming the loopback address `http://127.0.0.1:8080`
selftest: csp: rejected connect-src http://[::1]:9090, naming the loopback address `http://[::1]:9090`
selftest: csp: rejected connect-src wss://localhost:5000, naming the development host `wss://localhost:5000`
selftest: PASS
check: file: ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped
check: needed: none
check: runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
check: size: 84957688 bytes (81.0 MiB)
check: version: heic-image-converter-0.1.0-x86_64.AppImage contains 0.1.0
check: desktop: Name=HEIC Image Converter Terminal=false Categories=Utility; Exec=heic-image-converter Icon=heic-image-converter
check: icon: PNG at AppDir root
check: notices: usr/share/doc/heic-image-converter has 8 files; sha256sum -c licenses/SHA256SUMS passed
licences: 8 files, 372 rust + 5 npm
one-pager: present, byte-identical to HEAD
csp: production x2, dev x1 embedded, no dev origins
check: glibc: 176 ELFs inspected, ceiling GLIBC_2.39, largest GLIBC_2.39
check: PASS (artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

The glibc sweep inspected **176 ELFs** under `usr/` and found
**`GLIBC_2.39`** as the largest required symbol. The selftest rejects the
committed `GLIBC_2.43`/`GLIBC_2.44` capture, accepts the 2.39 capture, and
orders `GLIBC_2.4` below `GLIBC_2.39` numerically.

## Clean-box run (`scripts/appimage/clean-run.sh`)

The package gate launched the artifact as root entrypoint / app uid 1000 with
the network removed and traced the conversion from the root side:

```
clean: entrypoint: root (uid=0, gid=0); app: uid=1000 gid=1000
clean: /run/hic-evidence is root-owned mode 0700; uid 1000 cannot write the trace
clean: launched under strace (strace pid 38, app pid 75 at uid 1000) from / with /home/tester/photos
clean: window appeared: "HEIC Image Converter" after 1.1s
clean: sent ctrl+Return (attempt 1) to window 2097155
clean: converted 3 fixtures to JPEGs in 2.3s after 1 ctrl+Return send(s); app shutdown: sigterm after 0.0s; strace: exited after 0.6s (strace wait status 127)
```

```
==> Clean-box summary
artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage
sha256: 565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1
image: heic-appimage-clean:f49defd4eae3
image id: sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975
base image digest: sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
container entrypoint: root (uid 0); app: tester (uid 1000)
fusermount3: /usr/bin/fusermount3
launch: extract-and-run (APPIMAGE_EXTRACT_AND_RUN=1, FUSE launch not traceable under ptrace)
network: none (--network none)
interface: lo
probe: unreachable
probe text: bash: connect: Network is unreachable bash: line 1: /dev/tcp/1.1.1.1/443: Network is unreachable
window: "HEIC Image Converter"
window wait: 1.1s
focus: windowfocus (getwindowfocus matched)
ctrl+Return sends: 1
conversion time: 2.3s
outputs: 3
  photo.jpg 975 bytes ff-d8-ff
  rotated.jpg 1946 bytes ff-d8-ff
  mix-08-screenshot.jpg 40363 bytes ff-d8-ff
sources unchanged
alive: yes (after the output and source checks)
shutdown: SIGTERM, exited in 0.0s; app process 75 ended killed-SIGTERM (status 143)
app: killed-SIGTERM during this run's sigterm shutdown; capture complete; app_status 0
tracer: exited after 0.6s (pid 38); status 127 = launch process 46 exit exited-127
evidence: /run/hic-evidence (root-owned mode 700; uid 1000 cannot write it: blocked)
trace: /tmp/heic-clean.ONQnMv/hic-network.trace (concatenated from the per-process files copied after exit)
trace set: 153 files in /run/hic-evidence/trace; 548013 bytes; every file terminated; owner 0:0 mode 600
trace manifest sha256: a1d589d94a162449f1ad923de8e24a703db5a208b6a25cce90138b15dbc5d6a8 (matches the root-side report)
trace lines: 3289
network audit: PASS (af_inet=0 af_inet6=0 af_unix=58 af_netlink=10 execve=103 webkit_helpers=2 lines=3289 io_uring=0)
clean-run: PASS (network sealed: interface lo, probe unreachable; window "HEIC Image Converter" after 1.1s; 3 JPEGs in 2.3s; sources untouched; shutdown SIGTERM, exited in 0.0s; app_status 0 (app killed-SIGTERM, tracer status 127 explained by the launch process's own exit); 153 root-owned trace files, every one terminated, manifest-verified, audited)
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
docker run --name <container> --network none \
  --device /dev/fuse --cap-add SYS_ADMIN \
  -e HOME=/home/tester -e XDG_RUNTIME_DIR=/run/user/1000 -e DISPLAY=:99 \
  -v <artifact>:/mnt/artifact:ro -v <fixtures>:/mnt/fixtures:ro \
  heic-appimage-clean:f49defd4eae3 bash -c '<run script>'
```

The entrypoint runs as root so the tracer outranks the audited process; the app
and its children run as uid 1000 through `setpriv --clear-groups` with no
effective capabilities. `SYS_ADMIN` is there for the setuid `fusermount3` FUSE
mount, not for the app. Seccomp mode 2 is Docker's default profile, not an
unconfined run.

## glibc floor — measured

| Where | Command | glibc |
|---|---|---|
| This host (Arch) | `ldd --version` | **2.44** |
| Build image | `docker run --rm heic-appimage-build:497da38a7313 ldd --version` | **2.39** (`Ubuntu GLIBC 2.39-0ubuntu8.13`) |
| Clean image | `docker run --rm heic-appimage-clean:f49defd4eae3 ldd --version` | 2.39 (`Ubuntu GLIBC 2.39-0ubuntu8.13`) |
| Artifact | `check.sh` glibc sweep, 176 ELFs | largest required symbol **`GLIBC_2.39`** |

The artifact needs 2.39, not this host's 2.44, so it runs on a stock Ubuntu
24.04 desktop. A host-built AppImage on this machine carries 2.44 and is not
handed out; `docs/BUILD.md` says so.

## Repeatable, not bit-identical

The artifact is reproducible from the pinned base digest, Rust/Node/apt pins,
and the committed tree, but the bytes differ between runs. Recorded builds at
`84,957,688` bytes (the earlier `84,920,824`-byte builds are from before the
one-pager and notice changes):

| Commit | SHA-256 |
|---|---|
| `c60f963` | `0e16c819…` (truncated as recorded during feature work) |
| `c60f963` | `6d9d5a6c4167de10fc84c8ec861d03b68c99320d755b2ea7eb0441162f610016` |
| `e78ea5e` | `b8d563f059743fc9c4f045833b5ac0ef13823318662b449ecfd7d47fd7346280` |
| `c17740b` (this run) | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |

The cause is recorded: `linuxdeploy` and the AppImage output plugin are
downloaded at build time and not pinned by Tauri, so the tool bytes can change
between runs. The hashes above make that visible; the tool hashes in this
record name what actually ran.

## What this run proves, and what it does not

- Proves: the five gates pass on `c17740b`; the packaging gate builds one
  AppImage from `HEAD` inside the content-keyed 24.04 image, checks its shape,
  desktop entry, icon, runtime, size, notices, one-pager, production policy, and
  a 2.39 glibc ceiling across 176 ELFs, and launches it as uid 1000 in the
  stock-desktop clean image where it converts three fixtures to three valid
  JPEGs with the sources unchanged, zero IP socket records, and the app still
  alive.
- Does not prove: a claim about a different artifact or a different `HEAD`.
- A host-built AppImage from this machine is not distributable: it needs glibc
  2.44 and aborts on a stock 24.04 desktop.
