#!/usr/bin/env bash
#
# Local-only manual verification harness for "HEIC Image Converter".
#
# A developer tool: it never runs in CI, installs nothing and needs no network.
# It builds a synthetic sample corpus outside the repository, records a SHA-256
# manifest so a manual run can prove the app never touched its sources, and
# removes the directory again without leaving anything in the working tree.
#
# Safety: the scratch directory carries a `.heic-manual` marker. `sample`,
# `cleanup` and `close` refuse to touch a directory without that marker, refuse
# paths that contain the repository or the home directory, and refuse paths
# inside the repository. `close` also refuses to signal a pid that is not the
# app (checked against /proc/<pid>/exe, /proc/<pid>/comm and the Hyprland window
# pid), so a stale or recycled app.pid cannot kill an unrelated process. Never
# delete a scratch directory by hand; use `cleanup`.
#
# Window control: `launch` starts the app, waits for its window (matched by
# title in `hyprctl clients -j`), focuses it and records the PID; `focus`,
# `shot` and `close` drive that same window. `second` replays a path launch
# against the running window and proves the single-instance handoff: at least
# one supplied path must exist under the scratch directory, the second process
# exits, one window keeps the same PID, and the compositor shows the app active
# before the script asks it to focus - a different window must have been active
# first, so the raise is a real transition. Run artifacts (`app.log`, `app.pid`)
# live in the scratch directory, never in the repository.
#
# Usage:
#   scripts/manual-check.sh sample [dir]
#   scripts/manual-check.sh launch [path...]
#   scripts/manual-check.sh second <path...>
#   scripts/manual-check.sh focus
#   scripts/manual-check.sh shot <name>
#   scripts/manual-check.sh close
#   scripts/manual-check.sh cleanup [dir]
#   scripts/manual-check.sh --help

set -euo pipefail

script_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
repo_root="$(cd -- "$script_dir/.." && pwd)"
cd "$repo_root"

MANUAL_DIR="${MANUAL_DIR:-/tmp/heic-manual}"
MARKER=".heic-manual"
REQUIRED_FREE_KIB=$((3 * 1024 * 1024)) # roughly 3 GB
CORNER_TOLERANCE=8                     # HEIC is lossy; same tolerance as feature 02
CORPUS_DIRS=(ui edge heic estimate batch-cancel batch)

# Window control. The title is the app window title from src-tauri/tauri.conf.json
# ("HEIC Image Converter"); WebKitGTK derives the class "heic-image-converter".
APP_TITLE="HEIC Image Converter"
APP_CLASS="heic-image-converter"
APP_BIN_DEFAULT="src-tauri/target/release/heic-image-converter"
WINDOW_WAIT_SECONDS=15
CLOSE_WAIT_SECONDS=5
SECOND_TIMEOUT_SECONDS=10

# Run artifacts live in the scratch directory, never in the repository.
run_dir=""
app_log=""
app_pid_file=""

# Feature-02 palette: solid 8-bit RGB quadrants.
RED='#e02020'
GREEN='#20c020'
BLUE='#2040e0'
WHITE='#f0f0f0'

work_dir=""

