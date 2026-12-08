# Gate record — 2026-12-04 (feature 06, Task 10)

Automated gates re-run on 2026-12-04 after the manual M1/M12 observations in
`OBSERVATIONS.md`. Every command below was executed in
`/home/darticus/Code/work/image-converter` on the `HEAD` `a2799cf` + dirty
feature-06 tree (78 `git status --porcelain` entries). Raw output was captured
to `/tmp/opencode/gates-2026-12-04/` (scratch, outside the repository); the
counts below are from that output.

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives verified, 9 extracted libraries matched, `heif-rs` 26.10.3 locked from `vendor/heif-rs` |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **136 tests passed**; `tsc && vite build` transformed 35 modules |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; `cargo test --locked`: **259 tests, 254 passed, 0 failed, 5 ignored**, finished in 338.76 s |
| Build | `scripts/ci.sh build` | **PASS** (exit 0) — release build finished in 2 m 09 s; binary at `src-tauri/target/release/heic-image-converter` |
| No focused/skipped tests | `grep -rn "\.only(\|\.skip(" src` | **PASS** — no output, exit 1 (no matches) |
| Manual-script syntax | `bash -n scripts/manual-check.sh` | **PASS** (exit 0) |

`npm test` and `npm run build` are the two stages inside
`scripts/ci.sh frontend`, so the counts above (136 tests; the Vite production
build) are the same run rather than a second, separate measurement.

## Verbatim gate summaries

Trust:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
trust gate: PASS
```

Frontend:

```
 Test Files  6 passed (6)
      Tests  136 passed (136)
```

Rust:

```
running 259 tests
test result: ok. 254 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 338.76s
```

Build:

```
    Finished `release` profile [optimized] target(s) in 2m 09s
       Built application at: /home/darticus/Code/work/image-converter/src-tauri/target/release/heic-image-converter
```

## Notes

- The Rust gate's 5 ignored tests are the documented calibration/measurement
  runs, not skipped feature tests.
- `scripts/ci.sh rust` includes `cargo fmt --check` as its first stage, ahead of
  the locked test suite.
- The manual observations are separate and are recorded in `OBSERVATIONS.md`;
  no gate above exercises the native picker or the two-process handoff.
