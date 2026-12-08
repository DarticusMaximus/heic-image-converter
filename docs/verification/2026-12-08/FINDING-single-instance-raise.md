# Finding — the second launch does not bring the window forward (2026-12-08)

Status: **real defect found during feature-08 remediation; run stopped before
M1/`close` evidence was collected.** Recorded here instead of patched, per the
feature spec's scope rule.

## Artifact under test

| Field | Value |
|---|---|
| Binary | `src-tauri/target/release/heic-image-converter` |
| Built | `scripts/ci.sh build`, 2026-12-08, finished 08:59:07 |
| mtime | `2026-12-08 08:59:07.307251549 -0500` |
| size | 15,806,816 bytes |
| SHA-256 | `3ea29d341ce4fd1343381b0080007ffa805ffdfffd1b328cf3ace61306fd53f8` |
| Source freshness | no file under `src/`, `src-tauri/src/`, `src-tauri/Cargo.toml`, `package.json`, or the build configs is newer than the binary |
| HEAD | `a2799cfeb107ee8ccf419de60d1ebca92d04fe3a`, 83 dirty entries (the uncommitted feature tree) |
| Session | Hyprland 0.57.2, `WAYLAND_DISPLAY=wayland-1`, three monitors (`eDP-1`, `DP-1`, `HDMI-A-1`) |
| Driver | `scripts/manual-check.sh` only (feature spec constraint) |

## What was checked

M12 from `scripts/manual-check.sh --help`, with a genuine non-app baseline
window focused before every `second`. The harness's own check: the process must
exit before 10 s, exactly one `HEIC Image Converter` window must remain with the
same PID, and the app window must become the active window after the handoff.

Two baselines were used: the ghostty terminal on workspace 4, and the OpenCode
desktop window on workspace 2 (the same workspace as the app). Focus was moved
with the current Hyprland Lua dispatcher,
`hyprctl dispatch 'hl.dsp.focus({workspace="4"})'` / `...{window="address:…"}`,
and the active window was read back with `hyprctl activewindow -j` before each
launch.

## Result

The handoff itself works: the second process exits in 47–70 ms with status 0,
one window remains, the PID is unchanged, and the handed-off path is adopted
(the queue grows). The **raise does not**: the baseline window stays active.

| # | Handoff | Baseline | Exited | One window / same PID | Row added | App became active |
|---|---|---|---|---|---|---|
| 1 | absolute `ui/alpha.png` | ghostty, ws 4 | 70 ms | yes | yes (1→2) | **yes** |
| 2 | relative `ui/big.png` | ghostty, ws 4 | 51 ms | yes | yes (2→3) | **no** |
| 3 | relative `ui/big.png` (retry) | ghostty, ws 4 | 69 ms | yes | no (already queued) | **no** |
| 4 | relative `ui/rotated.heic` | ghostty, ws 4 | 51 ms | yes | yes | **no** |
| 5 | relative `ui/rotated.heic` | OpenCode desktop, ws 2 | 47 ms | yes | no | **no** |
| 6 | absolute `ui/alpha.png` (after restart) | ghostty, ws 4 | 67 ms | yes | yes (1→2) | **no** |
| 7 | relative `ui/big.png` (after restart) | ghostty, ws 4 | 51 ms | yes | yes (2→3) | **no** |
| 8 | absolute `ui/alpha.png` (after second restart) | OpenCode desktop, ws 2 | 48 ms | yes | yes (1→2) | **no** |

One of eight valid handoffs raised the window; the other seven left the baseline
active. A 10 s poll after one failure (`t=500…10000 ms`, 500 ms steps) never saw
the app become active, so this is not a slower-than-2 s raise.

Representative failure (verbatim, `/tmp/opencode/live/m12-13-samews.log`):

