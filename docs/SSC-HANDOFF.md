# SSC handoff

> **Status: historical snapshot, refreshed 2026-12-04.** This file records the
> pre-SSC briefing from the prototype's first handoff. The project now has a
> local `.ssc/` tree (stages 00–03; it is git-ignored but present), so the live
> map is `.ssc/BASELINE.md`, `.ssc/Plan.md`, and the stage/feature files. The
> current user-facing state is [`README.md`](../README.md) and
> [`docs/BEHAVIOR.md`](BEHAVIOR.md). Keep the rest of this document as the
> origin story; where a claim below is marked historical, the live file wins.
>
> **This file is not an SSC artifact.** Do not paste it into `.ssc/` verbatim.
> Treat it as review input and let `ssc-plan` / `ssc-spec` produce the real
> layers.

---

## State of play

- The app is a **working, SSC-tracked product**. Stages 00–03 are planned and
  stage 03 (the staff-facing app plus two hardening passes) is implemented. The
  live map is `.ssc/BASELINE.md` and `.ssc/Plan.md`; current state is in
  `.ssc/ssc-state.json`.
- This document dates from the first handoff (implementation commit `3077fb1`,
  documentation the following commit, 2026-11-18/20). It is kept as the origin
  story, not as the current plan.
- The code is real and exercised; the remaining gaps are platform runtime,
  packaging, and screen-reader work owned by later stages.
- The largest risk is still treating a prototype habit as a requirement without
  challenging it.

### Suggested session prompt

> Read `.ssc/BASELINE.md`, `.ssc/Plan.md`, `docs/BEHAVIOR.md`,
> `docs/DECISIONS.md`, and `docs/BUILD.md`; run `ssc-status` to see where the
> tree stands. Verify the claims in these docs (run the tests, inspect the
> code) before treating anything as baseline. Keep the product's core
> constraints — fully offline, no uploads, safe file handling, simple quality
> controls — and be critical of the rest.

### Suggested reading order

1. `BEHAVIOR.md` — what a user experiences, and what was never tried.
2. `DECISIONS.md` — why it is shaped this way, and what each choice costs.
3. `ARCHITECTURE.md` — how it is built, module by module.
4. `BUILD.md` — how to run, test, and package it.
5. The code, starting at `src-tauri/src/convert.rs` and `src/App.tsx`.

### Verify before you trust

```bash
cd src-tauri && cargo test        # 286 passed, 5 ignored
npm test                          # 153 tests, 6 files
npm run build                     # typecheck + frontend bundle
npm run tauri build               # real installers (slow, LTO)
```

Then check the **Not run** rows in `BEHAVIOR.md`'s verification matrix. Those
are honest gaps, not claims of failure.

On Linux the native picker is the desktop's XDG-portal dialog (D23): install a
portal backend for the desktop plus `zenity` before exercising M1, or the picker
cancels silently. The single-instance handoff (D22) uses DBus on Linux; a
Flatpak build must grant `io.darticus.heicconverter.SingleInstance`.

---

## Seeds for `PRODUCT.md` (Layer 1 — the north star)

Let the PM confirm or rewrite every line. This is a proposal distilled from the
original request.

**Why this exists**

Converting a HEIC photo is a five-second task that the software industry has
made annoying. Free GUI tools are scarce, Windows-centric, or bundled with
installers; online converters demand an upload, and "we convert on your device"
is a promise nobody can audit. This app exists so a normal person can convert a
folder of iPhone photos without sending them anywhere, and without learning a
CLI.

**Who it is for**

- Someone with a folder of iPhone photos who needs JPEGs for a website,
  printer, or older software.
- Privacy-conscious users who will not upload personal photos.
- Desktop users on Linux, Windows, or macOS who want one tool that behaves the
  same everywhere.

**What it must never become**

- A service with accounts, uploads, telemetry, or a cloud dependency.
- A tool that silently modifies or deletes originals.
- A settings maze. The default path must stay under a minute: add files, pick a
  format, convert.

**What "good" looks like**

- Zero decode/encode dependencies for the user to install.
- A batch of ordinary phone photos converts without babysitting.
- The estimate is close enough to trust before pressing Convert.
- The output opens in ordinary software and has the right orientation.

**Non-goals (for now)**

Photo editing, RAW development, format conversion for video, cloud sync,
library management, print layout.

---

## Seeds for `BASELINE.md` (brownfield territory map)

Superseded by `.ssc/BASELINE.md`, which is the live dossier. This section is
kept as the original proposal; the facts below were refreshed on 2026-12-04
where the live file changed.

