# Production webview policy — re-recorded 2026-12-10 (feature 09, Task 11)

Recorded run of stage 04's split content-security policy on the hardened
artifact: the five gates, the two policies as committed, the six config tests,
the two selftest cases plus the directive-parse mutations, the standalone
`--csp` pair, the artifact's embedded counts, and the clean-box conversion under
the tightened policy with feature 03's network audit. This record supersedes the
2026-12-08 entry in this directory; it lives here because
`docs/verification/2026-12-08/` is stage 04's evidence set. Every command below
ran in `/home/darticus/Code/work/image-converter` against a clean tree at the
certified `HEAD` `c17740b1f78b34e879eaf20e8dbe410c74f0021c` on `main`;
`git status --porcelain` was empty before the first gate, and the package gate
independently refuses a dirty tree. Raw output was captured to `/tmp/opencode/task11/` (scratch,
outside the repository); every value below is from that output. The evidence
file was written **after** the runs and committed as a separate bookkeeping
commit, so the certified tree is `c17740b`, not the commit that carries this
record.

No runtime code, UI, IPC payload, settings, metadata, or capability changed. The
policy strings are unchanged from feature 05; the hardening feature replaced
`check.sh`'s substring cases with a directive parse and made `ci.sh package`
run the config test before the build. Capabilities stay `core:default`,
`dialog:default`, `opener:default`.

## Gates

| Gate | Command | Result |
|---|---|---|
| Trust | `scripts/ci.sh trust` | **PASS** (exit 0) — 4 committed archives, 9 extracted libraries, `heif-rs` 26.10.3 from `vendor/heif-rs`; one-pager 8 sections / 4 shell blocks |
| Frontend | `scripts/ci.sh frontend` | **PASS** (exit 0) — Vitest 6 files / **157 tests passed**; `✓ built in 149ms` |
| Rust | `scripts/ci.sh rust` | **PASS** (exit 0) — `cargo fmt --check` clean; **406 tests, 401 passed, 0 failed, 5 ignored**, 294.59 s; the six `production_csp` tests are among the passes |
| Selftest | `scripts/appimage/check.sh --selftest` | **PASS** (exit 0) — both CSP count cases, eleven directive-parse mutations, the notice and glibc cases |
| Package | `CI_PACKAGE_DIR=/home/darticus/.cache/heic-package-task11 scripts/ci.sh package` | **PASS** (exit 0) — production-CSP config test before the build, build from `HEAD` in `heic-appimage-build:497da38a7313`, artifact checks, clean run, parser selftest, injected control |

`ci.sh package` exported `HEAD` with `git archive` and built inside the
content-keyed image. The commands are the feature spec's own; none was altered.

## Verbatim gate summaries

Trust:

```
heif-artifacts: verified 4 committed archives, 9 extracted libraries
trust gate: heif-rs 26.10.3 locked from vendor/heif-rs (path package)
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

## Policies as committed

From `src-tauri/tauri.conf.json` at the certified `HEAD`:

```
"csp": "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ipc: http://ipc.localhost",
"devCsp": "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ipc: http://ipc.localhost ws://localhost:1420 http://localhost:1420"
```

| Directive | Production (`csp`) | Development (`devCsp`) |
|---|---|---|
| `default-src` | `'self'` | `'self'` |
| `img-src` | `'self'`, `data:` | `'self'`, `data:` |
| `style-src` | `'self'`, `'unsafe-inline'` | `'self'`, `'unsafe-inline'` |
| `script-src` | `'self'` | `'self'` |
| `connect-src` | `'self'`, `ipc:`, `http://ipc.localhost` | the same plus `ws://localhost:1420`, `http://localhost:1420` |

The production string is 139 bytes and the dev string 181; the dev policy is the
production text followed by a space and the two Vite origins. That prefix
relation is what the artifact count relies on. D29 records the split and the two
unchanged allowances (`'unsafe-inline'` styles for the two React width styles,
`data:` images for `load_thumbnail`).

## Config test

`src-tauri/src/production_csp.rs`, registered as
`#[cfg(test)] mod production_csp;`. It reads `tauri.conf.json` from
`env!("CARGO_MANIFEST_DIR")`, parses it with `serde_json`, and asserts:

