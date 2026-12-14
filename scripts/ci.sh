#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'EOF'
Usage: scripts/ci.sh <subcommand>

Subcommands:
  trust     Verify the committed codec archives, any extracted libraries, the vendored heif-rs lock
            entry, and the IT one-pager's content rules (scripts/verify-one-pager.sh)
  frontend  Run the frontend tests (npm test) and frontend build (npm run build)
  rust      Run Rust formatting checks (cargo fmt --check) and tests (cargo test --locked)
  build     Run the Tauri release build without bundling, passing --locked to cargo
  offline   Prove the Rust gate builds and tests with no route to the network: clone HEAD into a
            throwaway directory, then run scripts/ci.sh rust inside a network namespace (needs
            unshare -rn or bwrap). Not part of `all`. CI_OFFLINE_DIR picks the working directory
            and needs about 8 GiB free; point it at a disk-backed path when the default is a small
            tmpfs. Refuses to run when HEIF_BINARIES_DIR or CARGO_TARGET_DIR is set, because either
            one changes which codec bytes and which build tree a PASS would describe
  package   Build the distributable AppImage from HEAD inside the pinned image, refusing to
            bundle when the committed dependency inventory is stale (the drift check runs
            after npm ci and before tauri build), check it including the embedded content
            security policies (the production policy carries no dev origins, the dev policy
            occurs once), then prove the runtime: launch it as uid 1000 in the clean desktop
            image with the network removed and wait for its window, require the host audit of
            the strace capture to PASS with zero IP sockets, require the parser selftest to
            pass, and require the injected network control (a shim forced into the app with
            LD_PRELOAD that opens an AF_INET connect) to make the audit FAIL after a
            successful conversion. The first step is the production-CSP config test
            (cargo test --locked --lib production_csp), so a policy naming a development
            origin fails before the build starts. The artifact carries the licence set and
            the dependency inventory under /usr/share/doc/heic-image-converter/. Not part of
            `all`. Local-only. Needs cargo, a container engine (HIC_CONTAINER_ENGINE,
            default docker, else podman), and git, tar, sha256sum, file, readelf.
            CI_PACKAGE_DIR picks the workspace and needs about 12 GiB free; it must be
            outside the repository. Refuses a dirty tree: the artifact is built from HEAD
            only
  package-windows
            Windows-only (Git Bash or MSYS2 on Windows). Build the x64 release exe from a clean
            HEAD, generate the Windows dependency inventory into a throwaway workspace, then
            stage the exe and nine documents (LICENSE, THIRD-PARTY-NOTICES.md, the generated
            inventory, IT-ONE-PAGER.md, and the five files under licenses/), zip them so the
            archive has one top-level folder, extract that zip and recompute every SHA-256, then
            write the zip and its .sha256 to src-tauri/target/windows/. An unexpected DLL beside
            the exe fails; WebView2Loader.dll is staged when the build emits it so the package
            stays runnable. The zip is written entry by entry with System.IO.Compression, so its
            entry names use forward slashes on Windows PowerShell 5.1 and PowerShell 7 alike and
            the archive has one top-level folder on any extractor. Requires a clean tree and
            npm ci first. Not part of `all`
  all       Run trust, then frontend, then rust, then build; stop at the first failure

Options:
  -h, --help  Show this help and exit

The script installs nothing: run npm ci first on a fresh checkout.
EOF
}

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"
cd "$repo_root"

die() {
  printf '%s\n' "$*" >&2
  exit 1
}

