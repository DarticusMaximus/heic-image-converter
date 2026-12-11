# Licences inside the artifact — re-recorded 2026-12-10 (feature 09, Task 11)

Recorded run of stage 04's licence delivery on the hardened artifact: the gates,
the packaged licence set extracted from the AppImage, the eight
artifact-versus-`HEAD` hash pairs, the inventory counts, and the notice check's
`--dir` and `--selftest` modes. This record supersedes the 2026-12-08 entry in
this directory; it lives here because `docs/verification/2026-12-08/` is stage
04's evidence set. The 2026-12-08 mutation controls (four notice mutations and
the stale-inventory scratch branch) were **not** re-run by Task 11 and are
retained below as that run's record.

Every command for the re-recorded values ran in
`/home/darticus/Code/work/image-converter` against a clean tree at the certified
`HEAD` `c17740b1f78b34e879eaf20e8dbe410c74f0021c`; `git status --porcelain`
was empty before the first gate, and the package gate independently refuses a
dirty tree. Raw
output was captured to `/tmp/opencode/task11/` (scratch, outside the
repository); every value below is from that output. The evidence file was
written **after** the package run and committed as a separate bookkeeping commit,
so the certified tree is `c17740b`, not the commit that carries this record.

No product source, UI, settings, metadata, or IPC behavior changed. The artifact
carries copies of committed files; the repository stays the source of truth. The
notice's §4/§6 wording changed in the hardening feature (C3); the packaged copy
below is the current one.

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs`; one-pager 8 sections / 4 shell blocks |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **157 tests passed**; `tsc && vite build` transformed 35 modules |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **406 tests, 401 passed, 0 failed, 5 ignored**, finished in 294.59 s |
| Inventory drift | run inside `scripts/ci.sh package` | **PASS** (exit 0) — `dependencies: inventory is current: THIRD-PARTY-DEPENDENCIES.md` |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-task11 scripts/ci.sh package` | **PASS** (exit 0) — build from `HEAD`, drift check green before bundling, artifact checks, clean run, parser selftest, injected control |

The drift check ran after `npm ci` and before `tauri build`:

```
==> dependency inventory drift check
dependencies: inventory is current: THIRD-PARTY-DEPENDENCIES.md
==> tauri build (appimage bundle)
```

Two supporting checks from the feature verification also ran:

| Check | Command | Result |
|---|---|---|
| Notice selftest | `scripts/appimage/check.sh --selftest` | **PASS** (exit 0) — staged `HEAD` set accepted, all four mutations rejected, both CSP count cases and eleven directive mutations rejected/accepted |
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
      Tests  157 passed (157)
```

Rust (`cargo fmt --check` printed nothing):

```
running 406 tests
test result: ok. 401 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 294.59s
```

Package, licence and drift lines:

```
==> dependency inventory drift check
dependencies: inventory is current: THIRD-PARTY-DEPENDENCIES.md
==> tauri build (appimage bundle)
...
    Finished `release` profile [optimized] target(s) in 2m 40s
    Bundling HEIC Image Converter_0.1.0_amd64.AppImage (...)