### Shape

Tauri v2 desktop app: React/TS frontend, Rust backend, all image work in Rust.
Supported input: HEIC/HEIF, JPEG, PNG, WebP, TIFF, BMP, GIF. Output: PNG, JPEG,
HEIC. Folder-aware queue, sample-based size estimates, four quality presets,
optional longest-edge resize.

### What works (evidence in `BEHAVIOR.md`)

- HEIC ⇄ JPEG/PNG conversion, including 10/12-bit HEIC input.
- HEIC container rotation and JPEG EXIF orientation.
- Folder recursion, structure mirroring, collision-safe naming.
- Sample-based size estimation with per-file and batch totals.
- Native pickers, reveal-in-file-manager, startup arguments.
- Linux release bundles build; UI exercised on Omarchy/Hyprland.

### What is unproven

- Windows and macOS runtime behavior.
- OS drag-and-drop, permission-denied inputs, and installer semantics
  (sidebar links, file associations, upgrades).
- Screen-reader navigation; keyboard-only navigation is covered by the
  rendered suite.
- HEIC output and non-reference hardware in the scale bar.

(The multi-frame rule, corrupt-input handling, and cancellation are settled by
features 02/03 and asserted by the suite.)

### Sacred (do not break without an explicit product decision)

1. **Fully offline.** No runtime network — proven on the packaged Linux artifact
   by the runtime audit (feature 03, `docs/verification/2026-12-08/NETWORK.md`).
   No upload path, not even optional.
2. **Originals are never modified or deleted.**
3. **No silent overwrite.** Collisions rename; the source path is never a
   target.
4. **Plain-language quality.** No raw codec numbers in the primary UI.
5. **One obvious path**: add → format → convert.
6. **No metadata leaks.** The settled policy (D8 update, 2026-11-30) keeps the
   capture date and source colour profile and drops GPS and everything else;
   HEIC output carries neither.

### Changeable (expect to refactor)

- The hand-rolled CSS and component structure; the staff path now has rendered
  tests, the visual design does not.
- The specific quality→codec mapping.
- Settings storage — settled by D19: a human-readable file under the app config directory.
- Window chrome, layout, empty-state copy, branding.
- The `heif-rs` dependency, if a better-maintained option appears.
- The single-image-per-HEIC behavior.
- The AppImage's size and packaging choices.

### Change appetite

The PM has not stated one yet. Ask. Current instinct: keep the conversion core
and its safety guarantees, refactor the UI freely, avoid adding features until
the baseline is specified and verified.

### Risk register

| Risk | Severity | Notes |
|---|---|---|
| `heif-rs` is a young single-maintainer crate with a date-based version and a hash-pinned codec archive | High | Pinned and vendored; four archives are committed and the other four fetch on first use for their target, all checksum-verified by the stage-01 trust gate |
| GPL obligation from x265 | Medium | Intentional; affects distribution and store plans. The AppImage carries the licence set and the dependency inventory under `/usr/share/doc/heic-image-converter/`, checked byte-for-byte against `HEAD` (D28). That is presence, not full redistribution compliance: the codec source/relink duties F01–F03 stay open, and the inventory is an inventory (no per-crate texts, no GTK/WebKit texts). The alpha's position is recorded in `THIRD-PARTY-NOTICES.md` §7 (D30): F01–F03 accepted in writing for this department's IT staff inside the university, and the upstream `binaries-heif` `26.10.1` recipe vendored as reference text at `src-tauri/vendor/heif-bundles/recipe/`, which the build never reads. Outside that written scope the obligations still gate any public release |
| Windows/macOS untested | High | CI builds it; nobody has run it |
| UI state is intricate; the rendered suite covers the staff path | Medium | Rendered tests exist now; keep them current as the window changes |
| Large-batch behavior measured only on the reference machine | Medium | 2026-11-25: 1,000 images in 193.1 s, 581.4 MiB peak; other hardware is unmeasured |
| Metadata policy | — | Settled 2026-11-30 (D8 update): keep the capture date and colour profile, drop GPS and everything else |
| Settings storage — resolved by D19: human-readable config file under the app config dir | — | Never lost to an identifier change without an intentional migration |
| Second launch — resolved by D22: the single-instance plugin hands its files to the running window and exits | — | One process; idle launches adopt paths, a launch during a conversion gets the busy notice. The Flatpak DBus name and packaging are stage 04 |
| Linux packaging — AppImage built, checked, and launched in a stock-desktop container from the pinned 24.04/glibc 2.39 image (D26) | Low | `scripts/ci.sh package` builds from `HEAD` and proves the window and three conversions as uid 1000. Target machines need `fuse3` (`fusermount3` + `/dev/fuse`), the one runtime prerequisite the artifact cannot bundle. The runtime network audit passes on the packaged artifact: zero IP sockets in a network-less traced run, and an injected connect fails it — `docs/verification/2026-12-08/NETWORK.md`. The artifact also carries the licence set and `THIRD-PARTY-DEPENDENCIES.md` under `/usr/share/doc/heic-image-converter/`, checked against `HEAD` (D28); that inventory does not cover the GTK/WebKit runtime texts. The packaged build carries the production CSP (no dev origins), and the artifact check counts both policies (D29; `docs/verification/2026-12-08/CSP.md`). A host-built AppImage carries glibc 2.44 and is not distributable |

