# Manual verification — 2026-12-07 (feature 07, Task 12)

This is the dated evidence record for the manual half of feature 07, Task 12
("full gates and manual observation"). It separates two things plainly:

1. what the hardening pass proves automatically or structurally, with the test
   names and the refusal-harness transcript that back it; and
2. what genuinely requires a seated, interactive Hyprland run — the native
   picker, the live second-launch raise, and `close` against a running app
   window — and **was not performed in this build session**.

Nothing below claims an observation that was not made. Where a behaviour is
proven only by a rendered or unit test, it is labelled that way; the native
dialog and the two-process focus transition are not claimed.

The automated gates for this task are recorded in `GATES.md` from the same date.

## Run block

| Field | Value |
|---|---|
| Run date | 2026-12-07 |
| Repository state | `HEAD` `a2799cfeb107ee8ccf419de60d1ebca92d04fe3a`; `git status --porcelain` = 82 entries (the feature-07 hardening tree is uncommitted) |
| Session present | Hyprland live (`HYPRLAND_INSTANCE_SIGNATURE` set, `WAYLAND_DISPLAY=wayland-1`); `hyprctl`, `wtype`, `grim`, `zenity` installed |
| Session used for GUI | **No** — the desktop was in active unrelated use, and M1 needs a physical Escape press (see *What remains manual*) |
| Binary | `src-tauri/target/release/heic-image-converter`, dated 2026-12-04 15:25; **not rebuilt** in this pass, so a live M-run must start from `scripts/ci.sh build` |
| Fixture corpus | `src-tauri/tests/fixtures/generate.sh` drift guard: all 47 committed fixtures match; no bytes changed |
| Scratch directory | none created (no GUI launch); refusal harness used throwaway directories under `/tmp/opencode/` and removed them |

## What this pass proves automatically or structurally

### Picker latch, Escape, and focus (U1, U2, T5)

The app's own latch is rendered-tested. `pickerBusy` is cleared when the native
`open()` call settles, so a scan does not own Escape or silently no-op the Add
controls. Passing rendered tests in `src/App.test.tsx`:

- `escape_dismisses_a_notice_during_a_scan` — Escape during an in-flight scan
  dismisses the notice instead of being swallowed by the picker latch.
- `a_second_picker_is_ignored_while_one_is_open` — the latch still refuses a
  second native dialog.
- `a_cancelled_picker_returns_focus_to_the_button_that_opened_it` — cancelling
  the native picker returns focus to its trigger.
- `reading_pickers_say_why_they_are_disabled` and
  `every_locked_control_explains_why_while_converting` — no enabled control
  silently no-ops.
- `removing_a_middle_row_keeps_focus_in_the_list` and
  `dismissing_the_toast_does_not_drop_focus_to_the_body` — focus never falls to
  `<body>`.
- `a_keyboard_only_run_adds_converts_and_reveals` — Tab reachability of
  `Show results` is proven from a non-focused start, with Enter to reveal.

**Boundary:** these prove the app-side latch and focus model. They do not prove
that the native XDG-portal dialog closes on Escape. That is M1 below.

### Single-instance argv and app identity (C3, C7)

Unit-tested in Rust:

- `single_instance::tests::startup_paths_takes_argv_as_os_strings` — the startup
  command intakes `args_os`, never `std::env::args()`.
- `single_instance::tests::paths_from_args_survives_a_non_utf8_argument` — a
  non-UTF-8 argv entry does not panic or abort adoption.

The manual-script safety guards from Task 11 were exercised without launching a
GUI. The commands and their exact output:

```
--- A: close refuses an unmarked scratch directory ---
$ MANUAL_DIR=<unmarked dir> scripts/manual-check.sh close
error: refusing to touch /tmp/opencode/refusal-harness-2026-12-07/unmarked.JR9flc: no .heic-manual marker (run 'sample' there, or remove the directory yourself)
exit=1

--- B: close refuses a live pid that is not the app ---
$ MANUAL_DIR=<marked dir with app.pid = a live `sleep`> scripts/manual-check.sh close
error: refusing to signal pid 295453: it does not look like 'HEIC Image Converter' (checked /proc/295453/exe, /proc/295453/comm and the Hyprland window pid); remove <dir>/app.pid if you know the record is stale
exit=1
victim 295453 still alive: no signal was sent

--- C: second refuses when no app window is open ---
$ MANUAL_DIR=<marked dir> scripts/manual-check.sh second missing.png
error: no window titled 'HEIC Image Converter' is open; a second launch needs a running instance (start it with 'launch')
exit=1

--- D: close is a no-op with nothing running (marked dir) ---
$ MANUAL_DIR=<marked dir> scripts/manual-check.sh close
nothing to close: no running app and no window titled HEIC Image Converter
exit=0
```

