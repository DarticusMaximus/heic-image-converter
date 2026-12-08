# No-network proof — 2026-12-08 (feature 03, Task 8)

Recorded end-to-end run of stage 04's no-network proof: the four gates, the
sealed and traced clean-box conversion of the packaged AppImage, the injected
network control, and the parser selftest. Every command below ran in
`/home/darticus/Code/work/image-converter` against a clean tree at the certified
`HEAD` `c67be3c74e6f7ca84601781c07de48524fa47e30` (commit "Prove the packaged
app opens no network socket, and trip on one added"); `git status --porcelain`
printed nothing before the first command and nothing between the gates. Raw
output was captured to `/tmp/opencode/task8/` (scratch, outside the repository);
every value below is from that output. The evidence file and the trace were
written **after** the package run and committed as a separate bookkeeping
commit, so the certified tree is `c67be3c`, not the commit that carries this
record.

No product source, UI, settings, metadata, or IPC behavior changed in this
feature. The only Rust change is the `#[cfg(test)] network_posture` module and
its `mod` line; the container run adds `--network none` and the trace.

The package gate built the artifact at `HEAD` and ran the normal clean run (which
passed), the injected clean run (which was detected), and the parser selftest.
The trace committed here came from a separate clean-run invocation of that same
artifact with `HIC_TRACE_COPY` set — the same binary, the same command the
package gate's normal run uses, which also PASSed. It is the exact text this
run's audit parsed; `cmp` confirmed the copy is byte-identical.

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs` |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **153 tests passed**; `tsc && vite build` transformed 35 modules |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **301 tests, 296 passed, 0 failed, 5 ignored**, finished in 310.00 s; the 10 `network_posture` tests are among the passes |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-task8 scripts/ci.sh package` | **PASS** (exit 0) — build from `HEAD`, artifact checks, sealed traced conversion, injected control, parser selftest |

`/home/darticus/.cache/heic-package-task8` was absent before the run;
`ci.sh package` exported `HEAD` with `git archive` and built inside the pinned
image. The four commands are the four from the feature spec; none was altered.

## Verbatim gate summaries

Trust:

```
==> Summary
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
trust gate: PASS
```

Frontend:

```
 Test Files  6 passed (6)
      Tests  153 passed (153)
```

```
✓ 35 modules transformed.
dist/index.html                   0.52 kB │ gzip:  0.32 kB
dist/assets/index-CrbbC-Ij.css   15.52 kB │ gzip:  3.91 kB
dist/assets/index-56VitffL.js   278.21 kB │ gzip: 84.51 kB
✓ built in 88ms
```

Rust (`cargo fmt --check` printed nothing):

```
running 301 tests
...
test result: ok. 296 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 310.00s
```

Package, tail:

```
package gate: injected run exit 1 (expected non-zero, after 3 outputs)
network control: the injected call was detected
package gate: PASS (artifact: src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

## Certified HEAD and artifact

| Field | Value |
|---|---|
| Certified HEAD | `c67be3c74e6f7ca84601781c07de48524fa47e30` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,920,824` bytes |
| SHA-256 (this run) | `50542aa841ccc2b6af79a65e5f7b7670a7dfeec9f24f00f9fe0039558c865fc5` |
| Sidecar | `<artifact>.sha256`, re-verified with `sha256sum -c`: `OK` |
| `file` | `ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped` |
| `readelf -d` NEEDED | none |
| AppImage runtime | `AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5` |

The artifact is built inside the pinned Ubuntu 24.04 image, not on this host.
The proof names this SHA-256; a trace from a different artifact is not evidence
for this one.

## Toolchain and images

| Item | Value |
|---|---|
| Build image | `heic-appimage-build:168a88cc61bd` — id `sha256:9412631c7272f883fcf720704c1d49e0d86506e89eec8b388dac5334cda3c828` |
| Clean image | `heic-appimage-clean:f49defd4eae3` — id `sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975` |
| Pinned base digest (`scripts/appimage/pins.env`) | `sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391` |
| Rust in build image | `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Node / npm in build image | `v22.23.5` / `10.9.9` |
| WebKitGTK 4.1 | `2.52.6` |
| libclang | `libclang-18.so.18` |
| Clean image desktop set | `ubuntu-desktop-minimal`, `fuse3`, `xvfb`, `xdotool`, plus `strace`, `gcc`, `libc6-dev` and the compiled injection shim as test tooling |

The clean image tag is a content key over the base digest, the Dockerfile, and
the injection shim (`clean-run.sh` computes it), so `f49defd4eae3` names this
precise clean-image recipe.

## Container flags and mounts

The clean run used exactly:

```sh
docker run --name <container> \
  --network none \
  --user 1000:1000 \
  --device /dev/fuse \
  --cap-add SYS_ADMIN \
  -e HOME=/home/tester \
  -e XDG_RUNTIME_DIR=/run/user/1000 \
  -e DISPLAY=:99 \
  -e HIC_INJECT_NETWORK=<0|1> \
  -v <artifact>:/mnt/artifact:ro \
  -v <fixtures>:/mnt/fixtures:ro \
  -v <host-work-dir>:/work \
  heic-appimage-clean:f49defd4eae3 bash -c '<run script>'
```

`SYS_ADMIN` is present for the setuid `fusermount3` FUSE mount, not for the app.
No `--security-opt` is passed, so Docker's default seccomp profile applies; the
WebKit sandbox is never disabled (`WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS` is
not set). `--network none` is the seal. The host work directory is created with
`mktemp`, printed, mounted at `/work`, and removed on exit.

## The seal

Before launch the script listed and asserted the container interfaces and probed
outbound reachability:

```
clean: /sys/class/net: lo
clean: probe to 1.1.1.1:443 did not connect: bash: connect: Network is unreachable bash: line 1: /dev/tcp/1.1.1.1/443: Network is unreachable
```

The interface list was exactly `lo`; the script refuses to certify any other
list. The probe's failure is corroboration; the interface list is the binding
guarantee.

## The trace and the audit

The traced launch was:

```sh
APPIMAGE_EXTRACT_AND_RUN=1 strace -f -qq -e trace=network,execve -o /work/hic-network.trace \
  bash -c '<launch wrapper>' hic-trace-launch <app> <photos>
```

After the container exited, the host ran
`scripts/appimage/network-audit.sh /tmp/heic-clean-work.EuGiII/hic-network.trace`
and printed:

```
network audit: PASS (af_inet=0 af_inet6=0 af_unix=46 af_netlink=10 execve=94 webkit_helpers=2 lines=4300)
```

`af_unix` and `af_netlink` count lines naming `AF_UNIX` / `AF_NETLINK`; they are
non-zero, so the trace recorded real syscalls rather than an empty file. There
are zero `socket(AF_INET`/`socket(AF_INET6` records and zero
`sa_family=AF_INET`/`sa_family=AF_INET6` records. The `execve` count is 94; two
of those execs are WebKit helpers.

Committed trace:

| Field | Value |
|---|---|
| File | `docs/verification/2026-12-08/NETWORK-trace.txt` |
| SHA-256 | `64d31d6627491d705e22fb019cc57a23beacb81d94843ad79e6e8585b2807275` |
| Lines | `4300` |
| Copy check | `cmp` against the host trace — byte-identical |

The app `execve` (led by the AppImage runtime's extracted copy) and the two
WebKit helper `execve` lines, verbatim:

```
69    execve("/tmp/appimage_extracted_fe31884dd6d3be0ed77c9e36d0d9a251/usr/bin//heic-image-converter", ["heic-image-converter", "/home/tester/photos"], 0xe3eb630 /* 32 vars */) = 0
113   execve("././/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitNetworkProcess", ["././/lib/x86_64-linux-gnu/webkit"..., "1", "15"], 0x55f15979c970 /* 32 vars */) = 0
157   execve("././/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitWebProcess", ["././/lib/x86_64-linux-gnu/webkit"..., "4", "19"], 0x55f159afd5c0 /* 32 vars */) = 0
```

The helper execs are the positive proof that `-f` followed children; the
AppImage runtime execs the app in its own pid, so the app `execve` alone would
not prove that.

The clean-run summary from the traced invocation that produced this trace:

```
==> Clean-box summary
artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage
sha256: 50542aa841ccc2b6af79a65e5f7b7670a7dfeec9f24f00f9fe0039558c865fc5
image: heic-appimage-clean:f49defd4eae3
image id: sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975
base image digest: sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
user: tester (uid 1000, non-root)
fusermount3: /usr/bin/fusermount3
launch: extract-and-run (APPIMAGE_EXTRACT_AND_RUN=1, FUSE launch not traceable under ptrace)
network: none (--network none)
interface: lo
probe: unreachable
probe text: bash: connect: Network is unreachable bash: line 1: /dev/tcp/1.1.1.1/443: Network is unreachable
window: "HEIC Image Converter"
window wait: 1.0s
focus: windowfocus (getwindowfocus matched)
ctrl+Return sends: 1
conversion time: 2.3s
outputs: 3
  photo.jpg 975 bytes ff-d8-ff
  rotated.jpg 1946 bytes ff-d8-ff
  mix-08-screenshot.jpg 40363 bytes ff-d8-ff
sources unchanged
alive: yes (after the output and source checks)
shutdown: SIGTERM, exited in 0.0s (strace wait status 127)
strace: exited after 0.2s (pid 32)
trace: /tmp/heic-clean-work.EuGiII/hic-network.trace
trace sha256: 64d31d6627491d705e22fb019cc57a23beacb81d94843ad79e6e8585b2807275
trace lines: 4300
trace copy: /home/darticus/.cache/heic-task8-trace.trace
network audit: PASS (af_inet=0 af_inet6=0 af_unix=46 af_netlink=10 execve=94 webkit_helpers=2 lines=4300)
clean-run: PASS (network sealed: interface lo, probe unreachable; window "HEIC Image Converter" after 1.0s; 3 JPEGs in 2.3s; sources untouched; shutdown SIGTERM, exited in 0.0s; trace audited)
```

Three fixtures converted to three valid JPEGs (magic `ff-d8-ff`) with the
sources unchanged, under the seal, while the trace ran.

## The injected control

`scripts/appimage/clean-run.sh <artifact> --inject-network` ran with
`LD_PRELOAD=/usr/local/lib/hic-inject-connect.so`, whose constructor opens an
`AF_INET` socket to `1.1.1.1:443`, calls `connect()`, ignores the result, and
closes. It converted the same three fixtures first (the shim is benign), then the
audit failed and the script exited **1**:

```
outputs: 3
  photo.jpg 975 bytes ff-d8-ff
  rotated.jpg 1946 bytes ff-d8-ff
  mix-08-screenshot.jpg 40363 bytes ff-d8-ff
...
trace sha256: 18ac6c764d91bac6b9f4b277a8e1efdff47905f7ee493e1fa715994191aeb40e
trace lines: 4256
network audit: FAIL — 26 IP socket record(s) in trace (AF_INET)
trace: 69    connect(4, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr("1.1.1.1")}, 16) = -1 ENETUNREACH (Network is unreachable)
injected network control: detected (exit 1)
```

The flagged line is
`connect(4, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr("1.1.1.1")}, 16) = -1 ENETUNREACH (Network is unreachable)`.
The connect cannot complete under `--network none`, so the control proves a
**failed** connect is recorded, not only a successful one. The package gate
requires this failure to come from the audit, to name the `1.1.1.1:443` connect,
and to arrive after `outputs: 3`; it printed
`network control: the injected call was detected`.

## Parser selftest

`scripts/appimage/network-audit.sh --selftest` exited 0 over all seven committed
captures:

```
selftest: trace-clean.txt expect=pass observed=pass
selftest: trace-injected.txt expect=af_inet observed=af_inet
selftest: trace-no-execve.txt expect=app_execve observed=app_execve
selftest: trace-no-helper.txt expect=webkit_helper observed=webkit_helper
selftest: trace-empty.txt expect=empty observed=empty
selftest: trace-netlink.txt expect=pass observed=pass
selftest: trace-socket.txt expect=af_inet6 observed=af_inet6
selftest: PASS
```

## Dependency listing

`(cd src-tauri && cargo tree --offline -e normal --depth 1)`:

```
heic-image-converter v0.1.0 (/home/darticus/Code/work/image-converter/src-tauri)
├── base64 v0.22.1
├── heif-rs v26.10.3 (/home/darticus/Code/work/image-converter/src-tauri/vendor/heif-rs)
├── image v0.25.10
├── kamadak-exif v0.6.2
├── rayon v1.12.0
├── serde v1.0.229
├── serde_json v1.0.154
├── tauri v2.12.6
├── tauri-plugin-dialog v2.8.4
├── tauri-plugin-opener v2.7.3
├── tauri-plugin-single-instance v2.5.5
└── walkdir v2.5.0
```

Twelve normal dependencies (the root plus eleven direct ones); none is an HTTP
client. `ureq` appears only as a `[build-dependencies]` entry of the vendored
`heif-rs`, where it fetches codec archives at build time and never links into the
shipped binary.

## Tracing accommodation and rule amendment

- **Extract-and-run.** A setuid `fusermount3` loses its privilege under ptrace,
  so the FUSE mount fails as uid 1000 and the traced launch cannot use it. The
  traced launch sets `APPIMAGE_EXTRACT_AND_RUN=1`: the AppImage runtime extracts
  and runs the same artifact bytes, with `--network none`, uid 1000, WebKit's
  sandbox, and the default seccomp profile unchanged. The summary prints
  `launch: extract-and-run (APPIMAGE_EXTRACT_AND_RUN=1, FUSE launch not
  traceable under ptrace)`. This is not permission to disable the sandbox or
  the network block.
- **Record-based IP rule (PM-approved, 2026-12-08).** The audit fails a line on
  `socket(AF_INET`, `socket(AF_INET6`, `sa_family=AF_INET`, or
  `sa_family=AF_INET6`, not on any substring `AF_INET`. The recorded run shows
  `WebKitNetworkProcess` enumerating routes over `AF_NETLINK`/`NETLINK_ROUTE`;
  the `recvmsg` route-dump payload names `rtm_family=AF_INET`/`AF_INET6` and
  `inet_addr("127.0.0.1")` for loopback routes. That is kernel route
  enumeration, not an IP socket, so the text is accepted while every IP socket
  (loopback included) stays banned. `trace-netlink.txt` pins the accepted case;
  `trace-socket.txt` pins an `AF_INET6` socket failing on its own.

## What this run proves, and what it does not

- **Proves:** the four gates pass at `c67be3c`; the packaged artifact
  `50542aa8…` converts three fixtures under `--network none` with only `lo`
  present and an unreachable probe, and the traced process tree — the app and
  two WebKit helpers — records **zero** IP socket or address records
  (`af_inet=0 af_inet6=0`, `webkit_helpers=2`); the same audit fails, after the
  conversion, on an injected `AF_INET` connect; and the parser selftest passes
  all seven cases.
- **Does not prove:** a build-time claim — the vendored `heif-rs` build script's
  `ureq` runs before and outside the trace; anything about Windows or macOS
  (stages 05 and 06 own those); or a claim about a different artifact. The trace
  speaks only for this artifact SHA-256 at this `HEAD`; feature 05's CSP rebuild
  re-runs the audit and records its own evidence.
- **The static tripwire is not the proof.** `src-tauri/src/network_posture.rs`
  is a `#[cfg(test)]` module that scans Rust sources under `src-tauri/src/`, TS/TSX
  under `src/`, the direct `[dependencies]` table, and the vendored `heif-rs`
  manifest. It does not read `src/index.html`, CSS `url(…)`, or FFI calls
  (`libc::socket`, `getaddrinfo`) inside a dependency. It is a cheap per-PR
  regression tripwire; the runtime audit is authoritative. D27 records the same
  scope.

## Test counts

- Rust: **301 tests, 296 passed, 0 failed, 5 ignored**, 310.00 s, including the
  10 `network_posture` tests (the committed tree scans clean; each synthetic
  network primitive and malformed manifest is rejected by name; the vendor
  build-only `ureq` fact is accepted).
- Frontend: **153 tests passed** across 6 files; `tsc && vite build` passed.
- Trust: 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 locked
  from `vendor/heif-rs`.
