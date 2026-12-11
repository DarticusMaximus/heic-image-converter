# Hardening review 2026-12-10 — evidence (feature 09, Task 11)

Record of the ten findings in
[`review-stage-04-portable-linux-delivery-2026-12-10.md`](../../../.ssc/reviews/review-stage-04-portable-linux-delivery-2026-12-10.md)
and the rebuild/certification that closes them. The implementation tasks were
committed one finding at a time; their red→green and mutation proofs are below.
The final certification ran from the clean certified tree at `HEAD`
`c17740b1f78b34e879eaf20e8dbe410c74f0021c` ("Verify the Rust installer and pin
the apt toolchain"). Raw logs for this run are under
`/tmp/opencode/task11/` (scratch, outside the repository); the per-task
development logs are under `/tmp/opencode/task1/` … `/tmp/opencode/task10/`.

This evidence file, the re-recorded `docs/verification/2026-12-08/` files, and
the `docs/BUILD.md` / `docs/DECISIONS.md` corrections were written **after** the
gate run and committed as a separate bookkeeping commit. The certified tree is
`c17740b`, not the commit that carries this record.

No conversion, decode, metadata, IPC, settings-JSON-schema, user-facing copy, or
settings-file-format behavior changed in this feature. The alpha licence
position and its written acceptance are untouched: F01–F03 remain accepted in
writing for this internal alpha and open for any public release, exactly as
`D30`, `THIRD-PARTY-NOTICES.md` §7, and the source review record them.

## Findings

| ID | Change | Proof |
|---|---|---|
| S1 | Root-side evidence, root-owned trace, host provenance check | Forgery and truncation controls exit non-zero; injected control still detected |
| S2 | AF_UNIX/AF_NETLINK allowlist, io_uring capture, vsock/io_uring fixtures | Old parser PASSed both fixtures; new parser FAILs both by name |
| S3 | Directive parse in `check.sh`; config test in `ci.sh package` | Package gate fails before the build on a loopback origin mutation |
| S4 | `cargo metadata` graph, every dependency section, `syn` module walk | 99 tripwire tests; planted egress sources fail closed by name |
| S5 | Handle-bounded settings read, non-regular/symlink refusal | `/dev/zero` symlink OOM, stalled FIFO timeout, symlink accepted before; all rejected after |
| C1 | Content-keyed build image, toolchain assertion | `pins.env` edit changes the tag; stale-tag image exits 51 |
| C2 | Tracer exit and per-process completeness asserted | Killed tracer passed before, exit 48 after; truncation control exits 48 |
| C3 | Review-time wording in §4/§6, drift test | Drift test FAILs on the old sentence, passes on the new notice |
| C4 | Fence extractor matches indented/unclosed fences | `indented-fence` and `unterminated-fence` selftest cases fail by rule |
| D1 | Hash-verified `rustup-init`, pinned apt set, WebKitGTK pin | Corrupt hash fails the image build; 24 named apt versions match |

### S1 — the network witness is separated from the audited process

**Files.** `scripts/appimage/clean-run.sh`.

**Change.** The container entrypoint runs as root, starts the app as uid 1000
through `setpriv --reuid=1000 --regid=1000 --clear-groups`, and traces from the
root side into `/run/hic-evidence` (mode 0700, root-owned). The container's
self-report is streamed to the host over stdout inside a nonce-tagged block
(`HIC-EVIDENCE-BEGIN`/`END`) instead of a `$HOME/result.txt` the app can
rewrite. The host checks the run nonce, the root entrypoint uid, the evidence
directory owner/mode, the trace owner/mode, and a manifest of every trace file
(name, size, SHA-256) before it audits anything. The `chmod 0777` work-directory
widening is gone; `grep -c 'chmod 0777' scripts/appimage/clean-run.sh` prints
`0`.

**Negative control.** `HIC_FORGERY_CONTROL=1` replaces the copied trace set with
the committed clean trace after the container exits. A provenance-verified run
must exit non-zero.

**Red → green.** The pre-fix run accepted the forgery and printed `clean-run:
PASS` (log `/tmp/opencode/task1/red-prefix.log`: the work directory was
`/work`-writable, `strace` wrote `/work/hic-network.trace`, and the host audited
a uid-1000 file). After the fix the same control is refused:

```
clean-run: refusing the trace: its SHA-256 on the host (c704a8ee…) does not match the root-side hash the container reported (b7dfec0b…); the evidence cannot be attributed to this run
```

The clean run still converts three fixtures and records
`evidence: /run/hic-evidence (root-owned mode 700; uid 1000 cannot write it:
blocked)`, `trace set: … every file terminated; owner 0:0 mode 600`, and a
manifest that matches the root-side report.

**Divergence.** The retained evidence is now a directory of per-process
`hic-network.trace.<pid>` files (also needed by C2), not one flat file. The
committed `NETWORK-trace.txt` is a deterministic concatenation of that set.

### S2 — the parser is an allowlist and the capture sees io_uring

**Files.** `scripts/appimage/network-audit.sh`,
`scripts/appimage/clean-run.sh`, `scripts/appimage/tests/trace-io-uring.txt`,
`scripts/appimage/tests/trace-vsock.txt`.

**Change.** Every `socket()`/`socketpair()` first argument and every
`sa_family=` value — symbol, hex, decimal, `0x2e /* AF_??? */`, or empty — must
be exactly `AF_UNIX` or `AF_NETLINK`; anything else fails and is named.
`io_uring_setup`/`io_uring_enter` fail the run because the operation submitted
to the ring cannot be verified from the trace. The capture filter is
`-e trace=network,execve,io_uring_setup,io_uring_enter`.

**Proof.** The pre-fix parser (kept at
`/tmp/opencode/verify2b/old/network-audit.sh`) PASSes both new fixtures:

```
$ bash old/network-audit.sh tests/trace-io-uring.txt
network audit: PASS (af_inet=0 af_inet6=0 af_unix=3 af_netlink=2 execve=4 webkit_helpers=2 lines=12)
$ bash old/network-audit.sh tests/trace-vsock.txt
network audit: PASS (af_inet=0 af_inet6=0 af_unix=3 af_netlink=0 execve=4 webkit_helpers=2 lines=10)
```

The committed parser FAILs both, naming the offender:

```
network audit: FAIL — 3 io_uring ring submission record(s) (io_uring_setup/io_uring_enter); the operation submitted to the ring cannot be verified from the trace, so no socket/sockaddr family can be ruled out
network audit: FAIL — 2 socket/sockaddr record(s) name a family outside the allowlist (AF_UNIX, AF_NETLINK); got: AF_VSOCK
```

`trace-clean.txt` still passes. `network-audit.sh --selftest` runs 30 cases and
prints `selftest: PASS`, including `trace-io-uring.txt expect=io_uring`,
`trace-vsock.txt expect=af_vsock`, and synthetic `AF_INET`, `AF_INET6`, `AF_PACKET`, `AF_VSOCK`,
`AF_XDP`, `AF_TIPC`, `AF_BLUETOOTH`, unknown-family, and io_uring records.

**Divergence.** The io_uring gap is closed by failing closed, not by decoding
ring submissions. That is recorded as the limitation, not a claim to see inside
the ring.

### S3 — the CSP check parses directives and the package gate runs the config test

**Files.** `scripts/appimage/check.sh`, `scripts/ci.sh`.

**Change.** `check_csp` splits the production policy on `;` and each directive
on whitespace, then rejects any source naming `localhost`, `127.0.0.1`, `::1`,
`ws:`, `wss:`, `*`, `'unsafe-eval'`, `data:` outside `img-src`, or any scheme in
`connect-src` other than the one allowed `http://ipc.localhost`. A repeated
directive is a violation. `ci.sh package` runs
`cargo test --locked --lib production_csp` before `build.sh`, so a bad policy
fails in seconds rather than after a container build.

**Red → green.** The pre-fix `case` patterns matched only the literal
`localhost:1420` and the substring `ws:`, so `wss://localhost:5000`,
`http://localhost:9999`, `http://127.0.0.1:*`, and `http://[::1]:*` passed, and
`package()` ran no Rust test. The mutation proof is the package gate itself with
`http://127.0.0.1:8080` added to `connect-src` (log
`/tmp/opencode/task4/package-red.log`): exit non-zero **before** the build, with
three of six config tests failing, including

```
the shipped csp names a development or network origin:
connect-src allows the loopback address `http://127.0.0.1:8080`
```

`check.sh --selftest` now rejects each banned shape and names it:
`http://127.0.0.1:8080`, `http://[::1]:9090`, `wss://localhost:5000`,
`wss://relay.example.test:5000`, `https://cdn.example.test`, `*`,
`'unsafe-eval'`, `data:` outside `img-src`, a repeated `connect-src`, and a
`connect-src` split across lines.

### S4 — the static tripwire reads the real graph and the real sources

**Files.** `src-tauri/src/network_posture.rs`.

**Change.** The module resolves dependencies with
`cargo metadata --locked --format-version 1` and matches resolved package names,
including `package = "..."` renames and workspace inheritance; it inspects every
dependencies-suffixed section, including `[target.<cfg>.dependencies]` and
in-table target forms, and fails closed on an unknown one. It walks Rust sources
from the resolved package targets with `syn`, following `mod`, `#[path]`,
`include!`, aliases and re-exports, scans `src-tauri/build.rs`, and exempts only
its own file by `file!()` — not every file with that name. Frontend shapes add
`fetch (`, `new window.WebSocket(...)`, and aliased fetch.

**Mutation tests.** Each of these constructs the mutation in the test and
requires a failure naming the offender:
`a_renamed_http_dependency_is_rejected_by_package_name`,
`a_renamed_resolved_dependency_is_rejected_by_package_name`,
`a_target_section_http_dependency_is_rejected`,
`a_target_scoped_sub_table_dependency_is_rejected`,
`a_target_inline_dependencies_table_is_rejected`,
`a_tauri_http_plugin_is_rejected`, `a_tauri_updater_plugin_is_rejected`,
`a_path_module_in_a_sibling_directory_is_scanned_by_the_whole_tree`,
`an_include_outside_the_source_directory_is_followed`,
`a_window_websocket_is_rejected`, `a_fetch_call_with_a_space_is_rejected`,
`an_aliased_fetch_is_rejected`, and
`only_this_module_file_is_exempt_not_every_file_of_that_name`.

**Red → green.** The pre-fix module matched manifest *keys* and source *lines*;
it inspected only a section literally named `dependencies`, exempted any file
named `network_posture.rs`, and walked only `.rs`/`.ts`/`.tsx` under two
directories. The review reproduced each bypass against it, and the pre-fix
module (saved at `/tmp/opencode/task5/network_posture.orig.rs`) carries **10**
tests with no rename, target-section, `#[path]`, or WebSocket case. The committed
suite has **99** `network_posture` tests; all pass, and the committed tree scans
clean.

**Fail-closed controls.** Planted payloads during development made
`the_committed_tree_scans_clean` fail by name, e.g.
`data/outer/deep.rs:1: network primitive `std::net::`` (case
`/tmp/opencode/case_B_inline_path_conditional.log`), and unparsable sources,
symlinked files, and targets outside the tree fail closed
(`out-unparsable.txt`, `out-symlink_file.txt`).

**Divergence.** The scanner is still a static tripwire: it does not evaluate
macro expansion or computed include paths, and it does not scan test, bench, or
example sources. Those are recorded limitations; the runtime audit remains
authoritative.

### S5 — the settings read is bounded from the opened handle

**Files.** `src-tauri/src/settings.rs`.

**Change.** `read_settings` opens the file, checks the handle's own metadata for
a regular file, rejects a symlink at the settings path, and reads through
`take(MAX_SETTINGS_BYTES + 1)`, rejecting over-cap bodies with `InvalidData`.
`NotFound` still returns `Ok(None)`. `write_settings` and the JSON contract are
untouched.

**Red → green.** Three new tests fail against the pre-fix
metadata-then-`read_to_string` code and pass after it:

```
read_rejects_a_symlink_to_a_character_device  → left: OutOfMemory / right: InvalidData
read_rejects_a_fifo_with_a_stalled_writer     → "read_settings did not return; the read is unbounded: Timeout"
read_rejects_a_symlink_even_to_a_regular_file → accepted Some("{\"format\":\"jpeg\"}")
```

After the fix the focused settings run reports **17 passed** and the full suite
is green. The at-cap and over-cap tests still pass.

**Divergence.** The FIFO test uses a timeout so it cannot hang; a writerless
FIFO can still block at `open` before the bounded read is reached, and a
post-open unlink can return `Ok(None)`. Both are recorded as residual
limitations, not solved.

### C1 — the build image is content-keyed and the toolchain is asserted

**Files.** `scripts/appimage/build.sh`.

**Change.** The tag is
`heic-appimage-build:<first 12 hex of sha256(base digest + Dockerfile + pins.env)>`,
replacing `<first 12 hex of the base digest>`. Every run compares the
container's rustc, Node, and WebKitGTK versions to `pins.env` and exits `51`
with `appimage: toolchain-mismatch` on a mismatch.

**Red → green.** The pre-fix derivation produced the same tag after editing
`RUST_VERSION`, so a stale image was reused (`/tmp/opencode/task7/red-tag.txt`:
`RUST_VERSION=1.100.0 ... -> heic-appimage-build:168a88cc61bd`, and no
version comparison in `build.sh`). After the fix, the same edit produces a new
tag (`heic-appimage-build:cfe964b00e94`) and a stale image retagged under it is
rejected by the assertion:

```
appimage: toolchain-mismatch: rustc is 1.100.1, but pins.env pins 1.100.0
exit=51
```

**Divergence.** None. WebKitGTK is asserted too because D1 added
`WEBKIT2GTK_VERSION`; before that the module recorded it without a pin.

### C2 — a tracer exit or truncated capture cannot certify

**Files.** `scripts/appimage/clean-run.sh`.

**Change.** The run requires `strace_stop=exited`; every per-process trace file
must end with strace's termination marker; the tracer's waited status must equal
the launch process's recorded exit; `app_status` must be `0`; and the host
re-checks the copied set's manifest, line count, and bytes against the root-side
report. `HIC_TRUNCATE_CONTROL=1` drops the app trace's final record after the
provenance check.

**Red → green.** The pre-fix code captured `app_status` but never compared it.
A SIGKILLed tracer still printed `clean-run: PASS` with `app_status=137`
(`/tmp/opencode/task3/red-killed-tracer.log`). After the fix the same run exits
non-zero:

```
clean: refusing to certify: 47 of 85 per-process trace files end without a strace termination marker: …
```

and the truncation control exits 48 with
`clean-run: trace-truncated: 1 of 155 per-process trace files end without an
exit marker`. The clean run reports `app_status 0`, every file terminated, and
the manifest matching the root-side report.

**Divergence.** The AppImage runtime reports its signal-terminated child as 127
(`EXIT_EXECERROR`), so the tracer status is checked against the launch
process's own recorded exit rather than required to be zero; a status the
completed trace does not explain fails the run.

### C3 — the shipped notice agrees about the vendored recipe

**Files.** `THIRD-PARTY-NOTICES.md`, `src-tauri/src/source_review.rs`.

**Change.** §4's present-tense "does not carry that patch or the archive's build
recipe" became an explicit review-time position, followed by the current state:
the upstream recipe is vendored at
`src-tauri/vendor/heif-bundles/recipe/`, it does not reproduce the committed
archive because no vcpkg baseline is recorded, and the library sources still do
not travel. §6 uses the same wording instead of calling the recipe missing. The
new drift test `notice_does_not_claim_the_vendored_recipe_is_absent` refuses a
present-tense claim that the recipe is absent.

**Red → green.** Re-inserting the old sentence makes the test exit 101 naming
three offending sentences (`/tmp/opencode/task8/red-old-wording.txt`); the
committed notice passes all 14 `source_review` tests
(`/tmp/opencode/task8/green-final-source-review.txt`). The acceptance's scope,
gap, exit condition, acceptor, and date are unchanged.

**Divergence.** The drift test is sentence-scoped: it catches the specific
present-tense absence claim but cannot judge a wrong-direction or
archive-reproducibility claim elsewhere in the prose.

### C4 — every fenced shell block is checked or the page is rejected

**Files.** `scripts/verify-one-pager.sh`.

**Change.** The extractor matches a fence indented up to three spaces, tracks the
open fence, fails an unclosed shell fence at EOF naming its opening line, treats
`sh`, `bash`, `shell`, `zsh`, `dash`, and `ksh` as shell, and asserts the number
of shell fences equals the number of blocks passed to `bash -n`.

**Red → green.** On the pre-fix extractor, a copy with a bad command indented by
one space and a copy with an unclosed `sh` fence both exited 0 and printed
`4 shell blocks` (the review's reproductions are kept at
`/tmp/opencode/task9/indented.md` and `unterminated.md`). After the fix
`verify-one-pager.sh --selftest` prints 17 cases including

```
selftest: indented-fence expect=fail(rule=fence indent) observed=fail(rule=fence indent)
selftest: unterminated-fence expect=fail(rule=unterminated fence) observed=fail(rule=unterminated fence)
```

and the real `IT-ONE-PAGER.md` still passes with four shell blocks.

**Divergence.** Tilde, blockquote, and console fences are outside the one-pager's
`sh` contract and are not extracted.

### D1 — the Rust installer is verified and the apt set is pinned

**Files.** `scripts/appimage/Dockerfile`, `scripts/appimage/pins.env`.

**Change.** `rustup-init` `1.29.3` is downloaded to a file and checked against
`RUSTUP_INIT_SHA256` before it runs; no `curl`-to-`sh`. The apt install list
pins 24 named components by `name=version` (WebKitGTK, GTK, libsoup, libclang,
build-essential/gcc, pkg-config, libssl, curl, ca-certificates, file, xz-utils,
git). `WEBKIT2GTK_VERSION=2.52.6` is pinned and asserted by `build.sh`.

**Red → green.** The pre-fix Dockerfile piped `https://sh.rustup.rs` to `sh`
with no hash and installed apt packages by name only
(`/tmp/opencode/task10/red.txt`). Corrupting the committed rustup hash makes the
image build fail at the verification step:

```
#8 1.076 /tmp/rustup-init: FAILED
#8 1.076 sha256sum: WARNING: 1 computed checksum did NOT match
```

The committed pins build the image, and `dpkg-query` output matches all 24
pinned versions (`/tmp/opencode/task10/version-match.txt`:
`MATCH: all 24 pinned packages match the image`), with
`actual=2.52.6 pin=2.52.6` for WebKitGTK. The content-keyed tag after this
change is `heic-appimage-build:497da38a7313`.

**Divergence.** The linuxdeploy tools Tauri's bundler downloads are
bundler-scoped and remain unpinned; this record keeps their hashes. Apt pins
cover the named components, not the full transitive closure.

## Certification

The certified tree is `c17740b1f78b34e879eaf20e8dbe410c74f0021c`, with
`git status --porcelain` empty before the gate run. The rebuilt artifact:

| Field | Value |
|---|---|
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| SHA-256 | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |
| Size | `84,957,688` bytes (81.0 MiB) |
| Build image | `heic-appimage-build:497da38a7313` — content key `497da38a731348b36901ebc7b467549c295623cca0067ce76d578b688b8560e8`, id `sha256:7d9db171eb08804ada28b1b604db2eaca673b51b27f80248647548dbec544978` |
| Clean image | `heic-appimage-clean:f49defd4eae3` — id `sha256:0b43a77363b00453de0694b6c672ca339051386696952c746876c55bba160975` |
| Toolchain | rustc/cargo `1.100.1`, Node `v22.23.5` / npm `10.9.9`, WebKitGTK `2.52.6`, libclang-18 |
| Sidecar | `<artifact>.sha256`, re-verified: `OK` |

### Gates

| Gate | Command | Exit | Summary |
|---|---|---|---|
| Trust | `scripts/ci.sh trust` | 0 | 4 archives, 9 libraries, `heif-rs` 26.10.3; one-pager 8 sections / 4 shell blocks |
| Frontend | `scripts/ci.sh frontend` | 0 | 6 files, **157 tests passed**, 35 modules built |
| Rust | `scripts/ci.sh rust` | 0 | `fmt` clean; **406 tests, 401 passed, 0 failed, 5 ignored** (294.59 s) |
| Offline | `CI_OFFLINE_DIR=/home/darticus/.cache/heic-offline-task11 scripts/ci.sh offline` | 0 | `unshare -rn`, clone of `c17740b`, `CARGO_NET_OFFLINE=true`, 401 passed |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-task11 scripts/ci.sh package` | 0 | pre-build CSP test, build from `HEAD`, artifact checks, clean run, selftest, injected control |

Package spoke for the artifact: `check: PASS`, `licences: 8 files, 372 rust + 5
npm`, `one-pager: present, byte-identical to HEAD`, `csp: production x2, dev x1
embedded, no dev origins`, `glibc: 176 ELFs … GLIBC_2.39`.

One operator note for the transcript: the first offline invocation exited
immediately because `CI_OFFLINE_DIR` did not exist; the directory was created and
the gate re-ran to the PASS recorded here (duration 359 s). A `docs/BUILD.md`
edit was made between the Rust and offline gates and reverted before the offline
and package runs, so both ran on the clean tree; the package gate refuses a dirty
tree independently. The final tree is clean.

### Fresh trace and controls

The committed trace was captured by a separate clean-run of the new artifact
with `HIC_TRACE_COPY`:

| Field | Value |
|---|---|
| Per-process trace files | **155** |
| Set bytes / lines | `557,306` / `3,323` |
| Root-side manifest SHA-256 | `a011b1b6071200f67895226456da82a9a3677c8d747320e365f742c0ba64e54e` (matches host) |
| Committed `NETWORK-trace.txt` | `3,478` lines, SHA-256 `b326c290ac40128564a9a3ff55f8a9add01fbed50ecbedd260f0c81975277b06` |
| Audit on committed file | `PASS (af_inet=0 af_inet6=0 af_unix=58 af_netlink=10 execve=103 webkit_helpers=2 lines=3478 io_uring=0)` |

Negative controls re-run on the same artifact:

| Control | Exit | Observed |
|---|---|---|
| `clean-run.sh --inject-network` | 1 | `network audit: FAIL — 26 … got: AF_INET`; names the `1.1.1.1:443` connect after `outputs: 3` |
| `HIC_FORGERY_CONTROL=1` | 1 | host manifest `07ec1b09…` ≠ root-side `2ce74684…`; evidence refused |
| `HIC_TRUNCATE_CONTROL=1` | 48 | 1 of 154 trace files lacks a termination marker |
| `network-audit.sh --selftest` | 0 | 30 cases, including io_uring and AF_VSOCK failures |
| `check.sh --selftest` | 0 | notice mutations, CSP counts, eleven directive mutations |
| `verify-one-pager.sh --selftest` | 0 | 17 cases, including indented and unterminated fences |

### Re-recorded and corrected paths

- `docs/verification/2026-12-08/NETWORK.md` — new artifact/capture, gate
  summaries, injected and provenance controls.
- `docs/verification/2026-12-08/NETWORK-trace.txt` — combined per-process set
  (155 files, name-sorted, header-prefixed, untruncated).
- `docs/verification/2026-12-08/APPIMAGE.md` — new artifact SHA/size, gates,
  content-keyed build image and pinned toolchain.
- `docs/verification/2026-12-08/CSP.md` — new artifact SHA and the directive
  parse/selftest output.
- `docs/verification/2026-12-08/LICENSES.md` — new artifact SHA, current
  packaged hash pairs, and the changed notice hash; the 2026-12-08 mutation
  controls are retained and labelled.
- `docs/verification/2026-12-08/ONE-PAGER.md` — a re-recorded artifact section;
  the page and its bundled bytes are unchanged.
- `docs/verification/2026-12-08/LICENCE-POSITION.md` — new artifact SHA, gates,
  artifact check, and packaged notice pair; decision and red→green records
  retained.
- `docs/verification/2026-12-10/HARDENING.md` — this file.
- `docs/BUILD.md`, `docs/DECISIONS.md` — doc-consistency fix outside the
  original file list: the old digest-only tag language and "Dockerfile edit
  changes nothing" / "apt floats within 24.04" statements described the pre-C1
  and pre-D1 behavior. They now describe the content-keyed tag, the toolchain
  assertion, the verified `rustup-init`, and the pinned apt set. The clean-image
  tag reference was corrected to `f49defd4eae3` at the same time.

### Test counts, before and after

| Suite | Feature start | Now |
|---|---|---|
| Rust | 291 tests (286 passed, 5 ignored) | **406 tests (401 passed, 5 ignored)** |
| Frontend | 153 tests / 6 files | **157 tests / 6 files** |
| `network_posture` | 10 tests | **99 tests** |

The Rust suite grew from 291 to 406 tests; the largest block is the hardened
`network_posture` suite (10 to 99 executed tests). The frontend grew from 153 to
157 tests. No test was removed or weakened.

### Unchanged

No conversion, decode, metadata, IPC, settings-JSON-schema, user-facing copy, or
settings-file-format behavior changed. The S5 change bounds how the settings
read allocates; `Ok(None)` on a missing file and `InvalidData` on a bad body are
unchanged, and `write_settings` is untouched. The alpha licence position and its
written acceptance are untouched: F01–F03 remain accepted in writing for this
internal alpha and open for any public release, as `D30`, §7 of the notices, and
the source review record.

### Residual and limitations

- A writerless FIFO can still block at `open` before the bounded read is
  reached; a post-open unlink can return `Ok(None)`.
- The notice drift test is sentence-scoped; it catches the old present-tense
  absence claim but not a wrong-direction or archive-reproducibility claim
  elsewhere in the prose.
- The static tripwire does not evaluate macro expansion or computed include
  paths, and does not scan test, bench, or example sources.
- Tilde, blockquote, and console fences are outside the one-pager's `sh`
  contract.
- `linuxdeploy` and its plugins are bundler-scope inputs Tauri downloads; they
  are recorded by SHA-256, not pinned.
- The apt pins cover the named components, not the full transitive closure.
- `docs/BUILD.md` and `docs/DECISIONS.md` required the doc-consistency fix
  recorded above.

