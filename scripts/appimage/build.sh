#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/../.." && pwd)"
cd "$repo_root"

die() {
  printf '%s\n' "$*" >&2
  exit 1
}

usage() {
  cat <<'EOF'
Usage: scripts/appimage/build.sh

Build the distributable AppImage from HEAD inside the pinned build image.

Environment:
  CI_PACKAGE_DIR        Workspace (default: ${TMPDIR:-/tmp}/heic-package.XXXXXX).
                        Must be outside the repository, empty or absent, and needs
                        about 12 GiB free. Point it at a disk-backed path when the
                        default is a small tmpfs.
  HIC_CONTAINER_ENGINE  Container engine (default: docker, else podman).
  TMPDIR                Prefix for the default workspace.

Prints the artifact path, its SHA-256 and size, the certified HEAD, the build
image and base digest, the toolchain versions that ran, the AppImage runtime
commit, and the hashes of the linuxdeploy tools the bundler downloaded.
EOF
}

case "${1-}" in
  "") ;;
  -h | --help)
    usage
    exit 0
    ;;
  *)
    die "appimage: unknown argument: $1"
    ;;
esac

dirty="$(git status --porcelain)"
if [[ -n "$dirty" ]]; then
  printf '%s\n' "$dirty" >&2
  die "appimage: working tree is dirty; commit first. The artifact is built from HEAD, so uncommitted work is not certified."
fi

for tool in git tar sha256sum file readelf mktemp df awk stat find; do
  command -v "$tool" >/dev/null 2>&1 || die "appimage: required host tool not found on PATH: $tool"
done

engine="${HIC_CONTAINER_ENGINE:-}"
if [[ -n "$engine" ]]; then
  command -v "$engine" >/dev/null 2>&1 || die "appimage: HIC_CONTAINER_ENGINE=$engine is not on PATH"
elif command -v docker >/dev/null 2>&1; then
  engine=docker
elif command -v podman >/dev/null 2>&1; then
  engine=podman
else
  die "appimage: no container engine found; install docker or podman, or set HIC_CONTAINER_ENGINE"
fi
"$engine" info >/dev/null 2>&1 || die "appimage: the container engine ($engine) is not usable; is its daemon running?"
echo "appimage: engine: $engine"

pins_file="scripts/appimage/pins.env"
[[ -f "$pins_file" ]] || die "appimage: missing $pins_file"
# shellcheck source=scripts/appimage/pins.env
. "$pins_file"
[[ -n "${BASE_IMAGE-}" ]] || die "appimage: pins.env does not set BASE_IMAGE"
case "$BASE_IMAGE" in
  *@sha256:*) ;;
  *) die "appimage: BASE_IMAGE is not pinned by digest: $BASE_IMAGE" ;;
esac
image_digest="sha256:${BASE_IMAGE##*@sha256:}"
[[ "$image_digest" =~ ^sha256:[0-9a-f]{64}$ ]] || die "appimage: BASE_IMAGE digest is not 64 hex characters: $image_digest"
short_digest="${image_digest#sha256:}"
image_tag="heic-appimage-build:${short_digest:0:12}"

pkg_dir="${CI_PACKAGE_DIR-}"
created_pkg_dir=0
if [[ -z "$pkg_dir" ]]; then
  pkg_dir="$(mktemp -d "${TMPDIR:-/tmp}/heic-package.XXXXXX")"
  created_pkg_dir=1
else
  if [[ -e "$pkg_dir" && ! -d "$pkg_dir" ]]; then
    die "appimage: CI_PACKAGE_DIR exists and is not a directory: $pkg_dir"
  fi
  if [[ -d "$pkg_dir" ]]; then
    [[ -z "$(ls -A -- "$pkg_dir")" ]] || die "appimage: CI_PACKAGE_DIR is not empty: $pkg_dir (remove it or pick another path)"
  else
    mkdir -p -- "$pkg_dir"
  fi
