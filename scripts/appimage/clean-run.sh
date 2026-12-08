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
Usage: scripts/appimage/clean-run.sh <path-to-AppImage>

Launch the AppImage as an unprivileged user in the clean desktop image and
prove a window appears: assert fusermount3 and /dev/fuse, start Xvfb, run the
artifact from / with a photos directory, and wait up to 30 s for the window.

Environment:
  HIC_CONTAINER_ENGINE  Container engine (default: docker, else podman).

The image installs ubuntu-desktop-minimal (the host libraries a stock Ubuntu
24.04 desktop has), fuse3, xvfb, xdotool, and fonts-dejavu-core. The container
runs as uid 1000; FUSE mounts need SYS_ADMIN, which the default capability set
drops, so the container adds that one capability. The WebKit sandbox and the
default seccomp profile stay enabled.
EOF
}

case "${1-}" in
  "") usage >&2; exit 2 ;;
  -h | --help) usage; exit 0 ;;
  -*) die "clean-run: unknown option: $1" ;;
  *)
    [[ "$#" -eq 1 ]] || die "clean-run: expected exactly one artifact path"
    artifact=$1
    ;;
esac

for tool in realpath sha256sum awk stat; do
  command -v "$tool" >/dev/null 2>&1 || die "clean-run: required host tool not found on PATH: $tool"
done

[[ -e "$artifact" ]] || die "clean-run: artifact not found: $artifact (build it with scripts/appimage/build.sh, or check the path)"
[[ -f "$artifact" ]] || die "clean-run: artifact is not a regular file: $artifact"
[[ -x "$artifact" ]] || die "clean-run: artifact is not executable: $artifact"

fixtures_dir="$repo_root/src-tauri/tests/fixtures"
for fixture in photo.heic rotated.heic mix-08-screenshot.png; do
  [[ -f "$fixtures_dir/$fixture" ]] || die "clean-run: missing fixture: $fixtures_dir/$fixture"
done

pins_file="scripts/appimage/pins.env"
[[ -f "$pins_file" ]] || die "clean-run: missing $pins_file"
# shellcheck source=scripts/appimage/pins.env
. "$pins_file"
[[ -n "${BASE_IMAGE-}" ]] || die "clean-run: pins.env does not set BASE_IMAGE"
case "$BASE_IMAGE" in
  *@sha256:*) ;;
  *) die "clean-run: BASE_IMAGE is not pinned by digest: $BASE_IMAGE" ;;
esac
image_digest="sha256:${BASE_IMAGE##*@sha256:}"
[[ "$image_digest" =~ ^sha256:[0-9a-f]{64}$ ]] || die "clean-run: BASE_IMAGE digest is not 64 hex characters: $image_digest"
short_digest="${image_digest#sha256:}"
image_tag="heic-appimage-clean:${short_digest:0:12}"

engine="${HIC_CONTAINER_ENGINE:-}"
if [[ -n "$engine" ]]; then
  command -v "$engine" >/dev/null 2>&1 || die "clean-run: HIC_CONTAINER_ENGINE=$engine is not on PATH"
elif command -v docker >/dev/null 2>&1; then
  engine=docker
elif command -v podman >/dev/null 2>&1; then
  engine=podman
else
  die "clean-run: no container engine found; install docker or podman, or set HIC_CONTAINER_ENGINE"
fi
"$engine" info >/dev/null 2>&1 || die "clean-run: the container engine ($engine) is not usable; is its daemon running?"
echo "clean-run: engine: $engine"

[[ -e /dev/fuse ]] || die "clean-run: /dev/fuse is missing on the host; the AppImage runtime needs FUSE to mount itself"

artifact_abs="$(realpath -m -- "$artifact")"
artifact_sha="$(sha256sum -- "$artifact_abs" | awk '{ print $1 }')"
if ! runtime_version="$("$artifact_abs" --appimage-version 2>&1)"; then
  die "clean-run: $artifact_abs --appimage-version failed: $runtime_version"
fi

if ! "$engine" image inspect "$image_tag" >/dev/null 2>&1; then
  echo "==> Building clean image $image_tag from $image_digest"
  "$engine" build \
    --build-arg "BASE_IMAGE=$BASE_IMAGE" \
    -f scripts/appimage/clean-box.Dockerfile \
    -t "$image_tag" \
    scripts/appimage
fi
image_id="$("$engine" image inspect --format '{{.Id}}' "$image_tag")"

run_script="$(cat <<'CONTAINER'
set -euo pipefail
export HOME=/home/tester
export XDG_RUNTIME_DIR=/run/user/1000
export DISPLAY=:99
cd "$HOME"

echo "clean: user: $(id -un) (uid=$(id -u), gid=$(id -g))"

if ! fusermount3="$(command -v fusermount3)"; then
  echo "clean: missing prerequisite: fusermount3 is not on PATH; the AppImage runtime mounts its squashfs with it, so install fuse3" >&2
  exit 21
fi
if [[ ! -e /dev/fuse ]]; then
  echo "clean: missing prerequisite: /dev/fuse does not exist; the AppImage runtime needs FUSE (pass --device /dev/fuse)" >&2
  exit 22
fi
if [[ ! -r /dev/fuse || ! -w /dev/fuse ]]; then
  echo "clean: missing prerequisite: /dev/fuse is not readable and writable by $(id -un) (mode $(stat -c %A /dev/fuse)); the AppImage runtime needs FUSE" >&2
  exit 23
fi
if ! { exec 9<>/dev/fuse; } 2>/dev/null; then
  echo "clean: missing prerequisite: /dev/fuse could not be opened by $(id -un); FUSE is unusable" >&2
  exit 24
