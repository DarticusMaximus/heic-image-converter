#!/usr/bin/env bash
set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/../.." && pwd)"
cd "$repo_root"

die() {
  printf '%s\n' "$*" >&2
  exit 1
}

reject() {
  local status=$1
  shift
  printf '%s\n' "$*" >&2
  exit "$status"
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
traces it from the root side; the capture lives in a root-owned directory the
audited uid cannot write, and the container's self-report is streamed over its
stdout. strace writes one file per process (-ff) in a root-owned directory; the
host copies the set out after the container exits, checks a manifest of every
file (name, size, SHA-256) against the root-side report, and refuses evidence it
cannot attribute to the run. Every process trace file must end with strace's
termination marker, and the tracer's own exit status must be the exit its launch
process recorded, so a capture cut short or a tracer that stopped early cannot
pass. The app is stopped with SIGTERM and SIGKILLed after 10 s if it does not
exit; the app's own termination record is reported as app_exit, and app_status is
0 only when the app ended under the run's own shutdown and the capture is
complete. The AppImage runtime reports its signal-terminated child as 127
(type2-runtime's EXIT_EXECERROR), so the tracer status is checked against the
launch process's recorded exit rather than required to be zero; a nonzero tracer
status the completed trace does not account for fails the run. The capture also
records io_uring_setup and io_uring_enter so a ring-submitted socket/connect is
seen. A trace that did not cover the app and a WebKit helper, that names any
socket/sockaddr family other than AF_UNIX or AF_NETLINK, or that submits an
io_uring operation, fails the run.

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
  HIC_TRACE_COPY        Host directory to copy the audited per-process trace
                        files to before the evidence directory is removed. The
                        trace is kept only when this is set; nothing outside the
                        run retains it otherwise.
  HIC_FORGERY_CONTROL   Test-only negative control. When set to 1, the host
                        replaces the copied trace set with the committed clean
                        trace before auditing it. A provenance-verified run must
                        exit non-zero; exit 0 means forged evidence was accepted.
  HIC_TRUNCATE_CONTROL  Test-only negative control. When set to 1, the host
                        drops the final record from the app's copied trace file
                        after the provenance check, so the completeness check
                        must refuse the capture. It can only fail a run.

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
trace_dir=$evidence/trace
trace_prefix=$trace_dir/hic-network.trace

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
install -d -m 0700 -o root -g root "$trace_dir"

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
  exec env APPIMAGE_EXTRACT_AND_RUN=1 strace -ff -q -e trace=network,execve,io_uring_setup,io_uring_enter -o "$trace_prefix" \
    bash -c 'printf "%s\n" "$$" > "$1"; shift; exec "$@"' hic-trace-launch "$evidence/main_tracee.pid" \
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
tracer_status=0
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
app_pid_seen=$app_pid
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
wait "$strace_pid" || tracer_status=$?
strace_pid=""

if [[ ! -d "$trace_dir" ]]; then
  echo "clean: the traced run did not write a trace directory at $trace_dir" >&2
  exit 44
fi
main_tracee_pid=""
if [[ -f "$evidence/main_tracee.pid" ]]; then
  main_tracee_pid="$(cat -- "$evidence/main_tracee.pid")"
fi
if [[ ! "$main_tracee_pid" =~ ^[0-9]+$ ]]; then
  echo "clean: the traced launch did not record the pid of its main tracee; the capture cannot be attributed to the launch" >&2
  exit 44
fi
app_trace=$trace_prefix.$app_pid_seen
main_trace=$trace_prefix.$main_tracee_pid
if [[ ! -f "$app_trace" ]]; then
  echo "clean: no trace file for the app process $app_pid_seen ($app_trace); the capture did not cover the app" >&2
  exit 49
fi
if [[ ! -f "$main_trace" ]]; then
  echo "clean: no trace file for the launch process $main_tracee_pid ($main_trace); the capture did not start with the launch" >&2
  exit 47
fi

terminal_marker() {
  awk 'NF { last = $0 } END { print last }' "$1"
}

marker_outcome() {
  local marker=$1
  if [[ "$marker" =~ ^\+\+\+\ exited\ with\ ([0-9]+)\ \+\+\+$ ]]; then
    printf 'exited-%s\n' "${BASH_REMATCH[1]}"
  elif [[ "$marker" =~ ^\+\+\+\ killed\ by\ SIG([A-Z0-9]+)(\ \(core\ dumped\))?\ \+\+\+$ ]]; then
    printf 'killed-SIG%s\n' "${BASH_REMATCH[1]}"
  else
    printf 'unterminated\n'
  fi
}

signal_status() {
  case "$1" in
    HUP) printf '129\n' ;;
    INT) printf '130\n' ;;
    QUIT) printf '131\n' ;;
    KILL) printf '137\n' ;;
    SEGV) printf '139\n' ;;
    PIPE) printf '141\n' ;;
    ALRM) printf '142\n' ;;
    TERM) printf '143\n' ;;
    *) printf '1\n' ;;
  esac
}

