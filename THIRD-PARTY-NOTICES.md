# Third-party notices

This repository statically links a prebuilt HEIC codec archive into the
application binary. This file records what that archive contains, which license
each component grants, and what follows for anyone who redistributes a build.

It is a factual record, not legal advice, and it does not declare the project
compliant: section 4 names an obligation this repository cannot currently
satisfy on its own.

## 1. What this binary contains

| Component | Version | License | Evidence |
| --- | --- | --- | --- |
| libheif | 1.23.6 | LGPL-3.0-or-later | `include/libheif/heif_version.h` inside `bundle_linux_x64.zip`: `#define LIBHEIF_VERSION "1.23.6"`, `#define LIBHEIF_NUMERIC_VERSION ((1<<24) \| (23<<16) \| (6<<8) \| 0)` |
| libde265 | 1.1.3 | LGPL-3.0-or-later | archive member `de265.cc.o` carries the string `1.1.3`; libde265's `heifrs_de265_get_version` family is linked |
| x265 | 4.3-vcpkg | GPL-2.0-or-later | archive member `version.cpp.o`: `4.3-vcpkg`, `[Linux][GCC 13.3.0][64 bit][noasm] 8bit`, `GCC: (Ubuntu 13.3.0-6ubuntu2~24.04.1) 13.3.0` |
| heif-rs | 26.10.3 | Apache-2.0 | `src-tauri/vendor/heif-rs/Cargo.toml` (`version = "26.10.3"`, `license = "Apache-2.0"`) and its `LICENSE` |

The version evidence above comes from the committed archive
`src-tauri/vendor/heif-bundles/bundle_linux_x64.zip`, inspected with `unzip -l`,
`unzip -Z1`, and `strings -a lib/libheif.a`. Version strings are quoted, not
recalled. `heif_get_version()` returns the `LIBHEIF_VERSION` string compiled
into that archive.

An archive-integrity check: the extracted `lib/libheif.a` hashes to
`1e308363b99ff5ef69711ff9a4eea3d39c3eb590ba145656e73b22efeaa390b3`, which is
the `lib_sha256` the manifest records for this target.

The archive itself ships **no license or notice files**: it has 32 members, all
under `include/` and `lib/`, and
`unzip -Z1 bundle_linux_x64.zip | grep -icE 'license|copying|notice'` prints
`0`. The texts under [`licenses/`](licenses/) are this repository's substitute
for what the archive omits.

## 2. Why the application is GPL-3.0-or-later

x265 is licensed GPL-2.0-or-later and is statically linked into the same
executable as the application, so the conveyed binary is a single combined
work. The application is therefore distributed under GPL-3.0-or-later: GPL-3.0
is compatible with x265's "or later" option, and the root [`LICENSE`](LICENSE)
holds that text.

libheif and libde265 are LGPL-3.0-or-later, which GPL-3.0 also accommodates.
Their relink duty is not absorbed by the application's license — see section 3.

## 3. If you redistribute a build, you must

- **Convey the complete corresponding source** of the application at the
  released commit, under GPL-3.0-or-later, as [`LICENSE`](LICENSE) requires.
  That includes the build scripts and the `src-tauri/` tree as released.
- **Ship this notice and every text under [`licenses/`](licenses/)**, including
  `licenses/Apache-2.0.txt`, `licenses/GPL-2.0.txt`, and
  `licenses/LGPL-3.0.txt`. Those texts cover the Apache-2.0, GPL-2.0, and
  LGPL-3.0 grants of the bundled components, but they do not by themselves
  satisfy LGPL-3.0 §4(b): `licenses/GPL-2.0.txt` is x265's text, not the GNU
  GPL-3.0 text that §4(b) requires. Ship the root [`LICENSE`](LICENSE) —
  GPL-3.0 — with the binary **in addition to** the texts under `licenses/`, so
  the recipient receives a copy of the GNU GPL and a copy of the LGPL alongside
  the Combined Work.