trust() {
  echo "==> Codec trust gate"
  local log
  log="$(mktemp "${TMPDIR:-/tmp}/heif-trust.XXXXXX")"
  if ! scripts/heif-artifacts.sh verify 2>&1 | tee "$log"; then
    rm -f "$log"
    echo "trust gate: the artifact verifier failed" >&2
    return 1
  fi
  if ! grep -qE '^heif-artifacts: verified 4 committed archives, [0-9]+ extracted libraries$' "$log"; then
    rm -f "$log"
    echo "trust gate: the verifier did not report the four committed archives; refusing to certify" >&2
    return 1
  fi
  rm -f "$log"

  # Cargo.lock: exactly one heif-rs entry, version 26.10.3, no source or checksum. The block for a package runs from
  # its `name =` line to the next `[[package]]`, so this reads the lock as text and needs no jq, python3, or build.
  local lock="src-tauri/Cargo.lock"
  local blocks count version
  blocks="$(awk '
    /^name = "heif-rs"$/ { inside = 1 }
    inside && /^\[\[package\]\]$/ { inside = 0; next }
    inside { print }
  ' "$lock")"
  count="$(awk '/^name = "heif-rs"$/{n++} END{print n + 0}' <<<"$blocks")"

  if [[ "$count" -eq 0 ]]; then
    echo "trust gate: Cargo.lock has no heif-rs package entry" >&2
    return 1
  fi
  if [[ "$count" -ne 1 ]]; then
    echo "trust gate: Cargo.lock has $count heif-rs package entries; expected 1" >&2
    return 1
  fi
  version="$(awk -F'"' '/^version = /{print $2; exit}' <<<"$blocks")"
  if [[ "$version" != "26.10.3" ]]; then
    echo "trust gate: heif-rs is locked to $version; expected 26.10.3" >&2
    return 1
  fi
  if grep -q '^source = ' <<<"$blocks"; then
    echo "trust gate: heif-rs resolves from a registry source; expected the vendored path package" >&2
    return 1
  fi
  if grep -q '^checksum = ' <<<"$blocks"; then
    echo "trust gate: heif-rs carries a registry checksum; expected the vendored path package" >&2
    return 1
  fi

  echo "trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)"

  echo "==> IT one-pager content check"
  if ! scripts/verify-one-pager.sh; then
    echo "trust gate: the one-pager content check failed; see the rule named above" >&2
    return 1
  fi
  echo "trust gate: the one-pager matches its rules"

  echo "trust gate: PASS"
}

frontend() {
  echo "==> Frontend tests"
  npm test
  echo "==> Frontend build"
  npm run build
}

rust() {
  echo "==> Rust formatting"
  ( cd src-tauri && cargo fmt --check )
  echo "==> Rust tests"
  ( cd src-tauri && cargo test --locked )
}

build() {
  echo "==> Tauri release build (no bundle)"
  npm run tauri -- build --no-bundle -- --locked
}

