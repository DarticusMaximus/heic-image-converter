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
Usage: scripts/appimage/clean-run.sh [--inject-network] <path-to-AppImage>
       scripts/appimage/clean-run.sh <path-to-AppImage> --inject-network

Launch the AppImage as an unprivileged user in the clean desktop image with the
container's network removed, refuse to certify unless /sys/class/net lists only
lo and an outbound probe fails, prove a window appears, then send ctrl+Return
and prove the three fixtures convert to three valid JPEGs with the sources
byte-identical. A root entrypoint starts the app as uid 1000 with setpriv and
traces it from the root side; the trace lives in a root-owned directory the
audited uid cannot write, and the container's self-report is streamed over its
stdout. The host copies the trace out after the container exits, checks its
SHA-256 and size against the root-side report, and refuses evidence it cannot
attribute to the run. The app is stopped with SIGTERM and SIGKILLed after 10 s
if it does not exit. The capture also records io_uring_setup and io_uring_enter
so a ring-submitted socket/connect is seen. A trace that did not cover the app
and a WebKit helper, that names any socket/sockaddr family other than AF_UNIX or
AF_NETLINK, or that submits an io_uring operation, fails the run.

  --inject-network  Negative control, valid only alongside exactly one artifact
                    path. The run is identical except the app launch carries
                    LD_PRELOAD=/usr/local/lib/hic-inject-connect.so, which forces
                    an AF_INET connect to 1.1.1.1:443. The three outputs, the
                    sources, the liveness check, and the shutdown still have to
                    pass, after which the audit must fail on that record; the
                    script exits with the audit's non-zero status. It refuses to
                    run when the shim is absent or empty inside the image, so a
                    missing shim cannot pass for a working injection.

Environment:
  HIC_CONTAINER_ENGINE  Container engine (default: docker, else podman).
  HIC_TRACE_COPY        Host path to copy the audited trace to before the
                        evidence directory is removed. The trace is kept only
                        when this is set; nothing outside the run retains it
                        otherwise.
  HIC_FORGERY_CONTROL   Test-only negative control. When set to 1, the host
                        replaces the copied trace with the committed clean trace
                        before auditing it. A provenance-verified run must exit
                        non-zero; exit 0 means forged evidence was accepted.

The image installs ubuntu-desktop-minimal (the host libraries a stock Ubuntu
24.04 desktop has), fuse3, xvfb, xdotool, strace, and fonts-dejavu-core. The
container entrypoint runs as root so the tracer outranks the audited process;
the app and its children run as uid 1000 through setpriv --clear-groups. FUSE
mounts need SYS_ADMIN, which the default capability set drops, so the container
adds that one capability. It runs with --network none. The WebKit sandbox and
the default seccomp profile stay enabled.

Tracing accommodation: the traced launch uses the AppImage runtime's
extract-and-run mode (APPIMAGE_EXTRACT_AND_RUN=1). A setuid fusermount cannot
mount while its process is ptraced, so the FUSE mount is skipped for the traced
launch; the same artifact is extracted and run, and the app and its WebKit
helpers are traced. The network block and the WebKit sandbox are unchanged.
EOF
}

artifact=""
inject_network=0
for arg in "$@"; do
  case "$arg" in
    -h | --help) usage; exit 0 ;;
    --inject-network) inject_network=1 ;;
    -*) die "clean-run: unknown option: $arg" ;;
    *)
      [[ -z "$artifact" ]] || die "clean-run: expected exactly one artifact path"
      artifact=$arg
      ;;
  esac
done

if [[ -z "$artifact" ]]; then
  if (( inject_network )); then
    die "clean-run: --inject-network is only valid alongside exactly one artifact path"
  fi
  usage >&2
  exit 2
fi

for tool in realpath sha256sum awk stat wc grep od; do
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

dockerfile="scripts/appimage/clean-box.Dockerfile"
shim_source="scripts/appimage/tests/inject-connect.c"
[[ -f "$dockerfile" ]] || die "clean-run: missing $dockerfile"
[[ -f "$shim_source" ]] || die "clean-run: missing $shim_source"
image_content_key="$(
  {
    printf '%s\n' "$image_digest"
    cat "$dockerfile"
    cat "$shim_source"
  } | sha256sum | awk '{ print $1 }'
)"
[[ "$image_content_key" =~ ^[0-9a-f]{64}$ ]] || die "clean-run: could not compute the clean image content key"
image_tag="heic-appimage-clean:${image_content_key:0:12}"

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