- **Meet LGPL-3.0 §4 for libheif and libde265.** Convey the Combined Work only
  under terms that, taken together, effectively do not restrict modification of
  the portions of the Library contained in the Combined Work and reverse
  engineering for debugging such modifications, and also do each of the
  following:
  - **(a)** Give prominent notice with each copy of the Combined Work that the
    Library is used in it and that the Library and its use are covered by
    LGPL-3.0. Section 1 supplies the component and license facts that notice
    states.
  - **(b)** Accompany the Combined Work with a copy of the GNU GPL and the LGPL
    text — the root [`LICENSE`](LICENSE) and `licenses/LGPL-3.0.txt`.
  - **(c)** **If the work displays copyright notices during execution**, include
    the copyright notice for the Library among those notices, as well as a
    reference directing the user to the copies of the GNU GPL and LGPL text.
    This application displays no copyright notice during execution today, so
    (c) is conditional and does not currently apply; if that changes, it does.
  - **(d)** Satisfy §4(d)(0) through the relink duty in the next item.
- **Provide the §4(d)(0) means to relink.** libheif and libde265 are statically
  linked into the executable, so a source URL is not enough: the recipient needs
  the effective means to relink the application against a modified library — for
  example the application's object files or a buildable source tree plus the
  scripts to rebuild the binary. Providing only a link to upstream sources
  leaves this duty unmet.
- **Mark the codec modifications and supply their source.** The linked libheif,
  libde265, and x265 are all modified builds (section 4), and each one's
  corresponding source — the upstream version plus the symbol-renaming patch —
  must travel with the binary.
- **Make no warranty claim.** The components carry their upstream disclaimers;
  the application's own terms apply to it alone.
- Keep the version, archive, and hash record in section 5 accurate for the
  artifact you actually shipped.

## 4. Modified codecs

The archive renames every non-API symbol with a `heifrs_` prefix, so all three
statically linked libraries — libheif, libde265, and x265 — are modified builds.
Examples drawn from `strings -a lib/libheif.a`: `heifrs_de265_new_decoder`,
`heifrs_de265_get_version`, `heifrs_x265_version_str`,
`heifrs__ZN4x2658Analysis6createEPNS_15ThreadLocalDataE`, and the libheif
internal `heifrs__ZN11HeifContext12add_propertyE`. libheif's public `heif_*`
API is preserved — those exports stay unprefixed — but its internal C++ symbols
are renamed, so the linked libheif is a modified build in the same sense as
libde265 and x265. The symbol inventory in
`docs/verification/2026-11-19/source-review/archive-inventory.txt` §7 records
the prefixed symbols against the preserved public exports.

**At review time, this repository did not carry that patch or the archive's
build recipe.** `src-tauri/vendor/heif-rs/VENDORED.md` documents the Rust wrapper
fork and its build-script changes; it does not contain, and has never contained,
the C/C++ changes applied to produce the static library. A redistributor
therefore cannot fully satisfy section 3 from this repository alone. The input
missing at review time was the `binaries-heif` build recipe or the
symbol-renaming patch for the whole archive — the one that produces the
`heifrs_` renaming across libheif, libde265, and x265 — for the pinned release.

The upstream recipe has since been located and vendored as reference text at
`src-tauri/vendor/heif-bundles/recipe/`. That is a narrower gap, not a solved
one: with no vcpkg baseline recorded, the recipe does not reproduce the committed
archive, and the corresponding library sources still do not travel with the
binary. The alpha's written acceptance of the remaining gap is recorded in §7,
and the obligations stay open for any public release. The vendored copy is
reference text: no build, CI workflow, or Tauri configuration reads, fetches, or
executes it.

## 5. Where the exact bytes come from

- **Archive release:** `26.10.1` of <https://github.com/vegidio/binaries-heif>,
  as recorded in `src-tauri/vendor/heif-bundles/manifest.json`.
- **URL template:**
  `https://github.com/vegidio/binaries-heif/releases/download/{release}/{archive}`
  (same manifest).
- **Manifest:** `src-tauri/vendor/heif-bundles/manifest.json` is the authority
  for every archive's name, byte length, SHA-256, library path, and library
  hash.
- **The inspected artifact:** `bundle_linux_x64.zip`, SHA-256
  `b5cbed5d08fc79f64b5171cd401fbd62da43333d26b5ad9905354704cf072f82`,
  3325156 bytes, library `lib/libheif.a`.
