# No-network proof — re-recorded 2026-12-10 (feature 09, Task 11)

Recorded end-to-end run of stage 04's no-network proof on the hardened
artifact: the five gates, the sealed and root-traced clean-box conversion of the
packaged AppImage, the injected network control, the forgery and truncation
controls, and the parser selftest. This record supersedes the 2026-12-08 entry in
this directory; it lives here because `docs/verification/2026-12-08/` is stage
04's evidence set. Every command below ran in
`/home/darticus/Code/work/image-converter` against a clean tree at the certified
`HEAD` `c17740b1f78b34e879eaf20e8dbe410c74f0021c` ("Verify the Rust installer
and pin the apt toolchain"); `git status --porcelain` was empty before the first
gate, and the package gate independently refuses a dirty tree. Raw output was captured to
`/tmp/opencode/task11/` (scratch, outside the repository); every value below is
from that output. The evidence file and the trace were written **after** the
package run and committed as a separate bookkeeping commit, so the certified
tree is `c17740b`, not the commit that carries this record.

No product source, UI, settings, metadata, or IPC behavior changed in this task.
The network machinery changed in the hardening feature (root-side evidence,
per-process trace files, trace-exit assertion, allowlist parser), not in this
task; this task re-ran it and re-recorded what it observed.

The package gate built the artifact at `HEAD` and ran the normal clean run (which
passed), the injected clean run (which was detected), and the parser selftest.
The trace committed here came from a separate clean-run invocation of that same
artifact with `HIC_TRACE_COPY` set — the same binary, the same command the
package gate's normal run uses, which also PASSed. `HIC_TRACE_COPY` now retains a
**directory** of per-process `hic-network.trace.<pid>` files (S1/C2), so the
committed `NETWORK-trace.txt` is a deterministic concatenation of those files,
not a single kernel-written stream.

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs`; one-pager 8 sections / 4 shell blocks |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **157 tests passed**; `tsc && vite build` transformed 35 modules |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **406 tests, 401 passed, 0 failed, 5 ignored**, finished in 294.59 s; the 99 `network_posture` tests are among the passes |
| Offline | `CI_OFFLINE_DIR=/home/darticus/.cache/heic-offline-task11 scripts/ci.sh offline` | **PASS** (exit 0) — `unshare -rn`, clone of `c17740b`, `CARGO_NET_OFFLINE=true`, 401 passed / 5 ignored |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-task11 scripts/ci.sh package` | **PASS** (exit 0) — pre-build CSP config test, build from `HEAD`, artifact checks, sealed traced conversion, parser selftest, injected control |

`/home/darticus/.cache/heic-offline-task11` and
`/home/darticus/.cache/heic-package-task11` were empty before their runs;
`ci.sh package` exported `HEAD` with `git archive` and built inside
`heic-appimage-build:497da38a7313`. The commands are the feature spec's own;
none was altered.

## Verbatim gate summaries

Trust:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
==> IT one-pager content check
one-pager: 8 sections, 130 lines, 936 words, 4 shell blocks
trust gate: the one-pager matches its rules
trust gate: PASS
```

Frontend:

```
 Test Files  6 passed (6)
      Tests  157 passed (157)
```

```
✓ 35 modules transformed.
✓ built in 149ms
```

Rust (`cargo fmt --check` printed nothing):

```
running 406 tests
test result: ok. 401 passed; 0 failed; 5 ignored; 0 measured; 0 filtered out; finished in 294.59s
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
| Certified HEAD | `c17740b1f78b34e879eaf20e8dbe410c74f0021c` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,957,688` bytes |
| SHA-256 (this run) | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |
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
| Build image | `heic-appimage-build:497da38a7313` — content key `497da38a731348b36901ebc7b467549c295623cca0067ce76d578b688b8560e8`, id `sha256:7d9db171eb08804ada28b1b604db2eaca673b51b27f80248647548dbec544978` |
| Clean image | `heic-appimage-clean:f49defd4eae3` — id `sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975` |
| Pinned base digest (`scripts/appimage/pins.env`) | `sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391` |
| Rust in build image | `rustc 1.100.1 (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)` |
| Node / npm in build image | `v22.23.5` / `10.9.9` |
| WebKitGTK 4.1 | `2.52.6` |
| libclang | `libclang-18.so.18` |
| Clean image desktop set | `ubuntu-desktop-minimal`, `fuse3`, `xvfb`, `xdotool`, plus `strace`, `gcc`, `libc6-dev` and the compiled injection shim as test tooling |

The build image tag is a content key over the base digest, the Dockerfile, and
`pins.env`; the clean image tag is a content key over the base digest, the clean
Dockerfile, and the injection shim. `497da38a7313` and `f49defd4eae3` name
these precise recipes.

## Container flags and mounts

The clean run used exactly:

```sh
docker run --name <container> \
  --network none \
  --device /dev/fuse \
  --cap-add SYS_ADMIN \
  -e HOME=/home/tester \
  -e XDG_RUNTIME_DIR=/run/user/1000 \
  -e DISPLAY=:99 \
  -e HIC_INJECT_NETWORK=<0|1> \
  -v <artifact>:/mnt/artifact:ro \
  -v <fixtures>:/mnt/fixtures:ro \
  heic-appimage-clean:f49defd4eae3 bash -c '<run script>'
```

The container entrypoint runs as root and starts the app as uid 1000 through
`setpriv --reuid=1000 --regid=1000 --clear-groups`; the trace is written by the
root-side tracer into `/run/hic-evidence` (mode 0700, root-owned), which uid 1000
cannot write. `SYS_ADMIN` is present for the setuid `fusermount3` FUSE mount, not
for the app. No `--security-opt` is passed, so Docker's default seccomp profile
applies; the WebKit sandbox is never disabled
(`WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS` is not set). `--network none` is the
seal.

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
APPIMAGE_EXTRACT_AND_RUN=1 strace -ff -q -e trace=network,execve,io_uring_setup,io_uring_enter \
  -o /run/hic-evidence/trace/hic-network.trace bash -c '<launch wrapper>' hic-trace-launch <app> <photos>
```

`-ff` writes one file per process into a root-owned directory. After the
container exited, the host copied the set out, checked every file's name, size,
and SHA-256 against the root-side manifest, required every file to end with
strace's termination marker, and concatenated the files by pid for the audit.

The fresh capture (separate clean-run invocation of the same artifact, with
`HIC_TRACE_COPY=/tmp/opencode/task11/trace-copy`):

| Field | Value |
|---|---|
| Trace set | **155** per-process files in `/run/hic-evidence/trace` |
| Set bytes | `557,306` |
| Set lines | `3,323` |
| Manifest SHA-256 | `a011b1b6071200f67895226456da82a9a3677c8d747320e365f742c0ba64e54e` (matches the root-side report) |
| Owner / mode | `0:0`, `600`, every file terminated |
| Audit on the concatenated set | `network audit: PASS (af_inet=0 af_inet6=0 af_unix=58 af_netlink=10 execve=103 webkit_helpers=2 lines=3323 io_uring=0)` |

Committed trace:

| Field | Value |
|---|---|
| File | `docs/verification/2026-12-08/NETWORK-trace.txt` |
| Composition | per-process files sorted by name (`LC_ALL=C sort`), each prefixed with `--- <filename> ---`, concatenated without truncation |
| SHA-256 | `b326c290ac40128564a9a3ff55f8a9add01fbed50ecbedd260f0c81975277b06` |
| Lines | `3,478` (3,323 trace lines + 155 headers) |
| Files represented | `155` |
| Audit on the committed file | `network audit: PASS (af_inet=0 af_inet6=0 af_unix=58 af_netlink=10 execve=103 webkit_helpers=2 lines=3478 io_uring=0)` |

The parser takes a file, so the audit was run directly on the committed
concatenation and passed; the added `--- <filename> ---` headers match none of
its socket/execve records and only change the `lines` count.

The app `execve` (led by the AppImage runtime's extracted copy) and the two
WebKit helper `execve` lines, verbatim from the committed file:

```
execve("/tmp/appimage_extracted_66051fabd908542c9662a5e8944f4340/usr/bin//heic-image-converter", ["heic-image-converter", "/home/tester/photos"], 0x66bd740 /* 33 vars */) = 0
execve("././/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitNetworkProcess", ["././/lib/x86_64-linux-gnu/webkit"..., "1", "15"], 0x55efa3669110 /* 33 vars */) = 0
execve("././/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitWebProcess", ["././/lib/x86_64-linux-gnu/webkit"..., "4", "19"], 0x55efa4d7a980 /* 33 vars */) = 0
```

The helper execs are the positive proof that `-f` followed children; the
AppImage runtime execs the app in its own pid, so the app `execve` alone would
not prove that.

The clean-run summary from the traced invocation that produced this trace:

```
==> Clean-box summary
artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage
sha256: 565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1
image: heic-appimage-clean:f49defd4eae3
image id: sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975
base image digest: sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391
runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
container entrypoint: root (uid 0); app: tester (uid 1000)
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
shutdown: SIGTERM, exited in 0.1s; app process 81 ended killed-SIGTERM (status 143)
app: killed-SIGTERM during this run's sigterm shutdown; capture complete; app_status 0
tracer: exited after 0.2s (pid 38); status 127 = launch process 46 exit exited-127
evidence: /run/hic-evidence (root-owned mode 700; uid 1000 cannot write it: blocked)
trace: /tmp/heic-clean.y7bQV5/hic-network.trace (concatenated from the per-process files copied after exit)
trace set: 155 files in /run/hic-evidence/trace; 557306 bytes; every file terminated; owner 0:0 mode 600
trace manifest sha256: a011b1b6071200f67895226456da82a9a3677c8d747320e365f742c0ba64e54e (matches the root-side report)
trace lines: 3323
trace copy: /tmp/opencode/task11/trace-copy
network audit: PASS (af_inet=0 af_inet6=0 af_unix=58 af_netlink=10 execve=103 webkit_helpers=2 lines=3323 io_uring=0)
clean-run: PASS (network sealed: interface lo, probe unreachable; window "HEIC Image Converter" after 1.0s; 3 JPEGs in 2.3s; sources untouched; shutdown SIGTERM, exited in 0.1s; app_status 0 (app killed-SIGTERM, tracer status 127 explained by the launch process's own exit); 155 root-owned trace files, every one terminated, manifest-verified, audited)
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
trace set: 154 files in /run/hic-evidence/trace; 585734 bytes; every file terminated; owner 0:0 mode 600
trace manifest sha256: 61fa9e27196d06b9e5eb0fe0451671e0a325c372ec9ad016464fd7ae47986b0e (matches the root-side report)
trace lines: 3500
network audit: FAIL — 26 socket/sockaddr record(s) name a family outside the allowlist (AF_UNIX, AF_NETLINK); got: AF_INET
trace: connect(4, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr("1.1.1.1")}, 16) = -1 ENETUNREACH (Network is unreachable)
injected network control: detected (exit 1)
```

The flagged line is
`connect(4, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr("1.1.1.1")}, 16) = -1 ENETUNREACH (Network is unreachable)`.
The connect cannot complete under `--network none`, so the control proves a
**failed** connect is recorded, not only a successful one. The package gate
requires this failure to come from the audit, to name the `1.1.1.1:443` connect,
and to arrive after `outputs: 3`; it printed
`package gate: injected run exit 1 (expected non-zero, after 3 outputs)` and
`network control: the injected call was detected`.

## Evidence-provenance controls

Both controls ran on the same artifact after the capture. Each exits non-zero
and names the reason, so a forged or shortened capture cannot certify:

| Control | Result |
|---|---|
| `HIC_FORGERY_CONTROL=1` (replace the copied set with the committed clean trace) | exit **1** — `refusing the trace: its manifest on the host (07ec1b09…) does not match the root-side manifest the container reported (2ce74684…); the evidence cannot be attributed to this run` |
| `HIC_TRUNCATE_CONTROL=1` (drop the app trace's final record after the provenance check) | exit **48** — `trace-truncated: 1 of 154 per-process trace files end without an exit marker; the capture was cut short` |

The provenance check compares a manifest of every per-process file — name, size,
SHA-256 — against the manifest the root-side entrypoint reported over stdout, and
the completeness check requires every file to end with strace's termination
marker. A uid-1000 process can write neither the trace nor the report.

## Parser selftest

`scripts/appimage/network-audit.sh --selftest` exited 0 over the committed
captures and synthetic records (30 cases, abbreviated):

```
selftest: trace-clean.txt expect=pass observed=pass
selftest: trace-injected.txt expect=af_inet observed=af_inet
selftest: trace-no-execve.txt expect=app_execve observed=app_execve
selftest: trace-no-helper.txt expect=webkit_helper observed=webkit_helper
selftest: trace-empty.txt expect=empty observed=empty
selftest: trace-netlink.txt expect=pass observed=pass
selftest: trace-socket.txt expect=af_inet6 observed=af_inet6
selftest: trace-io-uring.txt expect=io_uring observed=io_uring
selftest: trace-vsock.txt expect=af_vsock observed=af_vsock
selftest: trace-af-unknown-numeric.txt expect=numeric observed=numeric
selftest: socket-af-inet6 expect=af_inet6 observed=af_inet6
selftest: sendmsg-af-packet expect=af_packet observed=af_packet
selftest: recvmsg-af-xdp expect=af_xdp observed=af_xdp
selftest: socketpair-af-tipc expect=af_tipc observed=af_tipc
selftest: socket-af-bluetooth expect=af_bluetooth observed=af_bluetooth
selftest: io-uring expect=io_uring observed=io_uring
selftest: PASS
```

The parser PASSes only `AF_UNIX`/`AF_NETLINK` records; every other family,
numeric or unknown, and every io_uring ring submission fails and is named.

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

## Tracing accommodation and rule

- **Extract-and-run.** A setuid `fusermount3` loses its privilege under ptrace,
  so the FUSE mount fails as uid 1000 and the traced launch cannot use it. The
  traced launch sets `APPIMAGE_EXTRACT_AND_RUN=1`: the AppImage runtime extracts
  and runs the same artifact bytes, with `--network none`, uid 1000, WebKit's
  sandbox, and the default seccomp profile unchanged. The summary prints
  `launch: extract-and-run (APPIMAGE_EXTRACT_AND_RUN=1, FUSE launch not
  traceable under ptrace)`. This is not permission to disable the sandbox or
  the network block.
- **Allowlist by record (hardening S2, 2026-12-10).** The audit reads the first
  argument of every `socket()`/`socketpair()` and every `sa_family=` value and
  accepts only `AF_UNIX` or `AF_NETLINK`; a symbol, hex, decimal, comment form,
  or empty value outside those two fails. It is no longer a denylist that can
  miss a family it does not name. `WebKitNetworkProcess` enumerates routes over
  `AF_NETLINK`/`NETLINK_ROUTE`; the `recvmsg` route-dump payload naming
  `rtm_family=AF_INET`/`AF_INET6` and `inet_addr("127.0.0.1")` is payload text,
  not a socket record, so it is accepted while every IP socket stays banned.
  `trace-netlink.txt` pins the accepted case; `trace-socket.txt` and the new
  `trace-vsock.txt` pin failures.
- **io_uring fails closed.** The capture now includes
  `io_uring_setup`/`io_uring_enter`. Because the operation handed to the ring
  cannot be verified from the trace, any ring submission fails the run rather
  than being assumed benign. `trace-io-uring.txt` pins that verdict.

## What this run proves, and what it does not

- **Proves:** the five gates pass at `c17740b`; the packaged artifact
  `565ddbce…` converts three fixtures under `--network none` with only `lo`
  present and an unreachable probe, and the root-side traced process tree — the
  app and two WebKit helpers — records **zero** IP socket or address records
  (`af_inet=0 af_inet6=0`, `webkit_helpers=2`, `io_uring=0`) across 155
  per-process files whose manifest matches the root-side report; the committed
  concatenation is audit-clean; the same audit fails, after the conversion, on
  an injected `AF_INET` connect; the forgery and truncation controls exit
  non-zero; and the parser selftest passes all 30 cases.
- **Does not prove:** a build-time claim — the vendored `heif-rs` build script's
  `ureq` runs before and outside the trace; anything about Windows or macOS
  (stages 05 and 06 own those); or a claim about a different artifact. The trace
  speaks only for this artifact SHA-256 at this `HEAD`.
- **The static tripwire is not the proof.** `src-tauri/src/network_posture.rs`
  is a `#[cfg(test)]` module hardened by S4 to read the resolved dependency
  graph, every dependencies-bearing manifest section, and the module walk
  including `#[path]`/`include!`/`build.rs`. It still does not evaluate macro
  expansion or computed include paths, and it does not scan test, bench, or
  example sources. It is a cheap per-PR regression tripwire; the runtime audit
  is authoritative.