app_uid=1000
app_gid=1000
app_home=/home/tester
evidence=/run/hic-evidence
trace=$evidence/hic-network.trace

as_app() {
  setpriv --reuid="$app_uid" --regid="$app_gid" --clear-groups -- "$@"
}

xdo() {
  as_app env DISPLAY=:99 HOME="$app_home" XDG_RUNTIME_DIR=/run/user/1000 xdotool "$@"
}

if [[ "$(id -u)" -ne 0 ]]; then
  echo "clean: refusing to certify: the entrypoint must run as root so the tracer outranks the audited uid, but it is $(id -un) (uid $(id -u))" >&2
  exit 20
fi
if [[ ! "${HIC_RUN_NONCE:-}" =~ ^[0-9a-f]{32}$ ]]; then
  echo "clean: refusing to certify: the host did not pass a run nonce; the report could not be attributed to this run" >&2
  exit 20
fi
echo "clean: entrypoint: $(id -un) (uid=$(id -u), gid=$(id -g)); app: uid=$app_uid gid=$app_gid"

install -d -m 0700 -o root -g root "$evidence"

if ! fusermount3="$(command -v fusermount3)"; then
  echo "clean: missing prerequisite: fusermount3 is not on PATH; the AppImage runtime mounts its squashfs with it, so install fuse3" >&2
  exit 21
fi
if [[ ! -e /dev/fuse ]]; then
  echo "clean: missing prerequisite: /dev/fuse does not exist; the AppImage runtime needs FUSE (pass --device /dev/fuse)" >&2
  exit 22
fi
if ! as_app test -r /dev/fuse || ! as_app test -w /dev/fuse; then
  echo "clean: missing prerequisite: /dev/fuse is not readable and writable by uid $app_uid (mode $(stat -c %A /dev/fuse)); the AppImage runtime needs FUSE" >&2
  exit 23
fi
if ! as_app bash -c 'exec 9<>/dev/fuse' 2>/dev/null; then
  echo "clean: missing prerequisite: /dev/fuse could not be opened by uid $app_uid; FUSE is unusable" >&2
  exit 24
fi
echo "clean: fusermount3: $fusermount3"

net_entries="$(ls -1 /sys/class/net | sort | tr '\n' ' ')"
net_entries="${net_entries% }"
echo "clean: /sys/class/net: $net_entries"
if [[ "$net_entries" != "lo" ]]; then
  echo "clean: refusing to certify: expected the sealed network to list only \"lo\", but /sys/class/net lists \"$net_entries\"" >&2
  exit 40
fi

probe="reachable"
if probe_text="$(timeout 5 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443' 2>&1)"; then
  echo "clean: refusing to certify: the outbound probe to 1.1.1.1:443 succeeded inside the sealed container" >&2
  exit 41
else
  probe="unreachable"
fi
probe_detail="${probe_text//$'\n'/ }"
echo "clean: probe to 1.1.1.1:443 did not connect: ${probe_detail:-<no output>}"

if as_app bash -c ": > $evidence/hic-probe" 2>/dev/null; then
  echo "clean: refusing to certify: the audited uid $app_uid could write the evidence directory $evidence" >&2
  rm -f -- "$evidence/hic-probe"
  exit 43
fi
evidence_probe=blocked
echo "clean: $evidence is root-owned mode 0700; uid $app_uid cannot write the trace"

app="$app_home/app.AppImage"
cp /mnt/artifact "$app"
chmod 0755 "$app"

photos="$app_home/photos"
install -d -m 0755 -o "$app_uid" -g "$app_gid" "$photos"
cp /mnt/fixtures/photo.heic /mnt/fixtures/rotated.heic /mnt/fixtures/mix-08-screenshot.png "$photos/"
chown "$app_uid:$app_gid" "$photos/photo.heic" "$photos/rotated.heic" "$photos/mix-08-screenshot.png"
sha256sum "$photos/photo.heic" "$photos/rotated.heic" "$photos/mix-08-screenshot.png" > "$evidence/sources.sha256"
echo "clean: staged artifact and 3 fixtures under $app_home"

Xvfb :99 -screen 0 1280x900x24 -ac > "$evidence/xvfb.log" 2>&1 &
xvfb_pid=$!
app_pid=""
strace_pid=""
cleanup_inner() {
  [[ -z "$app_pid" ]] || kill "$app_pid" 2>/dev/null || true
  [[ -z "$strace_pid" ]] || kill "$strace_pid" 2>/dev/null || true
  kill "$xvfb_pid" 2>/dev/null || true
}
trap cleanup_inner EXIT

