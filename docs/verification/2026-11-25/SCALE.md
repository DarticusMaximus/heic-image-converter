# Measured scale behavior — 2026-11-25 (enforced re-run, cold-cache protocol)

This is the record of the enforced 200- and 1,000-image run re-taken after
hardening feature 07 moved the cache eviction and the `mincore` probe to
immediately before `convert_all` (review finding `N2-20261125`). Every number
below is from this run's transcript unless a line says otherwise.

The 2026-11-24 transcript is kept unchanged as the record of the pre-hardening
protocol (eviction before the scan only, so the conversion read pages the scan
had just pulled in). This file replaces it as the current evidence.

| Field | Value |
|---|---|
| Date | 2026-11-25, 15:13–15:20 local (EST, -05:00) |
| Command | `HIC_SCALE_LOG=/tmp/opencode/scale-2026-11-25.log scripts/scale-check.sh` (the script runs the driver with `HIC_SCALE_ENFORCE=1`) |
| Exit code | **0** — `test result: ok. 1 passed; 0 failed`, all six verdicts `PASS` |
| Commit | `a2799cfeb107ee8ccf419de60d1ebca92d04fe3a` (`git rev-parse HEAD`) |
| Tree | **The hardening tree is uncommitted**: `git status --porcelain \| wc -l` = **52 entries** at the time this file was written (`HEAD` alone does not reproduce this run; the dirty tree does). |
| Machine | Intel(R) Core(TM) Ultra 7 268V, 8 logical CPUs — the named reference machine |
| RAM | 30.9 GiB (`MemTotal`) |
| Filesystem / disk | btrfs; 46.1 GiB free of 474.9 GiB at run time |
| Scale root | `/home/darticus/.cache/hic-scale` (outside the checkout), `.hic-scale-root` present |
| Binary profile | release (`cargo test --release --locked`), build 1 m 50 s |
| Batch | 1,000 files / 5,556.4 MiB in `batch/`; 200 / 1,111.3 MiB in `batch-200/`; 7 masters retained in `masters/` |
| Conversion pool | 4 workers for JPEG output on 8 logical CPUs (`(cores / 2).clamp(1, 6)`) |
| Protocol | JPEG output at `Balanced`, no resize cap, overwrite off, into `out-*/` on the same filesystem; evict + `mincore` immediately before the scan and again immediately before `convert_all` |
| Enforcement | `HIC_SCALE_ENFORCE=1`: a reduced count, a tmpfs root, a non-reference machine, or any `FAIL` verdict panics |
| Total run | 338.5 s (batch setup 0 s — the driver reports `built now`; the copy from the retained masters completed inside the timer's rounding — plus every phase) |
| Log | `/tmp/opencode/scale-2026-11-25.log` (this file's source) |

## Cold-cache protocol (finding N2)

Cold is measured, not assumed, and the measurement that describes the
conversion is now taken after the scan. Each timed phase takes **two** readings:

1. **Scan start** — `sync()` + `posix_fadvise(POSIX_FADV_DONTNEED)` on every
   source, then `mmap` + `mincore` over 20 spread sources, taken before the scan
   read anything.
2. **Conversion start** — the same eviction and probe again, after the scan and
   immediately before `convert_all`. The scan drains every HEIC file in full
   (`heic::dimensions`), so only this second reading describes the conversion's
   starting state.

The phase rows print both readings and an ordering row with offsets from the
phase start. The eviction and probe are outside the wall clock; the wall clock
is the scan plus the conversion.

The 1,000-image ordering row, verbatim:

```
| phase order (offsets from the phase start) | scan +0.00 s → +1.38 s; evict + mincore probe +1.38 s → +1.53 s; convert_all +1.53 s → +193.29 s (eviction and probe are outside the wall clock) |
```

The 200-image ordering row, verbatim:

```
| phase order (offsets from the phase start) | scan +0.00 s → +0.28 s; evict + mincore probe +0.28 s → +0.28 s; convert_all +0.28 s → +37.04 s (eviction and probe are outside the wall clock) |
```

The probe starts where the scan ended and `convert_all` starts where the probe
ended, so the conversion genuinely ran with the cache state recorded below.

The run's cache line, verbatim:

```
Cache: cold — worst sampled resident share 0.00% across 4 readings (scan start and conversion start of 2 timed phases; fsync + posix_fadvise, measured with mincore)
```

All four readings reported `failed 0` and `0.00% resident (cold)`, so no phase
is labelled `warm-partial` in this run. A sampled share above the documented 5%
threshold would print `warm-partial`, and a failed advice call would print
`advice failed: not proven cold`; both labels are pinned by
`scale_cache_share_above_the_threshold_reads_warm_partial`.

## 200-image run

| metric | value |
| --- | --- |
| files converted | 200 |
| wall (scan + convert) | 37 s (37.04 s on the ordering row) |
| scan | 0.3 s |
| scan share of wall | 0.8% |
| conversion (`convert_all`) | 36.8 s |
| prepare sum (decode + resize + encode) | 111.7 s |
| prepare mean | 558.5 ms |
| gate wait sum (worker-seconds) | 34.5 s |
| gate share of wall × workers | 23.32% of 148.1 worker-seconds (4 workers) |
| commit sum (dirs + atomic write + rename) | 0.2 s |
| commit mean | 0.9 ms |
| concurrency (prepare+gate+commit)/wall | 3.95× (98.8% of 4 workers busy) |
| peak RSS | 466.7 MiB |
| RSS sampler | VmRSS, 50 ms poll, seeded at 9.0 MiB |
| cache state at scan start | attempted 200, failed 0, sampled 20, 0.00% resident (cold) |
| cache state at conversion start | attempted 200, failed 0, sampled 20, 0.00% resident (cold) |

## 1,000-image run

| metric | value |
| --- | --- |
| files converted | 1,000 |
| wall (scan + convert) | 193.1 s |
| scan | 1.4 s |
| scan share of wall | 0.7% |
| conversion (`convert_all`) | 191.8 s |
| prepare sum (decode + resize + encode) | 587.8 s |
| prepare mean | 587.8 ms |
| gate wait sum (worker-seconds) | 177.5 s |
| gate share of wall × workers | 22.97% of 772.6 worker-seconds (4 workers) |
| commit sum (dirs + atomic write + rename) | 1.1 s |
| commit mean | 1.1 ms |
| concurrency (prepare+gate+commit)/wall | 3.97× (99.2% of 4 workers busy) |
| peak RSS | 581.4 MiB |
| RSS sampler | VmRSS, 50 ms poll, seeded at 208.3 MiB |
| cache state at scan start | attempted 1000, failed 0, sampled 20, 0.00% resident (cold) |
| cache state at conversion start | attempted 1000, failed 0, sampled 20, 0.00% resident (cold) |

**Honest note on run-to-run variance.** The three 1,000-image walls for this
batch and pool width now on record are 189.4 s (run 3, pre-§6b and before
enforcement), 228.8 s (the 2026-11-24 run) and 193.1 s (this run). All three
ran on the same real disk. The 2026-11-24 run used the pre-hardening
single-eviction protocol, so its conversion read pages the scan had just pulled
in; this run evicts again after the scan and its conversion is genuinely cold.
It is still 35.7 s faster, so the 2026-11-24 wall is machine variance rather
than a protocol effect. The cause of the variance was not measured. This run
stays 106.9 s inside the 300 s bar.

## Peak memory

- 200-image run: **466.7 MiB** (sampler seeded at 9.0 MiB).
- 1,000-image run: **581.4 MiB** (sampler seeded at 208.3 MiB).

The sampler is `RssSampler`: a 50 ms poll of `/proc/self/status` `VmRSS` over the
timed window, keeping the maximum. `VmHWM` is deliberately not used because it is
process-lifetime and would include batch generation. Both peaks are under the
1 GiB bar; the 1,000-image peak leaves 442.6 MiB of headroom.

## Cancellation

| metric | value |
| --- | --- |
| files in the batch | 1,000 |
| cancel requested at | 500 |
| written prefix k | 500 |
| cancelled items | 500 |
| cancellation drain (flag set → return) | 0.9 s |
| wall (conversion only) | 100.4 s |
| outputs on disk | 500 |
| cache state at conversion start | attempted 1000, failed 0, sampled 20, 0.00% resident (cold) |

The structural invariants assert: `0 < k < 1,000`, no cancelled row inside the
prefix, every row after it cancelled with no output and no error, exactly 500
files on disk, and no `.part` file. Drain is recorded, never asserted.

**Acknowledgment (decision 8) — not re-observed by this run.** The click →
"Cancelling…" +41.5 ms observation on the built app is a UI check from the
2026-11-24 run (`SCALE-cancel-01-before.png` … `SCALE-cancel-04-result.png`); no
screenshots were taken in this harness run, and the +41.5 ms figure is quoted
from that record rather than re-measured here.

## Readiness

| metric | value |
| --- | --- |
| files | 40 |
| work | one `scan::thumbnail(path, 128)` per file |
| requests in flight | 4 (peak 4) |
| wall | 4.5 s |
| mean per thumbnail | 431.1 ms |
| thumbnails | all ok |
| sources | warm: the timed runs and the cancellation run decoded them |

This run measures the first 40 files — the screenful the app asks for on open —
against the 8 s screenful bar. The full-list phase did not run; the transcript
says so, verbatim:

```
not measured: full-list readiness — this run measured 40 files against 8 s (the screenful the app asks for on open); no 1,000-file thumbnail phase ran here, so no 1,000-file readiness verdict is printed.
```

The manual scroll check (lazy thumbnails, `rchar` deltas per screenful) is the
2026-11-24 record; it is not re-observed here.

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

No container-metadata probe shipped; the scan stays inside its 15% share of
each bar.

## Verdict lines (verbatim)

```
PASS 200-image wall clock 37 s ≤ 60 s
PASS 1,000-image wall clock 193.1 s ≤ 300 s
PASS 1,000-image peak RSS 581.4 MiB ≤ 1024.0 MiB
PASS 200-image scan 0.3 s ≤ 9 s
PASS 1,000-image scan 1.4 s ≤ 45 s
PASS readiness (40-file screenful) 4.5 s ≤ 8 s

All 6 verdict lines pass.
```

The readiness verdict compares the 40-file screenful to its own 8 s bar (never
to the 1,000-file 45 s bar), and the run printed the "not measured: full-list
readiness" note quoted above. The three structural-invariant groups also held:
every item had an outcome, zero files failed, every claimed output existed and
was non-empty, the output tree matched the claimed set exactly, and no `.part`
file remained.

## Cleanup

`HIC_SCALE_KEEP` was unset. The driver printed `Outputs removed; set
HIC_SCALE_KEEP=1 to keep them.`, and the script's `EXIT` trap then found no
`out-*` tree or `.part` file to remove (it prints every removed path with its
size; no such line appeared). After the run the root holds only sources and the
sentinel:

```
batch/       5.5G
batch-200/   1.1G
masters/      29M
.hic-scale-root
```

No output tree is left to block a retry, and the 5.5 GiB source batch stays for
reuse.

## Disk footprint

Measured from run 1 in the 2026-11-24 record plus kept-output sizing; this
enforced run removed its outputs at the end.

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
requires **18 GiB free** rather than the spec's 8 GiB. The `~/.cache/hic-scale`
root is outside the checkout: `git status --porcelain` lists no batch, master, or
output file.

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
- **New manual UI captures.** The cancellation acknowledgment, lazy-scroll, and
  screenshot checks are the 2026-11-24 record and were not repeated.

## Evidence files in this directory

- `SCALE.md` — this transcript. No screenshots were captured by this run; the
  manual app captures remain in `docs/verification/2026-11-24/`.
