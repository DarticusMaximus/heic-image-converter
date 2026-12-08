#!/usr/bin/env bash
# Enforce the measured scale bar: the 200- and 1,000-image protocol on a real
# disk, with HIC_SCALE_ENFORCE=1 so any FAIL verdict panics.
#
# This is a local, recorded benchmark and is never a CI job (feature 06,
# decision 3): a shared runner cannot produce a meaningful wall clock, and the
# run needs ~7 minutes plus gigabytes of scratch space.
#
# Protocol the driver measures (decision 2): JPEG output at Balanced, no resize
# cap, overwrite off, same real disk. Cold is measured, not assumed (decision 6):
# the batch is evicted and probed with mincore again immediately before
# convert_all, after the scan, so the conversion starts from the state the
# transcript records. The driver prints the machine fingerprint on every run, so
# a non-reference number is never mistaken for the bar.
#
# Ownership: the root must be a directory named `hic-scale`. The driver writes a
# `.hic-scale-root` sentinel on first use; this script and the driver both refuse
# to create or delete batch/, batch-200/, or out-* without it. A failed run's
# out-* trees and .part files are removed on exit unless HIC_SCALE_KEEP=1.
set -euo pipefail

# Resolve the repository from this script's own location, so the check runs from
# any directory.
script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd -- "$script_dir/.." && pwd -P)"