for _ in $(seq 1 100); do
  [[ -S /tmp/.X11-unix/X99 ]] && break
  if ! kill -0 "$xvfb_pid" 2>/dev/null; then
    echo "clean: Xvfb exited before the display was ready" >&2
    cat "$evidence/xvfb.log" >&2 || true
    exit 25
  fi
  sleep 0.1
done
[[ -S /tmp/.X11-unix/X99 ]] || { echo "clean: Xvfb did not create a display socket" >&2; cat "$evidence/xvfb.log" >&2 || true; exit 25; }

display_ready=0
for _ in $(seq 1 100); do
  if xdo getdisplaygeometry >/dev/null 2>&1; then
    display_ready=1
    break
  fi
  if ! kill -0 "$xvfb_pid" 2>/dev/null; then
    echo "clean: Xvfb exited before it accepted X connections" >&2
    cat "$evidence/xvfb.log" >&2 || true
    exit 25
  fi
  sleep 0.1
done
[[ "$display_ready" -eq 1 ]] || { echo "clean: Xvfb did not accept X connections on :99" >&2; cat "$evidence/xvfb.log" >&2 || true; exit 25; }
echo "clean: Xvfb :99 ready"

inject_state=no
launch_wrapper='exec "$@" 2>&1'
if [[ "${HIC_INJECT_NETWORK:-0}" == "1" ]]; then
  shim=/usr/local/lib/hic-inject-connect.so
  if [[ ! -s "$shim" ]]; then
    echo "clean: refusing to certify: --inject-network was requested but $shim is missing or empty; a missing shim cannot prove a working injection" >&2
    exit 26
  fi
  inject_state=yes
  launch_wrapper="LD_PRELOAD=$shim exec \"\$@\" 2>&1"
  echo "clean: injected network control: the app launch carries LD_PRELOAD=$shim"
fi

cd /

tree_pids() {
  local parent=$1 child
  for child in $(pgrep -P "$parent" 2>/dev/null || true); do
    printf '%s\n' "$child"
    tree_pids "$child"
  done
}

find_app_pid() {
  local pid argv0
  for pid in $(tree_pids "$strace_pid"); do
    argv0="$(tr '\0' '\n' < "/proc/$pid/cmdline" 2>/dev/null | head -n 1 || true)"
    if [[ "$(basename -- "${argv0:-}")" == "heic-image-converter" ]]; then
      printf '%s\n' "$pid"
      return 0
    fi
  done
  return 1
}

(
  umask 077
  exec env APPIMAGE_EXTRACT_AND_RUN=1 strace -f -qq -e trace=network,execve,io_uring_setup,io_uring_enter -o "$trace" \
    setpriv --reuid="$app_uid" --regid="$app_gid" --clear-groups \
    env HOME="$app_home" XDG_RUNTIME_DIR=/run/user/1000 DISPLAY=:99 \
    bash -c "$launch_wrapper" hic-trace-launch "$app" "$photos"
) > "$evidence/app.log" 2> "$evidence/hic-network.stderr" &
strace_pid=$!
start_ns="$(date +%s%N)"
while :; do
  app_pid="$(find_app_pid || true)"
  [[ -z "$app_pid" ]] || break
  if ! kill -0 "$strace_pid" 2>/dev/null; then
    echo "clean: the traced launch exited before the app process started" >&2
    cat "$evidence/app.log" >&2 || true
    cat "$evidence/hic-network.stderr" >&2 || true
    exit 30
  fi
  if (( ($(date +%s%N) - start_ns) / 1000000 >= 30000 )); then
    echo "clean: no heic-image-converter process appeared under the trace within 30 s" >&2
    cat "$evidence/app.log" >&2 || true
    cat "$evidence/hic-network.stderr" >&2 || true
    exit 30
  fi
  sleep 0.25
done
launch_strace_pid=$strace_pid
app_uid_seen="$(awk '/^Uid:/ { print $2; exit }' "/proc/$app_pid/status" 2>/dev/null || true)"
if [[ "$app_uid_seen" != "$app_uid" ]]; then
  echo "clean: refusing to certify: the app process $app_pid runs as uid ${app_uid_seen:-unknown}, not $app_uid" >&2
  exit 27
