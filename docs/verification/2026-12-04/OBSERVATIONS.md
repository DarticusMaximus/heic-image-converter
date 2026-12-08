# Manual verification — 2026-12-04 (feature 06, Task 10)

This is the dated evidence record for the manual half of feature 06, Task 10:
M1 (the Linux picker and Escape) and M12 (single instance and second-launch
adoption). The live GUI checks ran on the Hyprland session described below; the
automated gates for the same task are recorded separately in `GATES.md`.

Every value below is what the run observed. Nothing is inferred from a test, an
older observation, or expectation. Where a check could not be completed with the
available input tools, the limitation is stated instead of a pass.

## Run block

| Field | Value |
|---|---|
| Run date | 2026-12-04 |
| Session / compositor | Hyprland 0.56.2 (branch `v0.56.2`, commit `efb50993780079460b0cbed1363e2166a2de1d9f`), 8 logical CPUs |
| Desktop portal | `xdg-desktop-portal` active; backends `hyprland.portal` and `gtk.portal` active |
| Input tools | `wtype` installed; `zenity` installed |
| Binary | release binary built by `scripts/ci.sh build` |
| Repository state | `HEAD` `a2799cfeb107ee8ccf419de60d1ebca92d04fe3a`; `git status --porcelain` = 78 entries (the feature-06 tree is uncommitted; measured when this record was written) |
| Screenshot directory | `docs/verification/2026-12-04/` (seven PNGs, below) |
| Scratch directory | `/tmp/heic-manual` |

## M1 — picker dialog and Escape

Command:

```sh
scripts/manual-check.sh launch
wtype -M ctrl -k o -m ctrl
```

A new client appeared in `hyprctl clients`:

```
title:   Choose images
class:   xdg-desktop-portal-gtk
address: 0x5560e243c620
pid:     1816
mapped:  true
active:  true
```

So the dialog was the XDG-portal picker (class `xdg-desktop-portal-gtk`), not
the `zenity` fallback. The dialog window is a separate client, so it was captured
with `grim -g` (the harness `shot` captures only the app window):

- `docs/verification/2026-12-04/m1-portal-dialog.png` — the portal dialog.

**Synthetic-key caveat.** Synthetic `wtype -k Escape` (and `wtype -k Tab`,
`wtype -k Down`) did not reach the GTK portal dialog: the dialog stayed mapped
and unchanged. This is a virtual-keyboard injection limitation, not the app
swallowing Escape. The PM then pressed Escape on a physical keyboard while the
dialog was active. The dialog client disappeared from `hyprctl clients`, the app
PID **17543** stayed alive, and the `HEIC Image Converter` window remained
listed with `pid=17543`.

Recorded outcome: portal dialog observed with title `Choose images` and class
`xdg-desktop-portal-gtk`; physical Escape closed it; the app stayed running; the
app PID was unchanged. No claim is made about synthetic Escape reaching the
portal dialog.

## M12 — single instance and second-launch adoption

### Idle launch and absolute-path adoption

`scripts/manual-check.sh launch /tmp/heic-manual/ui/portrait.jpg` produced one
window with one image; app PID **11861**.

```sh
scripts/manual-check.sh second /tmp/heic-manual/ui/alpha.png
```

Observed:

- exited in **68 ms** (well before the 10 s timeout);
- windows titled `HEIC Image Converter` = **1**;
- window PID **11861**, unchanged;
- `active-before-focus` = `HEIC Image Converter` (class `heic-image-converter`),
  read before the handoff focused the window;
- the queue then showed **2 images**: `portrait.jpg`, `alpha.png`.

Screenshots:

- `docs/verification/2026-12-04/m12-a-launch-single.png` — one image after launch.
- `docs/verification/2026-12-04/m12-b-absolute-adopted.png` — two images after
  the absolute-path second launch.

### Relative-path adoption

From `/tmp/heic-manual`:

```sh
scripts/manual-check.sh second ui/big.png
```

Observed: exited in **47 ms**; one window; same PID **11861**;
`active-before-focus` = `HEIC Image Converter` (class `heic-image-converter`);
the queue showed **3 images**, including `big.png` (PNG 6000×4000, 35.8 MB).

Screenshot: `docs/verification/2026-12-04/m12-c-relative-adopted.png`.

### Idle folder adoption (extra observation)

```sh
scripts/manual-check.sh second /tmp/heic-manual/batch
```

Observed: exited in **50 ms**; one window; same PID **11861**; the queue showed
**123 images**.

Screenshot: `docs/verification/2026-12-04/m12-d-batch-loaded.png`.

### During-conversion refusal

With the 123 images queued, Ctrl+Enter started the conversion (**35/123** at the
moment of capture):

```sh
scripts/manual-check.sh second ui/nested/photo.png
```

Observed:

- exited in **102 ms**; one window; same PID **11861**;
- the window showed the toast exactly
  `Let the current conversion finish first.`;
- the queue stayed at **123 images** and gained no `photo.png` row;
- `Add images`, `Add folder`, and `Clear` were disabled;
- the rail note read `Settings are locked while converting.`;
- `Cancel` was focused.

Screenshot: `docs/verification/2026-12-04/m12-e-busy-refusal.png`.

### Finished state and source integrity

After the batch finished, the banner read `123 images converted` and
`179 MB written · from 194 MB`. `Show results` was the only primary action
(focused, `data-primary`); `Convert` was unmarked.

Screenshot: `docs/verification/2026-12-04/m12-f-finished-primary.png`.

After closing the app:

```sh
cd /tmp/heic-manual && sha256sum -c sources.sha256
```

All lines reported `OK` — **254/254** hashed sources; `edge/denied.png` is
excluded by design — and the command exited **0**. The app closed cleanly: the
PID was gone in **112 ms** and no window remained.

## Screenshots

| File | What it shows |
|---|---|
| `m1-portal-dialog.png` | XDG-portal dialog titled `Choose images` (class `xdg-desktop-portal-gtk`), captured with `grim -g` |
| `m12-a-launch-single.png` | One image after launching with `portrait.jpg` |
| `m12-b-absolute-adopted.png` | Two images after the absolute-path second launch (`alpha.png` adopted) |
| `m12-c-relative-adopted.png` | Three images after the relative-path second launch (`big.png` adopted) |
| `m12-d-batch-loaded.png` | 123 images after the idle folder second launch |
| `m12-e-busy-refusal.png` | Busy toast `Let the current conversion finish first.` during a conversion; queue unchanged |
| `m12-f-finished-primary.png` | Finished banner (`123 images converted`, `179 MB written · from 194 MB`) with `Show results` primary |

## Limits of this record

- The synthetic-key limitation above applies to M1 only. Escape, Tab, and Down
  sent through `wtype` did not reach the GTK portal dialog; the closing Escape
  was physical. The app's own Escape handling is covered by the rendered tests
  and is not re-claimed here for the portal dialog.
- These observations do not re-measure the shipped suite or build; those counts
  are in `GATES.md` from the same date.