```
second launch from /tmp/heic-manual: …/heic-image-converter /tmp/heic-manual/ui/alpha.png
  recorded baseline: Stage 02 feature 08 · OpenCode (class ai.opencode.desktop, address 0x5636a2815950)
  accepted paths: 1
second launch exited in 48 ms with one window (pid 720330), but it did not come forward.
  baseline:        Stage 02 feature 08 · OpenCode (class ai.opencode.desktop, address 0x5636a2815950)
  expected active: HEIC Image Converter (address 0x5636a332b620)
  active window:   Stage 02 feature 08 · OpenCode (class ai.opencode.desktop, address 0x5636a2815950)
```

Representative success (verbatim, `/tmp/opencode/live/m12-04-absolute.log`):

```
  recorded baseline: ~ (class com.mitchellh.ghostty, address 0x5636a2b84710)
  accepted paths: 1
  exited in 70 ms (timeout 10 s)
  windows titled HEIC Image Converter: 1
  window pid: 712115 (unchanged)
  active before launch: ~ (class com.mitchellh.ghostty, address 0x5636a2b84710)
  active after handoff: HEIC Image Converter (class heic-image-converter, address 0x5636a332b620)
```

## Evidence that adoption, not focus, is what fails

- `m12-raise-failure-alpha-adopted.png` — after the failed handoff in row 8, the
  queue shows `portrait.jpg` + `alpha.png` (2 images). The path was handed off;
  the active window was still the OpenCode desktop.
- `m12-c-relative-attempt1.png` — after the failed relative handoff in row 2, the
  queue shows `portrait.jpg` + `alpha.png` + `big.png` (3 images).

The compositor itself can focus the app on request: `scripts/manual-check.sh
focus` succeeds immediately afterwards (`focused HEIC Image Converter …`). The
failure is specific to the app's own activation request from
`single_instance::activate_main_window` (`window.show()`, `unminimize()`,
`set_focus()`; focus errors are deliberately ignored there).

## Why this is a finding, not a harness quirk

- A clean restart does not restore the raise: after `close` + `launch`, the
  first handoff still failed (rows 6–8).
- Both baselines fail: a window on another workspace (ghostty, ws 4) and a
  window on the app's own workspace (OpenCode desktop, ws 2).
- The harness is unchanged between the one success and the failures, and its
  2 s poll is far longer than the 47–70 ms handoff.
- The app is mapped, not hidden (`mapped=true hidden=false`), so `show()` is not
  reviving a withdrawn window.

## Scope note

The feature spec says: *"any change to single-instance, picker, or focus
behaviour unless a live run exposes a real defect — if it does, stop and record
it as a new finding rather than silently patching inside this remediation."*
This file is that recording. No source change was made. The M1 physical-Escape
check and the dedicated `close` check were deferred, because any fix will
produce a new binary and invalidate evidence collected against this one.

## Next step needed from the PM

A normal (non-remediation) feature spec should decide how the second launch
raises the window on Wayland. The likely mechanism is an activation token
forwarded from the launching process (xdg-activation), or another compositor-
cooperative raise, plus a live M12 re-run on the rebuilt binary. Until that is
settled, stage-03 criterion 10 is **not** certified for the shipped tree.

## Resolution (2026-12-08, after this finding was written)

The PM split stage-03 criterion 10 and skipped `feature-08-remediation`. The
adoption/one-process half is certified on this evidence and the stage-03 portal
observation; the raise moves to stage 04 feature 2, which forwards an
activation token and re-runs M12 on the rebuilt binary. The urgency-hint
fallback was declined. Decision: `.ssc/Plan.md` (2026-12-08 row). The living
docs were corrected at stage-03 finalize so they no longer claim the raise
works.

## Follow-up (2026-12-08, later the same day)

Stage 04 feature 2 was dropped before it was specced. The PM accepted the
Linux/Wayland raise as best-effort: Linux's only user is the builder, the token
forward needs a patched `tauri-plugin-single-instance` crate, and the raise is
proven on the Windows and macOS stages where the real users are. The certified
handoff half is unchanged and stays in stage 04's acceptance criteria. This
finding stays open for the Windows/macOS raise work. Decision:
`.ssc/Plan.md` (2026-12-08 row, "Drop stage 04 feature 2").
