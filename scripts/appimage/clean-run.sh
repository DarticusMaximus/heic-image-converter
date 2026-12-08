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

Launch the AppImage as an unprivileged user in the clean desktop image, prove a
window appears, then send ctrl+Return and prove the three fixtures convert to
three valid JPEGs with the sources byte-identical and the app still alive.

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
echo "clean: window appeared: \"$window_title\" after ${window_wait_s}s"

# Under Xvfb there is no window manager, so windowactivate cannot work: input
# focus is set directly with windowfocus and then read back.
focus_window() {
  local ids id focused
  mapfile -t ids < <(xdotool search --name 'HEIC Image Converter' 2>/dev/null || true)
  for id in "${ids[@]}"; do
    if xdotool windowfocus "$id" 2>/dev/null; then
      focused="$(xdotool getwindowfocus 2>/dev/null || true)"
      if [[ "$focused" == "$id" ]]; then
        window_id="$id"
        return 0
      fi
    fi
  done
  return 1
}

focus_method="windowfocus"
focus_deadline_ns="$(( $(date +%s%N) + 10000000000 ))"
until focus_window; do
  if (( $(date +%s%N) >= focus_deadline_ns )); then
    echo "clean: could not focus the window (xdotool windowfocus); getwindowfocus reports \"$(xdotool getwindowfocus 2>/dev/null || printf 'none')\"" >&2
    cat "$HOME/app.log" >&2 || true
    exit 32
  fi
  sleep 0.25
done
echo "clean: focused window $window_id ($focus_method confirmed by getwindowfocus)"

jpeg_magic() {
  od -An -tx1 -N3 -- "$1" 2>/dev/null | tr -d ' \n'
}

expected=(photo.jpg rotated.jpg mix-08-screenshot.jpg)

sends=0
last_send_ns=0
conversion_start_ns="$(date +%s%N)"
while :; do
  valid=0
  present=0
  for name in "${expected[@]}"; do
    file="$photos/$name"
    if [[ -e "$file" ]]; then
      present=$((present + 1))
      if [[ -s "$file" && "$(jpeg_magic "$file")" == "ffd8ff" ]]; then
        valid=$((valid + 1))
      fi
    fi
  done
  (( valid == ${#expected[@]} )) && break

  now_ns="$(date +%s%N)"
  if (( present == 0 && sends < 3 )); then
    elapsed_ns=$((now_ns - conversion_start_ns))
    if (( sends == 0 ? elapsed_ns >= 2000000000 : now_ns - last_send_ns >= 8000000000 )); then
      if ! kill -0 "$app_pid" 2>/dev/null; then
        echo "clean: the app exited before writing any output" >&2
        cat "$HOME/app.log" >&2 || true
        exit 33
      fi
      if ! focus_window; then
        echo "clean: lost window focus before sending ctrl+Return" >&2
        exit 32
      fi
      if ! xdotool key --clearmodifiers ctrl+Return 2>/dev/null; then
        echo "clean: xdotool key --clearmodifiers ctrl+Return failed" >&2
        cat "$HOME/app.log" >&2 || true
        exit 34
      fi
      sends=$((sends + 1))
      last_send_ns=$now_ns
      echo "clean: sent ctrl+Return (attempt $sends) to window $window_id"
    fi
  fi

  if (( (now_ns - conversion_start_ns) / 1000000 >= 60000 )); then
    echo "clean: the three JPEGs were not all valid within 60 s (valid $valid/${#expected[@]})" >&2
    for name in "${expected[@]}"; do
      file="$photos/$name"
      if [[ -e "$file" ]]; then
        echo "clean:   $name: $(stat -c %s "$file") bytes, magic $(jpeg_magic "$file")" >&2
      else
        echo "clean:   $name: missing" >&2
      fi
    done
    cat "$HOME/app.log" >&2 || true
    exit 35
  fi
  sleep 0.25
done
conversion_s="$(awk -v ms=$(( ($(date +%s%N) - conversion_start_ns) / 1000000 )) 'BEGIN { printf "%.1f", ms / 1000 }')"

outputs=0
for name in "${expected[@]}"; do
  file="$photos/$name"
  if [[ ! -s "$file" || "$(jpeg_magic "$file")" != "ffd8ff" ]]; then
    echo "clean: output $name is missing, empty, or does not begin with FF D8 FF (magic $(jpeg_magic "$file"))" >&2
    cat "$HOME/app.log" >&2 || true
    exit 36
  fi
  outputs=$((outputs + 1))
  printf -v "output$outputs" '%s %s bytes ff-d8-ff' "$name" "$(stat -c %s "$file")"
done

alive=no
kill -0 "$app_pid" 2>/dev/null && alive=yes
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
  echo "focus_method=$focus_method"
  echo "sends=$sends"
  echo "conversion_s=$conversion_s"
  echo "outputs=$outputs"
  echo "output1=$output1"
  echo "output2=$output2"
  echo "output3=$output3"
  echo "sources=$sources"
  echo "alive=$alive"
} > "$HOME/result.txt"
echo "clean: converted 3 fixtures to JPEGs in ${conversion_s}s after $sends ctrl+Return send(s)"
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
focus_method="$(result_value focus_method)"
sends="$(result_value sends)"
conversion_s="$(result_value conversion_s)"
outputs="$(result_value outputs)"
output1="$(result_value output1)"
output2="$(result_value output2)"
output3="$(result_value output3)"
sources="$(result_value sources)"
alive="$(result_value alive)"

[[ "$user_uid" == "1000" ]] || die "clean-run: expected the app to run as uid 1000, but the result reported uid ${user_uid:-unknown}"
[[ "$outputs" == "3" ]] || die "clean-run: expected 3 JPEG outputs, but the result reported ${outputs:-none}"
[[ "$sources" == "unchanged" ]] || die "clean-run: the source fixtures were not byte-identical after conversion"
[[ "$alive" == "yes" ]] || die "clean-run: the app process was not alive after conversion"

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
echo "focus: $focus_method (getwindowfocus matched)"
echo "ctrl+Return sends: $sends"
echo "conversion time: ${conversion_s}s"
echo "outputs: $outputs"
echo "  $output1"
echo "  $output2"
echo "  $output3"
echo "sources unchanged"
echo "alive: yes"
echo "clean-run: PASS (window \"$window_title\" after ${window_wait_s}s, 3 JPEGs in ${conversion_s}s, sources untouched, app alive as uid $user_uid)"