package() {
  echo "==> AppImage package gate"

  # The artifact check can only see the policy bytes inside the built binary, and
  # only after the whole build. This test reads src-tauri/tauri.conf.json before
  # the build starts, so a policy naming a development origin fails in seconds
  # instead of after the container build and bundle.
  echo "==> Production CSP config test (before the build)"
  command -v cargo >/dev/null 2>&1 \
    || die "package gate: cargo is not on PATH; the production-CSP config test must run before the build"
  ( cd src-tauri && cargo test --locked --lib production_csp )

  scripts/appimage/build.sh

  local artifact
  shopt -s nullglob
  local -a found=(src-tauri/target/appimage/*.AppImage)
  shopt -u nullglob
  if [[ "${#found[@]}" -ne 1 ]]; then
    die "package gate: expected exactly one AppImage in src-tauri/target/appimage; found ${#found[@]}"
  fi
  artifact="${found[0]}"

  [[ -x scripts/appimage/check.sh ]] || die "package gate: scripts/appimage/check.sh is missing or not executable; refusing to certify the artifact unchecked"
  echo "==> AppImage artifact checks"
  scripts/appimage/check.sh "$artifact"

  [[ -x scripts/appimage/clean-run.sh ]] || die "package gate: scripts/appimage/clean-run.sh is missing or not executable; refusing to certify the artifact unlaunched"
  echo "==> Clean-box launch"
  scripts/appimage/clean-run.sh "$artifact"

  echo "==> Network audit parser selftest"
  scripts/appimage/network-audit.sh --selftest

  echo "==> Injected network control (must fail)"
  local inject_log inject_status=0
  inject_log="$(mktemp "${TMPDIR:-/tmp}/heic-inject.XXXXXX")"
  if scripts/appimage/clean-run.sh "$artifact" --inject-network >"$inject_log" 2>&1; then
    rm -f "$inject_log"
    die "package gate: the injected network call was not detected: clean-run.sh --inject-network exited 0"
  else
    inject_status=$?
  fi

  if ! grep -q '^network audit: FAIL' "$inject_log"; then
    tail -n 40 "$inject_log" >&2
    rm -f "$inject_log"
    die "package gate: the injected run failed (exit $inject_status) without the network audit reporting a failure; an unrelated failure is not a detection"
  fi
  if ! grep -qF 'sin_addr=inet_addr("1.1.1.1")' "$inject_log"; then
    tail -n 40 "$inject_log" >&2
    rm -f "$inject_log"
    die "package gate: the injected run failed (exit $inject_status) without the audit flagging the injected connect to 1.1.1.1:443; an unrelated failure is not a detection"
  fi
  if ! awk '
    /^outputs: 3$/ { seen_outputs = NR }
    /^network audit: FAIL/ { seen_fail = NR }
    END { exit (seen_outputs && seen_fail && seen_outputs < seen_fail) ? 0 : 1 }
  ' "$inject_log"; then
    tail -n 40 "$inject_log" >&2
    rm -f "$inject_log"
    die "package gate: the injected run did not report three converted outputs before the audit failure; the control must fail after a successful conversion"
  fi
  rm -f "$inject_log"
  echo "package gate: injected run exit $inject_status (expected non-zero, after 3 outputs)"
  echo "network control: the injected call was detected"

  echo "package gate: PASS (artifact: $artifact)"
}

package_windows() {
  echo "==> Windows portable zip gate"

  local uname_s
  uname_s="$(uname -s)"
  case "$uname_s" in
    MINGW* | MSYS* | CYGWIN*) ;;
    *)
      die "package-windows: this gate is Windows-only (uname -s is '$uname_s'); run it from Git Bash or MSYS2 on Windows"
      ;;
  esac

  local shell_cmd=""
  if command -v pwsh >/dev/null 2>&1; then
    shell_cmd="pwsh"
  elif command -v powershell >/dev/null 2>&1; then
    shell_cmd="powershell"
  else
    die "package-windows: neither pwsh nor powershell is on PATH; install PowerShell 7 (pwsh) or use Windows PowerShell (powershell)"
  fi

  # The workspace lives and dies inside one subshell: this script's EXIT trap
  # already belongs to the offline gate, and a second script-scope `trap ... EXIT`
  # would replace it. The subshell's trap removes the workspace on success and
  # on failure alike.
  (
    workspace="$(mktemp -d "${TMPDIR:-/tmp}/heic-windows.XXXXXX")"
    trap 'rm -rf -- "$workspace"' EXIT
    inventory="$workspace/inventory.md"

    echo "==> Windows dependency inventory"
    scripts/appimage/dependencies.sh --write-target x86_64-pc-windows-msvc "$inventory"

    one_pager_sha256="$(sha256sum IT-ONE-PAGER.md | awk '{ print $1 }')"
    [[ "$one_pager_sha256" =~ ^[0-9a-fA-F]{64}$ ]] \
      || die "package-windows: sha256sum produced no 64-hex one-pager hash (got '$one_pager_sha256')"
    echo "one-pager SHA-256: $one_pager_sha256"

    "$shell_cmd" -NoLogo -NoProfile -ExecutionPolicy Bypass -File scripts/windows/package.ps1 \
      -Inventory "$inventory" -OnePagerSha256 "$one_pager_sha256"

    # Verify the finished zip, not the staged tree: this is the artefact a user
    # unzips. package.ps1 guarantees exactly one zip after a successful run;
    # assert it anyway so a stale or extra file cannot make this check describe
    # the wrong archive.
    local zip_count=0 artifact_zip=""
    local candidate
    for candidate in src-tauri/target/windows/*.zip; do
      [[ -e "$candidate" ]] || continue
      zip_count=$((zip_count + 1))
      artifact_zip="$candidate"
    done
    [[ "$zip_count" -eq 1 ]] \
      || die "package-windows: expected exactly one zip in src-tauri/target/windows, found $zip_count"

    local artifact_dir="$workspace/artifact"
    mkdir -p "$artifact_dir"
    if command -v unzip >/dev/null 2>&1; then
      unzip -q "$artifact_zip" -d "$artifact_dir"
    else
      local zip_win artifact_win
      zip_win="$(cygpath -w "$artifact_zip")"
      artifact_win="$(cygpath -w "$artifact_dir")"
      "$shell_cmd" -NoLogo -NoProfile -Command \
        "Expand-Archive -LiteralPath '$zip_win' -DestinationPath '$artifact_win' -Force"
    fi

    local -a top_dirs
    shopt -s nullglob
    top_dirs=("$artifact_dir"/*/)
    shopt -u nullglob
    [[ "${#top_dirs[@]}" -eq 1 ]] \
      || die "package-windows: the extracted artifact has ${#top_dirs[@]} top-level folders; expected 1"

    local sums_out
    if ! sums_out="$( cd "${top_dirs[0]}" && sha256sum -c licenses/SHA256SUMS 2>&1 )"; then
      printf '%s\n' "$sums_out" >&2
      die "package-windows: licenses/SHA256SUMS inside $artifact_zip does not verify; the licence paperwork in the artifact is not the bytes the sums describe"
    fi
    echo "artifact licence sums: verified ($artifact_zip)"
  )
}