fi
echo "clean: launched under strace (strace pid $strace_pid, app pid $app_pid at uid $app_uid_seen) from / with $photos"
window_id=""
while :; do
  if ! kill -0 "$app_pid" 2>/dev/null; then
    echo "clean: the app exited before a window appeared" >&2
    cat "$evidence/app.log" >&2 || true
    exit 30
  fi
  window_id="$(xdo search --name 'HEIC Image Converter' 2>/dev/null | head -n 1 || true)"
  [[ -z "$window_id" ]] || break
  now_ns="$(date +%s%N)"
  if (( (now_ns - start_ns) / 1000000 >= 60000 )); then
    echo "clean: no window titled \"HEIC Image Converter\" appeared within 60 s" >&2
    cat "$evidence/app.log" >&2 || true
    exit 31
  fi
  sleep 0.25
done
end_ns="$(date +%s%N)"
window_wait_s="$(awk -v ms=$(( (end_ns - start_ns) / 1000000 )) 'BEGIN { printf "%.1f", ms / 1000 }')"
window_title="$(xdo getwindowname "$window_id" 2>/dev/null || printf 'unknown')"
echo "clean: window appeared: \"$window_title\" after ${window_wait_s}s"

# Under Xvfb there is no window manager, so windowactivate cannot work: input
# focus is set directly with windowfocus and then read back.
focus_window() {
  local ids id focused
  mapfile -t ids < <(xdo search --name 'HEIC Image Converter' 2>/dev/null || true)
  for id in "${ids[@]}"; do
    if xdo windowfocus "$id" 2>/dev/null; then
      focused="$(xdo getwindowfocus 2>/dev/null || true)"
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
    echo "clean: could not focus the window (xdotool windowfocus); getwindowfocus reports \"$(xdo getwindowfocus 2>/dev/null || printf 'none')\"" >&2
    cat "$evidence/app.log" >&2 || true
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
        cat "$evidence/app.log" >&2 || true
        exit 33
      fi
      if ! focus_window; then
        echo "clean: lost window focus before sending ctrl+Return" >&2
        exit 32
      fi
      if ! xdo key --clearmodifiers ctrl+Return 2>/dev/null; then
        echo "clean: xdotool key --clearmodifiers ctrl+Return failed" >&2
        cat "$evidence/app.log" >&2 || true
        exit 34
      fi
      sends=$((sends + 1))
      last_send_ns=$now_ns
      echo "clean: sent ctrl+Return (attempt $sends) to window $window_id"
    fi
  fi

  if (( (now_ns - conversion_start_ns) / 1000000 >= 120000 )); then
    echo "clean: the three JPEGs were not all valid within 120 s (valid $valid/${#expected[@]})" >&2
    for name in "${expected[@]}"; do
      file="$photos/$name"
      if [[ -e "$file" ]]; then
        echo "clean:   $name: $(stat -c %s "$file") bytes, magic $(jpeg_magic "$file")" >&2
      else
        echo "clean:   $name: missing" >&2
      fi
    done
    cat "$evidence/app.log" >&2 || true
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
    cat "$evidence/app.log" >&2 || true
    exit 36
  fi
  outputs=$((outputs + 1))
  printf -v "output$outputs" '%s %s bytes ff-d8-ff' "$name" "$(stat -c %s "$file")"
done

still_running() {
  local pid=$1 state
  kill -0 "$pid" 2>/dev/null || return 1
  state="$(sed -n 's/^[^)]*) //p' "/proc/$pid/stat" 2>/dev/null | awk '{ print $1 }')"
  [[ "$state" != "Z" ]]
}

sources=changed
if sha256sum --quiet -c "$evidence/sources.sha256" >/dev/null 2>&1; then
  sources=unchanged
fi

alive=no
if ! still_running "$app_pid"; then
  echo "clean: the app exited before shutdown (process $app_pid is no longer running, so no SIGTERM was sent)" >&2
  cat "$evidence/app.log" >&2 || true
  exit 37
fi
alive=yes
echo "clean: app alive after the output and source checks (pid $app_pid)"

shutdown="already-exited"
shutdown_s="0.0"
app_status=0
strace_stop="exited"
strace_wait_s="0.0"
if still_running "$app_pid"; then
  term_ns="$(date +%s%N)"
  kill -TERM "$app_pid" 2>/dev/null || true
  shutdown="sigterm"
  shutdown_deadline_ns=$(( term_ns + 10000000000 ))
  while still_running "$app_pid"; do
    if (( $(date +%s%N) >= shutdown_deadline_ns )); then
      echo "clean: the app did not exit within 10 s of SIGTERM; sending SIGKILL" >&2
      kill -KILL "$app_pid" 2>/dev/null || true
      shutdown="sigkill"
      break
    fi
    sleep 0.1
  done
  shutdown_s="$(awk -v ms=$(( ($(date +%s%N) - term_ns) / 1000000 )) 'BEGIN { printf "%.1f", ms / 1000 }')"
fi
app_pid=""

wait_strace() {
  while kill -0 "$strace_pid" 2>/dev/null; do
    (( $(date +%s%N) < $1 )) || return 1
    sleep 0.1
  done
  return 0
}

strace_start_ns="$(date +%s%N)"
if ! wait_strace $(( strace_start_ns + 10000000000 )); then
  echo "clean: strace was still running 10 s after the app stopped; sending SIGTERM" >&2
  kill -TERM "$strace_pid" 2>/dev/null || true
  strace_stop="sigterm"
  if ! wait_strace $(( $(date +%s%N) + 5000000000 )); then
    echo "clean: strace did not exit within 5 s of SIGTERM; sending SIGKILL" >&2
    kill -KILL "$strace_pid" 2>/dev/null || true
    strace_stop="sigkill"
    wait_strace $(( $(date +%s%N) + 2000000000 )) || true
  fi
fi
strace_wait_s="$(awk -v ms=$(( ($(date +%s%N) - strace_start_ns) / 1000000 )) 'BEGIN { printf "%.1f", ms / 1000 }')"
wait "$strace_pid" || app_status=$?
strace_pid=""

if [[ ! -f "$trace" ]]; then
  echo "clean: the traced run did not write the trace at $trace" >&2
  exit 44
fi
trace_owner="$(stat -c %u:%g -- "$trace")"
trace_mode="$(stat -c %a -- "$trace")"
trace_size="$(stat -c %s -- "$trace")"
trace_sha256="$(sha256sum -- "$trace" | awk '{ print $1 }')"
trace_lines="$(wc -l < "$trace" | tr -d ' ')"
evidence_dir_mode="$(stat -c %a -- "$evidence")"
strace_err_sha256="$(sha256sum -- "$evidence/hic-network.stderr" | awk '{ print $1 }')"
strace_err_size="$(stat -c %s -- "$evidence/hic-network.stderr")"
if [[ "$trace_owner" != "0:0" || "$trace_mode" != "600" ]]; then
  echo "clean: refusing to certify: the trace is owned $trace_owner mode $trace_mode, not root mode 600" >&2
  exit 45
fi
if [[ "$evidence_dir_mode" != "700" ]]; then
  echo "clean: refusing to certify: the evidence directory is mode $evidence_dir_mode, not 700" >&2
  exit 45
fi

app_user="$(as_app id -un)"
echo "clean: converted 3 fixtures to JPEGs in ${conversion_s}s after $sends ctrl+Return send(s); app shutdown: $shutdown after ${shutdown_s}s; strace: $strace_stop after ${strace_wait_s}s (strace wait status $app_status)"

echo "clean: HIC-EVIDENCE-BEGIN"
echo "run_nonce=$HIC_RUN_NONCE"
echo "container_uid=$(id -u)"
echo "app_user=$app_user"
echo "app_uid=$app_uid_seen"
echo "fusermount3=$fusermount3"
echo "interface=$net_entries"
echo "probe=$probe"
echo "probe_detail=$probe_detail"
echo "inject=$inject_state"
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
echo "shutdown=$shutdown"
echo "shutdown_s=$shutdown_s"
echo "strace_stop=$strace_stop"
echo "strace_wait_s=$strace_wait_s"
echo "strace_pid=$launch_strace_pid"
echo "app_status=$app_status"
echo "evidence_dir=$evidence"
echo "evidence_dir_mode=$evidence_dir_mode"
echo "evidence_probe=$evidence_probe"
echo "trace_path=$trace"
echo "trace_sha256=$trace_sha256"
echo "trace_size=$trace_size"
echo "trace_lines=$trace_lines"
echo "trace_owner=$trace_owner"
echo "trace_mode=$trace_mode"
echo "strace_err_sha256=$strace_err_sha256"
echo "strace_err_size=$strace_err_size"
echo "clean: HIC-EVIDENCE-END"
CONTAINER
)"

