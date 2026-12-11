# Licence position — re-recorded 2026-12-10 (feature 09, Task 11)

Recorded run of stage 04's licence-position settlement on the hardened artifact:
the six vendored recipe files and their hashes, the decision and its verbatim
acceptance line, the gates, the rebuilt artifact, the packaged notices hash pair,
and what remains open. This record supersedes the 2026-12-08 entry in this
directory; it lives here because `docs/verification/2026-12-08/` is stage 04's
evidence set.

The recipe-hash tests, their red→green transitions, and the four mutation
controls below were recorded on 2026-12-08 at `HEAD` `4a8fb6e` and were **not**
re-run by Task 11; they are retained as that run's proof. The artifact identity,
gate counts, artifact-check output, and packaged notices hash are re-recorded
from the Task 11 run at the certified `HEAD`
`c17740b1f78b34e879eaf20e8dbe410c74f0021c`; `git status --porcelain` printed
nothing before those commands. Raw output is under `/tmp/opencode/task11/`
(scratch, outside the repository). The evidence file was written **after** the
package run and committed as a separate bookkeeping commit, so the certified
tree is `c17740b`, not the commit that carries this record.

No product source, UI, settings, metadata, or IPC behavior changed. The only
`src-tauri/src/` change in the original feature is the two tests in
`source_review.rs`; the hardening feature added one more drift test
(`notice_does_not_claim_the_vendored_recipe_is_absent`) and rewrote §4/§6 of the
notice without changing the acceptance.

## What was decided, and on whose authority

`D30` in [`docs/DECISIONS.md`](../../DECISIONS.md) records the decision: F01–F03
are accepted in writing by the product manager, Darticus, on 2026-12-08, for
this internal alpha, handed only to this department's IT staff inside the
university; the upstream `binaries-heif` `26.10.1` build recipe is vendored as
reference text; the vcpkg baseline is unrecorded, so the recipe does not
reproduce the committed archive and F01 is not cleared; F02's renaming mechanism
is in the tree but the corresponding sources still do not travel; F03's relink
means are not staged. All three stay open for any public release.

The same acceptance appears once, as a single physical line, in
[`THIRD-PARTY-NOTICES.md`](../../../THIRD-PARTY-NOTICES.md) §7. Quoted verbatim:

```text
Alpha position: F01–F03 are accepted in writing by the product manager (Darticus, 2026-12-08) for this internal alpha, handed only to this department's IT staff inside the university; all three obligations remain open and gate any public release.
```

`grep -c '^Alpha position:' THIRD-PARTY-NOTICES.md` prints `1`, and the line
read from the file equals the sentence above character for character (en-dash
intact). §7 states the scope, the acceptor and date, and the not-a-clearance
sentence: the source review's §11–§12 and the F01–F03 rows remain the review's
position, and §7 claims no obligation closed. The hardening feature changed only
the surrounding §4/§6 description of the recipe; it did not touch this line.

## HEAD and the artifact