### Test coverage

286 Rust tests, concentrated on the conversion core, path planning, scanning,
settings, the metadata policy, the trust gate, and the single-instance helpers.
153 frontend tests across 6 files, including a rendered staff path. Manual
verification was screenshot- and keyboard-driven on Linux only, with dated runs
under `docs/verification/` (2026-11-18 baseline, 2026-11-24/25 scale and
estimate, 2026-12-04 picker/single-instance). Coverage is strongest where data
loss is possible, thin elsewhere.

---

## Suggested stage decomposition

Historical: this was the pre-adoption proposal. The adopted plan is
`.ssc/Plan.md`; read it first and treat the text below as the reasoning behind
it, not as the current stage list.

### Stage 00 — Adopt and prove the prototype

**Intent:** turn the working binary into a trustworthy baseline with a spec
trail, closing the verification gaps that could invalidate everything after it.

Candidate features:

1. **`feature-01-baseline-verification`**
   Intent: prove the documented behavior on every target platform before
   building on it.
   Tasks: reproduce the verification matrix on Linux; smoke-test Windows and
   macOS CI artifacts; add automated tests for JPEG EXIF orientation, corrupt
   input, and cancellation; record results in `BASELINE.md`.

2. **`feature-02-conversion-correctness`**
   Intent: make the core's safety and correctness properties executable.
   Tasks: property-style tests for output naming; golden tests for quality
   mappings; explicit behavior for multi-image HEIC and animated GIF (decode
   primary frame, or error clearly — decide); validate output with an external
   decoder in CI.

3. **`feature-03-batch-reliability`**
   Intent: batches of real phone libraries survive.
   Tasks: benchmark 100–500 mixed files; measure memory; tune worker counts;
   test cancel mid-batch; test permission-denied and read-only outputs; define
   a batch-size ceiling and communicate it.

4. **`feature-04-desktop-integration`**
   Intent: the app behaves like a desktop app, not a demo.
   Tasks: decide and implement single-instance behavior (settled by D22: the
   plugin hands a second launch to the running window and exits); `.desktop`
   file with MIME associations; "Open with" end-to-end; verify native dialogs
   and reveal on all platforms.

### Stage 01 — Product completeness

**Intent:** decisions the prototype deferred, made deliberately.

Candidate features:

1. **`feature-05-metadata-policy`** — opt-in preservation, default off, GPS
   never on by default; UI copy that matches the policy.
2. **`feature-06-target-size-mode`** — "make these under X MB" as the
   higher-value form of quality control; uses the existing sample encoder.
3. **`feature-07-quality-preview`** — encode one small preview per quality step
   so "smallest vs maximum" is visible, not described.
4. **`feature-08-accessibility-and-keyboard`** — full keyboard flow, focus
   management, screen-reader pass, contrast audit.
5. **`feature-09-packaging-and-signing`** — signed Windows/macOS builds,
   notarization, an update channel or an explicit "manual updates" decision,
   installer polish.

### Stage 02 — Scope expansion (only if the product says so)

WebP/AVIF output, presets/profiles, a resumable job queue, photo-library
import, localization. All of these fight the "simple tool" constraint; require
an explicit product decision.

---

## Proposed feature intents for the *existing* code

If the PM prefers to retro-spec what already exists before hardening it, these
are the capabilities as they stand. Each intent should trace to the north star.