run_nonce="$(od -An -tx1 -N16 /dev/urandom | tr -d ' \n')"
[[ "$run_nonce" =~ ^[0-9a-f]{32}$ ]] || die "clean-run: could not generate a run nonce"

tmp="$(mktemp -d "${TMPDIR:-/tmp}/heic-clean.XXXXXX")"
echo "clean-run: evidence directory: $tmp (root-owned inside the container)"
container_name="heic-clean-$$"
cleanup() {
  local status=$?
  trap - EXIT
  "$engine" rm -f "$container_name" >/dev/null 2>&1 || true
  rm -rf -- "$tmp" 2>/dev/null || true
  exit "$status"
}
trap cleanup EXIT

echo "==> Clean-box launch: root entrypoint, app as uid 1000, --network none"
if (( inject_network )); then
  echo "==> Injected network control: the app launch carries LD_PRELOAD=/usr/local/lib/hic-inject-connect.so"
fi
run_status=0
"$engine" run --name "$container_name" \
  --network none \
  --device /dev/fuse \
  --cap-add SYS_ADMIN \
  -e HIC_INJECT_NETWORK="$inject_network" \
  -e HIC_RUN_NONCE="$run_nonce" \
  -v "$artifact_abs:/mnt/artifact:ro" \
  -v "$fixtures_dir:/mnt/fixtures:ro" \
  "$image_tag" bash -c "$run_script" \
  2> "$tmp/container.stderr" | tee "$tmp/container.stdout" || run_status=$?