usage() {
  cat <<'EOF'
Usage: scripts/manual-check.sh <command> [args]

Commands:
  sample [dir]   Rebuild the synthetic sample corpus in the scratch directory,
                 write sources.sha256 and EXPECTED.md, print per-directory
                 counts, and exit 0. `sample` recreates the directory.
  launch [path...]
                 Start the app with these arguments, append its output to
                 <scratch>/app.log, wait up to 15 s for a window titled
                 "HEIC Image Converter", focus it, record its PID in
                 <scratch>/app.pid, and print the keyboard rules. Fails
                 non-zero when the binary is missing or no window appears.
                 Refuses to start while a window is already open.
  second <path...>
                 Run the binary with these paths as a second launch from the
                 scratch directory, so a relative path resolves there exactly as
                 a second launch from that directory would. Requires the app to
                 be running and at least one supplied path to exist under the
                 scratch directory (missing paths are named and dropped, the
                 accepted count is printed); with none, it fails instead of
                 reporting a handoff of nothing. Proves the handoff exits
                 before a 10 s timeout, keeps the same window PID with exactly
                 one "HEIC Image Converter" client, and really came forward: it
                 records the active window before the launch, refuses while the
                 app is already active, requires the app to become active, and
                 only then asks it to focus. Prints both windows and exits
                 non-zero when the compositor refused. Adoption itself is a
                 visible check recorded by M12.
  focus          Re-focus the app window. Fails non-zero when none is open.
  shot <name>    Focus the app window, wait briefly, and capture only that
                 window with `grim -g` into ${SHOT_DIR:-docs/verification/
                 <today>}/<name>.png. `.png` is appended (a trailing `.png` is
                 accepted); the name may not contain a directory.
  close          Terminate the app and wait up to 5 s. Refuses an unmarked
                 scratch directory and refuses to signal a pid that is not the
                 app (checked against /proc/<pid>/exe, /proc/<pid>/comm and the
                 Hyprland window pid), so a stale app.pid cannot kill an
                 unrelated process. Succeeds with a message when nothing is
                 running.
  cleanup [dir]  Restore mode 644 on edge/denied.png and remove the scratch
                 directory.

Options:
  -h, --help     Show this help and exit 0.

Environment:
  MANUAL_DIR     Scratch directory (default: /tmp/heic-manual). It also holds
                 app.log and app.pid; `launch` creates it and its marker when
                 it does not exist yet, so window control works without
                 `sample`.
  APP_BIN        Binary to launch (default:
                 src-tauri/target/release/heic-image-converter).
  SHOT_DIR       Screenshot directory, relative to the repository root unless
                 absolute (default: docs/verification/<ISO date>).

Safety: the scratch directory must contain a .heic-manual marker. sample,
cleanup and close refuse to touch or delete any directory without it, and refuse
paths that contain the repository or the home directory or that sit inside the
repository. close additionally refuses a pid that is not the app. The corpus is
synthetic and needs about 3 GB free in the scratch parent for the corpus plus
the app's outputs. Local-only: nothing is installed and no network is used.

Manual run protocol (M1-M12)

Keyboard rules: `launch` focuses the app window. Move focus with
  wtype -k Tab                    (forward)
  wtype -M shift -k Tab -m shift  (reverse)
The app draws a focus-visible ring. Activate a button with wtype -k space, pick
a select entry with wtype -k Home, wtype -k Down or a digit key, toggle a
checkbox with wtype -k space. Ctrl+Enter is `wtype -M ctrl -k Return -m ctrl`,
Escape is `wtype -k Escape`. Pointer synthesis is not available: Tab is the
supported path. Record the Tab count and the visible result for every
interaction, and reuse a recorded sequence when a later step needs the same
target. Feature 06 moves focus after add, Clear and convert, so confirm the
starting control before counting (a path launch usually lands on Convert) and
record the real sequence when it differs from the one written below. Take a
`shot` whenever the target state is uncertain; a screenshot
corroborates an observation and never replaces the written one.

  M1  Picker       scripts/manual-check.sh launch
                   Record the clients first:
                     hyprctl clients -j | jq -r '.[] | "\(.title) :: class=\(.class)"'
                   wtype -M ctrl -k o -m ctrl; poll the same command until a new
                   client appears (allow a few seconds). Record the dialog's
                   title and class. On Linux it is the desktop's XDG-portal
                   dialog (or the zenity fallback), a separate, focused window.
                   If no new client appears, record "no portal/zenity dialog
                   appeared" and do NOT record an Escape pass: a missing portal
                   backend or zenity is a silent cancel.
                   With the dialog focused, press Escape on the physical
                   keyboard. A synthetic `wtype -k Escape` is allowed only after
                   focusing the dialog client by address first
                   (hyprctl dispatch focuswindow address:<dialog>). Confirm the
                   dialog client is gone and the app is still running: the PID
                   in <scratch>/app.pid is unchanged and
                   `scripts/manual-check.sh focus` still finds the window.
                   Record the dialog title/class, portal vs zenity, that Escape
                   closed it, and the app PID before and after. No screenshot:
                   the dialog is a separate window and `shot` captures only the
                   app.
  M2  Drag-drop    the PM drags $MANUAL_DIR/ui into the window; record the five
                   file names with dimensions; shot M2-drag (five rows). Needs
                   the PM: stop and escalate if the PM is unavailable.
  M3  PNG note     launch $MANUAL_DIR/ui (five rows). Section 5 lands focus on
                   Convert once the queue fills; confirm that first (runtime).
                   Reverse-Tab from Convert instead of trusting a forward count
                   from the first control: with the default JPEG quality grid,
                   Shift+Tab 10 times is Overwrite -> Next to the originals ->
                   Resize -> Maximum -> High -> Balanced -> Smallest -> HEIC ->
                   JPEG -> PNG. If a previous run already selected PNG the grid
                   is absent and Shift+Tab 6 reaches PNG. Runtime-confirm the
                   landing focus and the count; record the actual sequence when
                   it differs. wtype -k space on PNG; record the exact note text;
                   shot M3-quality-note.
  M4  Persistence  focus stays on PNG after M3. Tab 3 times: JPEG -> HEIC ->
                   Resize (the quality grid is absent under PNG).
                   wtype -k Down 3 times: Keep original size -> 4096 -> 2560 ->
                   1920. close; launch $MANUAL_DIR/ui; confirm PNG is pressed and
                   the select still shows 1920 px (focus lands on Convert again);
                   print and record the settings file
                   at ${XDG_CONFIG_HOME:-$HOME/.config}/io.darticus.heicconverter/
                   settings.json, then assert jq -e '.format == "png" and
                   .maxDimension == 1920' FILE; shot M4-settings; close.
  M5  Conversion   launch $MANUAL_DIR/ui (PNG + 1920 persisted from M4; confirm
                   both, then focus lands on Convert). Ctrl+Enter; record the
                   focus moves (Cancel while converting, Show results when the
                   summary appears, per section 5), then wait for the summary;
                   check every output with `magick identify` (dimensions and
                   corners); shot M5-results.
  M6  Reveal       from the completed run activate "Show results"; record
                   hyprctl clients -j | jq -r '.[].class' | sort -u and the
                   file-manager class; close it; close the app.
  M7  Errors       launch $MANUAL_DIR/edge; set PNG if needed; Ctrl+Enter.
                   a) Rows: record both failed rows' primary sentence and advice
                   line verbatim. garbage.png: "This file is damaged or isn't a
                   valid image." with "Open it to check it, or remove it from
                   the list."; denied.png: "This file or folder couldn't be
                   opened." with "Check that it still exists and that you can
                   read it."
                   Assert neither primary text starts with "could not" or
                   "cannot". Open each row's Details and record the technical
                   string it reveals (garbage: could not decode image: ...;
                   denied: could not open file: ...). Record the zero-output
                   count (0 converted, 2 failed) and the banner's per-cause
                   line; shot M7-errors; close.
                   b) Folder toast: with the app closed, edit the Linux settings
                   file at
                   ${XDG_CONFIG_HOME:-$HOME/.config}/io.darticus.heicconverter/
                   settings.json so "outputDir" is
                   "$MANUAL_DIR/edge/garbage.png/out" (a path beneath a file,
                   inside the folder this launch converts), e.g.
                   "/tmp/heic-manual/edge/garbage.png/out" with the default
                   MANUAL_DIR; launch $MANUAL_DIR/edge; Ctrl+Enter. Record the
                   persistent error toast: "The output folder couldn't be
                   created or used." with "Choose another output folder, or
                   check that you can write there." Open its Details and record
                   the technical string; confirm the toast is still shown after
                   8 s; shot M7-folder-toast; close. Delete the settings.json
                   just edited to restore defaults (the next launch rewrites
                   it); docs/BEHAVIOR.md lists the settings path on macOS and
                   Windows.
  M8  HEIC output  launch $MANUAL_DIR/heic/source.png (one row; focus lands on
                   Convert). Reach HEIC by reverse-Tab from Convert until the
                   HEIC button is focused: 8 taps with a lossy format selected
                   (Overwrite -> Next to the originals -> Resize -> Maximum ->
                   High -> Balanced -> Smallest -> HEIC), or 4 taps when PNG is
                   still selected (Overwrite -> Next to the originals -> Resize
                   -> HEIC). Runtime-confirm which grid is present and record
                   the actual count; the anchor is "HEIC focused", not a fixed
                   number. wtype -k space, then Ctrl+Enter; record `heif-info`
                   fields, `heif-convert` exit status and the decoded
                   dimensions, plus both tool versions; close.
  M9  Estimate     launch $MANUAL_DIR/estimate (seven rows; focus lands on
                   Convert). With a lossy format selected the quality grid is
                   present: reverse-Tab 9 from Convert is Overwrite -> Next to
                   the originals -> Resize -> Maximum -> High -> Balanced ->
                   Smallest -> HEIC -> JPEG (5 when PNG is still selected:
                   Overwrite -> Next to the originals -> Resize -> HEIC -> JPEG).
                   wtype -k space on JPEG. From JPEG,
                   Tab 6 times reaches the Resize select: HEIC -> Smallest ->
                   Balanced -> High -> Maximum -> Resize; wtype -k Home for
                   Keep original size. Runtime-confirm both counts. Wait for the
                   450 ms debounce and the sample; shot M9-estimate; Ctrl+Enter;
                   record the seven output lengths and deviation.
  M10 Cancellation launch $MANUAL_DIR/batch-cancel (120 rows; focus lands on
                   Convert; M9 leaves JPEG selected, so the quality grid is
                   present). Reverse-Tab 10 from Convert reaches PNG: Overwrite
                   -> Next to the originals -> Resize -> Maximum -> High ->
                   Balanced -> Smallest -> HEIC -> JPEG -> PNG. Runtime-confirm
                   the count; if PNG is already selected the grid is absent and
                   Shift+Tab 6 reaches it. wtype -k space; Ctrl+Enter; wait for
                   five completed rows; Escape; record the banner counts; shot
                   M10-cancel; cd "$MANUAL_DIR" && sha256sum -c sources.sha256;
                   close.
  M11 Large batch  launch $MANUAL_DIR/batch; confirm PNG + "Keep original
                   size"; time Ctrl+Enter until the summary; record the
                   duration, the 120 outputs and sampled dimensions;
                   sha256sum -c again; close.
  M12 Single instance
                   launch "$MANUAL_DIR/ui/portrait.jpg" (one row; record the
                   single window and PID). Prove the zero-path guard:
                     scripts/manual-check.sh second ui/missing.png
                   It must exit non-zero naming ui/missing.png, and print no
                   "paths accepted for handoff" line; record that refusal, then
                   focus the terminal that runs the command: `second` records
                   the active window before the launch and refuses while the app
                   is already active, so the raise can only be observed from
                   another window. Then
                     scripts/manual-check.sh second "$MANUAL_DIR/ui/alpha.png"
                   (absolute path). Record the printed accepted count (1), the
                   exit time (before the 10 s timeout), one window with the same
                   PID, the recorded baseline (the terminal), that the app
                   became active, and two adopted rows.
                   Still idle, run a relative path (resolved against the scratch
                   directory):
                     scripts/manual-check.sh second ui/big.png
                   Record the same one-window/same-PID/baseline/active facts and
                   three rows.
                   With the terminal focused again, start a conversion
                   (Ctrl+Enter; use $MANUAL_DIR/batch instead if the three ui
                   rows finish too fast) and, before it ends, run
                     scripts/manual-check.sh second ui/nested/photo.png
                   Record that it still exits in time with one window and PID,
                   that the toast reads exactly "Let the current conversion
                   finish first.", and that the row count did not grow (no
                   photo.png row). Let the conversion finish, then close.