| Field | Value |
|---|---|
| HEAD built | `c17740b1f78b34e879eaf20e8dbe410c74f0021c` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,957,688` bytes (81.0 MiB) |
| SHA-256 | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |
| Package workspace | `/home/darticus/.cache/heic-package-task11` |
| Pinned base digest (`scripts/appimage/pins.env`) | `sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391` |

The artifact is built inside the pinned Ubuntu 24.04 image, not on this host.
Task 11 ran the package gate against the clean tree at this `HEAD` and produced
this file; the counts below name this SHA-256, and a count from a different
binary is not evidence for this one.

## The vendored recipe

Six files copied byte-for-byte into
`src-tauri/vendor/heif-bundles/recipe/` from tag `26.10.1` of
<https://github.com/vegidio/binaries-heif>:

| Vendored path | Upstream path | Bytes | SHA-256 |
|---|---|---|---|
| `actions/linux/action.yml` | `.github/actions/linux/action.yml` | 2589 | `fd9664a2f56dd06ae74750cbc4ff3fc76e20fbed9bb9163dafc9d416c72e8c8f` |
| `actions/macos/action.yml` | `.github/actions/macos/action.yml` | 3120 | `7ee5a716c1a93d0ceac192b185a50c7ec5ee8768810fb18c2f898fa962ec7146` |
| `actions/mingw/action.yml` | `.github/actions/mingw/action.yml` | 3754 | `580d1ccf580c234613a9a3fd312a35251ba9c613ec2620e05958c22958a710f8` |
| `actions/windows/action.yml` | `.github/actions/windows/action.yml` | 5451 | `0dc11b53b0e129fe5b91c4c275b8f44ad281648fb53ed8499e241b04cb85ef5f` |
| `build.yml` | `.github/workflows/build.yml` | 3597 | `e3df156554265d22f25a0e2cef7ac8d7ed8553d83326ba1aff11c397badfda30` |
| `bundle.sh` | `scripts/bundle.sh` | 29071 | `cd05c39bd3adc577c957c22fbcce7bb5acbb4bea339c8216a7dc76bc2fe879a6` |

`(cd src-tauri/vendor/heif-bundles/recipe && sha256sum -c SHA256SUMS)`, exit 0:

```
actions/linux/action.yml: OK
actions/macos/action.yml: OK
actions/mingw/action.yml: OK
actions/windows/action.yml: OK
build.yml: OK
bundle.sh: OK
```

**Provenance.** Repository `https://github.com/vegidio/binaries-heif`, tag
`26.10.1`, commit `c556c74332cccacb9fadb60fbf53b8db3d491f2c`, retrieved
2026-12-08. The files are inert reference text: no build, CI workflow, Tauri
config, or vendored build script reads, fetches, or executes them.

## The two red→green transitions (recorded 2026-12-08)

Both tests were written first in Task 1 and observed failing before the files
existed; they went green after Task 2 (recipe) and Task 3 (notices). This
sub-record was not re-run by Task 11.

**S12 — `recipe_files_match_their_recorded_hashes`.** Red in Task 1, naming the
missing `recipe/SHA256SUMS`. Re-observed at `4a8fb6e` by moving `SHA256SUMS`
aside, exit 101:

```
thread 'source_review::recipe_files_match_their_recorded_hashes' panicked at src/source_review.rs:30:31:
could not read /home/darticus/Code/work/image-converter/src-tauri/vendor/heif-bundles/recipe/SHA256SUMS: No such file or directory (os error 2)
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 308 filtered out; finished in 0.00s
```

Green after Task 2, exit 0:

```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 308 filtered out; finished in 0.00s
```

**S13 — `alpha_licence_position_is_recorded`.** Red in Task 1, naming 0
`Alpha position:` lines. Re-observed at `4a8fb6e` with the line deleted, exit
101:

```
thread 'source_review::alpha_licence_position_is_recorded' panicked at src/source_review.rs:863:5:
assertion `left == right` failed: THIRD-PARTY-NOTICES.md must carry exactly one line starting with `Alpha position:`; found 0
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 308 filtered out; finished in 0.00s
```

Green after Task 3, exit 0.

The hardening feature adds `notice_does_not_claim_the_vendored_recipe_is_absent`;
re-inserting the old present-tense sentence makes it exit 101 naming the
offending sentences, and the committed notice passes all 14 `source_review`
tests (`/tmp/opencode/task8/red-old-wording.txt`,
`green-final-source-review.txt`).

## Mutation controls (recorded 2026-12-08)

A hash or marker check that cannot fail is decoration, so each was also run
against a mutated copy at `4a8fb6e`. After every mutation the tree was restored
and `git status --porcelain` printed nothing. This sub-record was not re-run by
Task 11.

| # | Mutation | Failure observed | Restore |
|---|---|---|---|
| A | one byte flipped in `bundle.sh` (offset 100) | S12 exit 101 — `src-tauri/vendor/heif-bundles/recipe/bundle.sh is not the file tag 26.10.1 serves` | S12 green |
| B | `SHA256SUMS` records a zeroed digest for `bundle.sh` | S12 exit 101 — `recipe/SHA256SUMS records the wrong hash for bundle.sh` | S12 green |
| C | the `Alpha position:` line deleted | S13 exit 101 — `must carry exactly one line starting with ... found 0` | S13 green |
| D | `THIRD-PARTY-NOTICES.md` removed from the extracted AppDir | `check.sh --dir` exit 1 — `check: notices: missing THIRD-PARTY-NOTICES.md at usr/share/doc/heic-image-converter/THIRD-PARTY-NOTICES.md` | re-extract, `--dir` PASS |