if (( run_status != 0 )); then
  echo "clean-run: the container exited $run_status without a certifiable run" >&2
  sed 's/^/container: /' "$tmp/container.stderr" >&2 || true
  exit "$run_status"
fi

begin_count="$(grep -c -x 'clean: HIC-EVIDENCE-BEGIN' "$tmp/container.stdout" || true)"
end_count="$(grep -c -x 'clean: HIC-EVIDENCE-END' "$tmp/container.stdout" || true)"
if [[ "$begin_count" != "1" || "$end_count" != "1" ]]; then
  sed 's/^/container: /' "$tmp/container.stdout" >&2 || true
  die "clean-run: the container did not report exactly one evidence block (begin=$begin_count end=$end_count); refusing evidence the host cannot attribute to this run"
fi
evidence_block="$(awk '
  /^clean: HIC-EVIDENCE-BEGIN$/ { inside = 1; next }
  /^clean: HIC-EVIDENCE-END$/ { inside = 0; next }
  inside { print }
' "$tmp/container.stdout")"

duplicate_fields="$(printf '%s\n' "$evidence_block" | sed -n 's/^\([a-z0-9_]*\)=.*/\1/p' | sort | uniq -d)"
[[ -z "$duplicate_fields" ]] || die "clean-run: the container reported duplicate evidence fields ($(printf '%s' "$duplicate_fields" | tr '\n' ' ')); refusing ambiguous evidence"

required_fields=(
  run_nonce container_uid app_user app_uid fusermount3 interface probe
  inject window_title window_id window_wait_s focus_method sends conversion_s
  outputs output1 output2 output3 sources alive shutdown shutdown_s
  strace_stop strace_wait_s strace_pid app_status evidence_dir evidence_dir_mode
  evidence_probe trace_path trace_sha256 trace_size trace_lines trace_owner
  trace_mode strace_err_sha256 strace_err_size
)
for field in "${required_fields[@]}"; do
  if ! printf '%s\n' "$evidence_block" | grep -q "^$field="; then
    die "clean-run: the container's evidence block is missing the field $field; refusing evidence the host cannot attribute to this run"
  fi
done

result_value() {
  printf '%s\n' "$evidence_block" | sed -n "s/^$1=//p" | head -n 1
}

nonce="$(result_value run_nonce)"
container_uid="$(result_value container_uid)"
user="$(result_value app_user)"
user_uid="$(result_value app_uid)"
fusermount_path="$(result_value fusermount3)"
interface="$(result_value interface)"
probe="$(result_value probe)"
probe_detail="$(result_value probe_detail)"
inject="$(result_value inject)"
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
shutdown_state="$(result_value shutdown)"
shutdown_s="$(result_value shutdown_s)"
strace_stop="$(result_value strace_stop)"
strace_wait_s="$(result_value strace_wait_s)"
strace_pid="$(result_value strace_pid)"
app_status="$(result_value app_status)"
evidence_dir="$(result_value evidence_dir)"
evidence_dir_mode="$(result_value evidence_dir_mode)"
evidence_probe="$(result_value evidence_probe)"
trace_path="$(result_value trace_path)"
trace_sha256="$(result_value trace_sha256)"
trace_size="$(result_value trace_size)"
trace_lines_reported="$(result_value trace_lines)"
trace_owner="$(result_value trace_owner)"
trace_mode="$(result_value trace_mode)"
strace_err_sha256="$(result_value strace_err_sha256)"
strace_err_size="$(result_value strace_err_size)"