| Test | What it proves |
|---|---|
| `the_shipped_policy_is_exactly_the_five_directives` | The production map is exactly the five directives above, so any added, dropped, or reordered source fails and needs a decision. |
| `the_shipped_policy_names_no_development_or_network_origin` | No source names `localhost`, `127.0.0.1`, `::1`, a `ws:`/`wss:` origin, `*`, `'unsafe-eval'`, or a remote `http:`/`https:` source; `data:` is allowed only in `img-src` and `http://ipc.localhost` only in `connect-src`. |
| `the_development_policy_is_the_shipped_policy_plus_the_vite_origins` | `devCsp` has the same directive set, every source list equal except `connect-src`, which is the production list plus the two origins. |
| `the_development_policy_is_the_string_that_shipped_before_this_feature` | `devCsp` equals the pre-change literal byte for byte, so `tauri dev` keeps the policy it had. That Tauri selects it is a code-cited inference, not a test. |
| `asset_csp_injection_stays_enabled` | `dangerousDisableAssetCspModification` is absent or `false` and `pattern` is absent or `"brownfield"`, so Tauri still injects nonces and hashes. |
| `both_policies_are_plain_strings` | Either value as a JSON object fails, naming `tauri.conf.json`, because the artifact byte-match is only defined for a string. |

The package gate runs this test **before** `build.sh`; its transcript at the
certified `HEAD` (exit 0):

```
==> Production CSP config test (before the build)
running 6 tests
test production_csp::both_policies_are_plain_strings ... ok
test production_csp::asset_csp_injection_stays_enabled ... ok
test production_csp::the_development_policy_is_the_string_that_shipped_before_this_feature ... ok
test production_csp::the_shipped_policy_names_no_development_or_network_origin ... ok
test production_csp::the_shipped_policy_is_exactly_the_five_directives ... ok
test production_csp::the_development_policy_is_the_shipped_policy_plus_the_vite_origins ... ok

test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 400 filtered out; finished in 0.00s
```

The same six names appear as `... ok` in the Rust gate's full-suite output at
the same `HEAD`.

## Directive parse (hardening S3)

`check.sh` no longer matches two substrings. `csp_violations` splits the
production policy on `;`, each directive at its first space, and its sources on
whitespace; it prints a violation for any source naming `localhost`,
`127.0.0.1`, `::1`, `ws:`, `wss:`, `*`, `'unsafe-eval'`, a `data:` outside
`img-src`, or any scheme in `connect-src` other than `http://ipc.localhost`,
and for a repeated directive. `check_csp` refuses the artifact if the parse
returns anything.

`scripts/appimage/check.sh --selftest` mutates the shipped policy once per rule
and requires each mutation to fail by name (excerpt):

```
selftest: csp: rejected the dev-only policy as stale (production count 1, wanted 2)
selftest: csp: accepted the production-plus-dev file (production x2, dev x1)
selftest: csp: rejected connect-src http://127.0.0.1:8080, naming the loopback address `http://127.0.0.1:8080`
selftest: csp: rejected connect-src http://[::1]:9090, naming the loopback address `http://[::1]:9090`
selftest: csp: rejected connect-src wss://localhost:5000, naming the development host `wss://localhost:5000`
selftest: csp: rejected connect-src wss://relay.example.test:5000, naming the websocket origin `wss://relay.example.test:5000`
selftest: csp: rejected connect-src https://cdn.example.test, naming the network origin `https://cdn.example.test`
selftest: csp: rejected img-src *, naming the wildcard `*`
selftest: csp: rejected script-src 'unsafe-eval', naming 'unsafe-eval'
selftest: csp: rejected script-src data:, naming `data:` outside `img-src`
selftest: csp: rejected a repeated connect-src, naming repeats the `connect-src` directive
selftest: csp: rejected a connect-src split across lines, naming the loopback address `http://127.0.0.1:8080`
selftest: PASS
```

The pre-fix cases matched only `localhost:1420` and `ws:`, so
`wss://localhost:5000`, `http://localhost:9999`, `http://127.0.0.1:*`, and
`http://[::1]:*` passed. The package-gate half of the fix is proven by
`/tmp/opencode/task4/package-red.log`: with `http://127.0.0.1:8080` added to
`connect-src`, `scripts/ci.sh package` exits non-zero **before** the build,
with three of six config tests failing and the policy named as the reason:

```
the shipped csp names a development or network origin:
connect-src allows the loopback address `http://127.0.0.1:8080`
```

## Scratch-branch failure (recorded 2026-12-08)

The config test's red state was also proven on a committed scratch branch at the
feature-05 tree. This sub-record is retained from 2026-12-08 and was not re-run
by Task 11.

| Field | Value |
|---|---|
| Base (`main`) | `fd923d8fefc9af7fdbc2345f34f9445cfa834197` |
| Scratch branch | `scratch-csp-regression` |
| Scratch commit | `a8dc563aff4c30a407e73d3d87052701fad081dc` — "scratch: restore the pre-split CSP" |
| Mutation | the two keys replaced by the old single `csp`, carrying the dev string |
| Command | `cd src-tauri && cargo test --locked production_csp` |
| Result | **exit 101** — `1 passed; 5 failed` |

The failing tests named the missing `devCsp`, the extra Vite origins in the
shipped policy, and the loopback source. The branch was deleted and the tree
returned clean.

## `--csp` pass and fail

`scripts/appimage/check.sh --csp <path>` runs only the embedded-policy
assertion, skips the artifact identity checks, and needs no AppImage. Two files
were written under `/tmp/opencode/task11/` from
`git show HEAD:src-tauri/tauri.conf.json`: the dev policy alone (181 bytes) and
the production policy directly followed by the dev policy (320 bytes). Both
runs are at the certified `HEAD`.

The dev-only file, exit **1**, naming the count:

```
$ scripts/appimage/check.sh --csp /tmp/opencode/task11/dev-only.bin
check: csp: production policy count in /tmp/opencode/task11/dev-only.bin is 1; wanted 2
```

The production-plus-dev file, exit **0**:

```
$ scripts/appimage/check.sh --csp /tmp/opencode/task11/prod-then-dev.bin
csp: production x2, dev x1 embedded, no dev origins
```

The count is a byte-substring count
(`LC_ALL=C grep -aoF -- "$needle" "$binary" | wc -l`), so it is
layout-independent. A stale artifact built before the split carries only the
old single policy, which is the dev string, so its production count is 1 — the
failure above. Both policies are read from `HEAD`, not the working tree, so the
check is tied to the certified tree. The function is `check_csp`; `csp_policy`
extracts each string from `HEAD`.

## Artifact

| Field | Value |
|---|---|
| Certified HEAD | `c17740b1f78b34e879eaf20e8dbe410c74f0021c` |
| Path | `src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage` |
| Size | `84,957,688` bytes (81.0 MiB) |
| SHA-256 (this run) | `565ddbcebaf08904e2325aca74e0bcae8e29b227e80a132600ec777bc11733b1` |
| Sidecar | `<artifact>.sha256`, verified with `sha256sum -c`: `OK` |
| `file` | `ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped` |
| AppImage runtime | `AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5` |

The artifact is built inside the pinned Ubuntu 24.04 image, not on this host.
Every count below names this SHA-256; a count from a different binary is not
evidence for this one.

## Artifact check

`scripts/appimage/check.sh <artifact>` (the package gate runs the same check),
exit 0:

```
selftest: csp: rejected the dev-only policy as stale (production count 1, wanted 2)
selftest: csp: accepted the production-plus-dev file (production x2, dev x1)
selftest: PASS
check: file: ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[sha1]=ef655b05ac26feebfd3bc24ec7ccb30389cefc33, stripped
check: needed: none
check: runtime: AppImage runtime version: https://github.com/AppImage/type2-runtime/commit/fedfad5
check: size: 84957688 bytes (81.0 MiB)
check: version: heic-image-converter-0.1.0-x86_64.AppImage contains 0.1.0
check: desktop: Name=HEIC Image Converter Terminal=false Categories=Utility; Exec=heic-image-converter Icon=heic-image-converter
check: icon: PNG at AppDir root
check: notices: usr/share/doc/heic-image-converter has 8 files; sha256sum -c licenses/SHA256SUMS passed
licences: 8 files, 372 rust + 5 npm
one-pager: present, byte-identical to HEAD
csp: production x2, dev x1 embedded, no dev origins
check: glibc: 176 ELFs inspected, ceiling GLIBC_2.39, largest GLIBC_2.39
check: PASS (artifact: /home/darticus/Code/work/image-converter/src-tauri/target/appimage/heic-image-converter-0.1.0-x86_64.AppImage)
```

`check_csp` extracts both policies from `HEAD` and counts them in
`<AppDir>/usr/bin/heic-image-converter`.

`production x2` means the production literal occurs twice in the main executable
and the dev literal once: the compiler emits both `SecurityConfig` fields, the
production literal contributes one occurrence, and the dev policy begins with
the production text so it contributes the second. `dev x1` means exactly one
copy of the development policy is embedded. The check also runs the directive
parse on the production literal before it prints.

## Clean-box run

The package gate's clean run used `--network none`, root entrypoint / uid 1000
app, and the pinned clean image, and converted the three fixtures:

```
outputs: 3
  photo.jpg 975 bytes ff-d8-ff
  rotated.jpg 1946 bytes ff-d8-ff
  mix-08-screenshot.jpg 40363 bytes ff-d8-ff