# The driver's own resolution order is HIC_SCALE_DIR -> $XDG_CACHE_HOME/hic-scale
# -> $HOME/.cache/hic-scale. This script pins the same root explicitly so the
# free-space and tmpfs checks judge the directory the run will actually use.
scale_dir="${HIC_SCALE_DIR:-$HOME/.cache/hic-scale}"
if [[ "$scale_dir" != /* ]]; then
  echo "scale-check: HIC_SCALE_DIR must be an absolute path, got '$scale_dir'" >&2
  exit 1
fi
export HIC_SCALE_DIR="$scale_dir"

# Resolve the root without creating it yet, so refusing a root inside the
# checkout leaves nothing behind. `realpath -m` canonicalizes the existing
# prefix (resolving a symlink onto tmpfs or into the repository) and appends the
# missing components.
scale_root="$(realpath -m -- "$scale_dir")"

# Refuse a root inside the checkout: a generated batch there would show up in
# git status and could be committed. Compare resolved paths, so a symlink cannot
# slip past the check.
case "$scale_root/" in
  "$repo_root"/*)
    echo "scale-check: refusing the scale root $scale_root" >&2
    echo "  it is inside the repository $repo_root; generated batches live outside it." >&2
    echo "  Set HIC_SCALE_DIR to an absolute path outside the checkout." >&2
    exit 1
    ;;
esac

# The harness only creates and deletes `batch/`, `batch-200/`, and `out-*` under
# a directory named `hic-scale`. Refuse any other leaf name before the root is
# created, so `HIC_SCALE_DIR=$HOME` can never reach the cleanup path.
scale_leaf="$(basename -- "$scale_root")"
if [[ "$scale_leaf" != "hic-scale" ]]; then
  echo "scale-check: refusing the scale root $scale_root" >&2
  echo "  it ends in '$scale_leaf', not 'hic-scale'; the harness only creates and deletes" >&2
  echo "  batch/, batch-200/, and out-* under a directory named hic-scale." >&2
  echo "  Set HIC_SCALE_DIR to an absolute path whose last component is hic-scale." >&2
  exit 1
fi

# Only a root this script creates is claimed automatically below. An existing
# directory must already carry the harness's sentinel.
root_existed=0
if [[ -e "$scale_root" ]]; then
  root_existed=1
fi

# Refuse tmpfs/ramfs unless the caller opts in: a tmpfs wall clock is not a
# real-disk number and must never be presented as the bar. The driver repeats
# this guard; failing here is just an earlier, clearer message. The root may not
# exist yet (mkdir comes after this refusal, so a refused tmpfs run leaves no
# empty directory behind), so the nearest existing ancestor is the probe.
probe_dir="$scale_root"
while [[ ! -e "$probe_dir" ]]; do
  probe_parent="$(dirname -- "$probe_dir")"
  if [[ "$probe_parent" == "$probe_dir" ]]; then
    break
  fi
  probe_dir="$probe_parent"
done
filesystem="$(stat -f -c '%T' -- "$probe_dir" 2>/dev/null || echo unknown)"
case "$filesystem" in
  tmpfs | ramfs)
    if [[ "${HIC_SCALE_ALLOW_TMPFS:-}" != "1" ]]; then
      echo "scale-check: refusing the scale root $scale_root on $filesystem" >&2
      echo "  a $filesystem wall clock is not the real-disk bar." >&2
      echo "  Choose a real filesystem, or set HIC_SCALE_ALLOW_TMPFS=1 to accept it" >&2
      echo "  (that run's numbers are explicitly not the bar)." >&2
      exit 1
    fi
    echo "scale-check: warning: $scale_root is on $filesystem (HIC_SCALE_ALLOW_TMPFS=1);" >&2
    echo "  these numbers are not the real-disk bar." >&2
    ;;
esac

# Create the root only after the tmpfs refusal above, so a refused tmpfs root is
# never left behind as an empty unmarked directory that the next (opt-in) run
# would then have to refuse. `root_existed` was captured before this mkdir: only
# a root this script creates is claimed automatically below.
mkdir -p -- "$scale_root"
scale_root="$(realpath -m -- "$scale_root")"

# Ownership marker: the driver writes `.hic-scale-root` into a root on first
# creation and refuses any destructive step without it. Refuse an existing root
# that lacks it here, before anything is deleted and before the free-space
# check, so a mistyped HIC_SCALE_DIR cannot lose a directory that happens to
# hold batch/ or out-*. A root created by this script is claimed now, after the
# tmpfs refusal above, so no marker is left in a root the run refuses.
sentinel_path="$scale_root/.hic-scale-root"
if [[ -f "$sentinel_path" ]]; then
  :
elif ((root_existed == 0)); then
  printf 'hic-scale root: created by scripts/scale-check.sh; the harness removes batch/,\n' >"$sentinel_path"
  printf 'batch-200/, and out-* here. Delete this marker with the generated trees.\n' >>"$sentinel_path"
  echo "scale-check: claimed $scale_root (wrote .hic-scale-root)" >&2
else
  echo "scale-check: refusing the scale root $scale_root" >&2
  echo "  it exists but has no .hic-scale-root marker, so this script will not create or delete" >&2
  echo "  batch/, batch-200/, or out-* there." >&2
  echo "  If this directory really is the scale root, create the marker once with:" >&2
  echo "    touch '$sentinel_path'" >&2
  echo "  then run this check again." >&2
  exit 1
fi

# Failure cleanup (X1): a failed run must not leave out-* trees behind that block
# the retry. Sources (batch/, batch-200/, masters/) stay for reuse;
# HIC_SCALE_KEEP=1 keeps the outputs as well. Only a root that still carries the
# sentinel is cleaned, and every removed path is printed with its size.
scale_cleanup() {
  local status=$?
  local sentinel="$scale_root/.hic-scale-root"
  if [[ ! -f "$sentinel" ]]; then
    echo "scale-check: not cleaning $scale_root: $sentinel is missing" >&2
    exit "$status"
  fi
  if [[ "${HIC_SCALE_KEEP:-}" == "1" ]]; then
    echo "scale-check: leaving out-* trees in $scale_root (HIC_SCALE_KEEP=1)" >&2
    exit "$status"
  fi
  local removed=0 size
  for out in "$scale_root"/out-*; do
    [[ -d "$out" ]] || continue
    size="$(du -sh -- "$out" 2>/dev/null | cut -f1)" || size=unknown
    rm -rf -- "$out"
    echo "scale-check: removed $out (${size:-unknown})" >&2
    removed=$((removed + 1))
  done
  while IFS= read -r part; do
    size="$(du -h -- "$part" 2>/dev/null | cut -f1)" || size=unknown
    rm -f -- "$part"
    echo "scale-check: removed $part (${size:-unknown})" >&2
    removed=$((removed + 1))
  done < <(find "$scale_root" -type f -name '*.part' -print 2>/dev/null || true)
  exit "$status"
}
trap scale_cleanup EXIT

# Disk floor: the measured peak footprint is ~14.4 GiB — sources are 6.54 GiB
# (batch 5.43 + batch-200 1.09 + masters 0.03) and outputs peak at ~7.85 GiB
# (out-200 0.92 + out-1000 4.62 + out-cancel 2.31) — 2.2x the 3.0 GiB the spec
# originally estimated. 18 GiB leaves headroom for a rebuild while a previous
# output set is still on disk. This deviates from the spec's 8 GiB floor for
# that measured reason; docs/BUILD.md states it too.
required_kib=$((18 * 1024 * 1024))
available_kib="$(df -Pk -- "$scale_root" | awk 'NR == 2 { print $4 }')"
if [[ ! "$available_kib" =~ ^[0-9]+$ ]]; then
  echo "scale-check: could not read free space for $scale_root from df -Pk" >&2
  exit 1
fi
if ((available_kib < required_kib)); then
  echo "scale-check: refusing to start: $scale_root has $((available_kib / 1024 / 1024)) GiB free," >&2
  echo "  the measured peak footprint is ~14.4 GiB and this check requires 18 GiB." >&2
  leftovers=()
  for out in "$scale_root"/out-*; do
    [[ -d "$out" ]] || continue
    size="$(du -sh -- "$out" 2>/dev/null | cut -f1)" || size=unknown
    leftovers+=("$out (${size:-unknown})")
  done
  if ((${#leftovers[@]} > 0)); then
    echo "  a previous run's output directories still occupy space:" >&2
    for leftover in "${leftovers[@]}"; do
      echo "    $leftover" >&2
    done
    if [[ "${HIC_SCALE_KEEP:-}" == "1" ]]; then
      echo "  HIC_SCALE_KEEP=1 keeps them; remove them yourself or unset it to let the trap clean up." >&2
    else
      echo "  The EXIT trap removes them now, so a retry after this message can start." >&2
    fi
  fi
  echo "  Free space or point HIC_SCALE_DIR at another real filesystem." >&2
  exit 1
fi

log_path="${HIC_SCALE_LOG:-}"
total="${HIC_SCALE_TOTAL:-1000}"
if [[ "${HIC_SCALE_KEEP:-}" == "1" ]]; then
  outputs_text="kept after the run (HIC_SCALE_KEEP=1)"
else
  outputs_text="removed after the run (set HIC_SCALE_KEEP=1 to keep them)"
fi

cat <<EOF
scale-check: enforced scale measurement (feature 06)

  repository : $repo_root
  scale root : $scale_root ($filesystem)
  free space : $((available_kib / 1024 / 1024)) GiB (floor 18 GiB)
  footprint  : ~14.4 GiB peak — sources ~6.5 GiB (batch + batch-200 + masters),
               outputs ~7.9 GiB (out-200 + out-1000 + out-cancel)
  batch      : $total files (600 HEIC / 300 JPEG / 100 PNG of the staff mix at
               1,000); rebuilt from retained masters if the marker disagrees
  protocol   : JPEG at Balanced, no resize cap, overwrite off, cold at scan
               start and again at conversion start (evict + mincore, measured)
  binary     : release profile (--release --locked)
  enforcement: HIC_SCALE_ENFORCE=1 — any FAIL verdict panics
  outputs    : $outputs_text
  log        : ${log_path:-stdout only (set HIC_SCALE_LOG to tee)}
  machine    : the driver prints the CPU model, core count, RAM, filesystem,
               and disk; only the named reference machine's numbers are the bar.

This takes roughly 7 minutes plus a release rebuild. Starting now.
EOF

cd -- "$repo_root/src-tauri"

run() {
  HIC_SCALE_ENFORCE=1 cargo test --release --locked \
    scale_bench::tests::scale_measurements \
    -- --ignored --nocapture --test-threads=1
}

if [[ -n "$log_path" ]]; then
  # tee so the operator sees the run live; pipefail keeps cargo's status.
  run 2>&1 | tee -- "$log_path"
else
  run
fi
