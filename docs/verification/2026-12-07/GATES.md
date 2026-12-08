# Gate record — 2026-12-07 (feature 07, Task 12)

Automated gates for the stage-03 hardening pass (feature 07, Task 12). Every
command below was executed in `/home/darticus/Code/work/image-converter` on
`HEAD` `a2799cfeb107ee8ccf419de60d1ebca92d04fe3a` plus the uncommitted feature-07
working tree (**82** `git status --porcelain` entries). Raw output was captured
to `/tmp/opencode/gates-2026-12-07/` (scratch, outside the repository); the
counts below are from that output.

Toolchain: Node `v26.13.1`, npm `11.20.0`, cargo `1.100.1`
(`3acc79c0c 2026-11-05`, Arch Linux). The fixture generators were available:
`magick`, `heif-enc`, `heif-info`, `exiv2`, `python3`.

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives verified, 9 extracted libraries matched, `heif-rs` 26.10.3 locked from `vendor/heif-rs` |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **153 tests passed**; `tsc && vite build` transformed 35 modules |
| Frontend tests | `npm test` | **PASS** (exit 0) — Vitest 6 files / **153 tests passed** |
| Frontend build | `npm run build` | **PASS** (exit 0) — `tsc` clean; Vite production build finished in 132 ms |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; `cargo test --locked`: **291 tests, 286 passed, 0 failed, 5 ignored**, finished in 553.77 s |
| Rust tests | `(cd src-tauri && cargo test --locked)` | **PASS** (exit 0) — **286 passed, 0 failed, 5 ignored**, finished in 322.68 s |
| Manual-script syntax | `bash -n scripts/manual-check.sh` | **PASS** (exit 0), no output |

`npm test` and `npm run build` are the two stages inside
`scripts/ci.sh frontend`; they were re-run standalone as the feature spec asks,
and the counts matched the combined run.

## Verbatim gate summaries

Trust:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
trust gate: PASS
```

Frontend (`scripts/ci.sh frontend`, standalone `npm test` identical):

```
 Test Files  6 passed (6)
      Tests  153 passed (153)