Case B is the C7 guarantee that matters: a stale or recycled `app.pid` cannot
lead to an unrelated process being signalled, and the harness proves the victim
was still alive after the refusal. Case D shows the no-op path does not require
a running app. The zero-existing-path guard in `second` (N2) and the pre-launch
baseline-window requirement (N3) sit behind the "app window is open" check, so
they can only be exercised with a live instance; they remain part of M12.

### Settings I/O (A1, C1, P1, S1)

Rust (`settings::tests`): `save_creates_the_file_owner_only`,
`save_does_not_follow_a_pre_planted_temp_symlink`,
`save_survives_a_stale_temp_from_a_recycled_pid`,
`save_replaces_the_file_and_leaves_no_temp`,
`save_creates_the_config_directory`. Both commands are `async fn` Tauri commands
with the filesystem work on `spawn_blocking`, so the IPC/main thread never does
the I/O; the temp file is `create_new` with owner-only mode, and the atomic
rename is unchanged.

Frontend: `src/settings.test.ts` pins the `maxDimension` boundary
(`4294967295` parses, `4294967296` becomes `null`) and the `loadFailed` shape;
`src/App.test.tsx` `a_failed_settings_load_is_not_overwritten_on_mount_but_later_changes_save`
proves the mount save is skipped after a failed read while later user changes
still persist.

### Queue scan epoch (C2, T1)

Reducer tests in `src/machine.test.ts`:

- `clear_all_during_a_scan_discards_the_scan_when_it_lands`
- `clear_all_during_a_scan_discards_its_failure_and_keeps_a_newer_scans_slot`
- `a_scan_started_after_clear_all_still_adds_its_files`
- `a_scan_that_lands_mid_conversion_is_discarded` (asserts phase stays
  `converting`, `reading` decrements, files/summary/estimate key unchanged, and
  the exact info notice)

Rendered integration: `src/App.test.tsx`
`clear_all_during_a_scan_is_not_undone_when_the_scan_lands`.

### ICC ceiling (C4, N1)

`metadata::tests`: `an_oversized_icc_is_dropped_on_every_input_path`,
`an_oversized_icc_source_still_converts_to_every_output_format`,
`profiles_above_the_ceiling_are_dropped_not_errored`,
`the_heic_path_is_held_to_the_same_ceiling`,
`the_icc_ceiling_is_within_the_documented_bounds`,
`the_probe_budget_is_finite_and_covers_the_icc_ceiling`,
`the_probe_refuses_an_iccp_that_would_inflate_past_its_budget`.
`fixture_corpus::icc_helpers_distinguish_decodable_from_malformed_input` proves
the helpers no longer collapse a decode failure to "no profile".