fi
exec 9>&-
echo "clean: fusermount3: $fusermount3"

app="$HOME/app.AppImage"
cp /mnt/artifact "$app"
chmod 0755 "$app"

photos="$HOME/photos"
mkdir -p "$photos"
cp /mnt/fixtures/photo.heic /mnt/fixtures/rotated.heic /mnt/fixtures/mix-08-screenshot.png "$photos/"
sha256sum "$photos/photo.heic" "$photos/rotated.heic" "$photos/mix-08-screenshot.png" > "$HOME/source.sha256"
echo "clean: staged artifact and 3 fixtures under $HOME"

Xvfb :99 -screen 0 1280x900x24 > "$HOME/xvfb.log" 2>&1 &
xvfb_pid=$!
app_pid=""
cleanup_inner() {
  [[ -z "$app_pid" ]] || kill "$app_pid" 2>/dev/null || true
  kill "$xvfb_pid" 2>/dev/null || true
}
trap cleanup_inner EXIT

for _ in $(seq 1 100); do
  [[ -S /tmp/.X11-unix/X99 ]] && break
  if ! kill -0 "$xvfb_pid" 2>/dev/null; then
    echo "clean: Xvfb exited before the display was ready" >&2
    cat "$HOME/xvfb.log" >&2 || true
    exit 25
  fi
  sleep 0.1
done
[[ -S /tmp/.X11-unix/X99 ]] || { echo "clean: Xvfb did not create a display socket" >&2; cat "$HOME/xvfb.log" >&2 || true; exit 25; }
echo "clean: Xvfb :99 ready"

cd /
"$app" "$photos" > "$HOME/app.log" 2>&1 &
app_pid=$!
echo "clean: launched from / as pid $app_pid with $photos"

start_ns="$(date +%s%N)"
window_id=""
while :; do
  if ! kill -0 "$app_pid" 2>/dev/null; then
    echo "clean: the app exited before a window appeared" >&2
    cat "$HOME/app.log" >&2 || true
    exit 30
  fi
  window_id="$(xdotool search --name 'HEIC Image Converter' 2>/dev/null | head -n 1 || true)"
  [[ -z "$window_id" ]] || break
  now_ns="$(date +%s%N)"
  if (( (now_ns - start_ns) / 1000000 >= 30000 )); then
    echo "clean: no window titled \"HEIC Image Converter\" appeared within 30 s" >&2
    cat "$HOME/app.log" >&2 || true
    exit 31
  fi
  sleep 0.25
done
end_ns="$(date +%s%N)"
window_wait_s="$(awk -v ms=$(( (end_ns - start_ns) / 1000000 )) 'BEGIN { printf "%.1f", ms / 1000 }')"
window_title="$(xdotool getwindowname "$window_id" 2>/dev/null || printf 'unknown')"

alive=no
kill -0 "$app_pid" 2>/dev/null && alive=yes
outputs="$(find "$photos" -maxdepth 1 -type f -name '*.jpg' | wc -l)"
sources=changed
if sha256sum --quiet -c "$HOME/source.sha256" >/dev/null 2>&1; then
  sources=unchanged
fi

{
  echo "user=$(id -un)"
  echo "uid=$(id -u)"
  echo "fusermount3=$fusermount3"
  echo "window_title=$window_title"
  echo "window_id=$window_id"
  echo "window_wait_s=$window_wait_s"
  echo "outputs=$outputs"
  echo "sources=$sources"
  echo "alive=$alive"
} > "$HOME/result.txt"
echo "clean: window appeared: \"$window_title\" after ${window_wait_s}s"
CONTAINER
)"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/heic-clean.XXXXXX")"
container_name="heic-clean-$$"
cleanup() {
  local status=$?
  trap - EXIT
  "$engine" rm -f "$container_name" >/dev/null 2>&1 || true
  rm -rf -- "$tmp" 2>/dev/null || true
  exit "$status"
}
trap cleanup EXIT

echo "==> Clean-box launch as uid 1000"
"$engine" run --name "$container_name" \
  --user 1000:1000 \
  --device /dev/fuse \
  --cap-add SYS_ADMIN \
  -e HOME=/home/tester \
  -e XDG_RUNTIME_DIR=/run/user/1000 \
  -e DISPLAY=:99 \
  -v "$artifact_abs:/mnt/artifact:ro" \
  -v "$fixtures_dir:/mnt/fixtures:ro" \
  "$image_tag" bash -c "$run_script"

"$engine" cp "$container_name:/home/tester/result.txt" "$tmp/result.txt" >/dev/null 2>&1 \
  || die "clean-run: the container did not write a result file"

result_value() {
  sed -n "s/^$1=//p" "$tmp/result.txt" | head -n 1
}

user="$(result_value user)"
user_uid="$(result_value uid)"
fusermount_path="$(result_value fusermount3)"
window_title="$(result_value window_title)"
window_wait_s="$(result_value window_wait_s)"
outputs="$(result_value outputs)"
sources="$(result_value sources)"
alive="$(result_value alive)"

echo
echo "==> Clean-box summary"
echo "artifact: $artifact_abs"
echo "sha256: $artifact_sha"
echo "image: $image_tag"
echo "image id: $image_id"
echo "base image digest: $image_digest"
echo "runtime: $runtime_version"
echo "user: $user (uid $user_uid, non-root)"
echo "fusermount3: $fusermount_path"
echo "window: \"$window_title\""
echo "window wait: ${window_wait_s}s"
echo "outputs: $outputs"
echo "sources: $sources"
echo "app alive: $alive"
echo "clean-run: PASS (window \"$window_title\" after ${window_wait_s}s as uid $user_uid)"