trace_files=0
trace_bytes=0
trace_lines=0
trace_unterminated=0
unterminated_list=""
for trace_file in "$trace_prefix".*; do
  [[ -f "$trace_file" ]] || continue
  trace_files=$((trace_files + 1))
  trace_bytes=$((trace_bytes + $(stat -c %s -- "$trace_file")))
  trace_lines=$((trace_lines + $(wc -l < "$trace_file" | tr -d ' ')))
  file_owner="$(stat -c %u:%g -- "$trace_file")"
  file_mode="$(stat -c %a -- "$trace_file")"
  if [[ "$file_owner" != "0:0" || "$file_mode" != "600" ]]; then
    echo "clean: refusing to certify: $trace_file is owned $file_owner mode $file_mode, not root mode 600" >&2
    exit 45
  fi
  file_marker="$(terminal_marker "$trace_file")"
  if [[ "$(marker_outcome "$file_marker")" == "unterminated" ]]; then
    trace_unterminated=$((trace_unterminated + 1))
    unterminated_list="$unterminated_list $(basename -- "$trace_file")"
  fi
done
if [[ "$trace_files" -eq 0 ]]; then
  echo "clean: the traced run wrote no per-process trace files in $trace_dir" >&2
  exit 44
fi
trace_owner="$(stat -c %u:%g -- "$app_trace")"
trace_mode="$(stat -c %a -- "$app_trace")"
trace_manifest_sha256="$(
  cd "$trace_dir" || exit 1
  for trace_file in hic-network.trace.*; do
    printf '%s %s %s\n' "$trace_file" "$(stat -c %s -- "$trace_file")" "$(sha256sum -- "$trace_file" | awk '{ print $1 }')"
  done | LC_ALL=C sort | sha256sum | awk '{ print $1 }'
)"
evidence_dir_mode="$(stat -c %a -- "$evidence")"
strace_err_sha256="$(sha256sum -- "$evidence/hic-network.stderr" | awk '{ print $1 }')"
strace_err_size="$(stat -c %s -- "$evidence/hic-network.stderr")"
if [[ "$evidence_dir_mode" != "700" ]]; then
  echo "clean: refusing to certify: the evidence directory is mode $evidence_dir_mode, not 700" >&2
  exit 45
fi

