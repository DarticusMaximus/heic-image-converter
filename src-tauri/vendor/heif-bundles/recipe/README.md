# Codec recipe (reference copy)

This directory holds a read-only copy of the build recipe that produced the
`bundle_*.zip` archives committed in the parent directory. It is here so the
repository can show how those archives were made, byte for byte as the upstream
project published them.

## Provenance

- Upstream repository: <https://github.com/vegidio/binaries-heif>
- Tag: `26.10.1`
- Commit: `c556c74332cccacb9fadb60fbf53b8db3d491f2c`
- Retrieved: 2026-12-08, from
  `https://raw.githubusercontent.com/vegidio/binaries-heif/26.10.1/<upstream path>`

Every file below is a byte-identical copy of that tag. `SHA256SUMS` records the
digest of each one, and `src-tauri/src/source_review.rs` pins the same digests in
Rust, so a copy that drifts from the tag fails the test suite.

## Files

| Vendored path | Upstream path | Bytes | SHA-256 |
| --- | --- | --- | --- |
| `actions/linux/action.yml` | `.github/actions/linux/action.yml` | 2589 | `fd9664a2f56dd06ae74750cbc4ff3fc76e20fbed9bb9163dafc9d416c72e8c8f` |
| `actions/macos/action.yml` | `.github/actions/macos/action.yml` | 3120 | `7ee5a716c1a93d0ceac192b185a50c7ec5ee8768810fb18c2f898fa962ec7146` |
| `actions/mingw/action.yml` | `.github/actions/mingw/action.yml` | 3754 | `580d1ccf580c234613a9a3fd312a35251ba9c613ec2620e05958c22958a710f8` |
| `actions/windows/action.yml` | `.github/actions/windows/action.yml` | 5451 | `0dc11b53b0e129fe5b91c4c275b8f44ad281648fb53ed8499e241b04cb85ef5f` |
| `build.yml` | `.github/workflows/build.yml` | 3597 | `e3df156554265d22f25a0e2cef7ac8d7ed8553d83326ba1aff11c397badfda30` |
| `bundle.sh` | `scripts/bundle.sh` | 29071 | `cd05c39bd3adc577c957c22fbcce7bb5acbb4bea339c8216a7dc76bc2fe879a6` |

### What each file does

**`build.yml`** is the GitHub Actions workflow that drives a release. A push of
any tag fans out into four build jobs — macOS (x64 and arm64), Linux (x64 and
arm64), MinGW (x64 and arm64) and MSVC (x64 and arm64) — each of which checks the
repository out and then calls its own composite action. A final `release` job
collects the uploaded `*.zip` artifacts and publishes them as the tag's release.

**`actions/linux/action.yml`** builds the Linux archives. It installs `nasm`,
clones `microsoft/vcpkg` and bootstraps it, then runs
`vcpkg install "libheif[hevc]:<triplet>"` for both the static triplet and its
`-dynamic` counterpart. It copies the headers and `*.a` files into
`static_<arch>/`, copies the shared objects into `dynamic_<arch>/`, strips debug
info from the static archives, zips both, installs LLVM, and finally calls
`scripts/bundle.sh --os linux`.

**`actions/macos/action.yml`** does the same job on macOS. It installs `nasm` via
Homebrew (and uninstalls Homebrew's `jpeg-turbo` so it cannot conflict with
libheif's own), bootstraps vcpkg, builds the same `libheif[hevc]` static and
dynamic triplets, copies `*.a` and the versioned `*.dylib` files, strips the
static archives with `strip -S`, zips both, installs LLVM, and calls
`bundle.sh --os osx` with Homebrew's keg-only LLVM on `LLVM_BIN`.

**`actions/mingw/action.yml`** builds the MinGW (GNU) Windows archives inside
MSYS2. It installs NASM, sets up MSYS2 with the requested packages (pinning
CMake 3.31.6 for the `CLANGARM64` target), bootstraps vcpkg, builds the
`<prefix>-static` and `<prefix>-dynamic` triplets, copies `*.a` for static and
`*.dll` for dynamic, strips the static archives with the environment's own
`strip`, zips both, installs the matching LLVM package, and calls
`bundle.sh --os mingw`.

**`actions/windows/action.yml`** builds the MSVC Windows archives. It installs
NASM, bootstraps vcpkg in PowerShell, builds `<prefix>-static-md` and
`<prefix>` triplets, copies `*.lib`, `*.dll` and headers, then strips debug
sections (and `.chks64`) from the static `.lib` archives with `llvm-objcopy`,
skipping archives it cannot parse. It locates LLVM for the bundle step, sets up
the MSVC developer environment for the link tests, and calls
`bundle.sh --os windows`.

**`bundle.sh`** is the renaming and merging step, and the reason the committed
archive's symbols look the way they do. It takes the `static_<arch>` directory,
works out the closure of archives libheif actually needs (`heif`, `libde265`,
`x265` and whatever else resolves an undefined symbol), and builds a rename map
in which every defined symbol that does not match `PUBLIC_REGEX='^heif_'` gets
the `PREFIX=heifrs_` prefix. It rewrites the archives with
`llvm-objcopy --redefine-syms`, merges them into one archive per platform
(`libtool -static` on macOS, `llvm-ar -M` MRI scripts on Linux and MinGW,
`llvm-lib` on Windows), and then runs four verifications: every defined symbol
must be public, prefixed, or linker machinery; no reference to an unprefixed
private symbol may remain; a smoke program must encode and decode an image
through the renamed bundle; and a collision link against the original
unprefixed archives must succeed. Only then does it zip `include/libheif/` and
the merged library.

## Limits

This is a **reference copy that this repository never executes, never fetches,
and never wires into a build**. No script, CI workflow, Tauri configuration, or
vendored build script reads this directory; it is inert text next to the
archives it describes, and deleting it would not change a single build input.
The connectivity gate and the trust gate see the tree they saw before.

The recipe is **not reproducible as published**. The Linux action builds from a
freshly cloned vcpkg with no baseline commit recorded anywhere, so a rebuild
today resolves whatever the vcpkg registry serves now rather than the libheif
1.23.6, libde265 1.1.3 and x265 4.3-vcpkg that the committed Linux archive
carries. Until a vcpkg baseline is pinned, running these files does not
reproduce the committed archive's bytes or its manifest hash.

`bundle.sh` **produces the `heifrs_` renaming** and the four verifications that
go with it, but it is not self-sufficient: it needs the static libraries and
headers the per-platform action builds. It is the renaming mechanism, not the
whole build.

The **corresponding sources of libheif, libde265 and x265 still do not travel
with the binary**. This directory narrows the first two obligations by showing
the recipe and the renaming step; it does not satisfy them, and F02 and F03
remain open in `docs/HEIC-SOURCE-REVIEW.md` §12.