sources unchanged
alive: yes (after the output and source checks)
shutdown: SIGTERM, exited in 0.0s; app process 75 ended killed-SIGTERM (status 143)
network audit: PASS (af_inet=0 af_inet6=0 af_unix=58 af_netlink=10 execve=103 webkit_helpers=2 lines=3289 io_uring=0)
clean-run: PASS (network sealed: interface lo, probe unreachable; window "HEIC Image Converter" after 1.1s; 3 JPEGs in 2.3s; sources untouched; shutdown SIGTERM, exited in 0.0s; app_status 0; 153 root-owned trace files, every one terminated, manifest-verified, audited)
```

The window appeared after 1.1 s and the three conversions finished 2.3 s after
one ctrl+Return send. The audit is feature 03's: zero `AF_INET`/`AF_INET6`
socket or address records for the app and its two WebKit helpers, with `af_unix`
and `af_netlink` non-zero so the trace is not empty. All three outputs are valid
JPEGs (`ff-d8-ff`), and the sources were unchanged.

The injected control ran the same artifact with `LD_PRELOAD` opening an
`AF_INET` socket to `1.1.1.1:443`; it converted the same three fixtures, then
the audit failed and the script exited **1** after `outputs: 3`:

```
outputs: 3
  photo.jpg 975 bytes ff-d8-ff
  rotated.jpg 1946 bytes ff-d8-ff
  mix-08-screenshot.jpg 40363 bytes ff-d8-ff
...
network audit: FAIL — 26 socket/sockaddr record(s) name a family outside the allowlist (AF_UNIX, AF_NETLINK); got: AF_INET
trace: connect(4, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr("1.1.1.1")}, 16) = -1 ENETUNREACH (Network is unreachable)
injected network control: detected (exit 1)
```

The package gate printed `package gate: injected run exit 1 (expected non-zero,
after 3 outputs)`, `network control: the injected call was detected`, and
`package gate: PASS`. The parser selftest passed all 30 cases.

## What this run proves, and what it does not

- **Proves:** the five gates pass at `c17740b`; the artifact `565ddbce…`
  (84,957,688 bytes) embeds the production policy twice and the dev policy once,
  carries no dev origin in its shipped policy, and passes the notice, licence,
  one-pager, version, and glibc checks; the config test passes all six cases at
  `HEAD` and the package gate runs it before the build; a mutated policy naming
  `http://127.0.0.1:8080` fails the package gate before any build; the selftest
  rejects every banned shape by name and the standalone `--csp` pair fails the
  dev-only file with `is 1; wanted 2` and passes the two-policy file; and the
  clean-box run still finds the window, converts the three fixtures, leaves the
  sources unchanged, and reports the network audit `PASS` under the tightened
  policy.
- **Does not prove:** that the app received or honoured a CSP response header.
  The clean run shows the app works under the tightened policy — a blocked
  script or IPC source would leave a window without a working app and no
  conversion — but nothing in this record reads the header the webview received.
  It also does not show a `tauri dev` launch. That `tauri dev` selects `devCsp`
  is a code-cited inference from `tauri-codegen` `context.rs`
  (`if dev { dev_csp.or(csp) } else { csp }`, dev being
  `!cfg!(feature = "custom-protocol")`); the config test pins the string, not
  the selection.
- **Scope of the counts and the audit:** they speak only for this artifact
  SHA-256 at this `HEAD`. A count or trace from another artifact is not evidence
  for this one.
- **The two allowances are unchanged.** `style-src 'unsafe-inline'` and
  `img-src data:` were in the shipped policy before feature 05 and still are;
  both are documented in D29 and `docs/ARCHITECTURE.md`.
- **No jsdom test observes CSP.** jsdom does not enforce it, so a frontend test
  would assert nothing about the real policy. The config test and the artifact
  byte-count/parse are the checks; the clean run is the behavioral evidence for
  the directives that can break the app's function (`script-src`, `connect-src`
  IPC), not for the static ones that did not change.