app_marker="$(terminal_marker "$app_trace")"
main_marker="$(terminal_marker "$main_trace")"
app_exit="$(marker_outcome "$app_marker")"
tracer_exit="$(marker_outcome "$main_marker")"
app_exit_status=0
case "$app_exit" in
  exited-*) app_exit_status="${app_exit#exited-}" ;;
  killed-SIG*) app_exit_status="$(signal_status "${app_exit#killed-SIG}")" ;;
esac
app_trace_execve=no
if grep -q 'execve(.*heic-image-converter"' "$app_trace"; then
  app_trace_execve=yes
fi

if [[ "$strace_stop" != "exited" ]]; then
  echo "clean: refusing to certify: the run stopped the tracer ($strace_stop) after the app stopped; a capture the run had to kill cannot certify the app's whole lifetime" >&2
  exit 46
fi
if [[ "$trace_unterminated" -ne 0 ]]; then
  echo "clean: refusing to certify: $trace_unterminated of $trace_files per-process trace files end without a strace termination marker:$unterminated_list; the capture was cut short" >&2
  exit 48
fi
if [[ "$app_exit" == "unterminated" ]]; then
  echo "clean: refusing to certify: the app process $app_pid_seen has no termination record in its trace file; the capture does not cover the app's whole lifetime" >&2
  exit 49
fi
if [[ "$tracer_exit" == "unterminated" ]]; then
  echo "clean: refusing to certify: the launch process $main_tracee_pid has no termination record; the tracer did not exit cleanly" >&2
  exit 47
fi
main_status=0
case "$tracer_exit" in
  exited-*) main_status="${tracer_exit#exited-}" ;;
  killed-SIG*) main_status="$(signal_status "${tracer_exit#killed-SIG}")" ;;
esac
if [[ "$main_status" != "$tracer_status" ]]; then
  echo "clean: refusing to certify: the tracer exited $tracer_status but the completed trace records its launch process $main_tracee_pid as $tracer_exit; the tracer did not exit cleanly" >&2
  exit 47
fi
app_status=0
case "$app_exit" in
  exited-0) app_status=0 ;;
  killed-SIGTERM)
    if [[ "$shutdown" == "sigterm" || "$shutdown" == "sigkill" ]]; then app_status=0; else app_status=143; fi
    ;;
  killed-SIGKILL)
    if [[ "$shutdown" == "sigkill" ]]; then app_status=0; else app_status=137; fi
    ;;
  exited-*) app_status="${app_exit#exited-}" ;;
  killed-SIG*) app_status="$(signal_status "${app_exit#killed-SIG}")" ;;
esac
if [[ "$app_status" != "0" ]]; then
  echo "clean: refusing to certify: the app process $app_pid_seen ended $app_exit (status $app_exit_status) outside the run's $shutdown shutdown; the app did not finish cleanly" >&2
  exit 50
fi

app_user="$(as_app id -un)"
echo "clean: converted 3 fixtures to JPEGs in ${conversion_s}s after $sends ctrl+Return send(s); app shutdown: $shutdown after ${shutdown_s}s (app process $app_pid_seen $app_exit); tracer: $strace_stop after ${strace_wait_s}s, status $tracer_status = launch process $main_tracee_pid $tracer_exit; trace: $trace_files files, $trace_unterminated without a termination marker"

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
echo "app_pid=$app_pid_seen"
echo "app_exit=$app_exit"
echo "app_exit_status=$app_exit_status"
echo "app_status=$app_status"
echo "app_trace_execve=$app_trace_execve"
echo "main_tracee_pid=$main_tracee_pid"
echo "strace_stop=$strace_stop"
echo "strace_wait_s=$strace_wait_s"
echo "strace_pid=$launch_strace_pid"
echo "tracer_status=$tracer_status"
echo "tracer_exit=$tracer_exit"
echo "evidence_dir=$evidence"
echo "evidence_dir_mode=$evidence_dir_mode"
echo "evidence_probe=$evidence_probe"
echo "trace_dir=$trace_dir"
echo "trace_files=$trace_files"
echo "trace_bytes=$trace_bytes"
echo "trace_lines=$trace_lines"
echo "trace_unterminated=$trace_unterminated"
echo "trace_manifest_sha256=$trace_manifest_sha256"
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
  case "$run_status" in
    46) echo "clean-run: tracer-stopped: the container stopped the tracer after the app stopped, so the capture cannot certify the app's whole lifetime" >&2 ;;
    47) echo "clean-run: tracer-incomplete: the container could not account for the tracer's exit from the completed trace" >&2 ;;
    48) echo "clean-run: trace-truncated: the container's per-process trace files did not all end with an exit marker" >&2 ;;
    49) echo "clean-run: app-not-traced: the capture did not cover the app's whole lifetime" >&2 ;;
    50) echo "clean-run: app-exit-unexpected: the app did not finish under the run's shutdown" >&2 ;;
    *) echo "clean-run: the container exited $run_status without a certifiable run" >&2 ;;
  esac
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
  app_pid app_exit app_exit_status app_status app_trace_execve main_tracee_pid
  strace_stop strace_wait_s strace_pid tracer_status tracer_exit evidence_dir
  evidence_dir_mode evidence_probe trace_dir trace_files trace_bytes trace_lines
  trace_unterminated trace_manifest_sha256 trace_owner trace_mode
  strace_err_sha256 strace_err_size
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
app_pid="$(result_value app_pid)"
app_exit="$(result_value app_exit)"
app_exit_status="$(result_value app_exit_status)"
app_status="$(result_value app_status)"
app_trace_execve="$(result_value app_trace_execve)"
main_tracee_pid="$(result_value main_tracee_pid)"
strace_stop="$(result_value strace_stop)"
strace_wait_s="$(result_value strace_wait_s)"
strace_pid="$(result_value strace_pid)"
tracer_status="$(result_value tracer_status)"
tracer_exit="$(result_value tracer_exit)"
evidence_dir="$(result_value evidence_dir)"
evidence_dir_mode="$(result_value evidence_dir_mode)"
evidence_probe="$(result_value evidence_probe)"
trace_dir="$(result_value trace_dir)"
trace_files="$(result_value trace_files)"
trace_bytes="$(result_value trace_bytes)"
trace_lines_reported="$(result_value trace_lines)"
trace_unterminated_reported="$(result_value trace_unterminated)"
trace_manifest_reported="$(result_value trace_manifest_sha256)"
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
for numeric_field in app_pid main_tracee_pid strace_pid tracer_status app_status app_exit_status trace_files trace_bytes trace_lines trace_unterminated; do
  value="$(result_value "$numeric_field")"
  [[ "$value" =~ ^[0-9]+$ ]] || die "clean-run: the container reported $numeric_field=${value:-none}, not a number; refusing evidence the host cannot interpret"
