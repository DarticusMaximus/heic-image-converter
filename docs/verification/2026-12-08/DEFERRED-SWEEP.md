# Deferred review sweep — recorded run (feature 08, Task 8)

Recorded run of stage 04's deferred-findings sweep: the six fixes (C5, T2, U3,
U4, D1, T5) as one commit, the before/after test counts, the three gates, and the
orientation script's short-run guard. Every command below ran in
`/home/darticus/Code/work/image-converter` on `main` against a clean tree at the
certified `HEAD` `f2dde159495f58611390e1e7e190ec808c06e32e` (commit "Close the
six deferred review findings"); `git status --porcelain -uall` printed nothing
before the first gate and nothing between them. The evidence file is committed
as a separate later commit, so **the certified tree is `f2dde15`, not the commit
that carries this record.** Raw output was captured to
`/tmp/opencode/f08-task8/` (scratch, outside the repository).

The "before" counts were measured at the pre-feature `HEAD`
`9d84755f0fa2b45e28e5e924d9e3273874cfd2f9` by stashing the working tree
(`git stash push`, no `-u`, no untracked files), running both suites, and popping
the stash; the restored `git diff` hashed identically (`sha256 1a2a7e40…`) to the
pre-stash tree, so no task-1–7 change was lost.

No conversion, decode, metadata, IPC, settings JSON schema, error copy, or
user-facing text changed. The only visible effects are that **Cancel stays
focusable during a cancel while keeping its disabled look**, and **`Choose
images` stops claiming primary while it is disabled**. `docs/HEIC-SOURCE-REVIEW.md`,
the codec manifests under `src-tauri/vendor/heif-bundles/`, and the licence
obligations are untouched by this sweep.

## Before / after test counts

Measured, not estimated:

| Suite | Before (`9d84755`) | After (`f2dde15`) | Delta |
|---|---|---|---|
| Rust (unit `lib`) | `running 309` — **304 passed, 0 failed, 5 ignored** | `running 312` — **307 passed, 0 failed, 5 ignored** | **+3 pass, 5 ignored held** |
| Frontend (Vitest) | 6 files / **153 passed** | 6 files / **157 passed** | **+4 pass** |

The three Rust additions are the two C5 tests and the one D1 drift test; the four
frontend additions are the two T2 tests, the U3 focus test, and the U4 primary
test. The five ignored Rust tests are the pre-existing deliberate ones
(`scale_measurements`, the two `estimate_*_cost_*` reports, the lossy-metric
calibration report, and the fixture `update_fixture_manifest`).

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS (exit 0)** — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs`, one-pager rules pass |
| Frontend | `scripts/ci.sh frontend` | **PASS (exit 0)** — Vitest 6 files / **157 passed**; `✓ built in 110ms` |
| Rust | `scripts/ci.sh rust` | **PASS (exit 0)** — `cargo fmt --check` clean; `running 312 tests` → **307 passed, 0 failed, 5 ignored** (331.21 s) |
| Orientation | `scripts/verify-orientation.sh` | **PASS (exit 0)** — `summary: 13 of 13 checks passed` |
| Orientation, bumped | `TOTAL_CHECKS=14`, run, restore | **FAIL (exit 1)** — `summary: 13 of 14 checks passed` + `error: 13 of 14 checks passed` |

### Verbatim gate tails

Trust:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
==> IT one-pager content check
one-pager: 8 sections, 130 lines, 936 words, 4 shell blocks
trust gate: the one-pager matches its rules
trust gate: PASS
```

Frontend tests:

```
 Test Files  6 passed (6)
      Tests  157 passed (157)
```

Frontend build:

```
✓ 35 modules transformed.
...
✓ built in 110ms
```

Rust:

```
running 312 tests
test result: ok. 307 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 331.21s
```

The three added Rust tests appear as `... ok` in that run:

```
test fixture_corpus::fixture_licensing_matches_the_manifest_and_readme ... ok
test settings::tests::read_rejects_a_settings_file_over_the_size_cap ... ok
test settings::tests::save_rejects_settings_over_the_size_cap ... ok
```

## Orientation script (T5)

Full run against the committed tree (exit 0):

```
PASS deep10-rotated.heic
summary: 13 of 13 checks passed
```

Short-run proof: the script was backed up byte-for-byte, `TOTAL_CHECKS=13` was
changed to `14`, and the run produced:

```
summary: 13 of 14 checks passed
error: 13 of 14 checks passed
```

exit **1**. The backup was restored and `cmp` reported the file identical
(`sha256 6a837657…`); the restored script was re-run to
`summary: 13 of 13 checks passed`, exit **0**, and `git status --porcelain -uall`
printed nothing. The script remains local-only: it is not wired into
`scripts/ci.sh`, `.github/workflows/`, or `cargo`.

## Finding by finding

### C5 — bound the settings read and save (Rust)

- **File and change:** `src-tauri/src/settings.rs`. Adds
  `pub(crate) const MAX_SETTINGS_BYTES: u64 = 64 * 1024;` (**65536** bytes).
  `read_settings` checks `std::fs::metadata(path).len()` **before** reading the
  body: `NotFound` still returns `Ok(None)`; a file over the cap returns
  `Err(InvalidData)` naming the observed length and the cap. `write_settings`
  refuses `contents.len() as u64 > MAX_SETTINGS_BYTES` with the same `InvalidData`
  error **before** `create_dir_all`, so an oversized save leaves no directory and
  no file.
- **Tests:** `read_rejects_a_settings_file_over_the_size_cap` and
  `save_rejects_settings_over_the_size_cap`, each also asserting the boundary in
  the same test (exactly `MAX` bytes accepted).
- **Red → green:** added first against the pre-cap code (Task 1); they failed
  because the cap did not exist (the constant was absent and the guard
  unenforced). After Task 2's implementation both pass, and the existing
  missing-file, directory-creation, owner-only, temp-symlink, and stale-temp tests
  still pass.
- **Diverged:** none.
- **Verifier caveat (i):** the save test asserts the settings *file* is not
  created, but it does not observe that the parent *directory* was not created.
  The `guard-before-create_dir_all` ordering is verified by code read
  (`settings.rs`, the length check precedes `create_dir_all`), not by the test.

### T2 — restore the moved settings test and pin the storage guards

- **File and change:** `src/settings.test.ts`. Adds `vi` to the vitest import,
  `vi.mock("./api")` (auto-mock), and the `saveSettings` / `defaultSettingsIO`
  imports. No production source change — the guards already exist in
  `src/settings.ts`.
- **Tests:** `stays_silent_when_storage_rejects_writes` pins the public save seam
  (`saveSettings` = `createQueuedSaver(defaultSettingsIO.save)`) swallowing a
  rejected write; `default_settings_io_tolerates_a_throwing_local_storage`
  pins `readLegacy()` returning `null` and `removeLegacy()` not throwing when
  `Storage.prototype.getItem`/`removeItem` throw.
- **Mutation proof:** deleting the `catch` in `defaultSettingsIO.readLegacy`
  makes the storage test fail; making `createQueuedSaver`'s `.catch(() => {})`
  rethrow makes the save test fail. Both restored; both pass in the certified run.
- **Diverged:** none.

### U3 — keep focus through a cancel request

- **Files and change:** `src/components/SettingsRail.tsx` drops the native
  `disabled` attribute (which blurs a focused button to `<body>`) for
  `aria-disabled={cancelling ? "true" : undefined}` plus
  `onClick={cancelling ? undefined : onCancel}`. `src/styles.css` extends the
  disabled rule to `.btn:disabled, .btn[aria-disabled="true"]` (opacity 0.45,
  `cursor: not-allowed`) and adds `:not([aria-disabled="true"])` to `.btn:hover`,
  `.btn:active`, `.btn.primary:hover`, and `.btn.ghost:hover`, so the
  `aria-disabled` control gains no hover or active feedback.
- **Tests:** `src/App.test.tsx` adds
  `cancelling_keeps_focus_on_cancel_and_a_rejected_cancel_restores_it` and updates
  the escape-cancel assertion from `toBeDisabled()` to
  `toHaveAttribute("aria-disabled", "true")`.
- **Red → green:** the new test fails against the old component (the old Cancel
  carried native `disabled`, so `not.toBeDisabled()` and the `aria-disabled`
  assertion both fail); it passes with the fix. Restoring `disabled={cancelling}`
  reproduces the failure. The CSS parity is confirmed by `grep -n 'aria-disabled'
  src/styles.css` (the rule extension and the four exclusions) and a visual read,
  not by a unit test.
- **Diverged:** none.
- **Verifier caveat (ii):** jsdom does not blur a focused button when it is
  disabled, so the `toHaveFocus()` assertions are trivially green there. The
  red → green is carried by `not.toBeDisabled()` and the `aria-disabled`
  attribute assertion; the real-browser fix (no native `disabled`) is present and
  the CSS parity is grepped.

### U4 — no primary marker on a disabled control

- **Files and change:** `src/components/DropZone.tsx` makes the primary
  class/marker conditional on `!busy`:
  `className={busy ? "btn" : "btn primary"}` and
  `data-primary={busy ? undefined : "true"}`.
- **Test:** `src/App.test.tsx` adds
  `empty_while_reading_marks_no_disabled_primary`, reusing the reading flow: add
  a row, start a deferred second scan, remove the last row so the drop zone
  renders while `reading`, then assert every `[data-primary="true"]` element is
  enabled and the disabled `Choose images` carries no `data-primary`.
- **Red → green:** fails against the old unconditional `data-primary="true"` on
  the disabled picker; passes after the fix. Reverting the `busy` condition
  reproduces the failure. The existing
  `every_state_has_at_most_one_primary_action`,
  `a_cancelled_batch_keeps_convert_as_the_primary_action`, and
  `reading_pickers_say_why_they_are_disabled` still pass.
- **Diverged:** none.

### D1 — reconcile the fixture README with the manifest licence

- **Files and change:** `src-tauri/tests/fixtures/README.md` rewrites the opening
  paragraph to state that fixtures are generated by `generate.sh` and licensed
  `GPL-3.0-or-later`, matching each manifest entry's `provenance.license`, that
  the only non-generated asset (`icc/sP3-display-p3.icc`) is `CC0-1.0`, and that
  nothing in the corpus is non-redistributable. Prose only — the generated table
  between its markers is byte-identical and `manifest.json` licence values are
  unchanged. `grep -c 'carries no redistribution'` prints **0**.
- **Test:** `src-tauri/src/fixture_corpus.rs` adds
  `fixture_licensing_matches_the_manifest_and_readme`: every fixture's
  `provenance.license` equals `GPL-3.0-or-later`, the README contains
  `GPL-3.0-or-later`, and the README **after collapsing ASCII whitespace** does
  not contain `carries no redistribution obligation` (the raw phrase used to span
  a line break, so a plain `contains` would be vacuous).
- **Mutation proof:** changing one fixture's licence in `manifest.json` makes the
  test fail; re-inserting the old line-wrapped "carries no redistribution /
  obligation" sentence makes the whitespace-collapsed check fail. Both restored;
  it passes in the certified run. `readme_table_is_current` still passes.
- **Diverged:** none.

### T5 — the orientation script fails on a short run

- **File and change:** `scripts/verify-orientation.sh` adds, after the `summary:`
  line, a comparison that prints `error: %d of %d checks passed` to stderr and
  exits 1 when the passed count differs from `TOTAL_CHECKS`; the header `Exit:`
  line now says 0 only when all 13 pass, 1 on a first mismatch, a tool problem,
  or a short run.
- **Test:** the run is the test. Full run prints `summary: 13 of 13 checks
  passed` and exits 0; bumping `TOTAL_CHECKS` to 14 exits 1 with the `error:`
  line; restoring `13` and re-running exits 0. `bash -n` stays clean (the
  trust-gate Rust test `scripts_stay_within_bash_3_2_syntax` also passes).
- **Diverged:** none.

## What this sweep did not touch

No conversion, decode, metadata, IPC payload, settings JSON schema, error copy,
or user-facing text changed. `docs/HEIC-SOURCE-REVIEW.md`, the codec manifests
under `src-tauri/vendor/heif-bundles/`, and the licence obligations are untouched.
The only visible effects are Cancel staying focusable during a cancel while
keeping its disabled look, and `Choose images` no longer claiming primary while
it is disabled.
