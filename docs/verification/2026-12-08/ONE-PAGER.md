# The IT one-pager — recorded run and evidence (feature 06, Task 9)

Recorded run of feature 06's final task, on 2026-12-09, in
`/home/darticus/Code/work/image-converter` against a clean tree at `HEAD`
`ab681c7becd3e1af8184aa7b233f654fc97c70fa` ("Document the one-pager and record
D31"); `git status --porcelain` printed nothing before the first command. Every
gate below ran against that HEAD, the AppImage was rebuilt from it, and the
page-command checks ran against that rebuilt artifact. This evidence file is
committed after the run, so **the commit that carries this record is a separate
later commit; the certified HEAD is `ab681c7`**.

Earlier measurements in this file ran against earlier artifacts: the footprint
was measured on the Task 3 artifact built at `3dca2ed` (SHA-256 `1030527e…`,
84,953,592 bytes), and each cold-read round used the artifact rebuilt at that
round's page commit. Those sections are labelled as earlier artifacts and kept
as history. The artifact recorded in the Task 9 run below was built from
`ab681c7` and has SHA-256
`5cd441f154d5f59618cb30287110f9cf429355cbdbeda2e1d903cb1c97960a73`; it is now
superseded by the re-recorded artifact in the next section.

Values recorded by this run are copied from the scratch capture under
`/tmp/opencode/f06-task9/` (outside the repository) or re-read from the tree;
each earlier section names its own capture.

No product source, UI, settings, metadata, or IPC behavior changed in this
feature. The feature adds `IT-ONE-PAGER.md`, `scripts/verify-one-pager.sh`, the
one `bundle.linux.appimage.files` map entry, `check_one_pager` in
`scripts/appimage/check.sh`, the call to the content check from the trust gate,
three doc pointers, one decision (D31), and this evidence.

## Re-recorded artifact (2026-12-10, feature 09 Task 11)

The hardening feature rebuilt and re-certified the artifact from the clean
certified tree at `HEAD`
`c17740b1f78b34e879eaf20e8dbe410c74f0021c`. This section carries the current
artifact identity and gate results; the Task 9 and Task 4 command transcripts
later in this file remain the observations of those runs, and were not re-run by
Task 11.

| Gate | Result |
|---|---|
| `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries; one-pager 8 sections / 130 lines / 936 words / **4 shell blocks** |
| `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **157 tests passed**; `tsc && vite build` transformed 35 modules |
| `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **406 tests, 401 passed, 0 failed, 5 ignored** |
| `CI_OFFLINE_DIR=… scripts/ci.sh offline` | **PASS** (exit 0) — `unshare -rn`, 401 passed / 5 ignored |
| `CI_PACKAGE_DIR=… scripts/ci.sh package` | **PASS** (exit 0) — build from `HEAD`, artifact checks, sealed clean run, parser selftest, injected control |

| Field | Value |
|---|---|
| Certified HEAD | `c17740b1f78b34e879eaf20e8dbe410c74f0021c` |
| Artifact SHA-256 | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |
| Size | 84,957,688 bytes |
| Build image | `heic-appimage-build:497da38a7313` (content-keyed; id `sha256:7d9db171eb08804ada28b1b604db2eaca673b51b27f80248647548dbec544978`) |
| Bundled one-pager | present, `one-pager: present, byte-identical to HEAD`; SHA-256 `dc1ca22e5d249d3cbcb5d384594cb8ece9663c34029d36e9a80665e159b55d61`, unchanged from Task 9 |
| Artifact check | `check.sh` PASS — notices 8 files, `licences: 8 files, 372 rust + 5 npm`, `csp: production x2, dev x1 embedded, no dev origins`, 176 ELFs, ceiling `GLIBC_2.39` |

The page and its bundled bytes are unchanged, so the Task 9 command transcripts
below still describe the page's behavior; what changed is the artifact's bytes
and the build image's content key.

## Recorded run (Task 9, HEAD `ab681c7` — historical)

### The four gates

All four ran in the certified tree with real exit statuses. Logs:
`/tmp/opencode/f06-task9/gate-{trust,frontend,rust,package}.log`.

**1. `scripts/ci.sh trust` — exit 0.** Verbatim closing lines:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
==> IT one-pager content check
one-pager: 8 sections, 130 lines, 936 words, 4 shell blocks
trust gate: the one-pager matches its rules
trust gate: PASS
```

**2. `scripts/ci.sh frontend` — exit 0.**

```
==> Frontend tests

 RUN  v5.1.0 /home/darticus/Code/work/image-converter

 Test Files  6 passed (6)
      Tests  153 passed (153)

==> Frontend build

> heic-image-converter@0.1.0 build
> tsc && vite build

vite v8.3.8 building client environment for production...
transforming...
✓ 35 modules transformed.
...
✓ built in 107ms
```

**3. `scripts/ci.sh rust` — exit 0.**

```
==> Rust formatting
==> Rust tests
test result: ok. 304 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 308.39s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

**4. `scripts/ci.sh package` — exit 0.** Workspace
`/home/darticus/.cache/heic-package-f06-task9`, confirmed absent before the run.
The gate rebuilt the AppImage from HEAD, checked it, ran the sealed clean-box
conversion, the parser selftest, and the injected network control. Verbatim
lines that carry the claim:

```
appimage: PASS (HEAD ab681c7becd3e1af8184aa7b233f654fc97c70fa, image heic-appimage-build:168a88cc61bd)
==> AppImage artifact checks
licences: 8 files, 372 rust + 5 npm
one-pager: present, byte-identical to HEAD
csp: production x2, dev x1 embedded, no dev origins
check: glibc: 176 ELFs inspected, ceiling GLIBC_2.39, largest GLIBC_2.39
check: PASS (artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
==> Clean-box launch
clean: converted 3 fixtures to JPEGs in 2.3s after 1 ctrl+Return send(s); app shutdown: sigterm after 0.0s; strace: exited after 0.3s (strace wait status 127)
network audit: PASS (af_inet=0 af_inet6=0 af_unix=46 af_netlink=10 execve=94 webkit_helpers=2 lines=4056)
clean-run: PASS (network sealed: interface lo, probe unreachable; window "HEIC Image Converter" after 1.0s; 3 JPEGs in 2.3s; sources untouched; shutdown SIGTERM, exited in 0.0s; trace audited)
==> Network audit parser selftest
selftest: PASS
==> Injected network control (must fail)
package gate: injected run exit 1 (expected non-zero, after 3 outputs)
network control: the injected call was detected
package gate: PASS (artifact: src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

The clean-box summary listed `photo.jpg 975 bytes`, `rotated.jpg 1946 bytes`,
and `mix-08-screenshot.jpg 40363 bytes`, all `ff-d8-ff`, with `sources
unchanged` and the artifact SHA matching the table below. This run used the
existing clean image `heic-appimage-clean:f49defd4eae3` (id
`sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975`) and
the pinned base digest
`sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391`.

### The Task 9 final artifact (historical)

| Field | Value |
|---|---|
| HEAD built | `ab681c7becd3e1af8184aa7b233f654fc97c70fa` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | 84,957,688 bytes (81.0 MiB) |
| SHA-256 | `5cd441f154d5f59618cb30287110f9cf429355cbdbeda2e1d903cb1c97960a73` |
| Sidecar | `heic-image-converter-0.1.0-x86_64.AppImage.sha256` carries the same digest |
| Build image | `heic-appimage-build:168a88cc61bd` (`sha256:9412631c7272f883fcf720704c1d49e0d86506e89eec8b388dac5334cda3c828`) |
| Build toolchain | rustc 1.100.1, cargo 1.100.1, node v22.23.5, npm 10.9.9, webkit2gtk-4.1 2.52.6, libclang-18 |
| AppImage runtime | `https://github.com/AppImage/type2-runtime/commit/fedfad5` |
| ELF | static-pie, x86-64, no `NEEDED` libraries |

`scripts/appimage/check.sh` was run separately against this artifact, exit 0,
and printed the same `one-pager: present, byte-identical to HEAD` and
`licences: 8 files, 372 rust + 5 npm` lines plus `check: PASS`. Log:
`/tmp/opencode/f06-task9/check-artifact.log`.

### The bundled page against HEAD

Extracted with `--appimage-extract` into
`/tmp/opencode/f06-task9/hashcheck/`:

```
HEAD-hash: dc1ca22e5d249d3cbcb5d384594cb8ece9663c34029d36e9a80665e159b55d61  -
pkg-hash:  dc1ca22e5d249d3cbcb5d384594cb8ece9663c34029d36e9a80665e159b55d61  squashfs-root/usr/share/doc/heic-image-converter/IT-ONE-PAGER.md
cmp: identical
```

Commands: `git show HEAD:IT-ONE-PAGER.md | sha256sum`, and `sha256sum` plus
`cmp` against
`squashfs-root/usr/share/doc/heic-image-converter/IT-ONE-PAGER.md`. The bundled
copy is 130 lines, and those two hashes are the pair: HEAD's page and the page
inside the artifact are the same bytes.

### The page commands on the final artifact

Recorded in full under [Commands the page shows](#commands-the-page-shows-with-observed-results-feature-06-tasks-4-and-9);
the summary is: `chmod +x` exit 0; `sha256sum -c` printed
`heic-image-converter-0.1.0-x86_64.AppImage: OK`, exit 0;
`--appimage-extract` exit 0; `ls squashfs-root/usr/share/doc/heic-image-converter/`
printed `IT-ONE-PAGER.md`, `LICENSE`, `licenses`,
`THIRD-PARTY-DEPENDENCIES.md`, `THIRD-PARTY-NOTICES.md`, exit 0; and both GUI
launches, the plain one and `--appimage-extract-and-run`, opened the
`"HEIC Image Converter"` window (id 2097155) inside
`heic-appimage-clean:f49defd4eae3` with Xvfb `:99`, exit 0.

### What this run did not re-run

The cold-read rounds and the footprint measurement below are their own recorded
runs against their own artifacts (Task 3 artifact `1030527e…`; round 1
`822a1f23…`; round 2 `f46f977d…`). They are not re-executed here. What this run
proves is that the page accepted by the PM is the page at `ab681c7` and that
this artifact carries it byte for byte. The five answers and transcripts stay
as recorded.

## Certified inputs (Task 3 footprint measurement, earlier artifact)

This table describes the Task 3 artifact the footprint was measured on, not the
final artifact recorded above.

| Item | Value |
|---|---|
| Repository | `/home/darticus/Code/work/image-converter` |
| Tree | `3dca2ed215b774c4621686f00b44dafec77d91ac`, `git status --porcelain` empty before the run |
| Artifact | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` (Task 3 build) |
| Artifact size | 84,953,592 bytes |
| Artifact SHA-256 | `1030527eadeb0c430bd9a23092b52cea6b529170eb16328656f35a19d3eb8583` |
| Delivered sidecar | `heic-image-converter-0.1.0-x86_64.AppImage.sha256` carries the same digest |
| AppImage runtime | `https://github.com/AppImage/type2-runtime/commit/fedfad5` (from `--appimage-version`) |
| Fixtures | `src-tauri/tests/fixtures/{photo.heic,rotated.heic,mix-08-screenshot.png}` |
| Container engine | `docker` |
| Run timestamp | markers touched `2026-12-09 16:53:52.456822079 +0000` (the evidence folder keeps the feature's `2026-12-08` date) |

## The clean image

The existing feature-01 image was reused, not rebuilt. The tag is derived the
way `scripts/appimage/clean-run.sh` derives it: SHA-256 over the pinned base
digest, `scripts/appimage/clean-box.Dockerfile`, and
`scripts/appimage/tests/inject-connect.c`, first 12 hex characters.

```
image tag: heic-appimage-clean:f49defd4eae3
base image digest: sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
image id: sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975
repo digest: heic-appimage-clean@sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975
```

`docker image inspect heic-appimage-clean:f49defd4eae3` succeeded, so the image
was not rebuilt and its content is the feature-01 / feature-03 image.

## The harness

Scratch script, outside the repository, never committed:
`/tmp/opencode/f06-task3/footprint.sh` (invocation log beside it:
`/tmp/opencode/f06-task3/invocation.log`; per-run capture in
`/tmp/opencode/f06-task3/out/`).

It is an adaptation of `scripts/appimage/clean-run.sh`, not a new harness. It
keeps that script's launch mechanics — the same clean image, the same
`--network none --user 1000:1000 --device /dev/fuse --cap-add SYS_ADMIN`, the
same Xvfb `:99`, the same three fixtures, the same
`xdotool search --name 'HEIC Image Converter'` wait, the same
`windowfocus` + `ctrl+Return` conversion loop, the same `ff d8 ff` output
assertion, and the same SIGTERM-then-SIGKILL-after-10 s shutdown — and drops
only the strace/network audit, which belongs to feature 03. It deliberately runs
the **FUSE launch**, not `APPIMAGE_EXTRACT_AND_RUN`, because FUSE is what a
recipient will run and its mount point is part of the footprint.

What it adds:

1. A fresh `HOME` at `/home/tester/footprint-home` and a fresh
   `XDG_RUNTIME_DIR` at `/home/tester/footprint-runtime` (mode 700), created
   inside the container, with `XDG_CONFIG_HOME`, `XDG_CACHE_HOME`,
   `XDG_DATA_HOME`, and `XDG_STATE_HOME` unset so every default lands inside the
   fresh home.
2. The artifact copied to `/home/tester/app.AppImage`, outside the fresh home,
   and the three fixtures copied to `$HOME/photos`.
3. A marker file touched in each of the three scopes immediately before launch:
   `$HOME/.footprint-marker`, `$XDG_RUNTIME_DIR/.footprint-marker`,
   `/tmp/.footprint-marker`.
4. A mid-run snapshot while the app is alive, then the same `find` after
   shutdown.

### Exact invocation

```sh
bash /tmp/opencode/f06-task3/footprint.sh
```

### Container command

```sh
docker run --name "$container_name" \
  --network none \
  --user 1000:1000 \
  --device /dev/fuse \
  --cap-add SYS_ADMIN \
  -e HOME=/home/tester/footprint-home \
  -e XDG_RUNTIME_DIR=/home/tester/footprint-runtime \
  -e DISPLAY=:99 \
  -v "$artifact_abs:/mnt/artifact:ro" \
  -v "$fixtures_dir:/mnt/fixtures:ro" \
  -v "$work_dir:/work" \
  "$image_tag" bash -c "$run_script"
```

Resolved: `artifact_abs` =
`/home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage`;
`fixtures_dir` =
`/home/darticus/Code/work/image-converter/src-tauri/tests/fixtures`;
`image_tag` = `heic-appimage-clean:f49defd4eae3`; `$work_dir` is a host
`mktemp -d /tmp/opencode/f06-task3/work.XXXXXX` mounted at `/work` and removed by
the scratch script's trap.

## Markers and the empty baseline

```
footprint: markers touched immediately before launch:
2026-12-09 16:53:52.456822079 +0000 | /home/tester/footprint-home/.footprint-marker
2026-12-09 16:53:52.456822079 +0000 | /home/tester/footprint-runtime/.footprint-marker
2026-12-09 16:53:52.456822079 +0000 | /tmp/.footprint-marker
== baseline (paths newer than marker, before launch) ==
baseline home entries: 0
baseline runtime entries: 0
baseline /tmp entries: 0
```

The baseline is empty in all three scopes: Xvfb was already up and had created
`/tmp/.X11-unix/X99` and `/tmp/.X99-lock` before the markers, so they are older
than the markers and cannot appear in any listing. Everything in the listings
below therefore appeared after the app was launched.

## Conversion result

The window appeared in 0.3 s; one `ctrl+Return` produced the three JPEGs in
2.3 s. Both proof points required by Task 3:

```
footprint: window "HEIC Image Converter" (id 2097155) after 0.3s
footprint: sent ctrl+Return (attempt 1)
footprint: 3 JPEGs valid after 2.3s, 1 ctrl+Return send(s)
photo.jpg: 975 bytes, magic ffd8ff
rotated.jpg: 1946 bytes, magic ffd8ff
mix-08-screenshot.jpg: 40363 bytes, magic ffd8ff
footprint: sources after conversion: unchanged
```

Source hashes before launch, from `/work/sources-before.sha256`:

```
d587fa84c312bba09b8ae02c3201774596d5e1b3254f66c5d11039effb2fb6f1  /home/tester/footprint-home/photos/photo.heic
9818672eeb8a83a91c72905252a4b57396c57368eca67ba2c2af814572028e54  /home/tester/footprint-home/photos/rotated.heic
3cbeeaeb8085b8220cc88af029e867c1016053b35e595b7a1fd8e092988790ca  /home/tester/footprint-home/photos/mix-08-screenshot.png
```

After the run, `sha256sum --quiet -c` over that file passed (`sources:
unchanged`) and the three JPEGs were the only new image files; they are inside
`photos/`, which every persistent listing below excludes.

## Scope 1 — `$HOME` (persistent)

### The exact `find`

```sh
find "$HOME" -xdev -newer "$HOME/.footprint-marker" \
  ! -path "$HOME/photos" ! -path "$HOME/photos/*"
```

`-xdev` keeps container mounts out. The photos tree is excluded as the output
folder. The listing is passed through `sort` so the record is stable; the set of
paths is exactly what `find` printed.

### Raw output (210 entries)

```text
/home/tester/footprint-home
/home/tester/footprint-home/.cache
/home/tester/footprint-home/.cache/fontconfig
/home/tester/footprint-home/.cache/fontconfig/CACHEDIR.TAG
/home/tester/footprint-home/.cache/fontconfig/cabbd14511b9e8a55e92af97fb3a0461-le64.cache-9
/home/tester/footprint-home/.cache/fontconfig/e13b20fdb08344e0e664864cc2ede53d-le64.cache-9
/home/tester/footprint-home/.cache/mesa_shader_cache
/home/tester/footprint-home/.cache/mesa_shader_cache/04
/home/tester/footprint-home/.cache/mesa_shader_cache/04/43a1c72227b484da4371821666f50cdb6d7f36
/home/tester/footprint-home/.cache/mesa_shader_cache/04/82fc8fc2e117f4e5915f0b7bea68e9ddbf4ba6
/home/tester/footprint-home/.cache/mesa_shader_cache/06
/home/tester/footprint-home/.cache/mesa_shader_cache/06/e174aa05cf4a8932c62a2adf179019ec0876c3
/home/tester/footprint-home/.cache/mesa_shader_cache/07
/home/tester/footprint-home/.cache/mesa_shader_cache/07/83f67829c113cbb88cc4810e3a39966618e329
/home/tester/footprint-home/.cache/mesa_shader_cache/08
/home/tester/footprint-home/.cache/mesa_shader_cache/08/7c25d21b2afe7e7cf12ae4e2c0980d699f5ca3
/home/tester/footprint-home/.cache/mesa_shader_cache/0a
/home/tester/footprint-home/.cache/mesa_shader_cache/0a/742978356613ffb27e7ba67ce4b858cb926ab1
/home/tester/footprint-home/.cache/mesa_shader_cache/0d
/home/tester/footprint-home/.cache/mesa_shader_cache/0d/0102cd6f43a5f3880e1e6bb8370599fc0c9c0c
/home/tester/footprint-home/.cache/mesa_shader_cache/0e
/home/tester/footprint-home/.cache/mesa_shader_cache/0e/74ca29169c76815469f8034398ec48088e3de3
/home/tester/footprint-home/.cache/mesa_shader_cache/0e/bf1a6f14f905d2a1f01cf46f8b43f8cd0f7f73
/home/tester/footprint-home/.cache/mesa_shader_cache/13
/home/tester/footprint-home/.cache/mesa_shader_cache/13/08f6346ab4539744cbace0aa3096db3fe8828e
/home/tester/footprint-home/.cache/mesa_shader_cache/15
/home/tester/footprint-home/.cache/mesa_shader_cache/15/371cfb335611912f7121f2f499a197e30836ae
/home/tester/footprint-home/.cache/mesa_shader_cache/19
/home/tester/footprint-home/.cache/mesa_shader_cache/19/ae8e259e26acec8dff8b747b6f037e1241b25d
/home/tester/footprint-home/.cache/mesa_shader_cache/1b
/home/tester/footprint-home/.cache/mesa_shader_cache/1b/67f74c1364ac1142c27d6e8031c0c401bbb658
/home/tester/footprint-home/.cache/mesa_shader_cache/24
/home/tester/footprint-home/.cache/mesa_shader_cache/24/4335bdaf5bae9a53098c7c40e8d3a20433823b
/home/tester/footprint-home/.cache/mesa_shader_cache/27
/home/tester/footprint-home/.cache/mesa_shader_cache/27/88f0298eb9fd40fbe09097d9d15ea84b04f097
/home/tester/footprint-home/.cache/mesa_shader_cache/28
/home/tester/footprint-home/.cache/mesa_shader_cache/28/4b1c2420d38bcb3b3f889f5712b958b88b080e
/home/tester/footprint-home/.cache/mesa_shader_cache/2c
/home/tester/footprint-home/.cache/mesa_shader_cache/2c/dad54e3c3a18673f66a1e9683e98b8deb02af2
/home/tester/footprint-home/.cache/mesa_shader_cache/2d
/home/tester/footprint-home/.cache/mesa_shader_cache/2d/2a6503a59978bd743ba58211bcac65dd50e639
/home/tester/footprint-home/.cache/mesa_shader_cache/2f
/home/tester/footprint-home/.cache/mesa_shader_cache/2f/cecda041235a9c7f6fa7e1f21fab7deea3006e
/home/tester/footprint-home/.cache/mesa_shader_cache/31
/home/tester/footprint-home/.cache/mesa_shader_cache/31/6573de7a72e30e0fd35f51a614ebca6304d560
/home/tester/footprint-home/.cache/mesa_shader_cache/32
/home/tester/footprint-home/.cache/mesa_shader_cache/32/970606903b9ea974688ba63b2460c5a41021e8
/home/tester/footprint-home/.cache/mesa_shader_cache/32/ecd6ac6c8ec973da1d46f9fcc7a56785dfd873
/home/tester/footprint-home/.cache/mesa_shader_cache/39
/home/tester/footprint-home/.cache/mesa_shader_cache/39/b67177893afee0d7fd35aea14102598b4b7722
/home/tester/footprint-home/.cache/mesa_shader_cache/40
/home/tester/footprint-home/.cache/mesa_shader_cache/40/5eccef11adc3379265bccddac497908d159052
/home/tester/footprint-home/.cache/mesa_shader_cache/46
/home/tester/footprint-home/.cache/mesa_shader_cache/46/7c21c25b55545473dd1bae0897f722872279ea
/home/tester/footprint-home/.cache/mesa_shader_cache/4a
/home/tester/footprint-home/.cache/mesa_shader_cache/4a/cf54218baf94c964a3bc05fc420c20c57360ba
/home/tester/footprint-home/.cache/mesa_shader_cache/4c
/home/tester/footprint-home/.cache/mesa_shader_cache/4c/dbafd238b5b6a3ebf0f36570071da5a301ba11
/home/tester/footprint-home/.cache/mesa_shader_cache/4d
/home/tester/footprint-home/.cache/mesa_shader_cache/4d/4ebbbf4a02b5c06a189b428efc02e74adb7670
/home/tester/footprint-home/.cache/mesa_shader_cache/4e
/home/tester/footprint-home/.cache/mesa_shader_cache/4e/51b0a2740148da43a1de6b1ea858274cd89167
/home/tester/footprint-home/.cache/mesa_shader_cache/50
/home/tester/footprint-home/.cache/mesa_shader_cache/50/5252cae4ac9c3c0ce078c4db35f0c49b21c622
/home/tester/footprint-home/.cache/mesa_shader_cache/5c
/home/tester/footprint-home/.cache/mesa_shader_cache/5c/5438cce0cd4b5db41e0206d70af738a74162aa
/home/tester/footprint-home/.cache/mesa_shader_cache/5d
/home/tester/footprint-home/.cache/mesa_shader_cache/5d/efecf6634febc23587177fafb0a5f0d9b9173b
/home/tester/footprint-home/.cache/mesa_shader_cache/65
/home/tester/footprint-home/.cache/mesa_shader_cache/65/865112d5e95168537b38b2643d2c6548d3201d
/home/tester/footprint-home/.cache/mesa_shader_cache/68
/home/tester/footprint-home/.cache/mesa_shader_cache/68/85df2ddc9ac762c7a16b5d89794fc9057c1d69
/home/tester/footprint-home/.cache/mesa_shader_cache/68/f9126756401c5ee2d3df4b362965354627c30d
/home/tester/footprint-home/.cache/mesa_shader_cache/69
/home/tester/footprint-home/.cache/mesa_shader_cache/69/3bfa48a49aefd067010e9a2d46c8de566fb344
/home/tester/footprint-home/.cache/mesa_shader_cache/69/4f48f33878c997b8d1c8f720851153876e63fc
/home/tester/footprint-home/.cache/mesa_shader_cache/69/c4abc2368cdb445f30468d9674c0b7f6dddb64
/home/tester/footprint-home/.cache/mesa_shader_cache/6c
/home/tester/footprint-home/.cache/mesa_shader_cache/6c/f72f3cd8633b8191a48c2fc2f3b8a3e9e85c0a
/home/tester/footprint-home/.cache/mesa_shader_cache/70
/home/tester/footprint-home/.cache/mesa_shader_cache/70/52759c4cbeda2d57f203f0b7f33bfde1de266e
/home/tester/footprint-home/.cache/mesa_shader_cache/71
/home/tester/footprint-home/.cache/mesa_shader_cache/71/6a60a7d880a6d471d9675675d1b54e0dc1e65e
/home/tester/footprint-home/.cache/mesa_shader_cache/7e
/home/tester/footprint-home/.cache/mesa_shader_cache/7e/c26434413c45c0d7743a028bb4f9cf257fe329
/home/tester/footprint-home/.cache/mesa_shader_cache/82
/home/tester/footprint-home/.cache/mesa_shader_cache/82/0e668d340564d2f9271e9b70fcb049c5286a6e
/home/tester/footprint-home/.cache/mesa_shader_cache/82/5b1f2833286c4073561a627241bf495c63f42a
/home/tester/footprint-home/.cache/mesa_shader_cache/83
/home/tester/footprint-home/.cache/mesa_shader_cache/83/c407574237504ac5d15db9a1680a107cc7e574
/home/tester/footprint-home/.cache/mesa_shader_cache/86
/home/tester/footprint-home/.cache/mesa_shader_cache/86/51410e7647d1b1bd6c96c483399908a54c4094
/home/tester/footprint-home/.cache/mesa_shader_cache/87
/home/tester/footprint-home/.cache/mesa_shader_cache/87/1109aae6ea11015d53b826b53129269895ae8e
/home/tester/footprint-home/.cache/mesa_shader_cache/8d
/home/tester/footprint-home/.cache/mesa_shader_cache/8d/94c117a4ec06940840cf4933a2f6c22cb65501
/home/tester/footprint-home/.cache/mesa_shader_cache/8f
/home/tester/footprint-home/.cache/mesa_shader_cache/8f/df3869ebff0cef37c287d170a16e1a42145b0d
/home/tester/footprint-home/.cache/mesa_shader_cache/90
/home/tester/footprint-home/.cache/mesa_shader_cache/90/908d28b01bf57229c3f869ef65ad5ce7cb7355
/home/tester/footprint-home/.cache/mesa_shader_cache/91
/home/tester/footprint-home/.cache/mesa_shader_cache/91/86a455f29abf1075d6da784a0443d5923eae87
/home/tester/footprint-home/.cache/mesa_shader_cache/92
/home/tester/footprint-home/.cache/mesa_shader_cache/92/7c9e7fa14743ef489a45bfb5627f51198bdece
/home/tester/footprint-home/.cache/mesa_shader_cache/94
/home/tester/footprint-home/.cache/mesa_shader_cache/94/fb68953f45d89e850684b756457b9fbc514658
/home/tester/footprint-home/.cache/mesa_shader_cache/97
/home/tester/footprint-home/.cache/mesa_shader_cache/97/9d1d8e8bc5d5cc5df1a36aa3f2a2a3e4caaa29
/home/tester/footprint-home/.cache/mesa_shader_cache/97/cd09a4c343a4cde7a9297d71807ecb493b34bf
/home/tester/footprint-home/.cache/mesa_shader_cache/98
/home/tester/footprint-home/.cache/mesa_shader_cache/98/d0bb2dea709e63572ac64356a989846b8f0c34
/home/tester/footprint-home/.cache/mesa_shader_cache/99
/home/tester/footprint-home/.cache/mesa_shader_cache/99/95f320a946d4fa55cbc3532cc5ed8a5f341949
/home/tester/footprint-home/.cache/mesa_shader_cache/9b
/home/tester/footprint-home/.cache/mesa_shader_cache/9b/b0b59b9e86edea9768ea5682777fe23dffe4c6
/home/tester/footprint-home/.cache/mesa_shader_cache/9e
/home/tester/footprint-home/.cache/mesa_shader_cache/9e/5391e9554a42bfce225bfd420de58000c4e49e
/home/tester/footprint-home/.cache/mesa_shader_cache/a0
/home/tester/footprint-home/.cache/mesa_shader_cache/a0/08d1614fa75360b492f6d13efd7a8567aacf97
/home/tester/footprint-home/.cache/mesa_shader_cache/a0/d173d342950628f6821197ad6e0e2fd6347770
/home/tester/footprint-home/.cache/mesa_shader_cache/a1
/home/tester/footprint-home/.cache/mesa_shader_cache/a1/c5e595bf1ad06a37e175c541fa5661b647e28f
/home/tester/footprint-home/.cache/mesa_shader_cache/a2
/home/tester/footprint-home/.cache/mesa_shader_cache/a2/22a5525c181d37e6c68b672d511b9409d39cf7
/home/tester/footprint-home/.cache/mesa_shader_cache/a2/5e2dfd4411ce09695bdb522a6f44be84fa95f2
/home/tester/footprint-home/.cache/mesa_shader_cache/a2/d5620d5682edb5358f472aec3c16538c2b3693
/home/tester/footprint-home/.cache/mesa_shader_cache/a6
/home/tester/footprint-home/.cache/mesa_shader_cache/a6/e1edca6612f2731be3cfcf66560e8f19fc4b81
/home/tester/footprint-home/.cache/mesa_shader_cache/a8
/home/tester/footprint-home/.cache/mesa_shader_cache/a8/964ed547173c90094224b6fc7fae70669ed317
/home/tester/footprint-home/.cache/mesa_shader_cache/aa
/home/tester/footprint-home/.cache/mesa_shader_cache/aa/7c7344f6f4e3145c9bf873b588720dae9a3b77
/home/tester/footprint-home/.cache/mesa_shader_cache/ab
/home/tester/footprint-home/.cache/mesa_shader_cache/ab/1dbfe97683ef040f3f881fb11699e255cf4afe
/home/tester/footprint-home/.cache/mesa_shader_cache/ac
/home/tester/footprint-home/.cache/mesa_shader_cache/ac/25e32d79aea4ffa6975db476011181adf55ceb
/home/tester/footprint-home/.cache/mesa_shader_cache/ae
/home/tester/footprint-home/.cache/mesa_shader_cache/ae/2de722f10189bc2642488af7d87dbe523c446c
/home/tester/footprint-home/.cache/mesa_shader_cache/af
/home/tester/footprint-home/.cache/mesa_shader_cache/af/392b2952edc3db0adfe6f65a57d34212bffce5
/home/tester/footprint-home/.cache/mesa_shader_cache/b1
/home/tester/footprint-home/.cache/mesa_shader_cache/b1/8f2dca3c01f5cc70acdf36c9e59f310c775efa
/home/tester/footprint-home/.cache/mesa_shader_cache/b2
/home/tester/footprint-home/.cache/mesa_shader_cache/b2/c8ad206bc6039452b2573cdb2d7b75f91717c0
/home/tester/footprint-home/.cache/mesa_shader_cache/b7
/home/tester/footprint-home/.cache/mesa_shader_cache/b7/69edc045671dbbedec151eb9ad93a7d9e13c63
/home/tester/footprint-home/.cache/mesa_shader_cache/bb
/home/tester/footprint-home/.cache/mesa_shader_cache/bb/b276a50f497288649c37722cc590c9dfa09608
/home/tester/footprint-home/.cache/mesa_shader_cache/bd
/home/tester/footprint-home/.cache/mesa_shader_cache/bd/b8073f8027552b33547952936a05bf246f5d81
/home/tester/footprint-home/.cache/mesa_shader_cache/bf
/home/tester/footprint-home/.cache/mesa_shader_cache/bf/69dfe2bb2fad97b574718a4531f22f84666d36
/home/tester/footprint-home/.cache/mesa_shader_cache/c1
/home/tester/footprint-home/.cache/mesa_shader_cache/c1/c5deff99b1f042ce1a1fc550372199c722e4a0
/home/tester/footprint-home/.cache/mesa_shader_cache/c2
/home/tester/footprint-home/.cache/mesa_shader_cache/c2/a03937b700d97fb73cf1c94400553c958871f3
/home/tester/footprint-home/.cache/mesa_shader_cache/ca
/home/tester/footprint-home/.cache/mesa_shader_cache/ca/4d7a0cd1ad6b00c8cff3bfe016586317adfa92
/home/tester/footprint-home/.cache/mesa_shader_cache/d3
/home/tester/footprint-home/.cache/mesa_shader_cache/d3/360167e780f81360c4d7b9773838710fa13e35
/home/tester/footprint-home/.cache/mesa_shader_cache/d7
/home/tester/footprint-home/.cache/mesa_shader_cache/d7/36aad847a548808d3b913bacd07d07555e23c6
/home/tester/footprint-home/.cache/mesa_shader_cache/d7/ba2f8b441e37c459426e5e08b3bd329cd7acb9
/home/tester/footprint-home/.cache/mesa_shader_cache/d8
/home/tester/footprint-home/.cache/mesa_shader_cache/d8/2b1fbb7b21f07186cdd9cd2c0e848b0e8e7f40
/home/tester/footprint-home/.cache/mesa_shader_cache/d8/f860ce2dc910b7a28a7dca8606fb029ed25f85
/home/tester/footprint-home/.cache/mesa_shader_cache/d8/f8e300a3cb78b0e0aaca924349ae13eaea25b7
/home/tester/footprint-home/.cache/mesa_shader_cache/d9
/home/tester/footprint-home/.cache/mesa_shader_cache/d9/4143f25a22f6ce874260bc516c788c477936a6
/home/tester/footprint-home/.cache/mesa_shader_cache/db
/home/tester/footprint-home/.cache/mesa_shader_cache/db/e20a36c854fb15cfe7f94777c88a20fae55cf6
/home/tester/footprint-home/.cache/mesa_shader_cache/dc
/home/tester/footprint-home/.cache/mesa_shader_cache/dc/ac611c5f564c45484bfc6039c62e9cc6a71a0a
/home/tester/footprint-home/.cache/mesa_shader_cache/dc/ce9988f53411ee0ae896c8041f011582a9d30a
/home/tester/footprint-home/.cache/mesa_shader_cache/e0
/home/tester/footprint-home/.cache/mesa_shader_cache/e0/37474993439e74c7a799d702862e6c4efc33b2
/home/tester/footprint-home/.cache/mesa_shader_cache/e2
/home/tester/footprint-home/.cache/mesa_shader_cache/e2/06fbde58837b5e2701e7c247410d86333b3d37
/home/tester/footprint-home/.cache/mesa_shader_cache/ec
/home/tester/footprint-home/.cache/mesa_shader_cache/ec/b8fac32268c0118e5ffc650c4b6a1f79b292fb
/home/tester/footprint-home/.cache/mesa_shader_cache/ec/ea9a45a3ef59ec2af52a139ce3aaf7f85ee268
/home/tester/footprint-home/.cache/mesa_shader_cache/ed
/home/tester/footprint-home/.cache/mesa_shader_cache/ed/00a11690d4f6783bd7434d2f72939cf24e3b9c
/home/tester/footprint-home/.cache/mesa_shader_cache/ed/8397648d0820a9d2f5478fe48c58be99db2a24
/home/tester/footprint-home/.cache/mesa_shader_cache/ef
/home/tester/footprint-home/.cache/mesa_shader_cache/ef/c1ac9dca56af46cc8d2c42599dd484b65baf0c
/home/tester/footprint-home/.cache/mesa_shader_cache/fa
/home/tester/footprint-home/.cache/mesa_shader_cache/fa/d7ce25ba7c14547665ba5158b4a3b83e2ce170
/home/tester/footprint-home/.cache/mesa_shader_cache/fc
/home/tester/footprint-home/.cache/mesa_shader_cache/fc/51a8c061181c63ef641def8d54db0bcf2650d1
/home/tester/footprint-home/.cache/mesa_shader_cache/index
/home/tester/footprint-home/.cache/mesa_shader_cache/marker
/home/tester/footprint-home/.config
/home/tester/footprint-home/.config/io.darticus.heicconverter
/home/tester/footprint-home/.config/io.darticus.heicconverter/settings.json
/home/tester/footprint-home/.local
/home/tester/footprint-home/.local/share
/home/tester/footprint-home/.local/share/io.darticus.heicconverter
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/CacheStorage
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/CacheStorage/salt
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache/Version 17
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache/Version 17/Blobs
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache/Version 17/salt
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/hsts-storage.sqlite
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/mediakeys
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/mediakeys/v1
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/mediakeys/v1/salt
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/storage
/home/tester/footprint-home/.local/share/io.darticus.heicconverter/storage/salt
```

### Type and size for each entry

The full annotated output (`stat -c '%F | %s bytes | %A | %U:%G | %n'` over the
listing) has 210 lines. It is reproduced in full below except that the 186
`mesa_shader_cache` entries are summarised in the next subsection: they are one
artefact, one family, and printing 186 identical rows would hide the 24 rows
that matter.

```text
directory | 84 bytes | drwx------ | tester:tester | /home/tester/footprint-home
directory | 54 bytes | drwx------ | tester:tester | /home/tester/footprint-home/.cache
directory | 204 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.cache/fontconfig
regular file | 200 bytes | -rw-r--r-- | tester:tester | /home/tester/footprint-home/.cache/fontconfig/CACHEDIR.TAG
regular file | 173664 bytes | -rw-r--r-- | tester:tester | /home/tester/footprint-home/.cache/fontconfig/cabbd14511b9e8a55e92af97fb3a0461-le64.cache-9
regular file | 53936 bytes | -rw-r--r-- | tester:tester | /home/tester/footprint-home/.cache/fontconfig/e13b20fdb08344e0e664864cc2ede53d-le64.cache-9
directory | 50 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.config
directory | 26 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.config/io.darticus.heicconverter
regular file | 111 bytes | -rw------- | tester:tester | /home/tester/footprint-home/.config/io.darticus.heicconverter/settings.json
directory | 10 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local
directory | 50 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share
directory | 116 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter
directory | 8 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/CacheStorage
regular file | 8 bytes | -rw------- | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/CacheStorage/salt
directory | 20 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache
directory | 18 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache/Version 17
directory | 0 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache/Version 17/Blobs
regular file | 8 bytes | -rw------- | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/WebKitCache/Version 17/salt
regular file | 12288 bytes | -rw-r--r-- | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/hsts-storage.sqlite
directory | 4 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/mediakeys
directory | 8 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/mediakeys/v1
regular file | 8 bytes | -rw------- | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/mediakeys/v1/salt
directory | 8 bytes | drwxr-xr-x | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/storage
regular file | 8 bytes | -rw------- | tester:tester | /home/tester/footprint-home/.local/share/io.darticus.heicconverter/storage/salt
```

The 186 `~/.cache/mesa_shader_cache` entries, from the same annotated output:
84 directories (the two-character fan-out shards), 101 regular files, and 1
empty regular file, sizes 0 to 1,310,728 bytes; the two files named `index` and
`marker` are regular files. Every one of them is the shader cache described
below, and none is an image.

### What each persistent path is

| Path | Type, size | What it is |
|---|---|---|
| `$HOME` | directory | The home directory itself; its mtime changed when `.cache`, `.config`, and `.local` were created. It is a container, not new data. |
| `$HOME/.cache` | directory | Parent of the caches below. Container only. |
| `$HOME/.cache/fontconfig/` | directory + 3 regular files, 227,800 bytes | fontconfig's font-metric cache for the text the window draws: `CACHEDIR.TAG`, and two `*-le64.cache-9` files. Compiled font data, not images. |
| `$HOME/.cache/mesa_shader_cache/` | 186 entries, 1,592,618 bytes | The graphics driver's compiled-shader cache, written by Mesa's software renderer when the window's webview creates a GL context (Xvfb has no DRI3, so llvmpipe renders). Compiled shader binaries, not images. |
| `$HOME/.config` | directory | Parent of the settings directory. Container only. |
| `$HOME/.config/io.darticus.heicconverter/` | directory | The app's config directory. |
| `$HOME/.config/io.darticus.heicconverter/settings.json` | regular file, 111 bytes, mode 0600 | The app's settings file: the five settings keys as readable JSON. Quoted in full below. |
| `$HOME/.local`, `$HOME/.local/share` | directories | Parents of the webview data directory. Containers only. |
| `$HOME/.local/share/io.darticus.heicconverter/` | directory, 12,320 bytes in total | The embedded webview's data directory (WebKitGTK names the directory after the app id). Contains the six stores in the next five rows. |
| `…/CacheStorage/` + `salt` | directory + regular file, 8 bytes | Salt for WebKit's cache-storage backend. No cache entries were written. |
| `…/WebKitCache/Version 17/` | directory + `Blobs/` dir + `salt` file | WebKit's network cache directory and its salt. `Blobs` is empty: the app loads no remote page, so no cached content. |
| `…/hsts-storage.sqlite` | regular file, 12,288 bytes | WebKit's HTTP Strict Transport Security database. Inspected on the host: one table, `soup_hsts_policies`, **0 rows** — no site was ever visited. |
| `…/mediakeys/v1/salt` | regular file, 8 bytes | Salt for WebKit's media-key store; no keys were stored. |
| `…/storage/salt` | regular file, 8 bytes | Salt for WebKit's general web storage; no origin database exists. |

### The settings file, in full

```
present: /home/tester/footprint-home/.config/io.darticus.heicconverter/settings.json
--- contents ---
{
  "format": "jpeg",
  "quality": "high",
  "maxDimension": null,
  "outputDir": null,
  "overwrite": false
}
--- end ---
regular file | 111 bytes | -rw------- | /home/tester/footprint-home/.config/io.darticus.heicconverter/settings.json
```

So yes: the persistent set contains
`~/.config/io.darticus.heicconverter/settings.json`. It was created at launch
from the fresh profile, before any interaction, and its contents are the
documented defaults (JPEG / High / original size / next to the originals /
overwrite off) — no image data, no paths to the user's files. Mode `0600` means
the user can read, edit, and delete it.

## Scope 2 — `$XDG_RUNTIME_DIR` (ephemeral)

### The exact `find`

```sh
find "$XDG_RUNTIME_DIR" -xdev -newer "$XDG_RUNTIME_DIR/.footprint-marker"
```

### Raw output (3 entries) and type/size

```text
/home/tester/footprint-runtime
/home/tester/footprint-runtime/dconf
/home/tester/footprint-runtime/dconf/user

directory | 44 bytes | drwx------ | tester:tester | /home/tester/footprint-runtime
directory | 8 bytes | drwx------ | tester:tester | /home/tester/footprint-runtime/dconf
regular file | 2 bytes | -rw------- | tester:tester | /home/tester/footprint-runtime/dconf/user
```

`$XDG_RUNTIME_DIR` itself and `dconf/` are directories whose mtime changed when
`dconf/user` was created; `dconf/user` is the only file.

### What `dconf/user` is

It is dconf's runtime database — the 2-byte stub GTK's settings backend creates
in `$XDG_RUNTIME_DIR/dconf/` when a GTK program starts. `od -c` on a copy taken
while the app was alive shows exactly two NUL bytes:

```
0000000  \0  \0
0000002
```

It holds no settings of any kind; the app's settings are the JSON file above.
It lives on a tmpfs-backed runtime directory that the session removes, and it is
in any case recreated from defaults. Nothing under `$XDG_RUNTIME_DIR` is
persistent.

## Scope 3 — `/tmp` (ephemeral)

### The exact `find`

```sh
find /tmp -xdev -newer /tmp/.footprint-marker \
  ! -path /tmp/.X11-unix ! -path '/tmp/.X11-unix/*' ! -path /tmp/.X99-lock
```

The two Xvfb paths are excluded because they belong to the harness's display,
not the app, and they predate the marker anyway.

### Raw output (1 entry) and type/size, after shutdown

```text
/tmp

directory | 70 bytes | drwxrwxrwt | root:root | /tmp
```

Only `/tmp` itself — a directory whose mtime changed when the AppImage's mount
point appeared. **Nothing the app created survives in `/tmp` after it exits.**

### What was there while it ran

From `/tmp` taken mid-run, while the app was alive:

```text
total 4
drwxrwxrwt 1 root   root   108 Dec  9 16:53 .
drwxr-xr-x 1 root   root    28 Dec  9 16:53 ..
drwxrwxrwt 1 tester tester   6 Dec  9 16:53 .X11-unix
-r--r--r-- 1 tester tester  11 Dec  9 16:53 .X99-lock
-rw-r--r-- 1 tester tester   0 Dec  9 16:53 .footprint-marker
drwxr-xr-x 4 root   root     0 Dec  9 16:13 .mount_app.ApPHDbaD
```

`/tmp/.mount_app.ApPHDbaD` is the AppImage runtime's FUSE mount: the runtime
mounts the squashfs image read-only there and runs the app from inside it. The
mount table confirmed it, and the mount root listed the payload's top level:

```text
mount point while alive: /tmp/.mount_app.ApPHDbaD
  directory | 0 bytes | drwxr-xr-x | /tmp/.mount_app.ApPHDbaD
app.AppImage on /tmp/.mount_app.ApPHDbaD type fuse.app.AppImage (ro,nosuid,nodev,relatime,user_id=1000,group_id=1000)
  top-level entries inside: .DirIcon AppRun AppRun.wrapped HEIC Image Converter.desktop HEIC Image Converter.png apprun-hooks heic-image-converter.png usr 
```

`.X11-unix` and `.X99-lock` are the harness's X server, created before the
marker. On shutdown the runtime removed the mount without any urging from the
harness:

```
footprint: AppImage mount points after the app exited: /tmp/.mount_app.ApPHDbaD
footprint: AppImage mount points remaining: <none>
```

That row is why the post-shutdown `find` is just `/tmp`: the FUSE mount root
inherits the image's build-time mtime, so `-newer` never matched it, and it was
gone by the time the listing ran.

## The three questions, answered

### 1. Which persistent paths does the app create or write?

Four families, all under `$HOME`:

1. `~/.config/io.darticus.heicconverter/settings.json` — yes, it is in the
   listing, and its contents are quoted above.
2. `~/.cache/fontconfig/` — fontconfig's font cache.
3. `~/.cache/mesa_shader_cache/` — the graphics driver's shader cache.
4. `~/.local/share/io.darticus.heicconverter/` — the embedded webview's data
   directory (cache salts, an empty HSTS database, empty cache blobs).

The rest of the persistent listing is directories that only changed mtime
because one of those four families was created inside them.

### 2. Which paths under `$XDG_RUNTIME_DIR` and `/tmp` are ephemeral, and what are they?

- `$XDG_RUNTIME_DIR/dconf/user` — dconf's 2-byte runtime settings stub, created
  by GTK when the window starts. Removed with the runtime directory.
- `$XDG_RUNTIME_DIR/dconf/` and `$XDG_RUNTIME_DIR` itself — containers whose
  mtime changed.
- `/tmp/.mount_app.*` — the AppImage runtime's read-only FUSE mount of the
  artifact, present only while the app runs and removed when it exits.
- After shutdown, `/tmp` holds no app-created path at all.

### 3. Does the app write anything else persistent?

Not beyond the four families in answer 1. Specifically measured as absent in the
fresh home after the run:

- no log file (`find $HOME -name '*.log' -o -name '*.txt'` → 0);
- no crash dump (`core`, `core.*`, `*.dmp`, `*.crash` → 0);
- no localStorage database (`localstorage*` → 0) and no origin storage
  database, only the eight-byte `storage/salt`;
- no image, thumbnail, or output file outside `photos/`.

The scratch run also captured the whole `$HOME` tree (`/tmp/opencode/f06-task3/out/home-tree.txt`)
and the runtime directory (`…/runtime-tree.txt`); the tree matches the listing
above with the photos and the harness's own marker added.

## What the page author must say

The page's `## What it writes and where` section already claims the settings
path and the next-to-the-originals default. For the measured extras it must
carry one sentence per family, in the spec's "the app also writes X; it contains
Y, not your images" shape:

1. **Settings** — the app also writes its settings to
   `~/.config/io.darticus.heicconverter/settings.json`; it contains the five
   choices as readable JSON, not your images. (Already required by §1.)
2. **Font cache** — the app also writes a font cache under
   `~/.cache/fontconfig`; it contains the system's text-measurement cache, not
   your images.
3. **Shader cache** — the app also writes a graphics-driver shader cache under
   `~/.cache/mesa_shader_cache` (the directory name follows the graphics driver
   on the machine); it contains compiled rendering code, not your images.
4. **Webview data** — the app also writes its embedded window's data under
   `~/.local/share/io.darticus.heicconverter`; it contains cache salts, an empty
   security-policy database, and no page data, not your images.
5. **Ephemeral** — while it runs, the AppImage mounts itself read-only under
   `/tmp/.mount_*` and removes it on exit, and the window toolkit writes a
   2-byte stub in `$XDG_RUNTIME_DIR/dconf/`; neither survives the session.

Two constraints on the wording:

- Do **not** write "the app writes nothing else". It writes the three caches and
  the webview data directory; a claim of nothing would be false and IT can see
  the files.
- Do **not** promise the exact shader-cache path on every machine. It is Mesa's
  path on the measured machine; the sentence above says the name follows the
  driver, which is true and cannot drift into a false absolute.
- The page has a 130-line cap; grouping the three caches and the webview data in
  one short paragraph, with the parents not mentioned, keeps it inside the cap
  without dropping a path.

## Limits of this measurement

- It is one run on one machine, fresh profile, default settings, three fixtures,
  through the FUSE launch. It does not measure a settings change (which would
  rewrite `settings.json`), a chosen output folder (which writes only under that
  folder), or a second launch.
- The shader cache is environment-dependent by nature: under Xvfb the app gets
  software GL and Mesa writes `mesa_shader_cache`. On a machine with a different
  driver the cache directory is the driver's; what does not change is that it
  holds no image data. The page says so in those terms.
- `-xdev` means a mount inside a scope would not be descended; none exists in
  these scopes.
- The `find` listings are post-shutdown. The mid-run snapshot is kept beside
  them because `/tmp/.mount_*` cannot appear post-shutdown (it is removed, and
  its mtime comes from the image).

## Where the raw capture lives

Scratch, outside the repository, deleted with the machine's temp space:

```
/tmp/opencode/f06-task3/footprint.sh          the harness (this file's method)
/tmp/opencode/f06-task3/invocation.log        host-side stdout of the run
/tmp/opencode/f06-task3/out/run.log           container stdout, verbatim
/tmp/opencode/f06-task3/out/final-home.txt    scope 1 raw find
/tmp/opencode/f06-task3/out/final-home.stat.txt
/tmp/opencode/f06-task3/out/final-runtime.txt scope 2 raw find
/tmp/opencode/f06-task3/out/final-runtime.stat.txt
/tmp/opencode/f06-task3/out/final-tmp.txt     scope 3 raw find
/tmp/opencode/f06-task3/out/final-tmp.stat.txt
/tmp/opencode/f06-task3/out/midrun-*.txt      the while-alive snapshot
/tmp/opencode/f06-task3/out/settings.json     copy of the measured settings file
/tmp/opencode/f06-task3/out/hsts-storage.sqlite
```

## Commands the page shows, with observed results (feature 06, Tasks 4 and 9)

Every command in `IT-ONE-PAGER.md` was run twice: first against the Task 4
artifact (built at `3dca2ed`, before the one-pager was bundled), and again, as
the Task 9 record, against the artifact rebuilt from `ab681c7`. The Task 9
results come first; the earlier run is kept below, labelled, so the history
stays visible. Task 11 rebuilt the artifact again but did not re-run these
commands; the page bytes are unchanged.

There are four `sh` blocks and six command lines: the `chmod` and launch pair,
the extract-and-run fallback, the `sha256sum` check, and the extract plus `ls`
pair. `chmod +x`, `sha256sum -c`, `--appimage-extract`, and `ls` run on the host;
the two GUI launches run inside the existing clean image
`heic-appimage-clean:f49defd4eae3` with Xvfb, the same mechanics
`scripts/appimage/clean-run.sh` uses.

### The Task 9 artifact (historical, HEAD `ab681c7`)

The delivery directory is scratch, outside the repository:

```
/tmp/opencode/f06-task9/delivery/
  heic-image-converter-0.1.0-x86_64.AppImage          84,957,688 bytes, mode 0644 -> 0755 after chmod
  heic-image-converter-0.1.0-x86_64.AppImage.sha256   109 bytes
  IT-ONE-PAGER.md                                     6,149 bytes
  photos/photo.heic
  photos/rotated.heic
  photos/mix-08-screenshot.png
```

| Field | Value |
|---|---|
| Artifact SHA-256 | `5cd441f154d5f59618cb30287110f9cf429355cbdbeda2e1d903cb1c97960a73` |
| Artifact build tree | `ab681c7becd3e1af8184aa7b233f654fc97c70fa` (this HEAD) |
| Sidecar contents | `5cd441f1…60a73  heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | 84,957,688 bytes |
| Bundled one-pager | present, SHA-256 `dc1ca22e5d249d3cbcb5d384594cb8ece9663c34029d36e9a80665e159b55d61` = `HEAD:IT-ONE-PAGER.md` |
| Fixtures | `src-tauri/tests/fixtures/{photo.heic,rotated.heic,mix-08-screenshot.png}` |

#### 1. Make it executable (host, for real, in the delivery directory)

```sh
chmod +x heic-image-converter-*.AppImage
```

Observed, exit 0:

```
chmod-exit=0
-rwxr-xr-x 1 darticus darticus 84957688 Dec  9 12:58 heic-image-converter-0.1.0-x86_64.AppImage
```

#### 2. Launch it (clean image, FUSE)

Page line `./heic-image-converter-*.AppImage`. Harness:
`/tmp/opencode/f06-task9/run-gui.sh fuse` (scratch, never committed). It copies
the delivery directory to `/home/tester/delivery`, starts Xvfb `:99`, launches
the page's command from that directory, waits for an `xdotool` window, then
stops the launch. Container command:

```sh
docker run --rm --name f06t9-gui-fuse \
  --network none \
  --user 1000:1000 \
  --device /dev/fuse \
  --cap-add SYS_ADMIN \
  -e HOME=/home/tester \
  -e XDG_RUNTIME_DIR=/run/user/1000 \
  -e DISPLAY=:99 \
  -v /tmp/opencode/f06-task9/delivery:/mnt/delivery:ro \
  heic-appimage-clean:f49defd4eae3 bash -c '<inner script>'
```

Observed, exit 0:

```
gui: user: tester (uid=1000)
gui: cwd: /home/tester/delivery
gui: files:
IT-ONE-PAGER.md
heic-image-converter-0.1.0-x86_64.AppImage
heic-image-converter-0.1.0-x86_64.AppImage.sha256
photos
gui: Xvfb :99 ready
gui: launched: ./heic-image-converter-*.AppImage (launcher pid 22)
gui: window: "HEIC Image Converter" (id 2097155)
gui: launch command exited the window loop
```

The window is the result of the line as written, with no arguments, so its queue
is empty and no conversion is claimed here. The conversion proof for this build
is the package gate's clean run: 3 JPEGs in 2.3 s, sources unchanged.

#### 3. Launch it (clean image, `--appimage-extract-and-run`)

Page line `./heic-image-converter-*.AppImage --appimage-extract-and-run`, same
harness with `extract-and-run` selected; the docker invocation is the same apart
from the name (`f06t9-gui-extract-and-run`) and the launched command.

Observed, exit 0:

```
gui: user: tester (uid=1000)
gui: cwd: /home/tester/delivery
gui: files:
IT-ONE-PAGER.md
heic-image-converter-0.1.0-x86_64.AppImage
heic-image-converter-0.1.0-x86_64.AppImage.sha256
photos
gui: Xvfb :99 ready
gui: launched: ./heic-image-converter-*.AppImage --appimage-extract-and-run (launcher pid 24)
gui: window: "HEIC Image Converter" (id 2097155)
gui: launch command exited the window loop
```

#### 4. Check the digest against the sidecar (host)

```sh
sha256sum -c heic-image-converter-*.AppImage.sha256
```

Observed, exit 0:

```
heic-image-converter-0.1.0-x86_64.AppImage: OK
sha256sum-exit=0
```

#### 5. Unpack it and read the bundled documents (host)

```sh
./heic-image-converter-0.1.0-x86_64.AppImage --appimage-extract
ls squashfs-root/usr/share/doc/heic-image-converter/
```

Run in the empty directory `/tmp/opencode/f06-task9/extract-final`. Observed,
both exit 0:

```
extract-exit=0
IT-ONE-PAGER.md
LICENSE
licenses
THIRD-PARTY-DEPENDENCIES.md
THIRD-PARTY-NOTICES.md
ls-exit=0
```

### The earlier artifact (Task 4, superseded by the final run above)

These results were recorded against the Task 3 artifact, which was built at
`3dca2ed` before the one-pager existed; that artifact did not carry
`IT-ONE-PAGER.md`. They are kept as the Task 4 record, not as evidence about the
final artifact.

#### What was delivered and where it was staged

The delivery directory is scratch, outside the repository:

```
/tmp/opencode/f06-task4/delivery/
  heic-image-converter-0.1.0-x86_64.AppImage          84,953,592 bytes, mode 0755
  heic-image-converter-0.1.0-x86_64.AppImage.sha256   109 bytes
  photos/photo.heic
  photos/rotated.heic
  photos/mix-08-screenshot.png
```

It is the Task 3 artifact, unchanged:

| Field | Value |
|---|---|
| Artifact SHA-256 (earlier artifact) | `1030527eadeb0c430bd9a23092b52cea6b529170eb16328656f35a19d3eb8583` |
| Task 3's recorded SHA-256 | the same value (this file's "Certified inputs" table) |
| Sidecar contents | `1030527e…8583  heic-image-converter-0.1.0-x86_64.AppImage` |
| Artifact build tree | `3dca2ed215b774c4621686f00b44dafec77d91ac` (Task 3) |
| Repository HEAD while verifying | `694796409e9c794f6b7b84936c72591f62049517` (`6947964`, "Measure what the packaged app writes") |
| Fixtures | `src-tauri/tests/fixtures/{photo.heic,rotated.heic,mix-08-screenshot.png}` |

The artifact was built at `3dca2ed`, before the one-pager existed, so the
bundled document set it carries is the Task 3 set — `LICENSE`,
`THIRD-PARTY-NOTICES.md`, `THIRD-PARTY-DEPENDENCIES.md`, and `licenses/` — and
not yet `IT-ONE-PAGER.md`; feature 06 Task 5 adds that map entry. That earlier
artifact predates the bundled page; the final artifact's bundled copy is
verified above.

#### 1. Make it executable and run it

Page block 1, run on the host in the delivery directory:

```sh
chmod +x heic-image-converter-*.AppImage
```

Observed, exit 0:

```
chmod-exit=0
-rwxr-xr-x 1 darticus darticus 84953592 Dec  9 11:13 heic-image-converter-0.1.0-x86_64.AppImage
```

Page line 2, `./heic-image-converter-*.AppImage`, was run inside the clean
container. Harness: `/tmp/opencode/f06-task4/run-gui.sh fuse` (scratch, never
committed), which copies the delivery directory to `/home/tester/delivery`,
starts Xvfb `:99`, runs the page's command from that directory, waits for an
`xdotool` window, then stops the app. The container command was:

```sh
docker run --name f06t4-gui-fuse \
  --network none \
  --user 1000:1000 \
  --device /dev/fuse \
  --cap-add SYS_ADMIN \
  -e HOME=/home/tester \
  -e XDG_RUNTIME_DIR=/run/user/1000 \
  -e DISPLAY=:99 \
  -v /tmp/opencode/f06-task4/delivery:/mnt/delivery:ro \
  heic-appimage-clean:f49defd4eae3 bash -c '<inner script>'
```

Observed, exit 0 (FUSE launch, the page's first command; the window is the
result of the line as written, with no arguments):

```
gui: user: tester (uid=1000)
gui: cwd: /home/tester/delivery
gui: files: heic-image-converter-0.1.0-x86_64.AppImage
heic-image-converter-0.1.0-x86_64.AppImage.sha256
photos
gui: Xvfb :99 ready
gui: launched: ./heic-image-converter-*.AppImage (pid 18)
gui: window: "HEIC Image Converter" (id 2097155)
gui: ctrl+Return sends: 3
gui: launch command exited the window loop
```

The queue was empty because the command passes no files, so Ctrl+Return wrote no
outputs; that is the correct behaviour for launching the app alone, and the page
does not claim otherwise. The conversion itself is the Task 3 evidence in this
file (`3 JPEGs valid after 2.3s`).

#### 2. The FUSE-absent fallback

Page block 2, `./heic-image-converter-*.AppImage --appimage-extract-and-run`, run
in the same container and harness with `extract-and-run` selected:

```sh
bash /tmp/opencode/f06-task4/run-gui.sh extract-and-run
```

The docker invocation is identical to the one above except the container name
(`f06t4-gui-extract-and-run`) and the launched command, which carries the flag.
Observed, exit 0:

```
gui: user: tester (uid=1000)
gui: cwd: /home/tester/delivery
gui: launched: ./heic-image-converter-*.AppImage --appimage-extract-and-run (pid 18)
gui: window: "HEIC Image Converter" (id 2097155)
gui: ctrl+Return sends: 3
gui: launch command exited the window loop
```

#### 3. Check the digest against the sidecar

Page block 3, run on the host in the delivery directory:

```sh
sha256sum -c heic-image-converter-*.AppImage.sha256
```

Observed, exit 0:

```
heic-image-converter-0.1.0-x86_64.AppImage: OK
sha256sum-exit=0
```

#### 4. Unpack it and read the bundled documents

Page block 4, run on the host in an empty scratch directory
(`/tmp/opencode/f06-task4/extract`):

```sh
./heic-image-converter-*.AppImage --appimage-extract
ls squashfs-root/usr/share/doc/heic-image-converter/
```

Observed, both exit 0:

```
extract-exit=0
LICENSE
licenses
THIRD-PARTY-DEPENDENCIES.md
THIRD-PARTY-NOTICES.md
ls-exit=0
```

#### The page's text checks at the Task 4 commit

`scripts/verify-one-pager.sh` at the committed page as it stood then:

```
one-pager: 8 sections, 126 lines, 870 words, 4 shell blocks
```

Exit 0. `wc -l IT-ONE-PAGER.md` printed `126`; `grep -c '^## '` printed `8`;
`bash -n` over each of the four `sh` blocks passed inside the checker. The
`Alpha position:` line in the page is byte-identical to the notices line: the
checker's `grep -qxF` comparison passed, and a manual
`grep -FxF "$(grep -m1 '^Alpha position:' THIRD-PARTY-NOTICES.md)" IT-ONE-PAGER.md`
printed that whole line. The page has since grown to 130 lines and 936 words
through the two cold-read rounds; the current run is in "Recorded run" above.

The page's `--selftest` (run to confirm the checker's own cases were intact
before the page was checked) ended:

```
selftest: missing-path expect=fail(rule=repository path) observed=fail(rule=repository path)
selftest: 8 cases passed
selftest: PASS
```

## Cold-read round 1 findings

The first cold read — a fresh subagent given only the page as delivered, the
AppImage, its `.sha256`, and a `photos/` folder — completed the conversion and
answered all five questions, but stalled or guessed on three points. Each was a
page defect. The fixes below are in `IT-ONE-PAGER.md` at the commit that carries
this section.

### 1. The network proof was not inspectable from the delivery

The page named `docs/verification/2026-12-08/NETWORK.md` as the record of the
method and its output, but never said where that file is. It is in the project's
source tree, not inside the AppImage and not in the delivery folder, so the
reader could not open the method or the trace.

**Page change:** the sentence now reads "The method and its output are recorded
in `docs/verification/2026-12-08/NETWORK.md`, a file in the project's source tree
that is not shipped inside the AppImage; the team can send it." The check section
says the same thing: "The network proof and the method that produced it are in
the project source tree, not in the AppImage; the team can send them."

The claim and its limit are unchanged: the capture still certifies the artifact
it names, on Linux, not a different build or another operating system.

### 2. The output-location control was ambiguous

"By default outputs go next to the originals ... or into a folder you choose" did
not say whether that is a picker or a toggle, so the reader guessed.

**Page change:** the page names the control and its default: 'In the settings
rail the output-location control reads "Next to the originals". Leave it, or
click it to choose a folder.' That matches the app: the `SettingsRail.tsx` path
button is labelled `Next to the originals` and its click handler opens the folder
chooser; the default profile is `outputDir: null`, which the button renders as
that label.

### 3. Two picker paths were missing from the measured list

During the cold read's file-chooser interaction, `~/.local/share/recently-used.xbel`
(an XML list of the paths opened, no image data) and an empty
`~/.config/gtk-4.0/` directory appeared. They are written by the file chooser,
not by the conversion. They were **not** in the Task 3 measurement above: that
run seeded its queue and never opened the file chooser, so its listing could not
contain them.

**Page change:** the page now lists both, in a paragraph of their own: "The file
chooser, not the conversion, also writes `~/.local/share/recently-used.xbel` (an
XML list of paths opened, no image data) and creates an empty
`~/.config/gtk-4.0/` directory on the desktop used for this check; another
desktop may differ." The last clause is there so the sentence stays true if a
different desktop records this differently.

### What moved to stay under the cap

The fixes added seven lines; four were reclaimed by rewrapping or tightening
prose with no fact removed: the `## What this is` opening ("on behalf of
colleagues" → "for colleagues"; "and it is an alpha" → "and an alpha"), the
`## What it does` quality sentence ("does not apply to it" → "does not apply";
"only ever caps" → "only caps"), the `## How to run it` first-run paragraph (the
update and removal sentences were shortened, and the restated output location now
points at the control above), and the repeated network-proof sentence in
`## How to check it yourself`. No required phrase, the `Alpha position:` line,
the `Contact:` line, or the audience changed.

### The page after the fix

Run on the tree that carries this section:

```sh
scripts/verify-one-pager.sh
```

Observed, exit 0:

```
one-pager: 8 sections, 130 lines, 934 words, 4 shell blocks
```

`wc -l IT-ONE-PAGER.md` printed `130`; `grep -c '^## '` printed `8`; the
`Alpha position:` line still matches `THIRD-PARTY-NOTICES.md` byte for byte
(`grep -FxF "$(grep '^Alpha position:' THIRD-PARTY-NOTICES.md)" IT-ONE-PAGER.md`
printed the line).

## Cold-read round 2 findings

A second cold read used a fresh subagent, the same delivery shape — the page, the
AppImage, its `.sha256`, and a `photos/` folder — in a stripped container
(`hic-coldread2`) with no session bus. It found two factual inaccuracies: one
sentence overstated what a file held, and one paragraph understated what the
fallback creates. Both are fixed in `IT-ONE-PAGER.md` at the commit that carries
this section. The page is still 130 lines.

### 1. `recently-used.xbel` was described as if it listed paths

The page called the file "an XML list of paths opened". The file in this check is
218 bytes and holds no entries at all: an XBEL header and an empty `<xbel>`
element.

Observed in the round-2 container:

```sh
wc -c /home/tester/.local/share/recently-used.xbel
grep -o '<bookmark' /home/tester/.local/share/recently-used.xbel | wc -l
cat /home/tester/.local/share/recently-used.xbel
```

```
218 /home/tester/.local/share/recently-used.xbel
0
<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"
      xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
      xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info"
></xbel>
```

**Page change:** the sentence now reads "The file chooser, not the conversion,
may also write `~/.local/share/recently-used.xbel`, an XML file that can list
recently opened paths (it held no entries in this check) and never contains image
data; it may also create an empty `~/.config/gtk-4.0/` directory. Another desktop
may differ." The path and type are right, the observation replaces the assumption,
and the no-image-data claim is kept.

### 2. The fallback's footprint was incomplete

The page described only `/tmp/.mount_*`, the read-only FUSE mount the runtime
makes and removes. `--appimage-extract-and-run` does not mount anything: it
unpacks the payload into a content-named directory under `/tmp` and runs from
there. In this check that was
`/tmp/appimage_extracted_fdbd3ff3aef7643f8dbf28133a10b2f9`.

Observed while running, and after the app process was stopped:

```sh
ls -lad /tmp/appimage_extracted_*
```

```
while running:
drwx------ 1 tester tester 238 Dec  9 17:37 /tmp/appimage_extracted_fdbd3ff3aef7643f8dbf28133a10b2f9
after TERM to the app process (the runtime exited 127):
drwx------ 1 tester tester 238 Dec  9 17:37 /tmp/appimage_extracted_fdbd3ff3aef7643f8dbf28133a10b2f9
```

The runtime at the pinned commit (`fedfad5`, `src/runtime/runtime.c`) forks the
app, waits for it, and then calls `rm_recursive` on the extracted directory unless
`NO_CLEANUP` is set. The directory was still present after the app process exited
here, so this record does **not** claim removal on a normal exit — that was not
verified. The page says only what was observed.

**Page change:** the ephemeral paragraph now reads "The
`--appimage-extract-and-run` fallback instead unpacks a temporary copy under
`/tmp/appimage_extracted_*` while it runs, and that copy may remain if the process
is killed." The fallback sentence in `## How to run it` carries the same fact:
"If FUSE is missing, use the runtime's fallback, which unpacks a temporary copy
under `/tmp/appimage_extracted_*` while it runs:". The `/tmp/.mount_*` sentence
and its removal on exit are unchanged, and the 2-byte dconf stub sentence is
unchanged apart from being joined to the same paragraph.

### Environment limits and open questions, not page edits

Four findings from the round are properties of the stripped container or open
questions for the PM. None of them changed the page.

**a. The file chooser was the external `zenity` program.** The container has no
session bus, so the chooser could not go through the desktop portal. `zenity`
4.0.1-1build3 is installed in that image at `/usr/bin/zenity`, and a defunct
`zenity` process was in the container's process table. A real desktop with a
portal and a session bus routes the chooser through the portal, and the files it
leaves behind can differ. The page hedges the `gtk-4.0` directory with "another
desktop may differ". This is not a prerequisite claim and the page does not say a
recipient needs zenity.

**b. No session bus: no "Show results", and no second-launch handoff.** With no
`/run/user/1000/bus`, the app could not open the output folder for the reader, and
a second launch started a second process instead of handing its files to the
running window — two app processes were visible (pids 1586 and 2384). The stage-03
single-instance handoff remains the certified behaviour on a real desktop; this
container cannot exercise it. The page's "a second launch hands its files to the
running window" is unchanged and still carries the Wayland caveat.

**c. The network capture and `docs/HEIC-SOURCE-REVIEW.md` §12 are not shipped
inside the AppImage.** An IT reader can read only the page's summary of them and
must ask the team for the files. The page says this of the network record; it
names `HEIC-SOURCE-REVIEW.md` §12 as the record of the obligations without saying
that file is not shipped either. Recorded here rather than changed on the page.

**d. Open PM question: does installing the app on departmental staff machines
count as "passing it on"?** The `Alpha position:` line accepts the alpha for "this
department's IT staff", and the licence paragraph says not to pass the file to
other teams or outside the university. The PM has not said whether installing the
app on staff machines inside the department is covered or is a wider audience.
The page is unchanged pending that answer.

### What moved to stay under the cap

The two fixes added three lines: two in the ephemeral paragraph for the
fallback's unpacked copy and one for the same fact in `## How to run it`. Three
were reclaimed by merging and tightening prose with no fact dropped:

- the three "the app also writes X; it contains Y, not your images" sentences
  became one sentence naming the font cache, the shader cache, and the webview
  data directory, closing "None of these contains your images." (7 lines to 5,
  which paid for both new ephemeral lines);
- in `## How to check it yourself`, "The `.sha256` file that came with the build
  carries the digest; from the folder holding both files" became "The `.sha256`
  file that came with it holds the digest; from that folder" (2 lines to 1, which
  paid for the new line in `## How to run it`);
- smaller rewraps with no line change: "That line is the product manager's
  written decision for this alpha." joined the following sentence with a
  semicolon; "The method and its output are recorded" became "The method and
  output are recorded"; the settings sentence's "and a missing or corrupt file"
  became "; a missing or corrupt file"; and "The network proof and the method
  that produced it are in the project source tree, not in the AppImage" became
  "The network proof and method are in the project source tree, not in the
  AppImage".

No required phrase, the `Alpha position:` line, the `Contact:` line, the eight
headings, or the audience changed.

### The page after the fix

```sh
scripts/verify-one-pager.sh
```

Observed, exit 0:

```
one-pager: 8 sections, 130 lines, 944 words, 4 shell blocks
```

`wc -l IT-ONE-PAGER.md` printed `130`; `grep -c '^## '` printed `8`; the
`Alpha position:` line still matches `THIRD-PARTY-NOTICES.md` byte for byte —
`grep -FxF "$(grep '^Alpha position:' THIRD-PARTY-NOTICES.md)" IT-ONE-PAGER.md`
printed the line and exited 0.

## PM acceptance (2026-12-09)

The product manager (Darticus) accepts `IT-ONE-PAGER.md` as it stands after the
two cold-read corrections, in writing, on 2026-12-09, for feature 06. That is
§1's cold-read criterion in the accepted form: both rounds produced page fixes
rather than a surviving stall, and the page those fixes produced is the page
accepted here. This section records the acceptance; it does not re-open the
rounds above.

### The commit this acceptance applies to

```
page commit: 09d7cbac63d3203fb88bb4ab4a7fc2b9bd25ff87
```

The page is accepted at that commit, not at a working-tree copy. A later change
to `IT-ONE-PAGER.md` needs a new acceptance.

### The licence scope, as the PM stated it

The `Alpha position:` line accepts the alpha "handed only to this department's IT
staff inside the university". The PM's interpretation of that scope:

- Installing the app on machines used by this department's staff is inside this
  acceptance.
- Passing the file to other teams, to university central IT, or to anything
  outside the university needs the licence position revisited first.

That interpretation does not edit the `Alpha position:` line. The line in
`THIRD-PARTY-NOTICES.md` §7 and in `IT-ONE-PAGER.md` stays byte-identical, and
the byte comparison still passes at the accepted commit. This answers open
question (d) in "Environment limits and open questions, not page edits" above,
and is flagged for feature 07's record and the stage summary.

### The accepted page, checked

At the accepted commit:

```sh
scripts/verify-one-pager.sh
```

Observed, exit 0:

```
one-pager: 8 sections, 130 lines, 936 words, 4 shell blocks
```

`wc -l IT-ONE-PAGER.md` printed `130`; `grep -c '^## '` printed `8`;
`grep -FxF "$(grep '^Alpha position:' THIRD-PARTY-NOTICES.md)" IT-ONE-PAGER.md`
printed the line and exited 0.

The sentence this acceptance added to `## Licences` is: "Installing the app on
machines used by this department's staff is inside this acceptance. Passing it
to other teams, university central IT, or outside the university needs the
licence position revisited first."

## Cold-read transcripts and five answers (rounds 1 and 2)

Both rounds used a fresh subagent that did not write the page, given only the
delivered folder, the AppImage, its `.sha256`, and a `photos/` folder of the
three fixtures. The reader had no repository access and no instruction beyond
following the page. Each round ran on a fresh headless desktop — a clean
Ubuntu 24.04 container as uid 1000, Xvfb `:99`, `HOME=/home/tester`, the AppImage
runtime with `/dev/fuse`, and `xdotool` as the mouse and keyboard. The desktop
was driven over a `docker exec` wrapper; the screenshots were read as PNGs.

Each round ran against the AppImage rebuilt at that round's page commit. Those
artifacts are that round's builds, not the final artifact (`5cd441f1…`); the
rounds certified the page, and the final artifact carries the accepted page
byte for byte (the hash pair in "Recorded run" above).

### Round 1

Delivery: `IT-ONE-PAGER.md`, `heic-image-converter-0.1.0-x86_64.AppImage`
(SHA-256 `822a1f23…`, that round's build), its `.sha256`, `photos/` with
`photo.heic`, `rotated.heic`, `mix-08-screenshot.png`.

Commands the reader ran, in order:

```text
ls -la <delivery>; ls photos/
cat heic-image-converter-0.1.0-x86_64.AppImage.sha256
file heic-image-converter-0.1.0-x86_64.AppImage
chmod +x heic-image-converter-0.1.0-x86_64.AppImage
sha256sum -c heic-image-converter-0.1.0-x86_64.AppImage.sha256
ls ~/.config ~/.cache ~/.local/share; find /home/tester -maxdepth 4
ls -d /tmp/.mount_*; uname -a; ldd --version
./heic-image-converter-0.1.0-x86_64.AppImage --appimage-extract
ls squashfs-root/usr/share/doc/heic-image-converter/
md5sum IT-ONE-PAGER.md squashfs-root/usr/share/doc/heic-image-converter/IT-ONE-PAGER.md
grep "GNU GENERAL PUBLIC LICENSE" squashfs-root/usr/share/doc/heic-image-converter/LICENSE
find . -iname "*NETWORK*" -o -path "*verification*"
python3 (presence and byte comparison of the Alpha position line in both files)
./heic-image-converter-0.1.0-x86_64.AppImage
xdotool search --name "HEIC Image Converter"; xdotool getwindowgeometry
xdotool click "Choose folder"; ps -ef --forest (shows zenity --file-selection)
xdotool windowraise; xdotool mousemove ... click 1 (Home -> delivery -> photos -> OK)
xdotool mousemove ... click 1 ("Convert 3 Images")
ls -la photos/; file photos/*.jpg
find ~ -newer ~/.marker; ls -l ~/.config/io.darticus.heicconverter ~/.local/share/io.darticus.heicconverter
cat /proc/net/tcp /proc/net/tcp6 /proc/net/udp /proc/net/udp6
ls /proc/<app-pid>/fd | grep socket
xdotool windowclose <window-id>; mount | grep mount_
```

Observed: the checksum printed `OK`; the window appeared at 1100×780 showing the
empty state (`Choose images`, `Choose folder`, the "Offline" badge); choosing the
folder listed 3 images; the conversion banner read "3 images converted — 42.3 KB
written · from 7.2 KB"; the outputs were `photo.jpg` 975 B, `rotated.jpg` 1946 B,
`mix-08-screenshot.jpg` 40363 B, all `ffd8ff`, next to the originals, whose bytes
and mtimes were unchanged. `~/.config/io.darticus.heicconverter/settings.json`
held the five keys; the fontconfig, mesa and WebKit paths and the 2-byte
`dconf/user` appeared; the `/tmp/.mount_*` directory was present while the app ran
and gone after it exited; `/proc/net/tcp{,6}` and `udp{,6}` held no sockets and
every socket descriptor was AF_UNIX. The bundled and delivered one-pager were
identical, and the `Alpha position:` line matched byte-for-byte.

The reader's five answers:

1. It is an offline desktop program that converts HEIC/HEIF photos (and reads
   JPEG, PNG, WebP, TIFF, BMP, GIF) into JPEG, PNG, or HEIC, for single files or a
   whole folder recursively, entirely on the machine, with no server, upload, or
   account.
2. By default it writes next to the originals (or into a chosen folder), leaves
   the originals untouched, and stores its five settings in
   `~/.config/io.darticus.heicconverter/settings.json` plus caches and toolkit
   scaffolding (fontconfig, mesa shader cache, an empty WebKit store, a 2-byte
   dconf stub, and the temporary `/tmp/.mount_*` mount).
3. The page claims a full conversion of this build inside a no-network container
   with the whole process tree traced, zero `AF_INET`/`AF_INET6` sockets; its
   limit is that it certifies only that artifact on Linux, and the cited proof
   file was not supplied, so the reader could not reproduce the trace.
4. GPL-3.0-or-later because x265 is statically linked; the PM accepted F01–F03 in
   writing for this internal alpha; the file may be handed to this department's
   IT staff inside the university and no further, because a wider audience needs
   the licence position revisited.
5. Make it executable and run it (or the extract-and-run fallback), choose
   images/folder, pick a format, press Convert; check it with `sha256sum -c` and
   read the bundled documents after `--appimage-extract`.

Stalls and page edits. The reader completed the conversion and answered all five,
but guessed or stalled on three points, each fixed in the page before round 2:
(a) the network proof is a repository file, not shipped with the artifact — the
page now says so and that the team can send it; (b) the output-location control
read as ambiguous — the page now names it as the settings-rail control set to
"Next to the originals"; (c) the file chooser left `~/.local/share/recently-used.xbel`
and an empty `~/.config/gtk-4.0/`, which the page did not list — both are now
named as chooser files, not conversion output. The round's full findings table is
in "Cold-read round 1 findings" above.

### Round 2

Delivery: the page at `a7249e3`, the AppImage rebuilt at that page (SHA-256
`f46f977d…`, that round's build), its `.sha256`, and `photos/` with the same
three fixtures.

Commands the reader ran, in order:

```text
ls -la <delivery>
sha256sum -c heic-image-converter-*.AppImage.sha256
ldd --version | head -1; ls -l /dev/fuse; command -v fusermount3; echo $XDG_RUNTIME_DIR; xdpyinfo | head -3
find . -maxdepth 4 -printf "%y %p\n" | sort
nohup ./heic-image-converter-0.1.0-x86_64.AppImage >/tmp/app.log 2>&1 &
pgrep -af zenity; ps -ef --forest | grep heic
xdotool mousemove ... click 1 (Home -> delivery -> photos -> OK)
xdotool mousemove ... click 1 ("Convert 3 Images")
ls -la ~/delivery/photos; file photos/*.jpg; magick identify photos/*.jpg
find ~ -maxdepth 5 -printf "%y %p\n" | sort; du -sh ~/.cache/* ~/.local/share/*
cat ~/.config/io.darticus.heicconverter/settings.json
sqlite3 ~/.local/share/io.darticus.heicconverter/hsts-storage.sqlite ".schema" ".tables"
kill <app-pid>; mount | grep mount_
cat /proc/<app-pid>/net/{tcp,tcp6,udp,udp6}; lsof -p <app-pid> | grep -E "IPv4|IPv6|TCP|UDP"
ip -o addr
strace -f -e trace=network -o /tmp/net2.trace ./heic-image-converter-*.AppImage --appimage-extract-and-run
grep -c AF_INET /tmp/net2.trace; grep -o "socket(AF_[A-Z]*" /tmp/net2.trace | sort | uniq -c
xdotool ... click 1 (second Convert; collision check)
xdotool ... click 1 ("Show results")
./heic-image-converter-*.AppImage --appimage-extract; ls squashfs-root/usr/share/doc/heic-image-converter/
sha256sum -c squashfs-root/usr/share/doc/heic-image-converter/licenses/SHA256SUMS
find . -path "*verification*"
strings squashfs-root/usr/bin/heic-image-converter | grep -E "x265|vcpkg"
echo "this is not json {{{" > ~/.config/io.darticus.heicconverter/settings.json; restart
XDG_CONFIG_HOME=/tmp/xdgtest ./heic-image-converter-*.AppImage
mkdir -p photos/nested/deeper; cp photo.heic photos/nested/deeper/photo-copy.heic; Add folder; Convert
click HEIC; Convert (HEIC output)
second launch of the AppImage
```

Observed: the checksum printed `OK`; glibc 2.39, `/dev/fuse` and `fusermount3`
present; the empty state was as documented; the chooser spawned
`zenity --file-selection --directory --multiple`; the conversion wrote the same
three JPEGs (40363, 975, 1946 bytes) next to untouched originals; a second run
produced `photo (1).jpg` and the other `(1)` names without touching the
originals; the nested `photo-copy.heic` was found and converted beside its
source; HEIC output produced valid `.heic` files and `settings.json` changed to
`"format":"heic"`; a corrupt settings file was rewritten with the five defaults;
`XDG_CONFIG_HOME` was honoured; the mount was gone after exit; the fallback run
left `/tmp/appimage_extracted_*` while running and after the process was killed;
`strace` over a 9-image conversion recorded only AF_UNIX and AF_NETLINK sockets
(the two `AF_INET` text matches were netlink route dumps, not sockets); "Show
results" failed with `Failed to connect to address unix:path=/run/user/1000/bus`
because the container has no session bus; a second launch started a second
process and window in that bus-less box; the bundled licence set verified with
`sha256sum -c`, the delivered and bundled one-pagers matched, and the
`Alpha position:` line matched byte-for-byte.

The reader's five answers:

1. It batch-converts HEIC/HEIF (and reads JPEG, PNG, WebP, TIFF, BMP, GIF) to
   JPEG, PNG, or HEIC on the machine; the run turned the three fixtures into
   valid JPEGs and later into valid HEICs, with no account and no upload.
2. Outputs land next to the originals (or in a chosen folder) with structure
   mirrored and originals untouched; it writes the five-key settings file, the
   fontconfig and mesa caches, the WebKit data directory with an empty HSTS
   database, an empty `recently-used.xbel`, an empty `~/.config/gtk-4.0/`, the
   2-byte dconf stub, and the temporary mount (or the unpacked fallback copy).
3. The page claims the full-conversion trace with zero `AF_INET`/`AF_INET6`
   sockets; the capture is not in the package, so it certifies only the named
   artifact on Linux, and the reader's own strace (in a container that did have
   a network interface) saw only AF_UNIX/AF_NETLINK, which supports but does not
   reproduce the no-interface proof.
4. GPL-3.0-or-later because x265 is statically linked; F01–F03 are accepted in
   writing for this alpha; the file may be used within this department and
   passed to its IT staff, while other teams, central IT, and anything outside
   the university need the licence position revisited; it is a risk decision,
   not a compliance clearance.
5. `chmod +x` and run (or `--appimage-extract-and-run` if FUSE is missing), choose
   a folder, pick a format, press Convert; check with `sha256sum -c` and read the
   documents after `--appimage-extract`.

Stalls and page edits. The reader completed the task and answered all five.
Two page inaccuracies were fixed after this round: (a) the `recently-used.xbel`
sentence said it was "a list of paths opened" while the file held no entries —
the page now says it can list recently opened paths and held none in this check;
(b) the fallback's `/tmp/appimage_extracted_*` copy was undescribed — the page
now names it and says it may remain if the process is killed. The remaining items
are recorded as environment limits or open questions, not page edits: the
bus-less container's `zenity` chooser, its failed "Show results" and its
second-launch behaviour; the network capture and `HEIC-SOURCE-REVIEW.md` §12 not
being shipped; and the licence-scope question the PM has now answered. The full
table is in "Cold-read round 2 findings" above.

## What this feature did not change

No product source, UI, settings, metadata, or IPC behavior changed in feature 06.
The diff is the page, the content check, the single
`bundle.linux.appimage.files` map entry in `src-tauri/tauri.conf.json`,
`check_one_pager` in `scripts/appimage/check.sh`, the trust-gate call in
`scripts/ci.sh`, the README/BUILD/BEHAVIOR pointers, decision D31 in
`docs/DECISIONS.md`, and these verification records. The `licences: 8 files`
assertion and its eight-file list are unchanged; the one-pager is not a licence
file and is checked separately. The deb/rpm bundles are untouched — Linux
delivery is the AppImage.

The page is written for this department's IT staff, not university central IT
and not staff; the accepted licence position covers this department only (see
"PM acceptance (2026-12-09)"). The network claim is the artifact's own, on Linux,
and nothing wider. The licence position is the product manager's written risk
decision, not a compliance clearance.
