# HEIC Image Converter — the IT one-pager

This page is for this department's IT staff who hand the file on. It answers what
the app does, where data goes, what was proven about the network, the licence
position, and how to run and check it. The version is the one in the file name.

## What this is

The project ships a Linux x86-64 AppImage and a Windows x64 portable zip; this
alpha page describes both, and the copy you have is for your platform. It converts
HEIC and HEIF photos to JPEG, PNG, or HEIC on this machine, with no server, upload,
or account, so staff can batch-convert folders for colleagues.

Contact: Darticus, product manager for this build.

## What it does

It reads HEIC, HEIF, JPEG, PNG, WebP, TIFF, BMP, and GIF files and writes PNG,
JPEG, or HEIC. A dropped folder is walked recursively and its structure is
mirrored in the output. Four plain-language presets set the quality — Smallest,
Balanced, High, and Maximum; PNG is lossless, so the preset does not apply.
Resize is optional and only caps the longest edge. Overwrite is off by default:
an existing name becomes `name (1).ext`, and no file is silently replaced.

## What it writes and where

Outputs go next to the originals by default, mirroring the dropped folder; originals are not modified, moved, or deleted on both platforms. Settings are
pretty-printed JSON with five keys (`format`, `quality`, `maxDimension`, `outputDir`, `overwrite`) at
`${XDG_CONFIG_HOME:-~/.config}/io.darticus.heicconverter/settings.json` on Linux and `%APPDATA%\io.darticus.heicconverter\settings.json` on Windows;
a missing or corrupt file restores defaults. Linux also writes a font cache under `~/.cache/fontconfig`, a driver shader cache under
`~/.cache/mesa_shader_cache`, embedded-window data under `~/.local/share/io.darticus.heicconverter`, maybe `~/.local/share/recently-used.xbel`,
and mounts the AppImage read-only under `/tmp/.mount_*` (or unpacks it for `--appimage-extract-and-run`) until exit. Windows also writes its
embedded-window cache under `%LOCALAPPDATA%\io.darticus.heicconverter`, holding rendering data, not image files. None of these caches
contains your images.

## The network claim

The app has no upload path, no accounts, no telemetry, no updater, and no network call at runtime. On Linux, a full conversion ran inside a
container with no network interface and the whole process tree traced: zero `AF_INET` and zero `AF_INET6` sockets were opened. The method and
output are in `docs/verification/2026-12-08/NETWORK.md`, a source-tree file not shipped in the artifacts; the team can send it. That trace
certifies the Linux artifact it names, not a different build or another operating system. On Windows the build was converted with the
network disconnected, and the per-PR static tripwire (`src-tauri/src/network_posture.rs`) covers the code on Windows. There is no Windows
syscall trace; the disconnected run plus the tripwire are the Windows evidence.

## Licences

The application is `GPL-3.0-or-later` because the bundled x265 encoder is GPL and is statically linked into the same executable. On Linux the
licence and notice set travels inside the file under `/usr/share/doc/heic-image-converter/`; on Windows the zip carries `LICENSE`,
`THIRD-PARTY-NOTICES.md`, `THIRD-PARTY-DEPENDENCIES.md`, and `licenses/` beside the exe. The alpha position, copied verbatim from the notices:

Alpha position: F01–F03 are accepted in writing by the product manager (Darticus, 2026-12-08) for this internal alpha, handed only to this department's IT staff inside the university; all three obligations remain open and gate any public release.

That line is the product manager's written decision for this alpha; `THIRD-PARTY-NOTICES.md` §3–§4 and `docs/HEIC-SOURCE-REVIEW.md` §12 record the
obligations and what the decision means. Installing it on this department's staff machines is inside this acceptance; passing it to other
teams, central IT, or outside the university needs the licence position revisited first. This is a risk decision, not a clearance; it does
not claim the build is licence-compliant.

## How to run it

On Linux, run it as your own user — no installer, no admin password, and no root:

```sh
chmod +x heic-image-converter-*.AppImage
./heic-image-converter-*.AppImage
```

Double-clicking works where the desktop allows it. If FUSE is missing, unpack a temporary copy:

```sh
./heic-image-converter-*.AppImage --appimage-extract-and-run
```

Click Choose images or Choose folder, pick a format, press Convert; to update, replace
the file, to remove it delete the file and settings directory. Prerequisite: x86-64
Linux with glibc 2.39 or newer and FUSE-capable desktop or the fallback.

### Windows

Extract the zip anywhere and double-click `heic-image-converter.exe`; no installer and
no admin. Needs Windows 10/11 x64, WebView2 Evergreen (if absent the app names it and
gives the Microsoft link), and Microsoft Visual C++ 2015–2022 Redistributable (x64). If
SmartScreen warns because the exe is unsigned, choose More info, then Run anyway.

## How to check it yourself

Linux — check the digest, then unpack and read the documents:

```sh
sha256sum -c heic-image-converter-*.AppImage.sha256
./heic-image-converter-*.AppImage --appimage-extract
ls squashfs-root/usr/share/doc/heic-image-converter/
```

### Windows

Compare the zip's hash with the .sha256 file that came with it, then extract the
zip to read the documents beside the exe (for example):

```powershell
Get-ChildItem *.zip | Get-FileHash -Algorithm SHA256
```

## What this build does not promise

- Linux x86-64 and Windows x64 only; no arm64 or macOS build. It is not a public release.
- No installer, no auto-update, and no code signing.
- A second launch hands files to the running window; the Linux/Wayland raise is
  best-effort, and the observed Windows raise is in the Windows live-run record in docs/verification.
- Windows performance was recorded on one machine, not a guarantee, and Linux
  batch timings on one reference machine are not a guarantee for another.
- No claim of licence compliance.
