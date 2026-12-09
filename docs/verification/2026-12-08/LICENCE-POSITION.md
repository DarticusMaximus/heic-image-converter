# Licence position — 2026-12-08 (feature 07, Task 6)

Recorded run of stage 04's licence-position settlement: the six vendored recipe
files and their hashes, the two document-drift tests and their red→green
transitions, the four mutation controls, the gates, the rebuilt artifact, the
packaged notices hash pair, the decision number, and the verbatim acceptance
line. Every command below ran in `/home/darticus/Code/work/image-converter`
against a clean tree at `HEAD`
`4a8fb6edbe7a454cb7f7564c97a274bb51df654d` (commit "Record the alpha licence
position and vendor the codec recipe"); `git status --porcelain` printed nothing
before the first command and nothing between the gates. Raw output was captured
to `/tmp/opencode/` (scratch, outside the repository); every value below is from
that output or was re-read from the tree. The artifact was built from
`4a8fb6e`; this evidence commit comes after it, so the commit that carries this
record is not the commit the artifact was built from.

No product source, UI, settings, metadata, or IPC behavior changed. The only
`src-tauri/src/` change is the two tests in `source_review.rs`
(`recipe_files_match_their_recorded_hashes`,
`alpha_licence_position_is_recorded`). The rest of the feature's diff is the
vendored recipe, the notice text, one decision, one dated review note, and three
pointers.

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
position, and §7 claims no obligation closed.

## HEAD and the artifact

| Field | Value |
|---|---|
| HEAD built | `4a8fb6edbe7a454cb7f7564c97a274bb51df654d` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,953,592` bytes (81.0 MiB) |
| SHA-256 | `370ab349a215060f9ecfe2dabe3a5582fe445434519df68c360191d17db47393` |
| Package workspace | `/home/darticus/.cache/heic-package-f07-task5` (the tmpfs was too small for the build) |
| Pinned base digest (`scripts/appimage/pins.env`) | `sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391` |

The artifact is built inside the pinned Ubuntu 24.04 image, not on this host.
Task 5 ran the package gate against the clean tree at this `HEAD` and produced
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
2026-12-08. `git ls-remote --tags` resolves `refs/tags/26.10.1` to
`c556c74332cccacb9fadb60fbf53b8db3d491f2c`. Every vendored file was compared
with `cmp` against the raw file fetched at that commit, and all six are
byte-identical; feature verification repeats that comparison independently. The
files are inert reference text: no build, CI workflow, Tauri config, or vendored
build script reads, fetches, or executes them.

## The two red→green transitions

Both tests were written first in Task 1 and observed failing before the files
existed; they went green after Task 2 (recipe) and Task 3 (notices). Re-run at
this `HEAD` with the target removed, each reproduces its red state.

**S12 — `recipe_files_match_their_recorded_hashes`.** Red in Task 1, naming the
missing `recipe/SHA256SUMS`. Re-observed at this `HEAD` by moving `SHA256SUMS`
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
`Alpha position:` lines. Re-observed at this `HEAD` with the line deleted, exit
101:

```
thread 'source_review::alpha_licence_position_is_recorded' panicked at src/source_review.rs:863:5:
assertion `left == right` failed: THIRD-PARTY-NOTICES.md must carry exactly one line starting with `Alpha position:`; found 0
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 308 filtered out; finished in 0.00s
```

Green after Task 3, exit 0:

```
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 308 filtered out; finished in 0.00s
```

## Mutation controls

A hash or marker check that cannot fail is decoration, so each was also run
against a mutated copy at this `HEAD`. After every mutation the tree was
restored and `git status --porcelain` printed nothing.

| # | Mutation | Failure observed | Restore |
|---|---|---|---|
| A | one byte flipped in `bundle.sh` (offset 100) | S12 exit 101 — `src-tauri/vendor/heif-bundles/recipe/bundle.sh is not the file tag 26.10.1 serves` | S12 green |
| B | `SHA256SUMS` records a zeroed digest for `bundle.sh` | S12 exit 101 — `recipe/SHA256SUMS records the wrong hash for bundle.sh` | S12 green |
| C | the `Alpha position:` line deleted | S13 exit 101 — `must carry exactly one line starting with ... found 0` | S13 green |
| D | `THIRD-PARTY-NOTICES.md` removed from the extracted AppDir | `check.sh --dir` exit 1 — `check: notices: missing THIRD-PARTY-NOTICES.md at usr/share/doc/heic-image-converter/THIRD-PARTY-NOTICES.md` | re-extract, `--dir` PASS |

Mutation A, verbatim:

```
thread 'source_review::recipe_files_match_their_recorded_hashes' panicked at src/source_review.rs:798:9:
assertion `left == right` failed: src-tauri/vendor/heif-bundles/recipe/bundle.sh is not the file tag 26.10.1 serves
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 308 filtered out; finished in 0.00s
```

Mutation B, verbatim:

```
thread 'source_review::recipe_files_match_their_recorded_hashes' panicked at src/source_review.rs:809:9:
assertion `left == right` failed: recipe/SHA256SUMS records the wrong hash for bundle.sh
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 308 filtered out; finished in 0.00s
```

Mutation D ran against a fresh `--appimage-extract` tree under
`/tmp/opencode/lp-appdir/squashfs-root`; deleting the packaged
`usr/share/doc/heic-image-converter/THIRD-PARTY-NOTICES.md` made `check.sh --dir`
exit 1 naming the file, and re-extracting the same artifact made it exit 0 again.

## Gates

Task 5 ran the five gates against the clean tree at `4a8fb6e`. This record
re-ran `trust`, `frontend`, `rust`, the selftest, and the artifact check; the
values below are from those runs.

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs` |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **153 tests passed**; `tsc && vite build` transformed 35 modules, `✓ built in 101ms` |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **309 tests, 304 passed, 0 failed, 5 ignored**, finished in 325.02 s; two more passing tests than the previously recorded 302, with 5 still ignored |
| Selftest | `scripts/appimage/check.sh --selftest` | **PASS** (exit 0) — the four notice mutations and both CSP cases rejected/accepted as designed |
| Package | `scripts/ci.sh package` (workspace `/home/darticus/.cache/heic-package-f07-task5`) | **PASS** (exit 0) — build from `HEAD` in `heic-appimage-build:168a88cc61bd`, artifact checks, clean run, parser selftest, injected control |

Verbatim summaries:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
trust gate: PASS
```

```
 Test Files  6 passed (6)
      Tests  153 passed (153)
```

```
running 309 tests
test result: ok. 304 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 325.02s
```

## Artifact check

`scripts/appimage/check.sh <artifact>`, exit 0:

```
check: file: ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped
check: needed: none
check: runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
check: size: 84953592 bytes (81.0 MiB)
check: version: heic-image-converter-0.1.0-x86_64.AppImage contains 0.1.0
check: desktop: Name=HEIC Image Converter Terminal=false Categories=Utility; Exec=heic-image-converter Icon=heic-image-converter
check: icon: PNG at AppDir root
check: notices: usr/share/doc/heic-image-converter has 8 files; sha256sum -c licenses/SHA256SUMS passed
licences: 8 files, 372 rust + 5 npm
csp: production x2, dev x1 embedded, no dev origins
check: glibc: 176 ELFs inspected, ceiling GLIBC_2.39, largest GLIBC_2.39
check: PASS (artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

## Packaged notices hash pair

The artifact was extracted with `--appimage-extract` and the packaged notice
hashed against the committed file:

| Value | Hash |
|---|---|
| extracted `usr/share/doc/heic-image-converter/THIRD-PARTY-NOTICES.md` | `7251c5e7d5b3511f553c96ade5928296c47132d474eaa27e74f2ce918cb410d0` |
| `git show HEAD:THIRD-PARTY-NOTICES.md \| sha256sum` | `7251c5e7d5b3511f553c96ade5928296c47132d474eaa27e74f2ce918cb410d0` |

The pair proves the artifact carries the current §7 text, not a stale notice.
The extract came from the AppImage itself, independently of the repository
working tree; `check.sh --dir` on that same extracted tree also passes, and
feature verification re-extracts and re-hashes it on its own.

## The decision number

`D30` is the new decision, appended to `docs/DECISIONS.md`; `grep -c '^## D'`
prints `30`. It is the next free number because feature 06 has not run yet: the
tree was at D29, and feature 06 depends on feature 07, so feature 06 will take
`D31` when it runs. The spec's expectation of `D31` assumed feature 06 had
already landed.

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

The source review's only change is the dated post-review note at the end of §12:
`git diff -U0` against the pre-feature commit shows nine added lines and no
modification, and none of the §11 rows or the §12 table moved. `D30` is the
record for the decision.

## What this run proves, and what it does not

- **Proves:** the six recipe files are byte-identical to tag `26.10.1` at
  commit `c556c74`, hash-pinned, and `sha256sum -c` passes; the two drift tests
  go red without their target and green with it; each of the four mutations is
  caught by the check that should catch it; the trust, frontend, rust, selftest,
  and package gates pass at `4a8fb6e`, with 304 Rust tests passing and 5
  ignored; the artifact `370ab349…` (84,953,592 bytes) passes `check.sh` with
  `licences: 8 files, 372 rust + 5 npm`, `csp: production x2, dev x1 embedded,
  no dev origins`, and `glibc: 176 ELFs, ceiling GLIBC_2.39`; and the packaged
  notices equal `HEAD`'s file byte for byte.
- **Does not prove:** that F01–F03 are cleared, that the recipe reproduces the
  archive, or that the alpha is ready for a public release. The acceptance is a
  written risk decision with a stated scope, and nothing here widens it.
- **Scope of the hashes and counts:** they speak only for this artifact SHA-256
  at this `HEAD`. A hash or count from another build is not evidence for this
  one.