[[ "$nonce" == "$run_nonce" ]] || die "clean-run: the container's evidence block names run nonce ${nonce:-none}, not this run's $run_nonce; refusing a report the host cannot attribute to this run"
[[ "$container_uid" == "0" ]] || die "clean-run: the container entrypoint did not report root (container_uid=${container_uid:-none}); the tracer did not outrank the audited uid"
[[ "$user_uid" == "1000" ]] || die "clean-run: expected the app to run as uid 1000, but the result reported uid ${user_uid:-unknown}"
[[ "$interface" == "lo" ]] || die "clean-run: refusing to certify: the container network was not sealed; /sys/class/net listed \"${interface:-nothing}\""
[[ "$probe" == "unreachable" ]] || die "clean-run: refusing to certify: the outbound probe to 1.1.1.1:443 succeeded inside the container"
if (( inject_network )); then
  [[ "$inject" == "yes" ]] || die "clean-run: --inject-network was requested but the container did not record an injected launch (inject=${inject:-none}); refusing to count this run as the control"
else
  [[ "$inject" == "no" ]] || die "clean-run: the container recorded an injected launch (inject=${inject:-none}) without --inject-network; refusing to certify"
fi
[[ "$outputs" == "3" ]] || die "clean-run: expected 3 JPEG outputs, but the result reported ${outputs:-none}"
[[ "$sources" == "unchanged" ]] || die "clean-run: the source fixtures were not byte-identical after conversion"
[[ "$alive" == "yes" ]] || die "clean-run: the app exited before shutdown; liveness after the output and source checks was not asserted"
[[ -n "$shutdown_state" ]] || die "clean-run: the container did not record how the app exited"
case "$strace_stop" in
  exited | sigterm | sigkill) ;;
  *) die "clean-run: the container reported an unknown strace stop state: ${strace_stop:-none}" ;;
esac
[[ "$evidence_probe" == "blocked" ]] || die "clean-run: the container did not prove the audited uid cannot write the evidence directory (evidence_probe=${evidence_probe:-none})"
[[ "$evidence_dir_mode" == "700" ]] || die "clean-run: the evidence directory is mode ${evidence_dir_mode:-none}, not 700"
[[ "$trace_owner" == "0:0" ]] || die "clean-run: the trace is owned ${trace_owner:-none}, not root; the audited uid could have written it"
[[ "$trace_mode" == "600" ]] || die "clean-run: the trace is mode ${trace_mode:-none}, not 600"
[[ "$evidence_dir" == "/run/hic-evidence" ]] || die "clean-run: the evidence directory is ${evidence_dir:-none}, not /run/hic-evidence"
[[ "$trace_path" == "$evidence_dir/hic-network.trace" ]] || die "clean-run: the trace path is ${trace_path:-none}, not in the root-owned evidence directory $evidence_dir"

trace_file="$tmp/hic-network.trace"
"$engine" cp "$container_name:$trace_path" "$trace_file" >/dev/null 2>&1 \
  || die "clean-run: could not copy the trace out of the container at $trace_path"
[[ -f "$trace_file" && ! -L "$trace_file" ]] || die "clean-run: the copied trace is not a regular file: $trace_file"
strace_err_file="$tmp/hic-network.stderr"
"$engine" cp "$container_name:$evidence_dir/hic-network.stderr" "$strace_err_file" >/dev/null 2>&1 \
  || die "clean-run: could not copy the trace stderr out of the container"

if [[ "${HIC_FORGERY_CONTROL:-0}" == "1" ]]; then
  cp -- scripts/appimage/tests/trace-clean.txt "$trace_file" || die "clean-run: forgery control could not replace the copied trace"
  echo "clean-run: forgery control: replaced $trace_file with a forged clean trace; the provenance check must refuse it" >&2
fi

host_trace_sha="$(sha256sum -- "$trace_file" | awk '{ print $1 }')"
host_trace_size="$(stat -c %s -- "$trace_file")"
host_trace_lines="$(wc -l < "$trace_file" | tr -d ' ')"
[[ "$host_trace_sha" == "$trace_sha256" ]] || die "clean-run: refusing the trace: its SHA-256 on the host ($host_trace_sha) does not match the root-side hash the container reported ($trace_sha256); the evidence cannot be attributed to this run"
[[ "$host_trace_size" == "$trace_size" ]] || die "clean-run: refusing the trace: its size on the host ($host_trace_size) does not match the root-side report ($trace_size)"
[[ "$host_trace_lines" == "$trace_lines_reported" ]] || die "clean-run: refusing the trace: its line count on the host ($host_trace_lines) does not match the root-side report ($trace_lines_reported)"
host_strace_err_sha="$(sha256sum -- "$strace_err_file" | awk '{ print $1 }')"
host_strace_err_size="$(stat -c %s -- "$strace_err_file")"
[[ "$host_strace_err_sha" == "$strace_err_sha256" ]] || die "clean-run: refusing the trace diagnostics: their SHA-256 on the host ($host_strace_err_sha) does not match the root-side report ($strace_err_sha256)"
[[ "$host_strace_err_size" == "$strace_err_size" ]] || die "clean-run: refusing the trace diagnostics: their size on the host ($host_strace_err_size) does not match the root-side report ($strace_err_size)"