The shipped ceiling is `MAX_ICC_BYTES = 1 MiB`, inside the documented bounds
(≤ 4 MiB, below JPEG's 16,707,345-byte APP2 limit), and enforced on every
extraction path.

### HEIC transform vs. EXIF orientation (C6)

`decode::tests`: `an_auxiliary_item_transform_does_not_suppress_exif_rotation`,
`an_identity_container_rotation_does_not_suppress_exif_rotation`,
`a_container_rotation_wins_over_exif`, `a_container_mirror_wins_over_exif`,
`heic::tests::container_transform_detection_is_exact_on_fixtures_and_conservative_on_garbage`.
The generator's postconditions prove `aux-transform-exif.heic` reports no primary
transform and `identity-irot-exif.heic` reports an identity `irot`, both with
EXIF Orientation 6 on a 40x30 primary.

### IPTC (T6)

`format_matrix::metadata_fixture_outputs_carry_no_iptc` and
`synthetic_app13_photoshop_irb_is_reported_as_iptc`; the generator reads the IPTC
fields back from `metadata.jpg` and asserts `metadata.heic` carries none. The
matrix still asserts its 255-output budget (`MATRIX_OUTPUTS = 255`).

### Rendered copy and failure labels (T3, T4)

`src/App.test.tsx` `the_rail_renders_the_per_format_metadata_hint_and_the_full_footnote`;
`src/errors.test.ts` `every_summarizable_kind_prints_its_exact_label` and
`a_mixed_summary_pins_label_and_order_composition`.

## What remains manual, and why

These are the behaviours that need a seated Hyprland session and a human at the
keyboard. **They were not performed by this build session.** The release binary
on disk predates the feature-07 tree, so rebuild first:

```sh
scripts/ci.sh build
```

### M1 — the native picker and Escape

Why it is manual: the dialog is the desktop's XDG-portal window, a separate
focused client. On 2026-12-04 synthetic `wtype -k Escape` did not reach the GTK
portal dialog; the closing Escape was physical. The app-side Escape ladder is
covered by the rendered tests above; the dialog's own Escape is not.

```sh
scripts/manual-check.sh launch
hyprctl clients -j | jq -r '.[] | "\(.title) :: class=\(.class)"'
wtype -M ctrl -k o -m ctrl
# poll the same hyprctl command until a new client appears
# with the dialog focused, press Escape on the physical keyboard
scripts/manual-check.sh focus
```

Record: the dialog title and class (portal vs. `zenity` fallback), that a new
client appeared, that physical Escape closed it, the app PID before and after
(unchanged), and that `focus` still finds the app window. If no new client
appears, record "no portal/zenity dialog appeared" and do **not** record an
Escape pass.

### M12 — live second-launch raise and adoption

Why it is manual: the handoff's visible half is the compositor raising the
running window and the queue growing; the script can prove exit timing, window
count, PID stability and the active-window transition, but adoption itself is a
visible check. A raise can only be observed from another window, so the terminal
running the command must be focused first.

```sh
scripts/manual-check.sh launch "$MANUAL_DIR/ui/portrait.jpg"
scripts/manual-check.sh second ui/missing.png     # zero-path refusal; must exit non-zero and print no "paths accepted" line
# focus the terminal that runs the next command
scripts/manual-check.sh second "$MANUAL_DIR/ui/alpha.png"
scripts/manual-check.sh second ui/big.png
# focus the terminal again, start a conversion, then before it ends:
scripts/manual-check.sh second ui/nested/photo.png
```

Record for each accepted launch: the printed accepted count, that the process
exited before the 10 s timeout, exactly one `HEIC Image Converter` window with
the same PID, the recorded baseline (the terminal), that the app became active,
and the resulting row count. For the during-conversion launch, record the exact
toast `Let the current conversion finish first.` and that no `photo.png` row was
added. The zero-path launch must be recorded as a refusal.

### `close` against a live app window

Why it is manual: the identity check reads `/proc/<pid>/exe` and the Hyprland
window PID, which needs a real running window (the refusal half is proven above).

```sh
scripts/manual-check.sh launch "$MANUAL_DIR/ui/portrait.jpg"
scripts/manual-check.sh close
```

Record: the `terminating pid N` line, the `closed: pid N gone in X ms, no window
titled HEIC Image Converter left` line, and that no stray window remains.

## Limits of this record

- No GUI was launched, no window was focused or captured, and no screenshot was
  taken in this pass. There are no PNGs for 2026-12-07, and none are claimed.
- M2–M11 are unchanged by this hardening pass and are not re-observed here; the
  last full M-run remains `docs/verification/2026-12-04/OBSERVATIONS.md`.
- The 2026-12-04 synthetic-key caveat still applies to M1: `wtype` does not
  reach the GTK portal dialog, so the closing Escape must be physical.
- The zero-existing-path guard and the pre-launch baseline-window requirement in
  `second` could not be exercised without a live instance; they are code-present
  and `bash -n`-clean but not observed in this pass.
- Gate counts and fixture-drift results are in `GATES.md` from the same date.