done
[[ "$strace_stop" == "exited" ]] || reject 46 "clean-run: tracer-stopped: the run had to stop the tracer ($strace_stop) after the app stopped; a capture the run had to kill cannot certify the app's whole lifetime"
[[ "$evidence_probe" == "blocked" ]] || die "clean-run: the container did not prove the audited uid cannot write the evidence directory (evidence_probe=${evidence_probe:-none})"
[[ "$evidence_dir_mode" == "700" ]] || die "clean-run: the evidence directory is mode ${evidence_dir_mode:-none}, not 700"
[[ "$trace_owner" == "0:0" ]] || die "clean-run: the trace is owned ${trace_owner:-none}, not root; the audited uid could have written it"
[[ "$trace_mode" == "600" ]] || die "clean-run: the trace is mode ${trace_mode:-none}, not 600"
[[ "$evidence_dir" == "/run/hic-evidence" ]] || die "clean-run: the evidence directory is ${evidence_dir:-none}, not /run/hic-evidence"
[[ "$trace_dir" == "$evidence_dir/trace" ]] || die "clean-run: the trace directory is ${trace_dir:-none}, not in the root-owned evidence directory $evidence_dir"

trace_host_dir="$tmp/trace"
mkdir -p "$trace_host_dir"
"$engine" cp "$container_name:$trace_dir/." "$trace_host_dir/" >/dev/null 2>&1 \
  || die "clean-run: could not copy the trace set out of the container at $trace_dir"
strace_err_file="$tmp/hic-network.stderr"
"$engine" cp "$container_name:$evidence_dir/hic-network.stderr" "$strace_err_file" >/dev/null 2>&1 \
  || die "clean-run: could not copy the trace stderr out of the container"

unexpected="$(find "$trace_host_dir" -mindepth 1 -maxdepth 1 ! -type f -print -quit)"
[[ -z "$unexpected" ]] || die "clean-run: the copied trace set contains something that is not a regular file: $unexpected"
host_trace_files=0
for f in "$trace_host_dir"/hic-network.trace.*; do
  [[ -f "$f" ]] || continue
  host_trace_files=$((host_trace_files + 1))