# State for the offline gate's EXIT trap. Both live at script scope because a trap
# cannot see a variable that only ever existed in a function's local scope: on a
# `set -e` exit out of `offline` such a trap would find nothing and leave the
# throwaway clone behind.
offline_clone_dir=""
offline_running=0
cleanup_offline() {
  local status=$?
  # One closing line on every path: a failure must never look like a run that
  # simply had nothing to say. The PASS line is printed by `offline` itself.
  if [[ "$status" -ne 0 && "$offline_running" -eq 1 ]]; then
    echo "offline gate: FAIL (exit $status)" >&2
  fi
  if [[ -n "$offline_clone_dir" && -d "$offline_clone_dir" ]]; then
    rm -rf -- "$offline_clone_dir"
  fi
}
trap cleanup_offline EXIT

offline() {
  offline_running=1

  # An inherited override steers the build away from the bytes this gate claims
  # to prove, and nothing later in the transcript would say so. Refuse before the
  # disk check and the clone: a run that cannot describe what it certified must
  # not start. Both variables are reported in one pass so a machine with both set
  # learns about both.
  local overrides_set=0
  if [[ -n "${HEIF_BINARIES_DIR-}" ]]; then
    echo "offline gate: HEIF_BINARIES_DIR is set to \"$HEIF_BINARIES_DIR\": it bypasses the committed bundle manifest and its hashes, so a green result would not prove the committed codec bytes" >&2
    overrides_set=1
  fi
  if [[ -n "${CARGO_TARGET_DIR-}" ]]; then
    echo "offline gate: CARGO_TARGET_DIR is set to \"$CARGO_TARGET_DIR\": it moves the build out of the clone, so the copy this gate proves is not the one the clone builds" >&2
    overrides_set=1
  fi
  if [[ "$overrides_set" -eq 1 ]]; then
    echo "offline gate: refusing to certify with an override set; rerun with: env -u HEIF_BINARIES_DIR -u CARGO_TARGET_DIR ./scripts/ci.sh offline" >&2
    exit 1
  fi

  local rev short_rev
  rev="$(git -C "$repo_root" rev-parse HEAD)"
  short_rev="$(git -C "$repo_root" rev-parse --short HEAD)"
  # The clone carries committed files only, so a dirty tree is not what gets
  # proven. Say so rather than silently certifying something else.
  if [[ -n "$(git -C "$repo_root" status --porcelain)" ]]; then
    echo "offline gate: working tree is dirty; this run proves HEAD $short_rev only" >&2
  fi

  # 8 GiB is the measured floor, not a guess: this checkout's accumulated
  # src-tauri/target/debug is 6.4 GB, of which 5.0 GB is deps/, so a cold test
  # build needs that order. An ENOSPC partway through must never be mistaken for
  # an offline failure, so the floor refuses before anything is cloned.
  local work_dir avail_kib avail_gib
  work_dir="${CI_OFFLINE_DIR:-${TMPDIR:-/tmp}}"
  [[ -d "$work_dir" ]] || die "offline gate: CI_OFFLINE_DIR is not a directory: $work_dir"
  # -P is the POSIX output format: one line per filesystem, so a long device name
  # cannot wrap the row and shift the fields. Field 4 is the available 1 KiB blocks.
  avail_kib="$(df -Pk "$work_dir" | awk 'NR == 2 { print $4 }')"
  [[ "$avail_kib" =~ ^[0-9]+$ ]] || die "offline gate: cannot read free space for $work_dir from df"
  avail_gib=$((avail_kib / 1048576))
  if ((avail_kib < 8 * 1048576)); then
    echo "offline gate: only ${avail_gib} GiB free in $work_dir; a cold Rust test build needs about 8 GiB" >&2
    echo "offline gate: set CI_OFFLINE_DIR to a disk-backed path with room, e.g. $HOME/.cache/offline-gate" >&2
    exit 1
  fi
  if ((avail_kib < 12 * 1048576)); then
    echo "offline gate: warning: only ${avail_gib} GiB free in $work_dir; a full cold target can reach 12 GiB" >&2
  fi
  echo "offline gate: work dir: $work_dir (${avail_gib} GiB free)"

  offline_clone_dir="$(mktemp -d "${work_dir%/}/offline-gate.XXXXXX")"
  echo "offline gate: clone: $offline_clone_dir/repo"
  # --no-hardlinks: the clone must not lean on the source repository's object
  # store, so the build cannot read a file the clone itself lacks.
  git clone --quiet --no-hardlinks "$repo_root" "$offline_clone_dir/repo"

  # A clone of HEAD carries no ignored files. If one of these appears anyway, the
  # clone is not the clean checkout this gate claims to prove.
  local path
  for path in node_modules dist src-tauri/target; do
    if [[ -e "$offline_clone_dir/repo/$path" ]]; then
      die "offline gate: the clone contains $path; it is not a clean checkout"
    fi
  done

  # The wrapper is kept as an array so the probe and the gate run through exactly
  # the same command. Each candidate is probed with a harmless command first: a
  # wrapper that cannot even start looks like isolation, and must not.
  local -a iso=()
  local iso_name=""
  if unshare -rn true >/dev/null 2>&1; then
    iso=(unshare -rn)
    iso_name="unshare -rn"
  elif bwrap --unshare-net --dev-bind / / true >/dev/null 2>&1; then
    iso=(bwrap --unshare-net --dev-bind / /)
    iso_name="bwrap --unshare-net"
  else
    die "offline gate: no network isolation available (need unshare -rn or bwrap)"
  fi

  # The probe uses a literal IP so neither DNS nor a proxy can fake the result.
  local probe_cmd="timeout 5 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443'"
  local -a probe=(timeout 5 bash -c 'exec 3<>/dev/tcp/1.1.1.1/443')

  # Everything the positive control depends on, printed before it runs, so a
  # saved transcript explains itself.
  echo "offline gate: HEAD $rev"
  echo "offline gate: isolation: $iso_name"
  # Which bytes and which tree, stated before the build rather than inferred
  # after it. The clone path is printed so the two paths are checkable, and both
  # overrides are named as unset because the check at the top of this function is
  # what makes that true.
  echo "offline gate: codec source: $offline_clone_dir/repo/src-tauri/vendor/heif-bundles/manifest.json (committed archives; HEIF_BINARIES_DIR unset)"
  echo "offline gate: target: $offline_clone_dir/repo/src-tauri/target (inside the clone; CARGO_TARGET_DIR unset)"
  echo "offline gate: positive control (outside the sandbox): $probe_cmd"
  echo "offline gate: positive control (inside the sandbox): $iso_name $probe_cmd"

  # bash 3.2 — the /bin/bash macOS ships — aborts an array expansion under
  # `set -u` when the array holds no elements, where bash 4.4+ expands to
  # nothing. Both arrays are assigned by this point, so these are assertions as
  # much as guards: they turn a would-be `unbound variable` abort into a named
  # line, and they keep the expansions below safe on the older shell.
  if [[ ${#iso[@]} -eq 0 ]]; then
    die "offline gate: internal error: the isolation wrapper command is empty; refusing to certify"
  fi
  if [[ ${#probe[@]} -eq 0 ]]; then
    die "offline gate: internal error: the network probe command is empty; refusing to certify"
  fi

  # The outside run goes first on purpose. On a machine with no working network,
  # the inside probe would fail for a reason that has nothing to do with the
  # wrapper, and the run would certify nothing. It also proves the wrapper can
  # find bash and timeout, which an unreachable sandbox would otherwise hide.
  if ! "${probe[@]}" >/dev/null 2>&1; then
    die "offline gate: positive control cannot reach the network outside the sandbox; refusing to certify"
  fi
  if "${iso[@]}" "${probe[@]}" >/dev/null 2>&1; then
    die "offline gate: the sandbox still reaches the network; refusing to certify"
  fi
  echo "offline gate: sandbox verified unreachable (positive control)"

  # Two enforcement layers, and neither is sufficient alone. CARGO_NET_OFFLINE=true
  # makes Cargo refuse the network with a readable error, but it does not govern
  # what build.rs spawns. The namespace makes the refusal binding on everything
  # the build runs. Together they prove the claim.
  #
  # `-u` scrubs the two overrides in the child as well, even though the check at
  # the top of this function already refused them: a variable exported between
  # that check and this line would otherwise reach the build, and a build steered
  # by either is not the one this gate certifies.
  #
  # The clone's own committed scripts/ci.sh is what runs, so the committed gate is
  # what gets proven. The script's `set -o pipefail` makes this pipeline's status
  # the gate's status, so `tee` cannot launder a failure.
  local log="$offline_clone_dir/rust-gate.log"
  echo "==> Rust gate in the clone (CARGO_NET_OFFLINE=true)"
  if ! ( cd "$offline_clone_dir/repo" \
         && "${iso[@]}" env -u HEIF_BINARIES_DIR -u CARGO_TARGET_DIR CARGO_NET_OFFLINE=true ./scripts/ci.sh rust ) \
       2>&1 | tee "$log"; then
    tail -n 40 "$log" >&2
    exit 1
  fi
  # A committed artifact that quietly became a download makes the build pass for
  # the wrong reason. Feature 02's rule is an assertion here, not an eyeballed log.
  if grep -q "heif-rs: downloading" "$log"; then
    die "offline gate: a codec download was attempted"
  fi

  # Read HEAD from the clone, not from the value captured above, so this line can
  # never disagree with what was actually built.
  local clone_rev
  clone_rev="$(git -C "$offline_clone_dir/repo" rev-parse HEAD)"
  echo "offline gate: PASS (HEAD $clone_rev, isolation: $iso_name)"
}

case "${1-}" in
  trust)
    trust
    ;;
  frontend)
    frontend
    ;;
  rust)
    rust
    ;;
  build)
    build
    ;;
  package)
    package
    ;;
  package-windows)
    package_windows
    ;;
  offline)
    offline
    ;;
  all)
    trust
    frontend
    rust
    build
    ;;
  -h | --help)
    usage
    exit 0
    ;;
  "")
    usage >&2
    exit 2
    ;;
  *)
    echo "Unknown subcommand: $1" >&2
    usage >&2
    exit 2
    ;;
esac