==> AppImage artifact checks
check: notices: usr/share/doc/heic-image-converter has 8 files; sha256sum -c licenses/SHA256SUMS passed
licences: 8 files, 372 rust + 5 npm
one-pager: present, byte-identical to HEAD
csp: production x2, dev x1 embedded, no dev origins
check: glibc: 176 ELFs inspected, ceiling GLIBC_2.39, largest GLIBC_2.39
check: PASS (artifact: .../heic-image-converter-0.1.0-x86_64.AppImage)
...
network audit: PASS (af_inet=0 af_inet6=0 af_unix=58 af_netlink=10 execve=103 webkit_helpers=2 lines=3289 io_uring=0)
...
package gate: injected run exit 1 (expected non-zero, after 3 outputs)
network control: the injected call was detected
package gate: PASS (artifact: src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

## Certified HEAD and artifact

| Field | Value |
|---|---|
| Certified HEAD | `c17740b1f78b34e879eaf20e8dbe410c74f0021c` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,957,688` bytes (81.0 MiB) |
| SHA-256 (this run) | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |
| Sidecar | `<artifact>.sha256` records the same SHA-256; `sha256sum -c` prints `OK` |
| `file` | `ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped` |
| `readelf -d` NEEDED | none |
| AppImage runtime | `AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5` |

The artifact is built inside the pinned Ubuntu 24.04 image, not on this host. The
licence set adds 120,909 bytes across the eight files — well under 1 MB. The
proof names this SHA-256; a licence check against a different artifact is not
evidence for this one.

## Extracted documentation listing

Extracted with the artifact's own runtime in a scratch directory
(`/tmp/opencode/task11/extract`, `--appimage-extract`, exit 0), then listed:

```
./IT-ONE-PAGER.md                   6149
./LICENSE                          35562
./THIRD-PARTY-NOTICES.md           12545
./THIRD-PARTY-DEPENDENCIES.md      30807
./licenses/README.md                4736
./licenses/SHA256SUMS                265
./licenses/Apache-2.0.txt          11358
./licenses/GPL-2.0.txt             17984
./licenses/LGPL-3.0.txt             7652
```

They sit at `squashfs-root/usr/share/doc/heic-image-converter/`; all are regular
files (`file` reports ASCII or UTF-8 text for each; none is a symlink and none
is empty). The one-pager is also part of the set and is byte-identical to
`HEAD:IT-ONE-PAGER.md` (`dc1ca22e…60a73`).

## The eight artifact-versus-`HEAD` hash pairs

Every packaged licence/inventory file is byte-identical to
`git show HEAD:<path>`:

| File | Packaged SHA-256 | `HEAD` SHA-256 |
|---|---|---|
| `LICENSE` | `b9cc8c7b3f7e9f13827430e14bf96573f126d4cb466b123a82a23413648228bb` | same |
| `THIRD-PARTY-NOTICES.md` | `81a7add5503173aabab7522bb9d8b765880e661bacc1aeea94f68ac6386b1629` | same |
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
one. The `THIRD-PARTY-NOTICES.md` hash changed from the 2026-12-08 record because
C3 rewrote §4/§6; the packaged copy equals the current `HEAD` file.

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
`react` 19.3.1, `react-dom` 19.3.1, and `scheduler` 0.28.0.

Inputs and commands (from `scripts/appimage/dependencies.sh`, unchanged in this
task):

- `cargo tree --locked --target x86_64-unknown-linux-gnu -e normal --prefix none`
  in `src-tauri`, workspace root excluded, deduplicated by `(name, version)`;
- `cargo metadata --locked --format-version 1`, joined by `(name, version)`, with
  the vendored `heif-rs` path package included;
- `npm ls --omit=dev --all --json` at the repository root, each row's licence and
  source read from `node_modules/<name>/package.json`.

The package run's `--check` printed `inventory is current`; the drift check is
the same command inside the container.

## `check.sh --dir`

Against the freshly extracted tree (no re-extraction, no artifact identity
checks), exit 0:

```
check: desktop: Name=HEIC Image Converter Terminal=false Categories=Utility; Exec=heic-image-converter Icon=heic-image-converter
check: icon: PNG at AppDir root
check: notices: usr/share/doc/heic-image-converter has 8 files; sha256sum -c licenses/SHA256SUMS passed
licences: 8 files, 372 rust + 5 npm
one-pager: present, byte-identical to HEAD
csp: production x2, dev x1 embedded, no dev origins
check: PASS (--dir: /tmp/opencode/task11/extract/squashfs-root)
```

## `check.sh --selftest` and the four notice mutations

Exit 0. The selftest stages the eight licence files **as `HEAD` has them** into
a temporary `usr/share/doc/heic-image-converter/` tree, accepts the staged set,
then asserts each mutation exits non-zero and names the affected file:

```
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

## Stale-inventory control (recorded 2026-12-08)

The packaging gate refuses a dirty tree, so the committed inventory had to
differ in a commit. On a local scratch branch cut from the then-certified HEAD.
This sub-record was not re-run by Task 11.

| Field | Value |
|---|---|
| Base (`main`) | `778dd0dfb2d6e352f07a3f538af6bb23bb4906c0` |
| Scratch branch | `scratch-stale-inventory` |
| Scratch commit | `5ace2c9dc73ce7ba00e0bde48e894c0acc9f1483` — "Scratch: mutate one inventory license cell to prove the gate refuses a stale inventory" |
| Mutation | one license cell: `image` 0.25.10 changed from `MIT OR Apache-2.0` to `Apache-2.0` |
| Command | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-stale scripts/ci.sh package` |
| Result | **exit 1**, refused before any bundle |

The container ran `npm ci`, then the drift check failed with the inventory
diff and `THIRD-PARTY-DEPENDENCIES.md is stale; run
scripts/appimage/dependencies.sh --write`, and stopped before the bundle. The
branch was deleted and `main` returned to `778dd0d`.

## What this run proves, and what it does not

- **Proves:** the gates pass at `c17740b`; the artifact `565ddbce…` (84,957,688
  bytes) carries the eight licence/inventory files — plus the one-pager — at
  `usr/share/doc/heic-image-converter/`, each byte-identical to
  `git show HEAD:<path>`, with the packaged `SHA256SUMS` verifying; the notice
  check prints `licences: 8 files, 372 rust + 5 npm`; `--dir` runs the same
  assertions on an extracted tree; `--selftest` fails all four mutations by
  name; and the package gate still refuses a stale inventory before any bundle
  (the 2026-12-08 control).
- **Does not prove:** that the inventory bundles each crate's or package's
  licence text — it does not, by design; that the GTK/WebKit runtime libraries
  linuxdeploy bundles are inventoried or their texts reproduced — they are not;
  or a claim about any other artifact. A green `licences:` line says the
  committed set is present and unmodified, not that redistribution is fully
  compliant. F01–F03 are neither cleared nor accepted here; they stay exactly as
  `docs/HEIC-SOURCE-REVIEW.md` §12 records them, and the written alpha
  acceptance in `THIRD-PARTY-NOTICES.md` §7 is untouched.
- **Feature 01/03 behavior is unchanged.** The clean run still converted three
  fixtures under `--network none` (3 JPEGs in 2.3 s, `ff-d8-ff`), the parser
  selftest passed all 30 cases, and the injected control was still detected
  after three outputs, with the host audit at `af_inet=0 af_inet6=0`.
