# HEIC Image Converter — the IT one-pager

This page is for this department's IT staff who hand the file on. It answers what
the app does, where data goes, what was proven about the network, the licence
position, and how to run and check it. The version is the one in the file name.

## What this is

HEIC Image Converter converts HEIC and HEIF photos to JPEG, PNG, or HEIC. It is a
desktop app: every conversion runs on the machine it is started on, with no
server, no upload, and no account. This department's IT staff asked for it to
batch-convert folders for colleagues. This build is Linux x86-64 and an alpha.

Contact: Darticus, product manager for this build.

## What it does

It reads HEIC, HEIF, JPEG, PNG, WebP, TIFF, BMP, and GIF files and writes PNG,
JPEG, or HEIC. A dropped folder is walked recursively and its structure is
mirrored in the output. Four plain-language presets set the quality — Smallest,
Balanced, High, and Maximum; PNG is lossless, so the preset does not apply.
Resize is optional and only caps the longest edge. Overwrite is off by default:
an existing name becomes `name (1).ext`, and no file is silently replaced.

## What it writes and where

In the settings rail the output-location control reads "Next to the originals".
Leave it, or click it to choose a folder. Outputs go next to the originals by
default, mirroring the dropped folder structure. Originals are not modified,
moved, or deleted. Settings live in
`${XDG_CONFIG_HOME:-~/.config}/io.darticus.heicconverter/settings.json` as
pretty-printed JSON with five keys (`format`, `quality`, `maxDimension`,
`outputDir`, `overwrite`); you can inspect, edit, or delete it; a missing or
corrupt file restores the defaults.

The app also writes a font cache under `~/.cache/fontconfig` (text-measurement
cache), a graphics-driver shader cache under `~/.cache/mesa_shader_cache` (its
name follows the driver; compiled rendering code), and its embedded window's data
under `~/.local/share/io.darticus.heicconverter` (cache salts, an empty
security-policy database, no page data). None of these contains your images.

The file chooser, not the conversion, may also write
`~/.local/share/recently-used.xbel`, an XML file that can list recently opened
paths (it held no entries in this check) and never contains image data; it may
also create an empty `~/.config/gtk-4.0/` directory. Another desktop may differ.

While it runs, the AppImage mounts itself read-only under `/tmp/.mount_*` and
removes the mount when it exits. The `--appimage-extract-and-run` fallback
instead unpacks a temporary copy under `/tmp/appimage_extracted_*` while it runs,
and that copy may remain if the process is killed. The window toolkit also writes
a 2-byte stub in `$XDG_RUNTIME_DIR/dconf/`, which does not survive the session.

## The network claim

The app has no upload path, no accounts, no telemetry, no updater, and no network
call at runtime. That was proven by a full conversion of this build inside a
container with no network interface, with the whole process tree traced: zero
`AF_INET` and zero `AF_INET6` sockets were opened. The method and output are
recorded in `docs/verification/2026-12-08/NETWORK.md`, a file in the project's
source tree that is not shipped inside the AppImage; the team can send it. That
capture certifies the artifact it names, on Linux — not a different build or
another operating system.

## Licences

The application is `GPL-3.0-or-later` because the bundled x265 encoder is GPL and
is statically linked into the same executable. The licence and notice set travels
inside the file under `/usr/share/doc/heic-image-converter/`. The alpha position,
copied verbatim from the notices:

Alpha position: F01–F03 are accepted in writing by the product manager (Darticus, 2026-12-08) for this internal alpha, handed only to this department's IT staff inside the university; all three obligations remain open and gate any public release.

That line is the product manager's written decision for this alpha;
`THIRD-PARTY-NOTICES.md` §3–§4 and `docs/HEIC-SOURCE-REVIEW.md` §12 record the
obligations and what the decision means. The acceptance covers this department's
IT staff only: do not pass the file to other teams or outside the university. A
wider audience — another department, university central IT, or any public release
— needs the licence position revisited first. This is a risk decision, not a
clearance; it does not claim the build is licence-compliant.

## How to run it

No installer, no admin password, and no root. Run it as your own user:

```sh
chmod +x heic-image-converter-*.AppImage
./heic-image-converter-*.AppImage
```

Double-clicking the file also works where the desktop allows it. If FUSE is
missing, use the runtime's fallback, which unpacks a temporary copy under
`/tmp/appimage_extracted_*` while it runs:

```sh
./heic-image-converter-*.AppImage --appimage-extract-and-run
```

On first run, click Choose images or Choose folder, pick a format, and press
Convert. Outputs land where the control above is set; the settings are the file
named above. To update, replace the file; the settings stay. To remove it, delete
the file and the settings directory. The prerequisite is x86-64 Linux with glibc
2.39 or newer, and a FUSE-capable desktop or the fallback above.

## How to check it yourself

The `.sha256` file that came with it holds the digest; from that folder:

```sh
sha256sum -c heic-image-converter-*.AppImage.sha256
```

The same file can be unpacked and its documents read:

```sh
./heic-image-converter-*.AppImage --appimage-extract
ls squashfs-root/usr/share/doc/heic-image-converter/
```

The network proof and method are in the project source tree, not in the AppImage;
the team can send them.

## What this build does not promise

- Linux only. It is not a public release.
- No installer, no auto-update, and no code signing.
- A second launch hands its files to the running window, but the window raise on
  Wayland is best-effort and may stay behind the current window.
- Batch timings measured on one reference machine are not a guarantee for
  another machine.
- No Windows or macOS build, and no claim of licence compliance.