done
[[ "$host_trace_files" -eq "$trace_files" ]] || die "clean-run: the copied trace set has $host_trace_files per-process files, but the root-side report names $trace_files; the evidence cannot be attributed to this run"

if [[ "${HIC_FORGERY_CONTROL:-0}" == "1" ]]; then
  rm -f -- "$trace_host_dir"/hic-network.trace.*
  cp -- scripts/appimage/tests/trace-clean.txt "$trace_host_dir/hic-network.trace.1" || die "clean-run: forgery control could not replace the copied trace set"
  echo "clean-run: forgery control: replaced the copied trace set with a forged clean trace; the provenance check must refuse it" >&2
fi

host_manifest="$(cd "$trace_host_dir" && for f in hic-network.trace.*; do
  printf '%s %s %s\n' "$f" "$(stat -c %s -- "$f")" "$(sha256sum -- "$f" | awk '{ print $1 }')"
done | LC_ALL=C sort | sha256sum | awk '{ print $1 }')"
[[ "$host_manifest" == "$trace_manifest_reported" ]] || die "clean-run: refusing the trace: its manifest on the host ($host_manifest) does not match the root-side manifest the container reported ($trace_manifest_reported); the evidence cannot be attributed to this run"

if [[ "${HIC_TRUNCATE_CONTROL:-0}" == "1" ]]; then
  truncated="$trace_host_dir/hic-network.trace.$app_pid"
  [[ -f "$truncated" ]] || die "clean-run: truncation control could not find the app trace file $truncated"
  sed -i '$d' -- "$truncated" || die "clean-run: truncation control could not drop the final record"
  echo "clean-run: truncation control: dropped the final record from $truncated after the provenance check; the completeness check must refuse it" >&2
fi

terminal_marker() {
  awk 'NF { last = $0 } END { print last }' "$1"
}

is_terminal_marker() {
  [[ "$1" =~ ^\+\+\+\ (exited\ with\ [0-9]+|killed\ by\ SIG[A-Z0-9]+)(\ \(core\ dumped\))?\ \+\+\+$ ]]
}

host_unterminated=0
for f in "$trace_host_dir"/hic-network.trace.*; do
  [[ -f "$f" ]] || continue
  marker="$(terminal_marker "$f")"
  if ! is_terminal_marker "$marker"; then
    host_unterminated=$((host_unterminated + 1))
    printf 'clean-run:   %s: last record is not a termination marker: %.100s\n' "$(basename -- "$f")" "$marker" >&2
  fi
done
[[ "$host_unterminated" -eq 0 ]] || reject 48 "clean-run: trace-truncated: $host_unterminated of $host_trace_files per-process trace files end without an exit marker; the capture was cut short, so it cannot certify the app's whole lifetime"

app_trace="$trace_host_dir/hic-network.trace.$app_pid"
main_trace="$trace_host_dir/hic-network.trace.$main_tracee_pid"
[[ -f "$app_trace" ]] || reject 49 "clean-run: app-not-traced: no trace file for the app process $app_pid; the capture did not cover the app"
[[ -f "$main_trace" ]] || reject 47 "clean-run: tracer-incomplete: no trace file for the launch process $main_tracee_pid; the capture did not start with the launch"
app_marker="$(terminal_marker "$app_trace")"
main_marker="$(terminal_marker "$main_trace")"
case "$app_marker" in
  "+++ exited with 0 +++" | "+++ killed by SIGTERM +++" | "+++ killed by SIGKILL +++") ;;
  *) reject 50 "clean-run: app-exit-unexpected: the app process $app_pid ended \"$app_marker\", not under the run's $shutdown_state shutdown" ;;
esac
[[ "$app_marker" == *"$(printf '%s' "$app_exit" | sed 's/^exited-/exited with /; s/^killed-SIG/killed by SIG/')"* ]] \
  || reject 49 "clean-run: app-exit-mismatch: the app process $app_pid ended \"$app_marker\" on the host but the container reported $app_exit"
[[ "$app_trace_execve" == "yes" ]] || reject 49 "clean-run: app-not-traced: the app trace file does not contain the app binary's execve; the capture did not cover the app"