fi

repo_real="$(realpath -m -- "$repo_root")"
pkg_real="$(realpath -m -- "$pkg_dir")"
case "$pkg_real/" in
  "$repo_real"/*) die "appimage: CI_PACKAGE_DIR is inside the repository ($pkg_real); a build tree there would dirty the certified tree. Use a path outside $repo_real." ;;
esac

avail_kib="$(df -Pk -- "$pkg_dir" | awk 'NR == 2 { print $4 }')"
[[ "$avail_kib" =~ ^[0-9]+$ ]] || die "appimage: cannot read free space for $pkg_dir from df"
avail_gib=$((avail_kib / 1048576))
echo "appimage: workspace: $pkg_dir (${avail_gib} GiB free)"
if (( avail_kib < 12 * 1048576 )); then
  echo "appimage: warning: only ${avail_gib} GiB free in $pkg_dir; the container build needs about 12 GiB and may fail with ENOSPC" >&2
fi

version="$(awk '
  /^\[package\]$/ { inside = 1; next }
  /^\[/ { inside = 0 }
  inside && /^version = / { gsub(/"/, "", $3); print $3; exit }
' src-tauri/Cargo.toml)"
[[ -n "$version" ]] || die "appimage: cannot read the [package] version from src-tauri/Cargo.toml"

head_sha="$(git rev-parse HEAD)"
container_name="heic-package-$$"

# The container runs as root, so the files it writes are root-owned on the host
# and a plain rm cannot remove them. Fall back to a throwaway container for the
# delete rather than requiring sudo.
remove_tree() {
  local target=$1
  [[ -e "$target" ]] || return 0
  rm -rf -- "$target" 2>/dev/null || true
  [[ -e "$target" ]] || return 0
  if "$engine" image inspect "$image_tag" >/dev/null 2>&1; then
    "$engine" run --rm -v "$(dirname -- "$target"):/w" "$image_tag" \
      bash -c 'rm -rf -- "/w/$1"' _ "$(basename -- "$target")" >/dev/null 2>&1 || true
  fi
  [[ ! -e "$target" ]]
}

cleanup() {
  local status=$?
  trap - EXIT
  if [[ -n "$container_name" ]]; then
    "$engine" rm -f "$container_name" >/dev/null 2>&1 || true
  fi
  if [[ "$status" -eq 0 ]]; then
    rm -f -- "$pkg_dir/build.log" 2>/dev/null || true
    remove_tree "$pkg_dir/src" || printf 'appimage: warning: could not remove %s\n' "$pkg_dir/src" >&2
    remove_tree "$pkg_dir/out" || printf 'appimage: warning: could not remove %s\n' "$pkg_dir/out" >&2
    if [[ "$created_pkg_dir" -eq 1 ]]; then
      rm -rf -- "$pkg_dir" 2>/dev/null || true
    fi
  else
    printf 'appimage: build failed; workspace kept for inspection: %s\n' "$pkg_dir" >&2
  fi
  exit "$status"
}
trap cleanup EXIT

mkdir -p "$pkg_dir/src" "$pkg_dir/out"
echo "appimage: exporting HEAD $head_sha into $pkg_dir/src"
git archive --format=tar HEAD | tar -xf - -C "$pkg_dir/src"

if ! "$engine" image inspect "$image_tag" >/dev/null 2>&1; then
  echo "==> Building image $image_tag from $image_digest"
  "$engine" build \
    --build-arg "BASE_IMAGE=$BASE_IMAGE" \
    -f scripts/appimage/Dockerfile \
    -t "$image_tag" \
    scripts/appimage
fi

run_script="$(cat <<'CONTAINER'
set -euo pipefail
cd /src
{
  echo "rustc: $(rustc --version)"
  echo "cargo: $(cargo --version)"
  echo "node: $(node --version)"
  echo "npm: $(npm --version)"
  echo "webkit2gtk-4.1: $(pkg-config --modversion webkit2gtk-4.1)"
} | tee /out/build-env.txt

# bindgen, which the heif-rs build script runs, needs libclang. The hosted runner
# ships it; the pinned image does not, and this task may not edit the Dockerfile.
# Install it in this throwaway container and record the version that ran.
if ! ldconfig -p 2>/dev/null | grep -q 'libclang'; then
  echo "==> Installing libclang-dev (bindgen, for the heif-rs build script)"
  apt-get update
  apt-get install -y --no-install-recommends libclang-dev
  rm -rf /var/lib/apt/lists/*
fi
echo "libclang: $(ldconfig -p 2>/dev/null | awk '/libclang/ { print $1; exit }')" >> /out/build-env.txt

echo "==> npm ci"
npm ci
echo "==> tauri build (appimage bundle)"
npm run tauri -- build --bundles appimage -- --locked

shopt -s nullglob
appimages=(src-tauri/target/release/bundle/appimage/*.AppImage)
if (( ${#appimages[@]} != 1 )); then
  echo "appimage: expected exactly one AppImage under src-tauri/target/release/bundle/appimage, found ${#appimages[@]}" >&2
  exit 1
fi
cp -- "${appimages[0]}" /out/

find / -xdev -type f \( -name 'linuxdeploy*' -o -iname '*appimage*plugin*' \) 2>/dev/null \
  | sort | while IFS= read -r f; do sha256sum -- "$f"; done > /out/tool-hashes.txt
CONTAINER
)"

echo "==> Container build from HEAD $head_sha"
"$engine" run --name "$container_name" \
  -v "$pkg_dir/src:/src" \
  -v "$pkg_dir/out:/out" \
  -w /src \
  "$image_tag" bash -c "$run_script" 2>&1 | tee "$pkg_dir/build.log"

built_appimage="$(find "$pkg_dir/out" -maxdepth 1 -type f -name '*.AppImage' | head -n 1)"
[[ -n "$built_appimage" ]] || die "appimage: the container produced no AppImage in $pkg_dir/out"

artifact="src-tauri/target/appimage/heic-image-converter-$version-x86_64.AppImage"
mkdir -p "$(dirname -- "$artifact")"
cp -- "$built_appimage" "$artifact"
chmod 0755 "$artifact"
(
  cd "$(dirname -- "$artifact")"
  sha256sum "$(basename -- "$artifact")" > "$(basename -- "$artifact").sha256"
)

sha256="$(sha256sum "$artifact" | awk '{ print $1 }')"
size_bytes="$(stat -c %s "$artifact")"
size_human="$(du -h "$artifact" | awk '{ print $1 }')"
image_id="$("$engine" image inspect --format '{{.Id}}' "$image_tag")"
runtime_version="$("$artifact" --appimage-version 2>&1)" || runtime_version="(failed: $runtime_version)"
needed="$(readelf -d "$artifact" | awk '/\(NEEDED\)/ { gsub(/[][]/, "", $NF); printf "%s%s", sep, $NF; sep=", " }')"

# shellcheck disable=SC1091
mapfile -t env_lines < "$pkg_dir/out/build-env.txt"

echo
echo "==> AppImage"
echo "artifact: $artifact"
echo "sha256: $sha256"
echo "size: $size_bytes bytes ($size_human)"
echo "head: $head_sha"
echo "base image digest: $image_digest"
echo "build image: $image_tag ($image_id)"
for line in "${env_lines[@]}"; do echo "$line"; done
echo "appimage runtime: $runtime_version"
echo "file: $(file -b "$artifact")"
echo "needed: $needed"
echo "downloaded tools (sha256  path):"
sed 's/^/  /' "$pkg_dir/out/tool-hashes.txt"
echo "sidecar: $artifact.sha256"
echo "appimage: PASS (HEAD $head_sha, image $image_tag)"