```

```
✓ 35 modules transformed.
dist/index.html                   0.52 kB │ gzip:  0.32 kB
dist/assets/index-CrbbC-Ij.css   15.52 kB │ gzip:  3.91 kB
dist/assets/index-56VitffL.js   278.21 kB │ gzip: 84.51 kB
✓ built in 117ms
```

Rust (`scripts/ci.sh rust`; formatting stage printed nothing):

```
running 291 tests
test result: ok. 286 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 553.77s
```

Standalone Rust suite:

```
running 291 tests
test result: ok. 286 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 322.68s
```

The 5 ignored tests are the documented calibration/measurement runs plus the
manifest updater, not skipped feature tests:

- `estimate::tests::estimate_cost_on_the_mixed_batch`
- `estimate::tests::estimate_overlap_cost_on_the_mixed_batch`
- `format_matrix::measure_lossy_metrics_for_every_fixture_and_preset`
- `scale_bench::tests::scale_measurements`
- `fixture_corpus::update_fixture_manifest`

## Fixture drift guard

```sh
cd src-tauri/tests/fixtures && ./generate.sh
```

Result: exit 0. Every postcondition passed and the guard reported:

```
drift guard: all 47 committed fixtures match
```

No fixture bytes changed, so the documented regeneration path
(`ALLOW_FIXTURE_CHANGES=1 ./generate.sh` then
`cargo test -- --ignored update_fixture_manifest`) was **not** run. The
`manifest.json` and `README.md` hashes before and after the guard are identical:

```
4027ef218c4918d5a7d7f60c9ca77c3f222856fac85c1c4efb3f731ad3684ac7  manifest.json
ef398fd43e816c43a6d4619472caba73fcfb6562f60e5023224c3dcb9635cc7d  README.md
```

The 47 fixtures include the untracked new files from Tasks 2–4
(`metadata.jpg`, `metadata.heic`, `aux-transform-exif.heic`,
`identity-irot-exif.heic`, the transform-precedence HEICs, the wide-gamut pair,
the mixed batch, and the `icc/` asset); they are part of the uncommitted
feature-07 tree, not artifacts created by this pass.

## Acceptance evidence from this run

Every acceptance box that names a gate or an automated test is supported by the
run above. The mapping:

| Acceptance box | Evidence |
|---|---|
| `startup_paths` never calls `std::env::args()`; invalid-UTF-8 argv does not panic (`C3`) | `single_instance::tests::startup_paths_takes_argv_as_os_strings`, `paths_from_args_survives_a_non_utf8_argument` |
| One ICC ceiling on every input; oversized profile still converts; bounded probe; helpers distinguish decode failure (`C4`, `N1`) | `metadata::tests::an_oversized_icc_is_dropped_on_every_input_path`, `an_oversized_icc_source_still_converts_to_every_output_format`, `the_probe_budget_is_finite_and_covers_the_icc_ceiling`, `the_probe_refuses_an_iccp_that_would_inflate_past_its_budget`, `fixture_corpus::icc_helpers_distinguish_decodable_from_malformed_input` |
| HEIC orientation bound to the primary; auxiliary/identity transforms keep EXIF (`C6`) | `decode::tests::an_auxiliary_item_transform_does_not_suppress_exif_rotation`, `an_identity_container_rotation_does_not_suppress_exif_rotation`, `heic::tests::container_transform_detection_is_exact_on_fixtures_and_conservative_on_garbage`; `aux-transform-exif.heic` and `identity-irot-exif.heic` postconditions |
| IPTC fixture + APP13 control (`T6`) | `format_matrix::metadata_fixture_outputs_carry_no_iptc`, `synthetic_app13_photoshop_irb_is_reported_as_iptc`; matrix `MATRIX_OUTPUTS = 255` |
| `maxDimension` boundary 4294967295/4294967296 (`A1`) | `src/settings.test.ts` boundary case; `formats::tests::max_dimension_bounds_pin_the_u32_contract`, `sanitized_keeps_only_in_range_max_dimensions` |
| Failed settings read leaves file and legacy key; later change saves (`C1`) | `src/App.test.tsx` `a_failed_settings_load_is_not_overwritten_on_mount_but_later_changes_save`; `src/settings.test.ts` `loadFailed` cases |
| Settings commands off the main thread; exclusive owner-only temp; stale-temp safe (`P1`, `S1`) | `settings::tests::save_creates_the_file_owner_only`, `save_does_not_follow_a_pre_planted_temp_symlink`, `save_survives_a_stale_temp_from_a_recycled_pid`, `save_replaces_the_file_and_leaves_no_temp` |
| Clear during a scan is not undone; epoch documented; three reducer tests (`C2`, `T1`) | `machine.test.ts` `clear_all_during_a_scan_discards_the_scan_when_it_lands`, `a_scan_started_after_clear_all_still_adds_its_files`, `a_scan_that_lands_mid_conversion_is_discarded`; `App.test.tsx` `clear_all_during_a_scan_is_not_undone_when_the_scan_lands` |
| Rendered rail copy; all 20 failure labels (`T3`, `T4`) | `App.test.tsx` `the_rail_renders_the_per_format_metadata_hint_and_the_full_footnote`; `errors.test.ts` `every_summarizable_kind_prints_its_exact_label`, `a_mixed_summary_pins_label_and_order_composition` |
| Picker latch ends with the dialog; Escape during a scan; focus never falls to `<body>`; Tab reachability (`U1`, `U2`, `T5`) | `App.test.tsx` `escape_dismisses_a_notice_during_a_scan`, `a_second_picker_is_ignored_while_one_is_open`, `a_cancelled_picker_returns_focus_to_the_button_that_opened_it`, `removing_a_middle_row_keeps_focus_in_the_list`, `dismissing_the_toast_does_not_drop_focus_to_the_body`, `a_keyboard_only_run_adds_converts_and_reveals` |
| Docs state shipped behaviour; picker row matches evidence (`M1`–`M7`) | Doc edits are in the working tree; `docs/BEHAVIOR.md` now labels the picker-Escape row `By inspection + Manual` and cites the 2026-12-04 M1 record |
| Manual script cannot kill an unrelated PID, cannot report a zero-path handoff, requires a baseline window (`C7`, `N2`, `N3`) | `bash -n` clean; refusal harness transcript in `OBSERVATIONS.md` (unmarked dir and unrelated-PID cases exercised). The zero-path and baseline-window branches need a live app window and remain an M12 manual check |
| All gates pass | This table |

## Notes

- No gate needed a workaround. `scripts/ci.sh rust` and
  `(cd src-tauri && cargo test --locked)` are the same locked suite; the second
  run was faster (322.68 s vs 553.77 s) because the first had already built and
  the machine was less loaded.
- The live GUI checks (M1 picker Escape, M12 second-launch raise, `close` against
  a running app) were **not** performed in this pass. `OBSERVATIONS.md` records
  why, names the exact commands, and lists what each observation must capture.