Commands are literal: `wtype` sequences are typed into the focused window, so
run `focus` first if anything else took focus. `shot` acts on the single window
titled "HEIC Image Converter"; `close` acts on that window's app and refuses to
signal a pid that is not it.
EOF
}

die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

usage_error() {
  printf '%s\n\n' "$*" >&2
  usage >&2
  exit 2
}

require_tools() {
  local tool
  for tool in "$@"; do
    command -v "$tool" >/dev/null 2>&1 || die "required tool not found: $tool"
  done
}

# Normalise the scratch path and refuse anything that could destroy real data.
resolve_dir() {
  local dir=$1 protected

  [ -n "$dir" ] || die "empty scratch directory"
  dir=$(realpath -m -- "$dir")

  for protected in / /tmp /home "${HOME:-/nonexistent}" "$repo_root"; do
    if [ "$dir" = "$protected" ]; then
      die "refusing to use $dir as the scratch directory"
    fi
  done
  case "$repo_root/" in
    "$dir"/*) die "refusing to use $dir: it contains the repository" ;;
  esac
  case "${HOME:-/nonexistent}/" in
    "$dir"/*) die "refusing to use $dir: it contains the home directory" ;;
  esac
  case "$dir/" in
    "$repo_root"/*) die "refusing to keep scratch files inside the repository ($repo_root)" ;;
  esac

  printf '%s\n' "$dir"
}

# A directory is ours only if it carries the marker written by `sample`.
assert_marked() {
  local dir=$1
  [ -d "$dir" ] || die "refusing to touch $dir: not a directory"
  if [ ! -f "$dir/$MARKER" ]; then
    die "refusing to touch $dir: no $MARKER marker (run 'sample' there, or remove the directory yourself)"
  fi
}

check_free_space() {
  local dir=$1 parent available_kib
  parent=$(dirname -- "$dir")
  mkdir -p -- "$parent"
  available_kib=$(df -Pk "$parent" | awk 'NR == 2 { print $4 }')
  [ -n "${available_kib:-}" ] || die "could not read free space for $parent"
  if [ "$available_kib" -lt "$REQUIRED_FREE_KIB" ]; then
    die "not enough free space in $parent: $((available_kib / 1024 / 1024)) GiB available, roughly 3 GB (3 GiB) required for the corpus and its outputs"
  fi
  printf 'free space in %s: %d GiB (roughly 3 GB required)\n' \
    "$parent" "$((available_kib / 1024 / 1024))"
}

# ------------------------------------------------------------------ corpus ---

# Quadrant PNG in stored order top red/green, bottom blue/white (R G / B W),
# written as 8-bit RGB. Both rotated fixtures start from this order: after the
# app applies the orientation or the container rotation, the decoded corners
# are B R / W G, which is what EXPECTED.md and step M5 record.
quadrant_png() {
  local out=$1 width=$2 height=$3 half_w half_h
  half_w=$((width / 2))
  half_h=$((height / 2))
  magick -size "${half_w}x${half_h}" xc:"$RED" \
    -size "${half_w}x${half_h}" xc:"$GREEN" +append "$work_dir/quadrant-top.png"
  magick -size "${half_w}x${half_h}" xc:"$BLUE" \
    -size "${half_w}x${half_h}" xc:"$WHITE" +append "$work_dir/quadrant-bottom.png"
  magick "$work_dir/quadrant-top.png" "$work_dir/quadrant-bottom.png" \
    -append -depth 8 -type TrueColor "PNG24:$out"
}

# Plasma is content only: random per generation, never compared across runs.
plasma_png() {
  local out=$1 width=$2 height=$3
  magick -size "${width}x${height}" plasma: -depth 8 -type TrueColor "PNG24:$out"
}

plasma_jpeg() {
  local out=$1 width=$2 height=$3
  magick -size "${width}x${height}" plasma: -quality 85 -sampling-factor 4:4:4 "$out"
}

generate_corpus() {
  local dir=$1 index name

  mkdir -p -- "$dir/ui/nested" "$dir/edge" "$dir/heic" \
    "$dir/estimate" "$dir/batch-cancel" "$dir/batch"

  # -- ui/ ---------------------------------------------------------------
  # Stored 1200x1600 quadrant with EXIF orientation 6 (rotate 90 clockwise):
  # the app decodes it as 1600x1200 with corners B R / W G.
  quadrant_png "$work_dir/tall.png" 1200 1600
  magick "$work_dir/tall.png" -quality 92 -sampling-factor 4:4:4 "$dir/ui/portrait.jpg"
  exiv2 -M "set Exif.Image.Orientation 6" "$dir/ui/portrait.jpg"

  # Stored 1600x1200 quadrant rotated 90 clockwise at encode time, so the HEIC
  # container carries an irot box: libheif decodes it as 1200x1600, corners
  # B R / W G.
  quadrant_png "$work_dir/wide.png" 1600 1200
  heif-enc --rotate-cw 90 "$work_dir/wide.png" -o "$dir/ui/rotated.heic"

  # 900x600 RGBA: three quadrants painted, bottom-right left transparent.
  magick -size 900x600 xc:none \
    -fill "$RED" -draw 'rectangle 0,0 449,299' \
    -fill "$GREEN" -draw 'rectangle 450,0 899,299' \
    -fill "$BLUE" -draw 'rectangle 0,300 449,599' \
    PNG32:"$dir/ui/alpha.png"

  plasma_png "$dir/ui/big.png" 6000 4000
  plasma_png "$dir/ui/nested/photo.png" 900 600

  # -- edge/ -------------------------------------------------------------
  # Ten bytes of ASCII behind a .png name: valid content, invalid image.
  printf 'not a png\n' >"$dir/edge/garbage.png"
  # Permission-denied fixture. Mode 000 is applied after hashing.
  quadrant_png "$dir/edge/denied.png" 900 600

  # -- heic/ -------------------------------------------------------------
  plasma_png "$dir/heic/source.png" 1200 900

  # -- estimate/ ---------------------------------------------------------
  for index in $(seq 1 7); do
    name=$(printf 'photo-%02d.jpg' "$index")
    plasma_jpeg "$dir/estimate/$name" 1600 1200
  done

  # -- batch-cancel/ -----------------------------------------------------
  # 120 copies of one 1600x1200 JPEG, so Escape mid-batch has a long queue.
  plasma_jpeg "$work_dir/shot-master.jpg" 1600 1200
  for index in $(seq 1 120); do
    name=$(printf 'shot-%03d.jpg' "$index")
    cp -- "$work_dir/shot-master.jpg" "$dir/batch-cancel/$name"
  done

  # -- batch/ ------------------------------------------------------------
  # 116 files over 3000x2000 plus four at 6100x4100 (25.01 MP).
  plasma_jpeg "$work_dir/img-master.jpg" 3000 2000
  for index in $(seq 1 116); do
    name=$(printf 'img-%03d.jpg' "$index")
    cp -- "$work_dir/img-master.jpg" "$dir/batch/$name"
  done
  plasma_jpeg "$work_dir/big-master.jpg" 6100 4100
  for index in $(seq 1 4); do
    name=$(printf 'big-%03d.jpg' "$index")
    cp -- "$work_dir/big-master.jpg" "$dir/batch/$name"
  done
}

# --------------------------------------------------------------- self-check --

image_dims() {
  local file=$1
  if [ "${2-}" = auto-orient ]; then
    magick identify -auto-orient -format '%wx%h' "$file"
  else
    magick identify -format '%wx%h' "$file"
  fi
}

image_corners() {
  local file=$1 fmt='%[hex:p{4,4}] %[hex:p{W-5,4}] %[hex:p{4,H-5}] %[hex:p{W-5,H-5}]'
  if [ "${2-}" = auto-orient ]; then
    magick identify -auto-orient -format "$fmt" "$file"
  else
    magick identify -format "$fmt" "$file"
  fi
}

# Compare two hex colors channel by channel within CORNER_TOLERANCE.
channel_within() {
  local got=${1:0:6} want=${2:0:6} offset a b delta
  for offset in 0 2 4; do
    a=$((16#${got:offset:2}))
    b=$((16#${want:offset:2}))
    delta=$((a > b ? a - b : b - a))
    [ "$delta" -le "$CORNER_TOLERANCE" ] || return 1
  done
}

# assert_fixture <file> <decoded dims> <TL TR BL BR hex> [auto-orient]
assert_fixture() {
  local file=$1 want_dims=$2 want_corners=$3 orient=${4-} actual_dims index
  local -a want_list corners
  read -r -a want_list <<<"$want_corners"
  [ "${#want_list[@]}" -eq 4 ] || die "internal error: expected 4 corner colors for $file"

  actual_dims=$(image_dims "$file" "$orient")
  [ "$actual_dims" = "$want_dims" ] ||
    die "fixture check failed: $file decodes to $actual_dims, expected $want_dims"

  read -r -a corners <<<"$(image_corners "$file" "$orient")"
  [ "${#corners[@]}" -eq 4 ] || die "fixture check failed: $file returned ${#corners[@]} corners, expected 4"
  for index in 0 1 2 3; do
    channel_within "${corners[index]}" "${want_list[index]}" ||
      die "fixture check failed: $file corner $((index + 1)) is ${corners[index]}, expected ${want_list[index]} (tolerance $CORNER_TOLERANCE)"
  done
  printf 'fixture check: %s -> %s, corners %s\n' "$file" "$want_dims" "$want_corners"
}

# ------------------------------------------------------------------ sample ---

write_expected_md() {
  local dir=$1
  {
    printf '# Manual check corpus — expected facts\n\n'
    printf 'Scratch directory: `%s`\n\n' "$dir"
    cat <<'EOF'
Generated by `scripts/manual-check.sh sample`. Every file is synthetic: solid
color quadrants drawn with ImageMagick and ImageMagick plasma. Nothing is
downloaded, and `sample` rebuilds the whole corpus on every run.

`sources.sha256` lists 254 of the 255 images. `edge/denied.png` is left out
because it is the permission-denied fixture, is mode `000`, and must stay
unreadable. Plasma content is random per generation, so the manifest describes
this generation only: it exists to prove that a manual run did not modify its
sources, not to compare corpora across runs.

Check the manifest with:

    cd <scratch dir> && sha256sum -c sources.sha256

## Corner convention

Quadrant fixtures use the feature-02 palette as 8-bit sRGB hex:

| Quadrant     | Hex       | Letter |
| ------------ | --------- | ------ |
| top-left     | `#e02020` | R      |
| top-right    | `#20c020` | G      |
| bottom-left  | `#2040e0` | B      |
| bottom-right | `#f0f0f0` | W      |

Read the four corners of a decoded image in `TL TR / BL BR` order with:

    magick identify -format "%[pixel:p{4,4}] %[pixel:p{W-5,4}] %[pixel:p{4,H-5}] %[pixel:p{W-5,H-5}]" FILE

The expectations below describe the **decoded** image, because the app applies
EXIF orientation and the HEIC container rotation while decoding. ImageMagick
reports the *stored* pixels of a tagged JPEG, so add `-auto-orient` for
`ui/portrait.jpg`; libheif applies the `irot` box on decode, so
`ui/rotated.heic` needs no flag. HEIC is lossy: compare with a tolerance of 8
per channel, the same tolerance the feature-02 manifest uses.

## Inventory

| Path | Files | Stored | Decoded / expected |
| ---- | ----- | ------ | ------------------ |
| `ui/portrait.jpg` | 1 | 1200x1600 quadrant, EXIF orientation 6 | 1600x1200, corners B R / W G |
| `ui/rotated.heic` | 1 | 1600x1200 quadrant, `irot` 90 clockwise | 1200x1600, corners B R / W G |
| `ui/alpha.png` | 1 | 900x600 RGBA, three quadrants painted | bottom-right corner transparent |
| `ui/big.png` | 1 | 6000x4000 plasma | "Longest edge 1920 px" gives 1920x1280 |
| `ui/nested/photo.png` | 1 | 900x600 plasma | output mirrors the `nested/` folder |
| `edge/garbage.png` | 1 | ten bytes of ASCII named `.png` | decode failure |
| `edge/denied.png` | 1 | 900x600 quadrant, mode `000` | permission-denied failure; not hashed |
| `heic/source.png` | 1 | 1200x900 plasma | HEIC output decodes 1200x900 |
| `estimate/photo-01.jpg` ... `photo-07.jpg` | 7 | 1600x1200 plasma | seven outputs, `photo-0N (1).jpg` |
| `batch-cancel/shot-001.jpg` ... `shot-120.jpg` | 120 | 1600x1200 plasma copies | Escape mid-batch leaves a partial set |
| `batch/img-001.jpg` ... `img-116.jpg` | 116 | 3000x2000 plasma copies | "Keep original size" keeps 3000x2000 |
| `batch/big-001.jpg` ... `big-004.jpg` | 4 | 6100x4100 (25.01 MP) plasma copies | completed at 6100x4100 |
| **total** | **255** | | 254 hashed |

## Expected conversion results

With PNG selected and "Longest edge 1920 px":

- `ui/portrait.jpg` -> `portrait.png`, 1600x1200, corners B R / W G
- `ui/rotated.heic` -> `rotated.png`, 1200x1600, corners B R / W G
- `ui/alpha.png` -> `alpha (1).png`, 900x600, alpha preserved
- `ui/big.png` -> `big (1).png`, 1920x1280
- `ui/nested/photo.png` -> `nested/photo (1).png`, 900x600

With PNG selected and "Keep original size", `batch/` produces 120 outputs:
116 at 3000x2000 and 4 at 6100x4100.
EOF
  } >"$dir/EXPECTED.md"
}

print_counts() {
  local dir=$1 subdir files total=0
  for subdir in "${CORPUS_DIRS[@]}"; do
    files=$(find "$dir/$subdir" -type f | wc -l)
    files=${files// /}
    total=$((total + files))
    printf '  %-14s %3d file(s)\n' "$subdir/" "$files"
  done
  printf '  %-14s %3d file(s)\n' "total" "$total"
}

cmd_sample() {
  local dir hashed total_images existing=0

  [ $# -le 1 ] || usage_error "sample takes at most one directory"
  dir=$(resolve_dir "${1:-$MANUAL_DIR}")
  require_tools magick exiv2 heif-enc

  # Refuse an unmarked directory before anything else; only a directory that
  # carried the marker is ever deleted.
  if [ -e "$dir" ] || [ -L "$dir" ]; then
    assert_marked "$dir"
    existing=1
  fi
  check_free_space "$dir"
  [ "$existing" -eq 0 ] || rm -rf -- "$dir"
  mkdir -p -- "$dir"
  printf 'HEIC Image Converter manual-check scratch directory.\nCreated by scripts/manual-check.sh sample; remove it with scripts/manual-check.sh cleanup.\n' \
    >"$dir/$MARKER"

  work_dir=$(mktemp -d "${TMPDIR:-/tmp}/heic-manual-work.XXXXXX")
  printf 'rebuilding corpus in %s\n' "$dir"
  generate_corpus "$dir"

  # Prove the two rotation-sensitive fixtures decode as the corpus claims.
  assert_fixture "$dir/ui/portrait.jpg" 1600x1200 "2040E0 E01F20 F0F0F0 20C020" auto-orient
  assert_fixture "$dir/ui/rotated.heic" 1200x1600 "2040E0 E01F20 F0F0F0 20C020"

  # Hash every generated image except the mode-000 fixture, with paths
  # relative to the scratch directory.
  (
    cd "$dir"
    find "${CORPUS_DIRS[@]}" -type f \
      \( -name '*.png' -o -name '*.jpg' -o -name '*.heic' \) \
      ! -path 'edge/denied.png' -print0 |
      LC_ALL=C sort -z |
      xargs -0 -r sha256sum >sources.sha256
  )
  hashed=$(wc -l <"$dir/sources.sha256")
  hashed=${hashed// /}
  total_images=$(
    cd "$dir"
    find "${CORPUS_DIRS[@]}" -type f \
      \( -name '*.png' -o -name '*.jpg' -o -name '*.heic' \) | wc -l
  )
  total_images=${total_images// /}

  write_expected_md "$dir"

  # Last: make the permission-denied fixture unreadable. It is not in the
  # manifest, so `sha256sum -c` never hits it.
  chmod 000 "$dir/edge/denied.png"

  printf '\ncorpus ready: %s\n' "$dir"
  print_counts "$dir"
  printf '  hashed %d of %d images into sources.sha256 (edge/denied.png excluded, mode 000)\n' \
    "$hashed" "$total_images"
  printf '\nverify the sources before or after a manual run:\n'
  printf '  cd %q && sha256sum -c sources.sha256\n' "$dir"
  printf '\nwhen finished, remove the corpus:\n'
  printf '  scripts/manual-check.sh cleanup\n'
}

# ----------------------------------------------------------------- cleanup ---

cmd_cleanup() {
  local dir

  [ $# -le 1 ] || usage_error "cleanup takes at most one directory"
  dir=$(resolve_dir "${1:-$MANUAL_DIR}")

  if [ ! -e "$dir" ] && [ ! -L "$dir" ]; then
    printf 'nothing to clean up: %s does not exist\n' "$dir"
    return 0
  fi
  assert_marked "$dir"

  if [ -f "$dir/edge/denied.png" ]; then
    chmod 644 "$dir/edge/denied.png"
    printf 'restored mode 644: %s\n' "$dir/edge/denied.png"
  fi

  rm -rf -- "$dir"
  [ ! -e "$dir" ] || die "failed to remove $dir"
  printf 'removed %s\n' "$dir"
}

# --------------------------------------------------------------- app window --

# Milliseconds, for the wait/report timings below. Infallible on purpose: every
# caller runs after the app has been started, and a failed timestamp read must
# not take `set -e` down a path that leaves the child running.
now_ms() {
  date +%s%3N 2>/dev/null || printf '0'
}

pid_alive() {
  local pid=${1-}
  [ -n "$pid" ] || return 1
  case "$pid" in
    *[!0-9]*) return 1 ;;
  esac
  kill -0 "$pid" 2>/dev/null
}

# A pid is the app only when the compositor reports it for the app window, or
# its executable (or, where /proc hides it, its command name) matches the app
# binary. A recycled pid from a stale app.pid fails both, so `close` can tell a
# live unrelated process from the one this harness started.
app_binary_path() {
  realpath -m -- "${APP_BIN:-$APP_BIN_DEFAULT}" 2>/dev/null ||
    printf '%s\n' "${APP_BIN:-$APP_BIN_DEFAULT}"
}

pid_is_the_app() {
  local pid=${1-} window_pid exe comm app_bin app_name
  pid_alive "$pid" || return 1

  window_pid=$(app_client_field .pid 2>/dev/null) || window_pid=""
  if [ -n "$window_pid" ] && [ "$window_pid" = "$pid" ]; then
    return 0
  fi

  app_bin=$(app_binary_path)
  app_name=${app_bin##*/}

  # Linux names the program behind /proc/<pid>/exe, so it is authoritative when
  # readable: a mismatch there is a refusal, never a name-based guess. The
  # kernel appends " (deleted)" when the binary was replaced while it ran; the
  # path before it is still the app we launched.
  if [ -L "/proc/$pid/exe" ]; then
    exe=$(realpath -m -- "/proc/$pid/exe" 2>/dev/null) || exe=""
    exe=${exe% (deleted)}
    if [ -n "$exe" ]; then
      if [ "$exe" = "$app_bin" ]; then
        return 0
      fi
      return 1
    fi
  fi

  # Fallback for a kernel without /proc/<pid>/exe. comm is the executable name
  # truncated to 15 bytes, so compare the same prefix of ours.
  comm=$(cat "/proc/$pid/comm" 2>/dev/null) || comm=""
  if [ -n "$comm" ] && [ "${app_name:0:15}" = "$comm" ]; then
    return 0
  fi

  return 1
}

