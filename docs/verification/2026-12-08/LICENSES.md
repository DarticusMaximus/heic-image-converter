# Licences inside the artifact — 2026-12-08 (feature 04, Task 7)

Recorded end-to-end run of stage 04's licence delivery: the five gate commands,
the packaged licence set extracted from the AppImage, the eight artifact-versus-
`HEAD` hash pairs, the inventory counts, the notice check's `--dir` and
`--selftest` modes with their four mutations, and the package gate's refusal of a
stale inventory proven from a committed scratch-branch mutation.

Every command below ran in `/home/darticus/Code/work/image-converter` against a
clean tree at the certified `HEAD`
`778dd0dfb2d6e352f07a3f538af6bb23bb4906c0`; `git status --porcelain` printed
nothing before the first command and nothing between the gates. Raw output was
captured to `/tmp/opencode/task7/` (scratch, outside the repository); every value
below is from that output. The evidence file was written **after** the package
runs and committed as a separate bookkeeping commit, so the certified tree is
`778dd0d`, not the commit that carries this record.

The one non-evidence change in this task is a wording fix to `docs/DECISIONS.md`
D28, committed before the runs as its own commit (`778dd0d`, "Correct D28's
licence-set filenames"). It names the eight files exactly — `licenses/README.md`,
`licenses/SHA256SUMS`, and `licenses/{Apache-2.0,GPL-2.0,LGPL-3.0}.txt` — where
the previous bullet read as if `README.md` and `SHA256SUMS` carried a `.txt`
suffix. Nothing else in D28 changed, and no code, script, config, or inventory
file changed in this task.

No product source, UI, settings, metadata, or IPC behavior changed. The artifact
carries copies of committed files; the repository stays the source of truth.

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs` |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **153 tests passed**; `tsc && vite build` transformed 35 modules |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **301 tests, 296 passed, 0 failed, 5 ignored**, finished in 306.61 s |
| Inventory drift | `scripts/appimage/dependencies.sh --check` | **PASS** (exit 0) — `dependencies: inventory is current: THIRD-PARTY-DEPENDENCIES.md` |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-licenses scripts/ci.sh package` | **PASS** (exit 0) — build from `HEAD`, drift check green before bundling, artifact checks, clean run, parser selftest, injected control |

`/home/darticus/.cache/heic-package-licenses` was absent before the run;
`ci.sh package` exported `HEAD` with `git archive` and built inside the pinned
image. The commands are the feature spec's own; none was altered.

Two supporting checks from the feature verification also ran:

| Check | Command | Result |
|---|---|---|
| Notice selftest | `scripts/appimage/check.sh --selftest` | **PASS** (exit 0) — staged `HEAD` set accepted, all four mutations rejected |
| Wrong input | `scripts/appimage/check.sh /bin/true` | **FAIL as required** (exit 1) — `check: not an AppImage: /bin/true (the name must end .AppImage)` |

## Verbatim gate summaries

Trust:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
trust gate: PASS
```

Frontend:

```
 Test Files  6 passed (6)
      Tests  153 passed (153)
✓ 35 modules transformed.
✓ built in 80ms
```

Rust (`cargo fmt --check` printed nothing):

```
running 301 tests
test result: ok. 296 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 306.61s
```

Inventory drift check:

```
dependencies: inventory is current: THIRD-PARTY-DEPENDENCIES.md
```

Package, licence and drift lines:

```
==> dependency inventory drift check
dependencies: inventory is current: THIRD-PARTY-DEPENDENCIES.md
==> tauri build (appimage bundle)
...
    Finished `release` profile [optimized] target(s) in 2m 37s
    Bundling HEIC Image Converter_0.1.0_amd64.AppImage (...)
==> AppImage artifact checks
check: notices: usr/share/doc/heic-image-converter has 8 files; sha256sum -c licenses/SHA256SUMS passed
licences: 8 files, 372 rust + 5 npm
check: glibc: 176 ELFs inspected, ceiling GLIBC_2.39, largest GLIBC_2.39
check: PASS (artifact: .../heic-image-converter-0.1.0-x86_64.AppImage)
...
network audit: PASS (af_inet=0 af_inet6=0 af_unix=46 af_netlink=10 execve=94 webkit_helpers=2 lines=4070)
...
package gate: injected run exit 1 (expected non-zero, after 3 outputs)
network control: the injected call was detected
package gate: PASS (artifact: src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

The drift check ran after `npm ci` and before `tauri build`; the `==> tauri
build (appimage bundle)` line follows it, so the green run proves the drift check
does not stand in the way of a current inventory.

## Certified HEAD and artifact

| Field | Value |
|---|---|
| Certified HEAD | `778dd0dfb2d6e352f07a3f538af6bb23bb4906c0` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,953,592` bytes (82 MB, 81.0 MiB by the check's arithmetic) |
| SHA-256 (this run) | `a561da956aa8f39acfa2127f18333c96bcf0a6c1d2c3d40e3078fb7a221f341f` |
| Sidecar | `<artifact>.sha256` records the same SHA-256 |
| `file` | `ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped` |
| `readelf -d` NEEDED | none |
| AppImage runtime | `AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5` |

The artifact is built inside the pinned Ubuntu 24.04 image, not on this host. The
licence set adds 117,794 bytes across the eight files — well under 1 MB, as the
spec requires. The proof names this SHA-256; a licence check against a different
artifact is not evidence for this one.

## Extracted documentation listing

Extracted with the artifact's own runtime in a scratch directory
(`--appimage-extract`, exit 0), then listed:

```
./LICENSE                          35562
./THIRD-PARTY-NOTICES.md            9430
./THIRD-PARTY-DEPENDENCIES.md      30807
./licenses/README.md                4736
./licenses/SHA256SUMS                265
./licenses/Apache-2.0.txt          11358
./licenses/GPL-2.0.txt             17984
./licenses/LGPL-3.0.txt             7652
```

They sit at `squashfs-root/usr/share/doc/heic-image-converter/`; all eight are
regular files (`file` reports ASCII or UTF-8 text for each; none is a symlink and
none is empty).

## The eight artifact-versus-`HEAD` hash pairs

Every packaged file is byte-identical to `git show HEAD:<path>`:

| File | Packaged SHA-256 | `HEAD` SHA-256 |
|---|---|---|
| `LICENSE` | `b9cc8c7b3f7e9f13827430e14bf96573f126d4cb466b123a82a23413648228bb` | same |
| `THIRD-PARTY-NOTICES.md` | `ef20b3e779e5dc83380f2c835942b53b34166a124b7de48cbc6222fab78be5ea` | same |
| `THIRD-PARTY-DEPENDENCIES.md` | `e9a9c49289555b03e6284b2db742995ce95e0eb24ca84ddca368ccf9f8688ec3` | same |
| `licenses/README.md` | `735ed94a77962b5c5cc8221f7c2db41cdba024ceb9859688415c9bb6955d4f86` | same |
| `licenses/SHA256SUMS` | `37ef2c33907d0674ef01e8697060a4233b1cdbe6402b882e541583cf66955cca` | same |
| `licenses/Apache-2.0.txt` | `cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30` | same |
| `licenses/GPL-2.0.txt` | `edaef632cbb643e4e7a221717a6c441a4c1a7c918e6e4d56debc3d8739b233f6` | same |
| `licenses/LGPL-3.0.txt` | `e3a994d82e644b03a792a930f574002658412f62407f5fee083f2555c5f23118` | same |

`sha256sum -c licenses/SHA256SUMS` run from inside the packaged directory:

```
licenses/Apache-2.0.txt: OK
licenses/GPL-2.0.txt: OK
licenses/LGPL-3.0.txt: OK
```

exit 0. The packaged `SHA256SUMS` hashes to `37ef2c33…`, the same as the
committed `licenses/SHA256SUMS`, so the packaged checksum file is the committed
one.

## The inventory

| Field | Value |
|---|---|
| Document | `THIRD-PARTY-DEPENDENCIES.md`, 30,807 bytes |
| Rust heading | `## Rust (372)` — 372 data rows |
| npm heading | `## npm (5)` — 5 data rows |
| Table lines | 381 (377 data rows plus 4 header/separator rows) |
| `unknown` rows | none |
| Named components present | `tauri`, `image`, `rayon`, `heif-rs` (Rust) and `react` (npm), each with a non-empty license cell |
| First line | `# Third-party dependencies` |
| Scope statement | inventory only; Linux normal graph plus npm production tree; excludes build-only tools; does not inventory or reproduce the GTK/WebKit runtime texts |

The npm rows are `@tauri-apps/api` 2.12.5, `@tauri-apps/plugin-dialog` 2.8.4,
`react` 19.3.1, `react-dom` 19.3.1, and `scheduler` 0.28.0 — the five the spec
measured.

Inputs and commands (from `scripts/appimage/dependencies.sh`, unchanged in this
task):

- `cargo tree --locked --target x86_64-unknown-linux-gnu -e normal --prefix none`
  in `src-tauri`, workspace root excluded, deduplicated by `(name, version)`;
- `cargo metadata --locked --format-version 1`, joined by `(name, version)`, with
  the vendored `heif-rs` path package included;
- `npm ls --omit=dev --all --json` at the repository root, each row's licence and
  source read from `node_modules/<name>/package.json`.

The package run's `--check` printed `inventory is current`; the drift check is
the same command inside the container. `--write` twice was proven byte-identical
in Task 1, and the mutation cases below and in Task 2 prove `--check` can fail.

## `check.sh --dir`

Against the freshly extracted tree (no re-extraction, no artifact identity
checks), exit 0:

```
check: desktop: Name=HEIC Image Converter Terminal=false Categories=Utility; Exec=heic-image-converter Icon=heic-image-converter
check: icon: PNG at AppDir root
check: notices: usr/share/doc/heic-image-converter has 8 files; sha256sum -c licenses/SHA256SUMS passed
licences: 8 files, 372 rust + 5 npm
check: PASS (--dir: /tmp/opencode/task7/extract/squashfs-root)
```

## `check.sh --selftest` and the four mutations

Exit 0. The selftest stages the eight files **as `HEAD` has them** into a
temporary `usr/share/doc/heic-image-converter/` tree, accepts the staged set,
then asserts each mutation exits non-zero and names the affected file:

```
selftest: rejected GLIBC_2.43 GLIBC_2.44 against ceiling GLIBC_2.39
selftest: accepted .../scripts/appimage/tests/glibc-2.39.txt (largest GLIBC_2.39)
selftest: numeric order GLIBC_2.4 < GLIBC_2.39
selftest: notices: accepted the staged HEAD set of 8 files
selftest: notices: rejected removed THIRD-PARTY-NOTICES.md, naming THIRD-PARTY-NOTICES.md
selftest: notices: rejected altered LICENSE, naming LICENSE
selftest: notices: rejected truncated THIRD-PARTY-DEPENDENCIES.md, naming THIRD-PARTY-DEPENDENCIES.md
selftest: notices: rejected symlinked licenses/Apache-2.0.txt, naming licenses/Apache-2.0.txt
selftest: notices: all 4 mutations rejected
selftest: PASS
```

| Mutation | Result |
|---|---|
| Remove one file (`THIRD-PARTY-NOTICES.md`) | rejected, names `THIRD-PARTY-NOTICES.md` |
| Append a byte to one text (`LICENSE`) | rejected, names `LICENSE` |
| Truncate the inventory (`THIRD-PARTY-DEPENDENCIES.md`) | rejected, names `THIRD-PARTY-DEPENDENCIES.md` |
| Replace one file with a symlink (`licenses/Apache-2.0.txt` → `../LICENSE`) | rejected, names `licenses/Apache-2.0.txt` |

Each mutation asserts only "fails and names the file"; the reason may be the hash
or a content check, and a mutation that unexpectedly passed exits non-zero.

## Stale-inventory control (scratch branch)

The packaging gate refuses a dirty tree, so the committed inventory had to
differ in a commit. On a local scratch branch cut from the certified HEAD:

| Field | Value |
|---|---|
| Base (`main`) | `778dd0dfb2d6e352f07a3f538af6bb23bb4906c0` |
| Scratch branch | `scratch-stale-inventory` |
| Scratch commit | `5ace2c9dc73ce7ba00e0bde48e894c0acc9f1483` — "Scratch: mutate one inventory license cell to prove the gate refuses a stale inventory" |
| Mutation | one license cell: `image` 0.25.10 changed from `MIT OR Apache-2.0` to `Apache-2.0` |
| Command | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-stale scripts/ci.sh package` |
| Result | **exit 1**, refused before any bundle |

The container ran `npm ci`, then the drift check failed:

```
==> dependency inventory drift check
dependencies: THIRD-PARTY-DEPENDENCIES.md differs from the generated inventory
--- THIRD-PARTY-DEPENDENCIES.md
+++ generated inventory
@@ -167,7 +167,7 @@
 | ident_case | 1.0.1 | MIT/Apache-2.0 | https://github.com/TedDriggs/ident_case |
 | idna | 1.1.0 | MIT OR Apache-2.0 | https://github.com/servo/rust-url/ |
 | idna_adapter | 1.2.2 | Apache-2.0 OR MIT | https://github.com/hsivonen/idna_adapter |
-| image | 0.25.10 | Apache-2.0 | https://github.com/image-rs/image |
+| image | 0.25.10 | MIT OR Apache-2.0 | https://github.com/image-rs/image |
 | image-webp | 0.2.4 | MIT OR Apache-2.0 | https://github.com/image-rs/image-webp |
 | imgref | 1.12.3 | CC0-1.0 OR Apache-2.0 | https://github.com/kornelski/imgref |
 | indexmap | 1.9.3 | Apache-2.0 OR MIT | https://github.com/bluss/indexmap |
THIRD-PARTY-DEPENDENCIES.md is stale; run scripts/appimage/dependencies.sh --write
appimage: build failed; workspace kept for inspection: /home/darticus/.cache/heic-package-stale
```

It stopped before the bundle: the stale transcript has **no** `==> tauri build`
line, and the kept workspace's `out/` held only `build-env.txt` — no AppImage.
`build.sh` keeps its workspace on failure; it was removed afterwards. The branch
was deleted (`git branch -D scratch-stale-inventory`, was `5ace2c9`) and `main`
returned to `778dd0d`; `git branch --list` then showed only `main`, and the green
artifact's SHA-256 was unchanged by the failed run.

## What this run proves, and what it does not

- **Proves:** all five gates pass at `778dd0d`; the artifact
  `a561da95…` carries the eight licences at
  `usr/share/doc/heic-image-converter/`, each byte-identical to `git show
  HEAD:<path>`, with the packaged `SHA256SUMS` verifying; the notice check prints
  `licences: 8 files, 372 rust + 5 npm`; `--dir` runs the same assertions on an
  extracted tree; `--selftest` fails all four mutations by name; and the package
  gate refuses a stale inventory from a committed mutation before any bundle
  exists, exiting 1 with the named fix.
- **Does not prove:** that the inventory bundles each crate's or package's licence
  text — it does not, by design; that the GTK/WebKit runtime libraries
  linuxdeploy bundles are inventoried or their texts reproduced — they are not;
  or a claim about any other artifact. A green `licences:` line says the
  committed set is present and unmodified, not that redistribution is fully
  compliant. F01–F03 are neither cleared nor accepted here; they stay exactly as
  `docs/HEIC-SOURCE-REVIEW.md` §12 records them, feature 07's to settle.
- **Feature 01/03 behavior is unchanged.** The clean run still converted three
  fixtures under `--network none` (3 JPEGs in 2.3 s, `ff-d8-ff`), the parser
  selftest passed all seven captures, and the injected control was still
  detected after three outputs, with the host audit at `af_inet=0 af_inet6=0`.