shutdown_summary="SIGTERM, exited in ${shutdown_s}s"
case "$shutdown_state" in
  sigterm) ;;
  sigkill) shutdown_summary="SIGTERM then SIGKILL after 10 s" ;;
  already-exited) die "clean-run: the app exited before shutdown; no SIGTERM was sent to a live app" ;;
  *) die "clean-run: the container reported an unknown shutdown state: $shutdown_state" ;;
esac

if [[ -s "$strace_err_file" ]] && grep -q '^strace: ' "$strace_err_file"; then
  echo "clean-run: strace reported an error, so the trace cannot be trusted:" >&2
  grep '^strace: ' "$strace_err_file" >&2 || true
  exit 1
fi

audit_status=0
audit_output="$(scripts/appimage/network-audit.sh "$trace_file" 2>&1)" || audit_status=$?
audit_line="$(printf '%s\n' "$audit_output" | head -n 1)"
trace_sha="$host_trace_sha"
trace_lines="$host_trace_lines"
trace_copy=""
if [[ -n "${HIC_TRACE_COPY-}" ]]; then
  trace_copy="$(realpath -m -- "$HIC_TRACE_COPY")"
  cp -- "$trace_file" "$trace_copy" || die "clean-run: could not copy the trace to $trace_copy"
fi

echo
echo "==> Clean-box summary"
echo "artifact: $artifact_abs"
echo "sha256: $artifact_sha"
echo "image: $image_tag"
echo "image id: $image_id"
echo "base image digest: $image_digest"
echo "runtime: $runtime_version"
echo "container entrypoint: root (uid $container_uid); app: $user (uid $user_uid)"
echo "fusermount3: $fusermount_path"
echo "launch: extract-and-run (APPIMAGE_EXTRACT_AND_RUN=1, FUSE launch not traceable under ptrace)"
echo "network: none (--network none)"
echo "interface: $interface"
echo "probe: $probe"
echo "probe text: ${probe_detail:-<no output>}"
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
echo "alive: $alive (after the output and source checks)"
echo "shutdown: $shutdown_summary (strace wait status $app_status)"
echo "strace: $strace_stop after ${strace_wait_s}s (pid $strace_pid)"
echo "evidence: $evidence_dir (root-owned mode $evidence_dir_mode; uid $user_uid cannot write it: $evidence_probe)"
echo "trace: $trace_file (copied from the container after exit)"
echo "trace owner: $trace_owner mode $trace_mode"
echo "trace sha256: $trace_sha (matches the root-side report)"
echo "trace lines: $trace_lines"
[[ -z "$trace_copy" ]] || echo "trace copy: $trace_copy"
echo "$audit_line"

if (( audit_status != 0 )); then
  if (( inject_network )); then
    injected_line="$(printf '%s\n' "$audit_output" | grep -m 1 -F 'sin_addr=inet_addr("1.1.1.1")' || true)"
    if [[ -n "$injected_line" ]]; then
      echo "trace: $injected_line"
      echo "injected network control: detected (exit $audit_status)"
    else
      printf '%s\n' "$audit_output" | sed -n '2,$p' >&2
      echo "injected network control: NOT proven — the audit failed without naming the injected connect to 1.1.1.1:443" >&2
    fi
  else
    printf '%s\n' "$audit_output" | sed -n '2,$p' >&2
  fi
  exit "$audit_status"
fi

if (( inject_network )); then
  echo "injected network control: NOT detected — the audit passed although LD_PRELOAD forced an AF_INET connect to 1.1.1.1:443" >&2
  exit 1
fi

echo "clean-run: PASS (network sealed: interface $interface, probe unreachable; window \"$window_title\" after ${window_wait_s}s; 3 JPEGs in ${conversion_s}s; sources untouched; shutdown $shutdown_summary; trace root-owned, hash-verified, audited)"