| Feature | Intent | Exists in |
|---|---|---|
| conversion core | Turn any supported input into a correct, oriented, appropriately sized output without touching the original | `convert.rs`, `decode.rs` |
| format & quality model | Give users four comprehensible tradeoffs instead of codec knobs | `formats.rs` |
| folder queue | Handle a whole library without the user selecting files one by one | `scan.rs` |
| size estimation | Let users predict the result before committing | `estimate.rs` |
| desktop shell & IPC | Keep the UI responsive while Rust does the work | `lib.rs`, `api.ts` |
| queue UI | Make progress, failures, and results obvious | `App.tsx`, `FileList` |
| settings rail | Keep the default path short while exposing the few options that matter | `SettingsRail` |
| packaging | Deliver one installable artifact per platform with no codec setup | `tauri.conf.json`, workflows |

The value of this option is a complete blueprint set; the cost is that it
declares unverified behavior "done". A hybrid works well: retro-spec the core
(a feature per row above), then make Stage 00's verification features the next
specs.

---

## Open questions for the planning session

Ask these; the answers change the stage map.

1. **Platform priority.** Is Windows a day-one target, or is Linux enough while
   the design settles? This decides whether Stage 00 includes Windows smoke
   tests or a separate platform stage.
2. **Metadata.** ~~Feature or non-goal?~~ Resolved 2026-11-30: keep the capture
   date and colour profile, drop GPS and everything else (D8 update).
3. **HEIC output.** Keep it knowing the app is GPL, or drop it for a permissive
   license? The answer changes packaging and distribution plans.
4. **Scale.** What is the realistic largest batch — a camera roll (5k) or a
   handful of files? It decides whether the current all-at-once queue is
   acceptable or a resumable job model is required.
5. **Branding.** Stay literal ("HEIC Image Converter") or invest in a name
   before the first public release? The bundle identifier cannot change without
   losing stored settings.

Do not ask all five in one turn; pick the two that block planning.

---

## Review checklist for the new session

**Process**

- [ ] Read `.ssc/ssc-state.json` and `.ssc/Plan.md`; confirm the current stage
      and feature before planning anything new.
- [ ] Confirm the PM's actual goals, not just the prototype's behavior.
- [ ] Decide whether existing features are retro-specified or treated as
      unverified baseline.

**Code**

- [ ] `cargo test` and `npm run build` pass from a clean clone.
- [ ] Read `convert.rs::plan_targets` and argue about the collision logic.
- [ ] Read `decode.rs` and confirm the HEIC-vs-EXIF orientation split.
- [ ] Read `estimate.rs` and decide whether sample-based estimation is good
      enough for the product.
- [ ] Audit the IPC surface: only the listed commands exist; `startup_paths`
      filters arguments correctly.
- [ ] Check the capability list against what the app actually uses. The CSP half
      is settled by D29: `cargo test --locked production_csp` pins both policies
      and `scripts/appimage/check.sh` counts them in the artifact.
- [ ] Look for dead code, unused settings, and TODO-free but unfinished edges.

**Safety**

- [ ] No path traversal or symlink surprises in output naming.
- [ ] A read-only output directory produces a clean per-file error.
- [ ] Cancel mid-batch leaves no partial files (encoding is in-memory first).
- [ ] The app cannot be tricked into overwriting an input.

**Product**

- [ ] The empty state explains the tool in one read.
- [ ] A first-time user can go from launch to converted file without help.
- [ ] Quality labels are comprehensible to a non-technical user.
- [ ] The estimate's uncertainty is communicated honestly.
- [ ] The privacy claim is true in every code path.

**Compliance**

- [ ] GPL-3.0 notices are present and correct; `heif-rs` and x265 obligations
      are understood.
- [ ] No code or assets with unclear licensing (the app icon is original SVG;
      the README screenshot is generated content).

---

## Known deviations to fold into specs

- Settings live in a human-readable config file (D19), not the webview profile.
- No release has been published: the release workflow creates *draft* releases
  and has not been exercised end-to-end, and `README.md` says so rather than
  linking a releases URL.
- A second launch is handed to the running window by the single-instance
  plugin (D22); it never starts a second process and its files are adopted. The
  window raise is denied by the Wayland compositor (7 of 8 measured launches on
  2026-12-08) and is accepted as best-effort; the raise moves to the Windows and
  macOS stages where the real users are. The Flatpak DBus name
  `io.darticus.heicconverter.SingleInstance` and the portal runtime prerequisite
  are stage 04 packaging work.
- The AppImage is ~85 MB and is not optimized; `scripts/ci.sh package` is its
  build-and-check gate.
- The UI was only reviewed at two window sizes on one compositor.
- Documentation claims in `README.md` are checked against `BEHAVIOR.md`; the
  Windows/macOS text is a CI build claim, never a runtime test.
