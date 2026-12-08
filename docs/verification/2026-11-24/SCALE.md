# Measured scale behavior — 2026-11-24 (enforced run)

This is the record of the enforced 200- and 1,000-image run that closes stage
02's scale bar and feature 06. Every number below is from this run's transcript
unless a line says otherwise; the run-1 and run-3 references are labelled where
they are quoted.

| Field | Value |
|---|---|
| Date | 2026-11-24 (evening, local) |
| Command | `HIC_SCALE_LOG=/tmp/opencode/scale-enforced.log scripts/scale-check.sh` |
| Exit code | **0** — `test result: ok. 1 passed; 0 failed`, all six verdicts `PASS` |
| Commit | `a2799cfeb107ee8ccf419de60d1ebca92d04fe3a` (`git rev-parse HEAD`) |
| Tree | **The stage-02 tree is uncommitted**: `git status --porcelain | wc -l` = **51 entries** at the time this file was written (22 tracked modifications from stage 02, plus untracked fixtures, the new `scripts/scale-check.sh`, and this evidence file). `HEAD` alone does not reproduce this run; the dirty tree does. |
| Machine | Intel(R) Core(TM) Ultra 7 268V, 8 logical CPUs — the named reference machine |
| RAM | 30.9 GiB (`MemTotal`) |
| Filesystem / disk | btrfs; 47.1 GiB free of 474.9 GiB at run time |
| Scale root | `/home/darticus/.cache/hic-scale` (outside the checkout) |
| Binary profile | release (`cargo test --release --locked`), build 1 m 19 s |
| Batch | 1,000 files / 5,556.4 MiB in `batch/`; 200 / 1,111.3 MiB in `batch-200/`; 7 masters retained in `masters/` |
| Conversion pool | 4 workers for JPEG output on 8 logical CPUs (`(cores / 2).clamp(1, 6)`) |
| Protocol | JPEG output at `Balanced`, no resize cap, overwrite off, into `out-*/` on the same filesystem, from a cold source cache |
| Enforcement | `HIC_SCALE_ENFORCE=1`: any `FAIL` verdict panics |
| Total run | 375.9 s (batch setup 0 s — the driver reports `built now`; the copy from the retained masters completed inside the timer's rounding — plus every phase) |
| Log | `/tmp/opencode/scale-enforced.log` |

## Cache state

Cold, measured rather than assumed. The harness calls `sync()`, then
`posix_fadvise(POSIX_FADV_DONTNEED)` on every source, then samples 20 spread
sources with `mmap` + `mincore` immediately before each timed block:

```
Cache: cold — worst sampled resident share 0.00% across 2 timed phases
(fsync + posix_fadvise, measured with mincore)
```

Both timed phases report `attempted 200/1000, failed 0, sampled 20, 0.00%
resident (cold)`. No root was needed and no cache was assumed dropped.

## 200-image run

| metric | value |
| --- | --- |
| files converted | 200 |
| wall (scan + convert) | 38.2 s |
| scan | 0.3 s |
| scan share of wall | 0.7% |
| prepare sum (decode + resize + encode) | 115.1 s |
| prepare mean | 575.4 ms |
| gate wait sum (worker-seconds) | 36 s |
| gate share of wall × workers | 23.50% of 153.0 worker-seconds (4 workers) |
| commit sum (dirs + atomic write + rename) | 0.2 s |
| commit mean | 0.8 ms |
| concurrency (prepare+gate+commit)/wall | 3.95× (98.8% of 4 workers busy) |
| peak RSS | 467.5 MiB |
| RSS sampler | VmRSS, 50 ms poll, seeded at 9.1 MiB |
| eviction | attempted 200, failed 0, sampled 20, 0.00% resident (cold) |

## 1,000-image run

| metric | value |
| --- | --- |
| files converted | 1,000 |
| wall (scan + convert) | 228.8 s |
| scan | 1.4 s |
| scan share of wall | 0.6% |
| prepare sum (decode + resize + encode) | 698 s |
| prepare mean | 698.0 ms |
| gate wait sum (worker-seconds) | 209.7 s |
| gate share of wall × workers | 22.91% of 915.2 worker-seconds (4 workers) |
| commit sum (dirs + atomic write + rename) | 1 s |
| commit mean | 1.0 ms |
| concurrency (prepare+gate+commit)/wall | 3.97× (99.3% of 4 workers busy) |
| peak RSS | 655.5 MiB |
| RSS sampler | VmRSS, 50 ms poll, seeded at 266.4 MiB |
| eviction | attempted 1000, failed 0, sampled 20, 0.00% resident (cold) |

**Honest note on run-to-run variance.** This run's 1,000-image wall clock is
228.8 s, 39.4 s slower than run 3's 189.4 s (post-§6b, before enforcement) and
36.6 s slower than run 1's 192.2 s. The batch, protocol, pool width, and cold
state are identical, so the difference is machine variance (the whole run
started immediately after a 79 s release build); no cause was measured. It
stays 71.2 s inside the 300 s bar, and this evidence quotes the enforced run,
not the faster reference runs.

## Peak memory

- 200-image run: **467.5 MiB** (sampler seeded at 9.1 MiB).
- 1,000-image run: **655.5 MiB** (sampler seeded at 266.4 MiB).

The sampler is `RssSampler`: a 50 ms poll of `/proc/self/status` `VmRSS` over the
timed window, keeping the maximum. `VmHWM` is deliberately not used because it
is process-lifetime and would include batch generation. Both peaks are under
the 1 GiB bar; the 1,000-image peak leaves 368.5 MiB of headroom.

## Cancellation

| metric | value |
| --- | --- |
| files in the batch | 1,000 |
| cancel requested at | 500 |
| written prefix k | 500 |
| cancelled items | 500 |
| cancellation drain (flag set → return) | 0.9 s |
| wall (conversion only) | 100.6 s |
| outputs on disk | 500 |
| eviction | attempted 1000, failed 0, sampled 20, 0.00% resident (cold) |

The structural invariants assert: `0 < k < 1,000`, no cancelled row inside the
prefix, every row after it cancelled with no output and no error, exactly 500
files on disk, and no `.part` file. Drain is recorded, never asserted.

**Acknowledgment (decision 8) — observed on the built app, not the harness.**
Click → "Cancelling…" is the 2 s criterion; drain is reported separately above.

- Method: 90 `grim` captures of the status/button region over 2.13 s (~42 fps),
  each with a host timestamp; Escape sent at host timestamp `T` on a 1,000-file
  batch at High quality with output next to the originals.
- Last pre-`T` frame: "Converting... 67 / 1000".
- First frame after `T` (**+41.5 ms**): "Cancelling... 69 / 1000".
- UI returned to "Convert 1000 images" at **+997 ms** after `T`.
- The harness drain for the same phase class is **0.9 s**.
- Screenshots: `SCALE-cancel-01-before.png`, `SCALE-cancel-02-ack.png`,
  `SCALE-cancel-03-after-drain.png`, `SCALE-cancel-04-result.png` ("Cancelled
  after 69 images / The images already written are safe").

## Readiness

| Run | Work | Wall | Mean | In flight |
| --- | --- | ---: | ---: | ---: |
| Run 1, pre-§6b (recorded reference) | 1,000 thumbnails | **107.4 s** | 428.8 ms | 4 (peak 4) |
| Run 3, post-§6b (recorded reference) | 40-file screenful | **4.3 s** | 405.5 ms | 4 (peak 4) |
| **This run, post-§6b** | 40-file screenful | **4.6 s** | 439.5 ms | 4 (peak 4) |

The pre-fix 1,000-thumbnail phase missed the 45 s readiness gate (15% of the
300 s bar), which is why §6b's visibility-gated thumbnails shipped. The harness
now measures the first 40 files — the screenful the app requests on open — and
this run records 4.6 s, all thumbnails `Ok`, four requests in flight.

Manual scroll check on the built app (`SCALE-manual-01-initial.png` …
`SCALE-manual-03-scrolled-further.png`, window 1261×1386 on DP-1, 1,000-file
batch):

- `SCALE-manual-01-initial.png`: rows 1–18 show real thumbnails immediately.
- Idle 10 s after load: `/proc/<pid>/io` `rchar` delta **0 MiB** — an eager list
  would have kept decoding the remaining ~960 files.
- Each `Page_Down` (about one screenful): **+92 MiB**, then **+98 MiB** of
  `rchar`, with `SCALE-manual-02-scrolled.png` (rows 15–31) and
  `SCALE-manual-03-scrolled-further.png` (rows 43–59) showing formerly
  placeholder rows populated and row heights unchanged.

Method: keyboard scroll (`wtype Page_Down`) with `grim` captures; I/O read from
`/proc/<pid>/io`.

## Estimate

| metric | value |
| --- | --- |
| items | 1,000 |
| wall | 1.9 s |
| samples encoded | 5 |
| estimated output | 4718.2 MiB |
| mean per item | 1.9 ms |
| label | warm sources; not part of the bar and no verdict |

The estimator is timed separately and is not part of the conversion bar.

## Scan shares

- 200-image run: **0.3 s of the 9 s budget** (3.3% of the share).
- 1,000-image run: **1.4 s of the 45 s budget** (3.1% of the share).

§6a decision, recorded verbatim:

```
scan within its 15% share (1.4s of 45 s); metadata probe not required
```

`heic.rs` and `scan.rs` are untouched; no container-metadata probe shipped.

## Verdict lines (verbatim)

```
PASS 200-image wall clock 38.2 s ≤ 60 s
PASS 1,000-image wall clock 228.8 s ≤ 300 s
PASS 1,000-image peak RSS 655.5 MiB ≤ 1024.0 MiB
PASS 200-image scan 0.3 s ≤ 9 s
PASS 1,000-image scan 1.4 s ≤ 45 s
PASS readiness (40-file screenful) 4.6 s ≤ 45 s

All 6 verdict lines pass.
```

The three structural-invariant groups also held: every item had an outcome, zero
files failed, every claimed output existed and was non-empty, the output tree
matched the claimed set exactly, and no `.part` file remained.

## Disk footprint

Measured from run 1 plus kept-output sizing; this enforced run removed its
outputs at the end (`HIC_SCALE_KEEP` unset).

| Component | GiB |
| --- | ---: |
| Sources — `batch/` | 5.43 |
| Sources — `batch-200/` | 1.09 |
| Sources — `masters/` | 0.03 |
| **Sources subtotal** | **6.54** |
| Outputs — `out-200/` | 0.92 |
| Outputs — `out-1000/` | 4.62 |
| Outputs — `out-cancel/` | 2.31 |
| **Outputs subtotal** | **7.85** |
| **Peak total** | **≈ 14.4** |

That is 2.2× the spec's 3.0 GiB source estimate, so `scripts/scale-check.sh`
requires **18 GiB free** rather than the spec's 8 GiB. The
`~/.cache/hic-scale` root is outside the checkout: `git status --porcelain`
lists no batch, master, or output file.

## What was not measured

- **HEIC output** and **PNG output** throughput. This run measures the staff
  protocol (JPEG at `Balanced`); both other formats are supported but outside
  this bar.
- **Windows** and **macOS**. The harness is Linux-only (`/proc`, `posix_fadvise`,
  `mincore`); Windows belongs to stage 05 and macOS to stage 06.
- **Non-reference hardware.** Only the Intel Core Ultra 7 268V / 8-CPU machine
  produces the bar; no IT office machine was run, so no slowdown factor is
  claimed.
- **A second decoder for this run.** The conversion output was checked by the
  structural invariants above, not re-decoded by an external tool; the golden
  format matrix and orientation cross-check cover decode correctness.

## Evidence files in this directory

- `SCALE-manual-01-initial.png`, `SCALE-manual-02-scrolled.png`,
  `SCALE-manual-03-scrolled-further.png` — lazy-thumbnail scroll check.
- `SCALE-cancel-01-before.png`, `SCALE-cancel-02-ack.png`,
  `SCALE-cancel-03-after-drain.png`, `SCALE-cancel-04-result.png` —
  cancellation acknowledgment and result.