## Gates

Task 11 ran the five gates against the clean tree at `c17740b`; the values
below are from those runs.

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs`; one-pager 8 sections / 4 shell blocks |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **157 tests passed**; `tsc && vite build` transformed 35 modules, `✓ built in 149ms` |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **406 tests, 401 passed, 0 failed, 5 ignored**, finished in 294.59 s |
| Offline | `CI_OFFLINE_DIR=/home/darticus/.cache/heic-offline-task11 scripts/ci.sh offline` | **PASS** (exit 0) — `unshare -rn`, 401 passed / 5 ignored |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-task11 scripts/ci.sh package` | **PASS** (exit 0) — build from `HEAD` in `heic-appimage-build:497da38a7313`, artifact checks, clean run, parser selftest, injected control |

Verbatim summaries:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
trust gate: PASS
```

```
 Test Files  6 passed (6)
      Tests  157 passed (157)
```

```
running 406 tests
test result: ok. 401 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 294.59s
```

## Artifact check

`scripts/appimage/check.sh <artifact>`, exit 0:

```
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

## Packaged notices hash pair

The artifact was extracted with `--appimage-extract` at
`/tmp/opencode/task11/extract` and the packaged notice hashed against the
committed file:

| Value | Hash |
|---|---|
| extracted `usr/share/doc/heic-image-converter/THIRD-PARTY-NOTICES.md` | `81a7add5503173aabab7522bb9d8b765880e661bacc1aeea94f68ac6386b1629` |
| `git show HEAD:THIRD-PARTY-NOTICES.md \| sha256sum` | `81a7add5503173aabab7522bb9d8b765880e661bacc1aeea94f68ac6386b1629` |

The pair proves the artifact carries the current §4/§6/§7 text, not a stale
notice. The extract came from the AppImage itself, independently of the
repository working tree; `check.sh --dir` on that same extracted tree also
passes.

## The decision number

`D30` is the decision that settles the licence position; `grep -c '^## D'`
prints `31` because feature 06's `D31` (the one-pager) has since landed. The
numbering and the decision text are unchanged.

## What remains open for a public release

- **F01 — a recorded vcpkg baseline and a rebuild that reproduces the manifest
  hash.** The recipe installs `libheif[hevc]` against a freshly cloned vcpkg with
  no baseline commit recorded, so it does not yet reproduce the committed
  archive.
- **F02 — the corresponding source of libheif, libde265, and x265 travelling
  with the binary.** `bundle.sh` is the renaming mechanism and is now in the
  tree, but the library sources plus the rename patch still do not ship.
- **F03 — the staged relink means and the recorded walkthrough §12.3 names.**
  The application source and build scripts are in the repository; the effective
  relink story is not staged.

The obligations are **accepted, not cleared**. `docs/HEIC-SOURCE-REVIEW.md` §11
still marks F01–F03 `open obligation` for stage 04, and §12's clearing criteria
are unchanged. The notice is a decision record, not a declaration that the alpha
is licence-compliant or safe to publish. The vendored recipe is inert reference
text the build never reads.

## What this run proves, and what it does not

- **Proves:** the six recipe files are byte-identical to tag `26.10.1` at
  commit `c556c74`, hash-pinned, and `sha256sum -c` passes; the recipe drift
  tests are green on the committed tree (the 2026-12-08 red states are
  retained above); the trust, frontend, rust, offline, and package gates pass at
  `c17740b`, with 401 Rust tests passing and 5 ignored; the artifact
  `565ddbce…` (84,957,688 bytes) passes `check.sh` with `licences: 8 files, 372
  rust + 5 npm`, `csp: production x2, dev x1 embedded, no dev origins`, and
  `glibc: 176 ELFs, ceiling GLIBC_2.39`; and the packaged notices equal `HEAD`'s
  file byte for byte.
- **Does not prove:** that F01–F03 are cleared, that the recipe reproduces the
  archive, or that the alpha is ready for a public release. The acceptance is a
  written risk decision with a stated scope, and nothing here widens it.
- **Scope of the hashes and counts:** they speak only for this artifact SHA-256
  at this `HEAD`. A hash or count from another build is not evidence for this
  one.