- **The other seven platform archives are hash-pinned in the manifest but were
  not byte-inspected here.** Their contents are assumed equivalent in
  composition; stages 05 and 06 own inspecting them against their own targets.

Four archives are committed to the repository (`bundle_linux_x64.zip`,
`bundle_osx_x64.zip`, `bundle_osx_arm64.zip`, `bundle_windows_x64.zip`); the
other four are fetched on demand and verified against the manifest before use.

## 6. Not covered here

This notice covers the statically linked HEIC codec stack and the `heif-rs`
wrapper. It does **not** reproduce the licence text of each Rust crate or npm
package in a build. [`THIRD-PARTY-DEPENDENCIES.md`](THIRD-PARTY-DEPENDENCIES.md)
inventories them — the Linux normal-dependency graph and the npm production
tree, with a licence identifier and a source URL for each — and is generated by
`scripts/appimage/dependencies.sh --write`. It is an inventory, not a bundle of
their texts, and it does not inventory or reproduce the texts of the GTK/WebKit
runtime libraries that linuxdeploy bundles into the AppImage.

The AppImage carries this notice, the root [`LICENSE`](LICENSE), the texts under
[`licenses/`](licenses/), and `THIRD-PARTY-DEPENDENCIES.md` as regular files
under `/usr/share/doc/heic-image-converter/`; the packaging check compares each
one byte-for-byte with the committed file. That makes the set visible to whoever
receives the artifact, but it is not full redistribution compliance on its own:
the source, relink, and modification duties in section 3 still apply, and the
codec build recipe and symbol-renaming patch described in section 4 are vendored
at `src-tauri/vendor/heif-bundles/recipe/` as reference text but do not reproduce
the committed archive, because no vcpkg baseline is recorded; the library
sources do not travel here.

## 7. Alpha licence position (2026-12-08)

Alpha position: F01–F03 are accepted in writing by the product manager (Darticus, 2026-12-08) for this internal alpha, handed only to this department's IT staff inside the university; all three obligations remain open and gate any public release.

That line is the product manager's written decision for this alpha, recorded once
here as a single physical line because `IT-ONE-PAGER.md` copies it
byte-for-byte. It does not replace the source review; it records who accepted the
gap, for what, and until when.

**Scope.** The acceptance covers handing this alpha AppImage to this department's
IT staff inside the university for evaluation. It does not cover university
central IT or any other department, a public release, distribution outside the
university, or a later codec-stack change; those require F01–F03 cleared with the
evidence `docs/HEIC-SOURCE-REVIEW.md` §12 names.

**Acceptor and date.** Darticus, product manager, 2026-12-08, given with this
feature's spec.

**Not a clearance.** This is a decision, not a clearance:
`docs/HEIC-SOURCE-REVIEW.md` §11–§12 and the F01–F03 rows remain the review's
position, and this section claims no obligation closed.

Each obligation keeps the same status, `accepted in writing`. The evidence that
makes the decision informed is now in the tree; the table records what each
obligation has and what it still lacks.

| Obligation | Evidence now in the tree | Still open |
| --- | --- | --- |
| F01 — opaque archive, no build recipe (§12.1) | the upstream build recipe vendored at `src-tauri/vendor/heif-bundles/recipe/`, hash-pinned | a recorded vcpkg baseline (or equivalent) and a rebuild that reproduces the manifest hash |
| F02 — `heifrs_`-renamed libraries, no published patch (§12.2) | `bundle.sh` in the same recipe directory is the renaming recipe, and the committed archive's symbols already show the result | the corresponding source of libheif, libde265, and x265 travelling with the binary |
| F03 — LGPL-3.0 §4 relink duty (§12.3) | the application source and the build scripts that link the archive are in this repository | the staged relink means and the recorded walkthrough §12.3 names |

The vendored recipe is reference text: this repository never executes it, never
fetches it, and never wires it into a build. Nothing in this section asserts that
the alpha is licence-compliant, cleared, or safe to publish; F01–F03 remain open
obligations for any release beyond the scope above.