expected_tracer_status=0
case "$main_marker" in
  "+++ exited with "*) expected_tracer_status="${main_marker#+++ exited with }"; expected_tracer_status="${expected_tracer_status% +++}" ;;
  "+++ killed by SIGTERM +++") expected_tracer_status=143 ;;
  "+++ killed by SIGKILL +++") expected_tracer_status=137 ;;
  *) reject 47 "clean-run: tracer-incomplete: the launch process $main_tracee_pid ended \"$main_marker\", not a clean exit" ;;
esac
[[ "$expected_tracer_status" == "$tracer_status" ]] \
  || reject 47 "clean-run: tracer-status-mismatch: the run waited on the tracer and got $tracer_status, but the completed trace records the launch process $main_tracee_pid as \"$main_marker\"; the tracer did not exit cleanly"
case "$tracer_exit" in
  exited-*) ;;
  *) reject 47 "clean-run: tracer-status-unexpected: the container reported the launch process exit as $tracer_exit, which is not a normal exit" ;;
esac
[[ "$app_status" == "0" ]] || reject 50 "clean-run: app-status-unexpected: the container reported app_status $app_status (app $app_exit, status $app_exit_status); the app did not finish cleanly"
[[ "$trace_unterminated_reported" == "0" ]] || reject 48 "clean-run: trace-truncated: the container reported $trace_unterminated_reported unterminated trace files"

trace_file="$tmp/hic-network.trace"
: > "$trace_file"
trace_lines=0
for pid in $(for f in "$trace_host_dir"/hic-network.trace.*; do basename -- "$f"; done | sed 's/.*\.//' | sort -n); do
  cat -- "$trace_host_dir/hic-network.trace.$pid" >> "$trace_file"
  trace_lines=$((trace_lines + $(wc -l < "$trace_host_dir/hic-network.trace.$pid" | tr -d ' ')))
done
[[ "$trace_lines" == "$trace_lines_reported" ]] || die "clean-run: refusing the trace: its line count on the host ($trace_lines) does not match the root-side report ($trace_lines_reported)"
host_trace_bytes=0
for f in "$trace_host_dir"/hic-network.trace.*; do
  [[ -f "$f" ]] || continue
  host_trace_bytes=$((host_trace_bytes + $(stat -c %s -- "$f")))
done
[[ "$host_trace_bytes" == "$trace_bytes" ]] || die "clean-run: refusing the trace: its size on the host ($host_trace_bytes) does not match the root-side report ($trace_bytes)"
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
trace_copy=""
if [[ -n "${HIC_TRACE_COPY-}" ]]; then
  trace_copy="$(realpath -m -- "$HIC_TRACE_COPY")"
  mkdir -p -- "$trace_copy" || die "clean-run: could not create the trace copy directory $trace_copy"
  cp -a -- "$trace_host_dir"/. "$trace_copy"/ || die "clean-run: could not copy the trace set to $trace_copy"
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
echo "shutdown: $shutdown_summary; app process $app_pid ended $app_exit (status $app_exit_status)"
echo "app: $app_exit during this run's $shutdown_state shutdown; capture complete; app_status $app_status"
echo "tracer: $strace_stop after ${strace_wait_s}s (pid $strace_pid); status $tracer_status = launch process $main_tracee_pid exit $tracer_exit"
echo "evidence: $evidence_dir (root-owned mode $evidence_dir_mode; uid $user_uid cannot write it: $evidence_probe)"
echo "trace: $trace_file (concatenated from the per-process files copied after exit)"
echo "trace set: $trace_files files in $trace_dir; $host_trace_bytes bytes; every file terminated; owner $trace_owner mode $trace_mode"
echo "trace manifest sha256: $host_manifest (matches the root-side report)"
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

echo "clean-run: PASS (network sealed: interface $interface, probe unreachable; window \"$window_title\" after ${window_wait_s}s; 3 JPEGs in ${conversion_s}s; sources untouched; shutdown $shutdown_summary; app_status 0 (app $app_exit, tracer status $tracer_status explained by the launch process's own exit); $trace_files root-owned trace files, every one terminated, manifest-verified, audited)"