# Hyprland is the only supported session: the harness drives the live window
# through hyprctl and grim, so a missing instance is a hard stop with a reason.
require_window_tools() {
  require_tools hyprctl jq
  if ! hyprctl clients -j >/dev/null 2>&1; then
    die "cannot reach Hyprland (HYPRLAND_INSTANCE_SIGNATURE=${HYPRLAND_INSTANCE_SIGNATURE:-unset}); launch, focus, shot and close drive the live window"
  fi
}

# Print the matching client as compact JSON, or nothing when no window matches.
#
# Matching rule: the title is authoritative. The app window is exactly
# "HEIC Image Converter" (tauri.conf.json); the class "heic-image-converter" is
# used only when a window reports an empty title, which is what a crashed or
# still-mapping window can look like. Matching on the class alone is avoided
# because it would also match a stale surface. jq turns "no window" into an
# empty result instead of an error, so absence is handled, not crashed on.
app_client_json() {
  hyprctl clients -j 2>/dev/null |
    jq -c --arg title "$APP_TITLE" --arg class "$APP_CLASS" '
      [ .[] | select(((.title // "") == $title)
                     or (((.title // "") == "") and ((.class // "") == $class))) ]
      | .[0] // empty' 2>/dev/null || true
}

# app_client_field <jq filter>: one scalar field of the matching client.
app_client_field() {
  local filter=$1 json
  json=$(app_client_json)
  [ -n "$json" ] || return 1
  printf '%s\n' "$json" | jq -r "$filter"
}

# Hyprland reports `at` as [x, y] and `size` as [w, h] in *global layout*
# coordinates. grim -g reads the same layout space, so the geometry is passed
# through unchanged - including negative coordinates (a monitor placed left of
# or above the primary one) and the monitor scale, which makes the PNG larger
# than the layout size on a HiDPI output.
app_geometry() {
  local json
  json=$(app_client_json)
  [ -n "$json" ] || return 1
  printf '%s\n' "$json" |
    jq -r '"\(.at[0]),\(.at[1]) \(.size[0])x\(.size[1])"'
}

wait_for_app_window() {
  local deadline
  deadline=$(($(now_ms) + WINDOW_WAIT_SECONDS * 1000))
  while [ -z "$(app_client_json)" ]; do
    [ "$(now_ms)" -lt "$deadline" ] || return 1
    sleep 0.2
  done
  return 0
}

wait_for_window_gone() {
  local seconds=$1 deadline
  deadline=$(($(now_ms) + seconds * 1000))
  while [ -n "$(app_client_json)" ]; do
    [ "$(now_ms)" -lt "$deadline" ] || return 1
    sleep 0.1
  done
  return 0
}

wait_for_pid_exit() {
  local pid=$1 seconds=$2 deadline
  deadline=$(($(now_ms) + seconds * 1000))
  while pid_alive "$pid"; do
    [ "$(now_ms)" -lt "$deadline" ] || return 1
    sleep 0.1
  done
  return 0
}

# A failed launch must not leave an orphan window behind or a pid file that
# claims a process we walked away from: stop the child, confirm it exited, wait
# (best effort) for its surface to go, and drop the record before reporting.
abort_launch() {
  local pid=$1
  kill -TERM "$pid" 2>/dev/null || true
  if ! wait_for_pid_exit "$pid" 2; then
    kill -KILL "$pid" 2>/dev/null || true
    wait_for_pid_exit "$pid" 2 || true
  fi
  # A surface can outlive its process by a frame; a lingering one must not turn
  # a cleanup into a second failure, so this wait is best effort.
  wait_for_window_gone 2 || true
  rm -f -- "$app_pid_file" 2>/dev/null || true
}

# The single reaping mechanism for `launch`. cmd_launch arms this immediately
# after the child starts and clears it only once the launch is committed, so
# every exit path - an explicit `die`, a `set -e` trip on a statement nobody
# thought to guard, or a signal - reaps the child and drops the pid record.
# No error path calls abort_launch itself, so the child cannot be killed twice.
# (This replaces the global cleanup_work_dir EXIT trap for the duration of a
# launch; that trap only has work during `sample`, which is a separate run.)
launch_child=""
launch_committed=0

launch_trap() {
  local status=$?
  trap - EXIT INT TERM HUP
  if [ "${launch_committed:-0}" -eq 0 ] && [ -n "${launch_child:-}" ]; then
    abort_launch "$launch_child"
  fi
  exit "$status"
}

app_is_focused() {
  local address=$1 current
  current=$(hyprctl activewindow -j 2>/dev/null | jq -r '.address // ""' 2>/dev/null) || current=""
  [ "$current" = "$address" ]
}

# Focus by address: unique even if two windows ever shared the title. Hyprland
# 0.56 evaluates dispatch arguments as Lua dispatchers, so the classic
# `focuswindow address:...` form is tried first and the Lua form is the
# fallback for newer sessions (older Hyprland only knows the classic form).
focus_app_window() {
  local address deadline
  address=$(app_client_field .address) || return 1
  [ -n "$address" ] || return 1
  if ! hyprctl dispatch focuswindow "address:$address" >/dev/null 2>&1; then
    hyprctl dispatch "hl.dsp.focus({ window = 'address:$address' })" >/dev/null 2>&1 || return 1
  fi
  deadline=$(($(now_ms) + 2000))
  while :; do
    if app_is_focused "$address"; then
      return 0
    fi
    [ "$(now_ms)" -lt "$deadline" ] || return 1
    sleep 0.1
  done
}

# The scratch directory holds the corpus and the run artifacts (app.log,
# app.pid). `launch` may run before `sample`, so create it with its marker when
# absent; it is still protected by the same resolve/marker rules.
ensure_scratch_dir() {
  run_dir=$(resolve_dir "$MANUAL_DIR")
  if [ -e "$run_dir" ] || [ -L "$run_dir" ]; then
    assert_marked "$run_dir"
  else
    mkdir -p -- "$run_dir"
    printf 'HEIC Image Converter manual-check scratch directory.\nCreated by scripts/manual-check.sh sample; remove it with scripts/manual-check.sh cleanup.\n' \
      >"$run_dir/$MARKER"
    printf 'created scratch directory %s with its marker (run `sample` to build the corpus there)\n' "$run_dir"
  fi
  app_log="$run_dir/app.log"
  app_pid_file="$run_dir/app.pid"
}

# ---------------------------------------------------------------- launch -----

cmd_launch() {
  local binary pid start elapsed address window_pid geometry_wait
  require_window_tools

  binary="${APP_BIN:-$APP_BIN_DEFAULT}"
  [ -e "$binary" ] ||
    die "binary not found: $binary (build it with 'scripts/ci.sh build', or point APP_BIN at one)"
  [ -f "$binary" ] || die "not a regular file: $binary"
  [ -x "$binary" ] || die "binary is not executable: $binary"

  ensure_scratch_dir

  # A window without a PID we recorded cannot be closed or screenshotted
  # reliably, and two instances would fight over the same title.
  if [ -n "$(app_client_json)" ]; then
    die "a window titled '$APP_TITLE' is already open (pid $(app_client_field .pid 2>/dev/null || printf 'unknown')); run 'scripts/manual-check.sh close' first"
  fi

  printf 'launching: %s' "$binary"
  [ $# -eq 0 ] || printf ' %q' "$@"
  printf '\n  log: %s\n' "$app_log"
  # stdin from /dev/null so the window does not hold the caller's terminal.
  "$binary" "$@" >>"$app_log" 2>&1 </dev/null &
  pid=$!

  # From here on the child is live and the trap owns it: any exit that does not
  # reach the commit below stops the child and removes the pid record. The
  # signal traps give the EXIT trap the right status (130/143/129) instead of
  # bash's interrupted-command status.
  launch_child=$pid
  launch_committed=0
  trap 'launch_trap' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  trap 'exit 129' HUP

  if ! printf '%s\n' "$pid" >"$app_pid_file" 2>/dev/null; then
    # Without the record the child could not be found again; the trap stops it
    # rather than leaving a running window nobody knows about.
    die "cannot write the pid file $app_pid_file; the app was stopped again"
  fi

  start=$(now_ms)
  if ! wait_for_app_window; then
    die "no window titled '$APP_TITLE' appeared within ${WINDOW_WAIT_SECONDS} s; app output: $app_log"
  fi
  elapsed=$(($(now_ms) - start))

  if ! focus_app_window; then
    die "window appeared (pid $pid) but could not be focused; app output: $app_log"
  fi
  if ! address=$(app_client_field .address); then
    die "the '$APP_TITLE' window was focused but its address could not be read (hyprctl returned no matching client); app output: $app_log"
  fi
  window_pid=$(app_client_field .pid 2>/dev/null || printf '')
  if ! geometry_wait=$(app_geometry); then
    die "the '$APP_TITLE' window was focused but its geometry could not be read (hyprctl returned no matching client); app output: $app_log"
  fi

  # Reporting only: the app is up and its pid is recorded, so a broken stdout
  # (closed pipe, full disk) must neither kill it nor leave it unreported.
  (
    set +e
    printf 'window ready in %d ms\n' "$elapsed"
    printf '  pid:    %s (Hyprland reports %s)\n' "$pid" "${window_pid:-unknown}"
    printf '  window: %-28s class %s\n' "$APP_TITLE" "$APP_CLASS"
    printf '  focus:  %s\n' "$address"
    printf '  geometry: %s (global layout coordinates)\n' "$geometry_wait"
    printf '\nkeyboard rules (pointer synthesis is unavailable):\n'
    printf '  wtype -k Tab                    next control\n'
    printf '  wtype -M shift -k Tab -m shift  previous control\n'
    printf '  wtype -k space                  activate the focused button or checkbox\n'
    printf '  wtype -k Home / -k Down / 1-9   pick a select entry\n'
    printf '  wtype -M ctrl -k Return -m ctrl convert the queue\n'
    printf '  wtype -k Escape                 cancel a batch; while the XDG-portal\n'
    printf '                                  picker is open it owns Escape and closes\n'
    printf '                                  itself (the app keeps running)\n'
    printf '\nscreenshot the app window:  scripts/manual-check.sh shot M5-results\n'
    printf 'finish:                     scripts/manual-check.sh close\n'
    printf 'the full M1-M12 checklist:  scripts/manual-check.sh --help\n'
  ) || true

  # Committed: the pid file is written, the window is focused and recorded, and
  # the report has been attempted. The app is the caller's now; `close` owns it.
  launch_committed=1
  trap - EXIT INT TERM HUP
}

# ---------------------------------------------------------------- second -----

# A second launch must hand off to the running instance and exit: the plugin
# buffers its paths, focuses the existing window, and stops the second process
# before Tauri setup. This command proves the process story (exit before the
# timeout), that no second window appeared under a new PID, and that the
# compositor really brought the window forward. Adoption is a visible check
# recorded by M12, which this command cannot read.
#
# The binary runs from the scratch directory, so a relative path resolves
# exactly as a second launch from that directory would: the plugin resolves
# argv against the second process's cwd.
cmd_second() {
  local binary run_pid window_pid address pid_after count status start elapsed
  local active active_title active_class active_address deadline
  local baseline baseline_address baseline_title baseline_class
  local arg candidate accepted rejected

  [ $# -ge 1 ] || usage_error "second takes at least one path"
  require_window_tools
  require_tools timeout

  binary="${APP_BIN:-$APP_BIN_DEFAULT}"
  [ -e "$binary" ] ||
    die "binary not found: $binary (build it with 'scripts/ci.sh build', or point APP_BIN at one)"
  [ -f "$binary" ] || die "not a regular file: $binary"
  [ -x "$binary" ] || die "binary is not executable: $binary"
  # The command changes directory, so the binary must be absolute.
  binary=$(realpath -- "$binary")

  run_dir=$(resolve_dir "$MANUAL_DIR")
  app_log="$run_dir/app.log"
  app_pid_file="$run_dir/app.pid"
  [ -d "$run_dir" ] ||
    die "scratch directory $run_dir does not exist; start the app with 'launch' first"

  if [ -z "$(app_client_json)" ]; then
    die "no window titled '$APP_TITLE' is open; a second launch needs a running instance (start it with 'launch')"
  fi
  count=$(hyprctl clients -j 2>/dev/null |
    jq --arg title "$APP_TITLE" '[ .[] | select((.title // "") == $title) ] | length') ||
    die "could not read the client list from hyprctl"
  [ "$count" -eq 1 ] ||
    die "expected exactly one '$APP_TITLE' window before the second launch, found $count; close the extra instance first"
  window_pid=$(app_client_field .pid) ||
    die "could not read the running window's pid from hyprctl"
  address=$(app_client_field .address) ||
    die "could not read the running window's address from hyprctl"
  run_pid=""
  if [ -f "$app_pid_file" ]; then
    run_pid=$(tr -dc '0-9' <"$app_pid_file")
  fi

  # Resolve every argument against the scratch directory with the plugin's own
  # rule (paths_from_args): drop flags, join relative paths to that directory,
  # keep only existing paths. A typo would otherwise hand off nothing while the
  # process still exits 0, so require at least one accepted path and name the
  # rejects. The accepted count is what M12 records.
  accepted=0
  rejected=""
  for arg in "$@"; do
    case "$arg" in
      -*) continue ;;
      /*) candidate=$arg ;;
      *) candidate=$run_dir/$arg ;;
    esac
    if [ -e "$candidate" ]; then
      accepted=$((accepted + 1))
    else
      rejected="${rejected:+$rejected, }$arg"
    fi
  done
  if [ "$accepted" -lt 1 ]; then
    die "none of the supplied paths exists (checked against $run_dir${rejected:+; missing: $rejected}); the plugin would hand off nothing, so there is no handoff to prove"
  fi

  # Record the baseline *before* the launch: the handoff can only be shown to
  # have raised the app when some other window was active first. The terminal
  # running this command is the expected baseline.
  baseline=$(hyprctl activewindow -j 2>/dev/null) || baseline=""
  baseline_address=$(printf '%s' "$baseline" | jq -r '.address // ""' 2>/dev/null) ||
    baseline_address=""
  baseline_title=$(printf '%s' "$baseline" | jq -r '.title // ""' 2>/dev/null) ||
    baseline_title=""
  baseline_class=$(printf '%s' "$baseline" | jq -r '.class // ""' 2>/dev/null) ||
    baseline_class=""
  if [ "$baseline_address" = "$address" ]; then
    die "the '$APP_TITLE' window is already active, so a raise cannot be observed; focus another window (the terminal running this command) and retry"
  fi

  printf 'second launch from %s: %s' "$run_dir" "$binary"
  printf ' %q' "$@"
  printf '\n'
  printf '  recorded baseline: %s (class %s, address %s)\n' \
    "${baseline_title:-<none>}" "${baseline_class:-<none>}" "${baseline_address:-<none>}"
  printf '  accepted paths: %d\n' "$accepted"
  if [ -n "$rejected" ]; then
    printf '  will be dropped as missing: %s\n' "$rejected"
  fi

  start=$(now_ms)
  status=0
  ( cd "$run_dir" &&
    timeout "$SECOND_TIMEOUT_SECONDS" "$binary" "$@" >>"$app_log" 2>&1 </dev/null ) ||
    status=$?
  elapsed=$(($(now_ms) - start))

  if [ "$status" -eq 124 ]; then
    die "the second launch did not exit within ${SECOND_TIMEOUT_SECONDS} s; it must hand off and exit instead of running a second instance (log: $app_log)"
  fi
  [ "$status" -eq 0 ] ||
    die "the second launch exited with status $status instead of 0 (log: $app_log)"

  count=$(hyprctl clients -j 2>/dev/null |
    jq --arg title "$APP_TITLE" '[ .[] | select((.title // "") == $title) ] | length') ||
    die "could not read the client list from hyprctl"
  [ "$count" -eq 1 ] ||
    die "expected exactly one '$APP_TITLE' window after the second launch, found $count; two instances must never run"

  pid_after=$(app_client_field .pid) ||
    die "the '$APP_TITLE' window vanished during the second launch"
  [ "$pid_after" = "$window_pid" ] ||
    die "the second launch changed the window pid ($window_pid -> $pid_after); it must hand off, not restart"

  # Prove the window came forward *before* asking the compositor to focus it.
  # The baseline above was a different window, so a matching active window now
  # is the evidence that the plugin raised the app. The plugin discards focus
  # errors, so a refusal must be reported - never turned into a pass.
  deadline=$(($(now_ms) + 2000))
  while :; do
    active=$(hyprctl activewindow -j 2>/dev/null) || active=""
    active_address=$(printf '%s' "$active" | jq -r '.address // ""' 2>/dev/null) ||
      active_address=""
    active_title=$(printf '%s' "$active" | jq -r '.title // ""' 2>/dev/null) ||
      active_title=""
    active_class=$(printf '%s' "$active" | jq -r '.class // ""' 2>/dev/null) ||
      active_class=""
    if [ "$active_address" = "$address" ] && [ "$active_title" = "$APP_TITLE" ]; then
      break
    fi
    [ "$(now_ms)" -lt "$deadline" ] || break
    sleep 0.1
  done

  if [ "$active_address" != "$address" ] || [ "$active_title" != "$APP_TITLE" ]; then
    printf 'second launch exited in %d ms with one window (pid %s), but it did not come forward.\n' \
      "$elapsed" "$window_pid" >&2
    printf '  baseline:        %s (class %s, address %s)\n' \
      "${baseline_title:-<none>}" "${baseline_class:-<none>}" "${baseline_address:-<none>}" >&2
    printf '  expected active: %s (address %s)\n' "$APP_TITLE" "$address" >&2
    printf '  active window:   %s (class %s, address %s)\n' \
      "${active_title:-<none>}" "${active_class:-<none>}" "${active_address:-<none>}" >&2
    printf 'The compositor kept another window active. Do not record a pass; report the active window above.\n' >&2
    exit 1
  fi

  if ! focus_app_window; then
    printf 'active window: %s (class %s, address %s)\n' \
      "$active_title" "$active_class" "$active_address" >&2
    die "the window was active but could not be focused by address; do not record a pass"
  fi

  printf '  exited in %d ms (timeout %s s)\n' "$elapsed" "$SECOND_TIMEOUT_SECONDS"
  printf '  windows titled %s: %d\n' "$APP_TITLE" "$count"
  printf '  window pid: %s (unchanged)\n' "$window_pid"
  if [ -n "$run_pid" ] && [ "$run_pid" != "$window_pid" ]; then
    printf '  note: the recorded launcher pid %s differs from the window pid %s\n' \
      "$run_pid" "$window_pid"
  fi
  printf '  active before launch: %s (class %s, address %s)\n' \
    "${baseline_title:-<none>}" "${baseline_class:-<none>}" "${baseline_address:-<none>}"
  printf '  active after handoff: %s (class %s, address %s)\n' \
    "$active_title" "$active_class" "$active_address"
  printf '  paths accepted for handoff: %d' "$accepted"
  if [ -n "$rejected" ]; then
    printf ' (dropped as missing: %s)' "$rejected"
  fi
  printf '\n  paths handed off; confirm adoption in the window (M12)\n'
}

# ----------------------------------------------------------------- focus -----

cmd_focus() {
  local address
  [ $# -eq 0 ] || usage_error "focus takes no arguments"
  require_window_tools
  run_dir=$(resolve_dir "$MANUAL_DIR")
  app_log="$run_dir/app.log"
  app_pid_file="$run_dir/app.pid"

  if [ -z "$(app_client_json)" ]; then
    if [ -f "$app_pid_file" ]; then
      die "no window titled '$APP_TITLE' is open (recorded pid $(tr -dc '0-9' <"$app_pid_file") is not showing one); start the app with 'launch'"
    fi
    die "no window titled '$APP_TITLE' is open; start the app with 'launch'"
  fi

  focus_app_window || die "could not focus the '$APP_TITLE' window"
  address=$(app_client_field .address)
  printf 'focused %s (%s) at %s\n' "$APP_TITLE" "$address" "$(app_geometry)"
}

# ------------------------------------------------------------------ shot -----

cmd_shot() {
  local name dir file geometry capture_dims want_dims
  [ $# -eq 1 ] || usage_error "shot takes exactly one name (for example: shot M5-results)"
  name=${1%.png}
  case "$name" in
    "" | . | .. | */*) usage_error "shot name must be a plain name without directories: '$1'" ;;
  esac
  require_tools grim magick
  require_window_tools

  if [ -z "$(app_client_json)" ]; then
    die "no window titled '$APP_TITLE' is open; start the app with 'launch'"
  fi
  focus_app_window || die "could not focus the '$APP_TITLE' window"
  # Focus can switch workspaces and resize a tiled window, and the compositor
  # needs a moment for the focus animation and the repaint before grim reads
  # the output - so read the geometry *after* focusing, then settle.
  sleep 0.5
  geometry=$(app_geometry) || die "the '$APP_TITLE' window vanished before it could be captured"
  want_dims=$(app_client_json | jq -r '"\(.size[0])x\(.size[1])"')

  dir=${SHOT_DIR:-docs/verification/$(date +%F)}
  mkdir -p -- "$dir"
  file="$dir/$name.png"

  grim -g "$geometry" "$file" || die "grim failed to capture '$geometry' into $file"
  capture_dims=$(magick identify -format '%wx%h' "$file" 2>/dev/null) ||
    die "grim wrote $file but it is not a readable image"
  [ -s "$file" ] || die "grim wrote an empty file: $file"
  printf 'wrote %s (%s, window %s at %s)\n' "$file" "$capture_dims" "$want_dims" "$geometry"
  if [ "$capture_dims" != "$want_dims" ]; then
    printf 'note: the capture is %s and the window is %s in layout pixels; a monitor scale other than 1 makes the PNG larger\n' \
      "$capture_dims" "$want_dims"
  fi
}

# ----------------------------------------------------------------- close -----

cmd_close() {
  local pid window_pid start elapsed
  [ $# -eq 0 ] || usage_error "close takes no arguments"
  require_tools hyprctl jq

  run_dir=$(resolve_dir "$MANUAL_DIR")
  app_log="$run_dir/app.log"
  app_pid_file="$run_dir/app.pid"

  # The marker is the safety model's only proof that this directory (and the
  # app.pid in it) is ours. An unmarked directory is never signalled.
  if [ -e "$run_dir" ] || [ -L "$run_dir" ]; then
    assert_marked "$run_dir"
  fi

  pid=""
  if [ -f "$app_pid_file" ]; then
    pid=$(tr -dc '0-9' <"$app_pid_file")
  fi

  # A stale record must never be signalled. Use it only when it is really the
  # app; otherwise fall back to the pid Hyprland reports for the app window,
  # which is verified by the compositor. A live pid that is neither is refused.
  if [ -n "$pid" ] && pid_is_the_app "$pid"; then
    :
  else
    window_pid=$(app_client_field .pid 2>/dev/null) || window_pid=""
    if pid_alive "$window_pid"; then
      pid=$window_pid
    elif [ -n "$pid" ] && pid_alive "$pid"; then
      die "refusing to signal pid $pid: it does not look like '$APP_TITLE' (checked /proc/$pid/exe, /proc/$pid/comm and the Hyprland window pid); remove $app_pid_file if you know the record is stale"
    fi
  fi

  if ! pid_alive "$pid"; then
    rm -f "$app_pid_file"
    if [ -n "$(app_client_json)" ]; then
      die "a window titled '$APP_TITLE' is open but no live pid is recorded; close it by hand"
    fi
    printf 'nothing to close: no running app and no window titled %s\n' "$APP_TITLE"
    return 0
  fi

  # Re-check immediately before the signal: the branch above and the kill must
  # not be separated by a window that closed and a pid that got reused.
  pid_is_the_app "$pid" ||
    die "refusing to signal pid $pid: it does not look like '$APP_TITLE'"

  start=$(now_ms)
  printf 'terminating pid %s\n' "$pid"
  kill -TERM "$pid" 2>/dev/null || true
  if ! wait_for_pid_exit "$pid" "$CLOSE_WAIT_SECONDS"; then
    printf 'pid %s is still running after %s s; sending SIGKILL\n' "$pid" "$CLOSE_WAIT_SECONDS"
    kill -KILL "$pid" 2>/dev/null || true
    wait_for_pid_exit "$pid" 2 || die "pid $pid survived SIGKILL"
  fi
  # The window can outlive the process by a frame; `launch` refuses to start
  # while one is open, so wait for the surface to go too.
  wait_for_window_gone 2 || true
  elapsed=$(($(now_ms) - start))
  rm -f "$app_pid_file"

  if [ -n "$(app_client_json)" ]; then
    die "pid $pid exited but a window titled '$APP_TITLE' is still mapped"
  fi
  printf 'closed: pid %s gone in %d ms, no window titled %s left\n' \
    "$pid" "$elapsed" "$APP_TITLE"
}

# -------------------------------------------------------------------- main ---

cleanup_work_dir() {
  if [ -n "$work_dir" ] && [ -d "$work_dir" ]; then
    rm -rf -- "$work_dir"
  fi
}
trap cleanup_work_dir EXIT

command="${1-}"
if [ $# -gt 0 ]; then
  shift
fi

case "$command" in
  sample)
    cmd_sample "$@"
    ;;
  launch)
    cmd_launch "$@"
    ;;
  second)
    cmd_second "$@"
    ;;
  focus)
    cmd_focus "$@"
    ;;
  shot)
    cmd_shot "$@"
    ;;
  close)
    cmd_close "$@"
    ;;
  cleanup)
    cmd_cleanup "$@"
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
    printf 'Unknown command: %s\n\n' "$command" >&2
    usage >&2
    exit 2
    ;;
esac
