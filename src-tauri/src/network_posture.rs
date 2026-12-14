//! A static tripwire for network primitives in the shipped tree.
//!
//! Boundary, stated exactly:
//!
//! - Dependencies: `cargo metadata --locked` is resolved and the root package's
//!   **direct normal edges** are matched by resolved package name, so
//!   `client = { package = "reqwest" }` cannot hide behind its alias. The graph
//!   is deliberately not walked transitively: the baseline already links
//!   `tauri` → `reqwest` through the framework, so a transitive rule would
//!   either fail the committed tree or prove nothing. Separately, every
//!   dependency table of every **path package** the graph builds from this
//!   repository (the root crate and its vendored `[patch.crates-io]` crates,
//!   e.g. `src-tauri/vendor/heif-rs/Cargo.toml`) is parsed structurally and its
//!   normal tables scanned; a build-only table such as the vendored wrapper's
//!   `ureq` is a build-time fact and is accepted.
//! - Rust source: every Rust source under every compiled target's **package
//!   tree** is scanned, whether or not anything references it. The targets come
//!   from `cargo metadata`: the root crate and every path package whose
//!   `source` is null (the vendored `[patch.crates-io]` crates), taking each
//!   target whose kind is compiled (lib/bin/`custom-build`, including the
//!   crate-type-only kinds) and skipping test, bench and example targets so
//!   test-only code is not treated as shipped. For each compiled target the
//!   target's own `src_path` is read whatever its extension, and every `.rs`
//!   file under the target's package directory is read — not just the target's
//!   `src` subtree. Only immediate `target/`, `tests/`, `benches/`, `examples/`,
//!   `.git/` and `node_modules/` children of the package root are pruned; a
//!   directory with one of those names deeper in the tree is still scanned
//!   because it may be a shipped module. A nested directory is skipped only when
//!   it is the root of a path package reported by `cargo metadata` — that
//!   package's own targets cover it — so a stray `Cargo.toml` does not exempt a
//!   directory. Symlinked directories are followed, with a loop or walk error
//!   failing closed naming the path. Every file is parsed with `syn` and
//!   token-scanned as Rust, and files are deduplicated by canonical path.
//!
//!   A literal `include!` target is followed recursively, whatever its
//!   extension, from the directory of the file that names it, so a generated
//!   `.inc` outside the source directory is still read. `include!` is
//!   recognised by the last segment of its path, so `std::include!` and
//!   `::std::include!` are followed too, and a `use ...::include as alias;`
//!   binding marks `alias!` the same way. Alias resolution is global across the
//!   scan: every `use`/`pub use` binding found in any file contributes to one
//!   shared set, resolved to a fixpoint, so a re-export in one file marks the
//!   alias at a call site in another (including a name imported through a glob
//!   re-export). It is deliberately over-approximating and does not resolve
//!   module paths; the worst case is a user macro named like an alias whose
//!   literal argument is read and fails closed. `include!` is parsed as a
//!   comma-separated literal list, so an optional trailing comma is followed. A
//!   list that yields zero or several literals, or a string literal followed by
//!   tokens that are not a list, is malformed and fails closed rather than
//!   being skipped. A literal `include!` whose target does not exist, and a
//!   scanned file that cannot be read or parsed, fail the gate naming the file.
//!
//!   A literal `#[path = "…"]` on a file-backed `mod` is followed too, relative
//!   to the current module directory, whatever the target's extension and
//!   including a `path` nested in `cfg_attr`. Every cfg-selected candidate that
//!   exists is read. Inline modules advance the current directory
//!   (`<current>/name`), and a literal `#[path]` on one replaces it with
//!   `<current>/<candidate>`; nested inline modules compose. A direct,
//!   unconditional `#[path]` replaces the default location, while a candidate
//!   that came through `cfg_attr` also leaves the default location in force
//!   because a false predicate keeps rustc compiling it. If any conditional
//!   candidate exists, a missing default is not fatal (no artifact can ship on
//!   the cfg where the default is live); when no candidate exists, a missing
//!   default fails closed unless the declaration carries `#[cfg(…)]`. A missing
//!   literal `#[path]` target fails closed only when the declaration is not
//!   gated by `#[cfg]`/`#[cfg_attr]`. A plain `mod name;` declared in a file
//!   reached by `include!` or by a file `#[path]` target is resolved beside that
//!   file (`name.rs`, then `name/mod.rs`) and recursed, with a missing ungated
//!   module failing closed; a plain-module file reached that way uses the
//!   ordinary `foo.rs` → `foo/` or `mod.rs` rule for its own children. Ordinary
//!   `mod name;` in a file found by the package-tree or inline-directory walk is
//!   not resolved by name, because that walk already scans every `.rs` under the
//!   directory.
//!
//!   Because the scan is over the directory tree, reachability is irrelevant: a
//!   decoy layout, an unreferenced file, a raw identifier, a `#[path]`
//!   attribute placed outside `src/`, a `cfg_attr` predicate or a module the old
//!   resolver would have placed in the wrong directory cannot hide a file that
//!   is on disk under a compiled target's package tree, and a `#[path]` target
//!   outside the package is followed. The module itself is excluded by the path
//!   `file!()` reports, not by its name. Not covered: code produced by macro
//!   expansion (a `macro_rules!` body that emits `mod`/`include!`, or a
//!   build-script-written file), an `include!` whose argument is computed
//!   (`concat!`, `env!`, …) rather than a string literal, and test/bench/example
//!   sources, which are not shipped. Source the static parse cannot name is
//!   source this tripwire cannot certify. A package's build script is scanned
//!   the same way, with one documented exception: it may use an HTTP client its
//!   package declares under `[build-dependencies]`, which the manifest rule
//!   already accepts as a build-time fact. This tree declares `ureq` for the
//!   vendored codec download, so `ureq` is accepted in a declared build script
//!   and nowhere else; every other token is scanned in full.
//! - Frontend: the TypeScript sources under `src/` are scanned for fetch,
//!   WebSocket, XHR, beacon and EventSource shapes in a separate pass.
//!
//! It does not read `src/index.html`, CSS `url(…)` values, or FFI calls such as
//! `libc::socket` and `getaddrinfo` reached through a dependency. The runtime
//! audit over the packaged artifact is authoritative; this gate is a cheap
//! regression tripwire for the common case, not certification of the runtime
//! claim.
//!
//! The token rules are pure functions over `(path, text)` pairs and the
//! directory scan runs against a synthetic tree, so every rule is testable
//! without touching the real files. The dependency graph is checked as a pure
//! function over `cargo metadata` JSON, so a rename is testable without
//! resolving a mutant crate. The committed files are read through
//! `CARGO_MANIFEST_DIR`, the same way the other committed-file suites do it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use syn::ext::IdentExt;
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::Visit;
use toml::Value;
use walkdir::WalkDir;

/// The project manifest, whose dependency tables are the direct dependency set
/// that links into the shipped binary.
const MANIFEST: &str = "src-tauri/Cargo.toml";

/// The vendored HEIC wrapper's manifest, where `ureq` is a build-time fact.
const VENDOR_MANIFEST: &str = "src-tauri/vendor/heif-rs/Cargo.toml";

const RUST_TOKENS: [&str; 18] = [
    "std::net::",
    "tokio::net::",
    "TcpListener",
    "TcpStream",
    "UdpSocket",
    "reqwest",
    "ureq",
    "hyper::",
    "hyper_util::",
    "isahc",
    "attohttpc",
    "curl::",
    "surf::",
    "minreq",
    "socket2",
    "awc::",
    "tauri_plugin_http",
    "tauri_plugin_updater",
];

const FRONTEND_TOKENS: [&str; 14] = [
    "fetch(",
    "fetch (",
    "= fetch",
    "=fetch",
    "window.fetch",
    "globalThis.fetch",
    "self.fetch",
    "window[\"fetch\"]",
    "(fetch)",
    "XMLHttpRequest",
    "new WebSocket",
    "new window.WebSocket",
    "navigator.sendBeacon",
    "EventSource(",
];

/// Resolved package names that link an HTTP client or a Tauri HTTP surface into
/// the shipped binary, including the raw `http`/`h2`, WebSocket and TLS transport
/// crates a client could be assembled from. Matched against the graph's package
/// name, so a rename cannot hide the crate.
const DENIED_PACKAGES: [&str; 29] = [
    "reqwest",
    "ureq",
    "ureq-proto",
    "hyper",
    "hyper-util",
    "hyper-tls",
    "hyper-rustls",
    "isahc",
    "attohttpc",
    "curl",
    "curl-sys",
    "surf",
    "minreq",
    "awc",
    "http-client",
    "socket2",
    "h2",
    "http",
    "http-body",
    "http-body-util",
    "tungstenite",
    "tokio-tungstenite",
    "websocket",
    "async-tungstenite",
    "rustls",
    "tokio-rustls",
    "native-tls",
    "tauri-plugin-http",
    "tauri-plugin-updater",
];

/// The repository root, one level above `src-tauri`.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri must have a parent directory")
        .to_path_buf()
}

/// Reads a repo-relative file, panicking with the resolved path on failure so a
/// missing file is never reported as a mystery.
fn read_repo_file(relative: &str) -> String {
    let path = repo_root().join(relative);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("could not read {}: {err}", path.display()))
}

fn is_denied_package(name: &str) -> bool {
    DENIED_PACKAGES.contains(&name)
        || name.starts_with("tauri-plugin-http")
        || name.starts_with("tauri-plugin-updater")
}

/// Every line carrying a hit token, reported with its 1-based line number.
fn scan_tokens(path: &str, text: &str, tokens: &[&str]) -> Vec<String> {
    let mut violations = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for token in tokens {
            if line.contains(token) {
                violations.push(format!("{path}:{}: network primitive `{token}`", index + 1));
            }
        }
    }
    violations
}

/// The tripwire reads its own tokens, which are literals in this file, so the
/// module is excluded by the path `file!()` reports rather than by its name.
fn own_source_path() -> String {
    let absolute = Path::new(env!("CARGO_MANIFEST_DIR")).join(file!());
    absolute
        .strip_prefix(repo_root())
        .unwrap_or(&absolute)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Frontend token rules, routed by extension. Rust is not routed here: the walk
/// scans each file it reaches as Rust whatever the extension, so an
/// `#[path = "payload.inc"]` target cannot slip past an extension filter.
fn scan_tree(files: &[(&str, &str)]) -> Vec<String> {
    let mut violations = Vec::new();
    for (path, text) in files {
        if matches!(
            Path::new(path).extension().and_then(|ext| ext.to_str()),
            Some("ts" | "tsx")
        ) {
            violations.extend(scan_tokens(path, text, &FRONTEND_TOKENS));
        }
    }
    violations
}

/// The Rust token rules for one file the walk reached. The tripwire reads its
/// own tokens, so this module is excluded by the path `file!()` reports rather
/// than by its name.
fn scan_rust_source(path: &str, text: &str) -> Vec<String> {
    if path == own_source_path() {
        Vec::new()
    } else {
        scan_tokens(path, text, &RUST_TOKENS)
    }
}

/// A build script's own file, scanned like any Rust source except that it may
/// call the HTTP clients its package declares under `[build-dependencies]`. This
/// tree declares `ureq` only, for the vendored codec download, so that one token
/// is accepted here and nowhere else. Modules a build script declares are
/// reached separately and scanned in full.
fn scan_build_script_source(path: &str, text: &str) -> Vec<String> {
    if path == own_source_path() {
        return Vec::new();
    }
    let tokens: Vec<&str> = RUST_TOKENS
        .iter()
        .copied()
        .filter(|token| *token != "ureq")
        .collect();
    scan_tokens(path, text, &tokens)
}

// ---------------------------------------------------------------------------
// Manifests
// ---------------------------------------------------------------------------

const DEPENDENCY_KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// The section path of a dependency key, e.g. `target.cfg(unix).dependencies`.
fn section_label(location: &[String], key: &str) -> String {
    let mut parts = location.to_vec();
    parts.push(key.to_owned());
    parts.join(".")
}

/// The package a dependency entry resolves to: the `package` rename when one is
/// declared (either quote style — the TOML parser normalises it), otherwise the
/// key it was declared under.
fn entry_package(name: &str, spec: &Value) -> Result<String, String> {
    match spec {
        Value::String(_) => Ok(name.to_owned()),
        Value::Table(table) => Ok(table
            .get("package")
            .and_then(Value::as_str)
            .unwrap_or(name)
            .to_owned()),
        _ => Err(format!(
            "`{name}` is neither a version string nor a table; failing closed"
        )),
    }
}

/// The `[workspace.dependencies]` entries, keyed by the name a member inherits.
/// `None` means the workspace manifest could not be read, so an inherited entry
/// must fail closed rather than be skipped.
fn workspace_inherited(workspace: Option<&str>) -> Option<BTreeMap<String, String>> {
    let document: Value = toml::from_str(workspace?).ok()?;
    let table = document.get("workspace")?.get("dependencies")?.as_table()?;
    let mut inherited = BTreeMap::new();
    for (name, spec) in table {
        inherited.insert(name.clone(), entry_package(name, spec).ok()?);
    }
    Some(inherited)
}

/// Reads every dependency-bearing table structurally. The understood slots are
/// the root tables, `workspace.dependencies`, and `target.<cfg>` tables (whether
/// written as a header or an inline `dependencies = { … }`). A
/// `dependencies`-suffixed key anywhere else is a named failure rather than a
/// skip, because silence would mean those dependencies were never checked.
fn scan_manifest(path: &str, text: &str) -> Vec<String> {
    scan_manifest_with_workspace(path, text, None)
}

fn scan_manifest_with_workspace(path: &str, text: &str, workspace: Option<&str>) -> Vec<String> {
    let mut violations: BTreeSet<String> = BTreeSet::new();

    // `[dependencies]` cannot appear twice in valid TOML, but the duplicate is a
    // bypass the gate must name, so detect it before the parse rejects the file.
    let plain_headers = text
        .lines()
        .filter(|line| line.trim() == "[dependencies]")
        .count();
    if plain_headers > 1 {
        violations.insert(format!(
            "{path}: duplicate [dependencies] header ({plain_headers} tables); exactly one is allowed"
        ));
        return violations.into_iter().collect();
    }

    let document: Value = match toml::from_str(text) {
        Ok(document) => document,
        Err(err) => {
            violations.insert(format!(
                "{path}: could not parse the manifest as TOML ({err}); failing closed"
            ));
            return violations.into_iter().collect();
        }
    };
    let Some(root) = document.as_table() else {
        violations.insert(format!(
            "{path}: the manifest is not a table; failing closed"
        ));
        return violations.into_iter().collect();
    };

    let inherited = workspace_inherited(workspace);
    let mut saw_plain_dependencies = false;
    walk_manifest_table(
        path,
        root,
        &mut Vec::new(),
        inherited.as_ref(),
        &mut saw_plain_dependencies,
        &mut violations,
    );

    if !saw_plain_dependencies {
        violations.insert(format!(
            "{path}: no [dependencies] header; the direct dependency table is missing"
        ));
    }

    violations.into_iter().collect()
}

fn walk_manifest_table(
    path: &str,
    table: &toml::Table,
    location: &mut Vec<String>,
    inherited: Option<&BTreeMap<String, String>>,
    saw_plain_dependencies: &mut bool,
    violations: &mut BTreeSet<String>,
) {
    for (key, value) in table {
        let is_kind = DEPENDENCY_KINDS.contains(&key.as_str());
        let mentions_dependencies = key == "dependencies" || key.ends_with("dependencies");
        if is_kind || mentions_dependencies {
            let understood = match key.as_str() {
                "dependencies" => {
                    location.is_empty()
                        || (location.len() == 1 && location[0] == "workspace")
                        || (location.len() == 2 && location[0] == "target")
                }
                "dev-dependencies" | "build-dependencies" => {
                    location.is_empty() || (location.len() == 2 && location[0] == "target")
                }
                _ => false,
            };
            if !understood {
                violations.insert(format!(
                    "{path}: [{}] is a dependencies table the scanner does not understand; failing closed",
                    section_label(location, key)
                ));
                continue;
            }
            if location.is_empty() && key == "dependencies" {
                *saw_plain_dependencies = true;
            }
            let Some(entries) = value.as_table() else {
                violations.insert(format!(
                    "{path}: [{}] is a dependencies table that is not a table; failing closed",
                    section_label(location, key)
                ));
                continue;
            };
            scan_dependency_entries(
                path,
                location,
                key,
                entries,
                key == "dependencies",
                inherited,
                violations,
            );
            continue;
        }
        if let Some(child) = value.as_table() {
            location.push(key.clone());
            walk_manifest_table(
                path,
                child,
                location,
                inherited,
                saw_plain_dependencies,
                violations,
            );
            location.pop();
        }
    }
}

fn scan_dependency_entries(
    path: &str,
    location: &[String],
    kind: &str,
    entries: &toml::Table,
    normal: bool,
    inherited: Option<&BTreeMap<String, String>>,
    violations: &mut BTreeSet<String>,
) {
    let section = section_label(location, kind);
    for (name, spec) in entries {
        let package = match entry_package(name, spec) {
            Ok(package) => package,
            Err(err) => {
                violations.insert(format!("{path}: [{section}] {err}"));
                continue;
            }
        };

        let inherits_workspace = spec
            .as_table()
            .and_then(|table| table.get("workspace"))
            .and_then(Value::as_bool)
            == Some(true);
        if inherits_workspace {
            match inherited.and_then(|map| map.get(name)) {
                Some(package) if normal && is_denied_package(package) => {
                    violations.insert(format!(
                        "{path}: [{section}] `{name}` inherits HTTP-capable package `{package}` from the workspace manifest"
                    ));
                }
                Some(_) => {}
                None => {
                    violations.insert(format!(
                        "{path}: [{section}] `{name}` inherits from a workspace manifest that could not be resolved; failing closed"
                    ));
                }
            }
            continue;
        }

        if !normal || !is_denied_package(&package) {
            continue;
        }
        let entry = format!("{section}.{name}");
        if package == *name {
            violations.insert(format!(
                "{path}: [{section}] names HTTP-capable package `{package}` (entry [{entry}])"
            ));
        } else {
            violations.insert(format!(
                "{path}: [{section}] names `{name}` resolving to HTTP-capable package `{package}` (entry [{entry}])"
            ));
        }
    }
}

/// The nearest ancestor manifest declaring a `[workspace]`, if any.
fn workspace_manifest_text() -> Option<String> {
    let manifest = repo_root().join(MANIFEST);
    let start = manifest.parent()?.parent()?;
    for ancestor in start.ancestors() {
        let candidate = ancestor.join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        if toml::from_str::<Value>(&text)
            .ok()
            .and_then(|document| document.get("workspace").map(Value::is_table))
            == Some(true)
        {
            return Some(text);
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Resolved dependency graph
// ---------------------------------------------------------------------------

/// Matches the resolved package name behind every direct runtime dependency
/// edge of the root package, so `client = { package = "reqwest" }` is caught by
/// the crate it resolves to rather than the alias it was declared under.
fn scan_dependency_graph(path: &str, metadata_json: &str) -> Vec<String> {
    let document: serde_json::Value = match serde_json::from_str(metadata_json) {
        Ok(document) => document,
        Err(err) => {
            return vec![format!(
                "{path}: could not parse `cargo metadata` output: {err}; failing closed"
            )];
        }
    };

    let Some(root) = document
        .pointer("/resolve/root")
        .and_then(serde_json::Value::as_str)
    else {
        return vec![format!(
            "{path}: `cargo metadata` did not report a resolved root; failing closed"
        )];
    };
    let Some(nodes) = document
        .pointer("/resolve/nodes")
        .and_then(serde_json::Value::as_array)
    else {
        return vec![format!(
            "{path}: `cargo metadata` did not report resolved nodes; failing closed"
        )];
    };
    let Some(packages) = document
        .pointer("/packages")
        .and_then(serde_json::Value::as_array)
    else {
        return vec![format!(
            "{path}: `cargo metadata` did not report packages; failing closed"
        )];
    };

    let names: BTreeMap<&str, &str> = packages
        .iter()
        .filter_map(|package| Some((package.get("id")?.as_str()?, package.get("name")?.as_str()?)))
        .collect();

    let Some(root_node) = nodes
        .iter()
        .find(|node| node.get("id").and_then(serde_json::Value::as_str) == Some(root))
    else {
        return vec![format!(
            "{path}: `cargo metadata` did not report the root package's node; failing closed"
        )];
    };

    let mut violations = BTreeSet::new();
    let Some(deps) = root_node.get("deps").and_then(serde_json::Value::as_array) else {
        return vec![format!(
            "{path}: the root package's resolved dependencies are missing; failing closed"
        )];
    };
    for dep in deps {
        let runtime = dep
            .get("dep_kinds")
            .and_then(serde_json::Value::as_array)
            .map(|kinds| {
                kinds.is_empty()
                    || kinds
                        .iter()
                        .any(|kind| kind.get("kind").is_some_and(serde_json::Value::is_null))
            })
            .unwrap_or(true);
        if !runtime {
            continue;
        }
        let Some(package_id) = dep.get("pkg").and_then(serde_json::Value::as_str) else {
            violations.insert(format!(
                "{path}: a resolved dependency has no package id; failing closed"
            ));
            continue;
        };
        let Some(package) = names.get(package_id) else {
            violations.insert(format!(
                "{path}: resolved package `{package_id}` is not described; failing closed"
            ));
            continue;
        };
        if is_denied_package(package) {
            let alias = dep
                .get("name")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(package);
            if alias == *package {
                violations.insert(format!(
                    "{path}: resolved dependency `{package}` is HTTP-capable"
                ));
            } else {
                violations.insert(format!(
                    "{path}: resolved dependency `{package}` (declared as `{alias}`) is HTTP-capable"
                ));
            }
        }
    }

    violations.into_iter().collect()
}

/// Runs `cargo metadata --locked` against the project manifest. A failure to
/// run or resolve is a violation, never a skip: a graph that was not read is a
/// graph whose dependencies were never checked.
fn cargo_metadata_locked() -> Result<String, Vec<String>> {
    let manifest = repo_root().join(MANIFEST);
    let directory = manifest
        .parent()
        .expect("the manifest must have a parent directory");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let output = Command::new(&cargo)
        .arg("metadata")
        .arg("--locked")
        .arg("--format-version")
        .arg("1")
        .current_dir(directory)
        .output();

    match output {
        Err(err) => Err(vec![format!(
            "{MANIFEST}: could not run `{cargo} metadata --locked` ({err}); failing closed"
        )]),
        Ok(output) if !output.status.success() => Err(vec![format!(
            "{MANIFEST}: `{cargo} metadata --locked` failed; failing closed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )]),
        Ok(output) => Ok(String::from_utf8_lossy(&output.stdout).into_owned()),
    }
}

/// The manifest of every package the resolved graph builds from this repository
/// rather than from the registry (`source` is null): the root crate and its
/// `[patch.crates-io]` / vendored path crates. They are compiled from the
/// committed tree, so their dependency tables are scanned the same way as the
/// root manifest's.
fn path_package_manifests(metadata_json: &str) -> Result<Vec<String>, Vec<String>> {
    let document: serde_json::Value = match serde_json::from_str(metadata_json) {
        Ok(document) => document,
        Err(err) => {
            return Err(vec![format!(
                "{MANIFEST}: could not parse `cargo metadata` output: {err}; failing closed"
            )]);
        }
    };
    let Some(packages) = document
        .pointer("/packages")
        .and_then(serde_json::Value::as_array)
    else {
        return Err(vec![format!(
            "{MANIFEST}: `cargo metadata` did not report packages; failing closed"
        )]);
    };

    let root = repo_root();
    let canonical_root = root.canonicalize().unwrap_or(root);
    let mut manifests = BTreeSet::new();
    for package in packages {
        if package
            .get("source")
            .is_some_and(|source| !source.is_null())
        {
            continue;
        }
        let Some(manifest_path) = package
            .get("manifest_path")
            .and_then(serde_json::Value::as_str)
        else {
            return Err(vec![format!(
                "{MANIFEST}: a path package has no manifest path; failing closed"
            )]);
        };
        let path = Path::new(manifest_path);
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let relative = match canonical.strip_prefix(&canonical_root) {
            Ok(relative) => relative,
            Err(_) => {
                return Err(vec![format!(
                    "{manifest_path}: path package manifest is outside the repository; failing closed"
                )]);
            }
        };
        manifests.insert(relative.to_string_lossy().replace('\\', "/"));
    }

    if manifests.is_empty() {
        return Err(vec![format!(
            "{MANIFEST}: `cargo metadata` reported no path packages; failing closed"
        )]);
    }
    Ok(manifests.into_iter().collect())
}

/// A compiled target's source surface: the target's own source file (whatever
/// its extension) plus the package directory whose `.rs` files are scanned in
/// full. The package tree, not just the target's `src` directory, is scanned so
/// a `#[path]` module placed beside `src/` is still seen on disk.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ScanTarget {
    own_file: PathBuf,
    package_directory: PathBuf,
    build_script: bool,
}

/// Target kinds that are not shipped code. A target of one of these kinds is
/// skipped so test, bench and example sources are not scanned as product code.
const SKIPPED_TARGET_KINDS: [&str; 3] = ["test", "bench", "example"];

/// Immediate children of a package root that are pruned: the Cargo build
/// directory and installed dependencies (generated/third-party), and the
/// test/bench/example trees (not shipped). Only names at the package root are
/// pruned; a directory with one of these names deeper in the tree may be a
/// shipped module and is still scanned.
const PACKAGE_ROOT_PRUNED_DIRECTORIES: [&str; 6] = [
    "target",
    "tests",
    "benches",
    "examples",
    ".git",
    "node_modules",
];

fn target_is_compiled(target: &serde_json::Value) -> bool {
    target
        .get("kind")
        .and_then(serde_json::Value::as_array)
        .map(|kinds| {
            !kinds.iter().any(|kind| {
                kind.as_str()
                    .is_some_and(|kind| SKIPPED_TARGET_KINDS.contains(&kind))
            })
        })
        .unwrap_or(true)
}

fn target_is_build_script(target: &serde_json::Value) -> bool {
    target
        .get("kind")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|kinds| {
            kinds
                .iter()
                .any(|kind| kind.as_str() == Some("custom-build"))
        })
}

fn scan_target(path: PathBuf, package_directory: PathBuf, build_script: bool) -> ScanTarget {
    ScanTarget {
        own_file: path,
        package_directory,
        build_script,
    }
}

/// The compiled targets of every path package (`source` is null): each
/// compiled target's own source plus its package directory, and each package's
/// build script (the metadata `build` path when set, otherwise a
/// beside-the-manifest `build.rs`). Test, bench and example targets are
/// skipped, so only code that ships is scanned.
fn path_package_scan_targets(metadata_json: &str) -> Result<Vec<ScanTarget>, Vec<String>> {
    let document: serde_json::Value = match serde_json::from_str(metadata_json) {
        Ok(document) => document,
        Err(err) => {
            return Err(vec![format!(
                "{MANIFEST}: could not parse `cargo metadata` output: {err}; failing closed"
            )]);
        }
    };
    let Some(packages) = document
        .pointer("/packages")
        .and_then(serde_json::Value::as_array)
    else {
        return Err(vec![format!(
            "{MANIFEST}: `cargo metadata` did not report packages; failing closed"
        )]);
    };

    let mut targets = BTreeSet::new();
    let mut saw_path_package = false;
    for package in packages {
        if package
            .get("source")
            .is_some_and(|source| !source.is_null())
        {
            continue;
        }
        saw_path_package = true;
        let Some(manifest_path) = package
            .get("manifest_path")
            .and_then(serde_json::Value::as_str)
        else {
            return Err(vec![format!(
                "{MANIFEST}: a path package has no manifest path; failing closed"
            )]);
        };
        let Some(package_targets) = package.get("targets").and_then(serde_json::Value::as_array)
        else {
            return Err(vec![format!(
                "{manifest_path}: a path package has no targets; failing closed"
            )]);
        };
        if package_targets.is_empty() {
            return Err(vec![format!(
                "{manifest_path}: a path package has an empty target list; failing closed"
            )]);
        }
        let package_directory = Path::new(manifest_path)
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        for target in package_targets {
            if !target_is_compiled(target) {
                continue;
            }
            let Some(src_path) = target.get("src_path").and_then(serde_json::Value::as_str) else {
                return Err(vec![format!(
                    "{manifest_path}: a target has no source path; failing closed"
                )]);
            };
            let path = PathBuf::from(src_path);
            targets.insert((
                path,
                package_directory.clone(),
                target_is_build_script(target),
            ));
        }

        match package.get("build").and_then(serde_json::Value::as_str) {
            Some(build) => {
                targets.insert((PathBuf::from(build), package_directory, true));
            }
            None => {
                let candidate = package_directory.join("build.rs");
                if candidate.is_file() {
                    targets.insert((candidate, package_directory, true));
                }
            }
        }
    }

    if !saw_path_package {
        return Err(vec![format!(
            "{MANIFEST}: `cargo metadata` reported no path packages; failing closed"
        )]);
    }
    if targets.is_empty() {
        return Err(vec![format!(
            "{MANIFEST}: `cargo metadata` reported no compiled path package targets; failing closed"
        )]);
    }
    Ok(targets
        .into_iter()
        .map(|(path, directory, build_script)| scan_target(path, directory, build_script))
        .collect())
}

// ---------------------------------------------------------------------------
// Source walk
// ---------------------------------------------------------------------------

/// Adds every `(leaf, bound)` binding in `bindings` to `aliases` when its source
/// leaf is already known, to a fixpoint. Returns whether the set grew. The
/// resolution is deliberately global and over-approximating: it never tries to
/// resolve module paths, so `use crate::a::inc;` contributes the leaf `inc`
/// wherever some file binds `inc`. The worst case is a user macro named like an
/// alias, whose literal argument is read and fails closed if it names a file
/// that does not exist; that is a safer error than missing an `include!`.
fn grow_aliases(aliases: &mut BTreeSet<String>, bindings: &[(String, String)]) -> bool {
    let mut grew = false;
    loop {
        let mut changed = false;
        for (leaf, bound) in bindings {
            if aliases.contains(leaf) && !aliases.contains(bound) {
                aliases.insert(bound.clone());
                changed = true;
                grew = true;
            }
        }
        if !changed {
            break;
        }
    }
    grew
}

/// Every `use`/`pub use`/`pub(restricted) use` binding a single parsed file
/// declares, including those inside inline modules, glob re-exports aside. The
/// bindings are merged into the walk's one shared alias set, so an alias
/// declared in one file is visible at a call site in another; the walk repeats
/// until the set is stable, which also covers a binding whose source alias is
/// declared in a file reached only on a later pass.
fn collect_file_use_bindings(file: &syn::File, bindings: &mut Vec<(String, String)>) {
    struct UseCollector<'a> {
        bindings: &'a mut Vec<(String, String)>,
    }
    impl<'ast> Visit<'ast> for UseCollector<'_> {
        fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
            collect_use_bindings(&item.tree, self.bindings);
        }
    }
    UseCollector { bindings }.visit_file(file);
}

/// The `(leaf, bound)` pairs a single `use` tree contributes: `use std::include;`
/// binds `include` to `include`, `use std::include as inc;` binds `include` to
/// `inc`, and a group such as `use std::{include as inc, fmt};` yields each arm.
fn collect_use_bindings(tree: &syn::UseTree, bindings: &mut Vec<(String, String)>) {
    match tree {
        syn::UseTree::Path(path) => collect_use_bindings(&path.tree, bindings),
        syn::UseTree::Name(name) => {
            let ident = name.ident.unraw().to_string();
            bindings.push((ident.clone(), ident));
        }
        syn::UseTree::Rename(rename) => bindings.push((
            rename.ident.unraw().to_string(),
            rename.rename.unraw().to_string(),
        )),
        syn::UseTree::Group(group) => {
            for item in &group.items {
                collect_use_bindings(item, bindings);
            }
        }
        syn::UseTree::Glob(_) => {}
    }
}

/// Every literal in a `#[path = "…"]` attribute, including one supplied through
/// `cfg_attr` (`#[cfg_attr(unix, path = "x.rs")]`). `syn` hands the attribute
/// back as a structured meta tree, so neither quote style nor spacing can hide
/// it, and a nested `cfg_attr` is descended rather than left unread. All
/// cfg-selected alternatives are returned because the configuration is not
/// evaluated; every target that exists is followed, which is the safe
/// over-approximation. `conditional` records whether any candidate came through
/// `cfg_attr`, because a false predicate then leaves the default module location
/// in force.
struct PathAttributeCandidates {
    values: Vec<String>,
    conditional: bool,
}

fn path_attribute_candidates(attributes: &[syn::Attribute]) -> PathAttributeCandidates {
    let mut candidates = PathAttributeCandidates {
        values: Vec::new(),
        conditional: false,
    };
    for attribute in attributes {
        collect_meta_path_values(&attribute.meta, &mut candidates, false);
    }
    candidates
}

/// Collects every `path = "…"` value inside one `syn::Meta`, descending
/// `cfg_attr` lists recursively. `cfg_attr(predicate, …)` puts its predicate
/// first and its conditional attributes after it, so the predicate is skipped;
/// anything reached through it is marked conditional.
fn collect_meta_path_values(
    meta: &syn::Meta,
    candidates: &mut PathAttributeCandidates,
    conditional: bool,
) {
    match meta {
        syn::Meta::NameValue(named) if named.path.is_ident("path") => {
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(literal),
                ..
            }) = &named.value
            {
                candidates.values.push(literal.value());
                if conditional {
                    candidates.conditional = true;
                }
            }
        }
        syn::Meta::List(list) if list.path.is_ident("cfg_attr") => {
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return;
            };
            for meta in nested.iter().skip(1) {
                collect_meta_path_values(meta, candidates, true);
            }
        }
        _ => {}
    }
}

/// Whether a module declaration is gated by `#[cfg(…)]` or `#[cfg_attr(…)]`, so
/// a missing `#[path]` target may mean the module was compiled out rather than
/// lost.
fn is_cfg_gated(attributes: &[syn::Attribute]) -> bool {
    attributes
        .iter()
        .any(|attribute| attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr"))
}

/// Whether the declaration itself is conditionally compiled out. A `cfg_attr`
/// that only supplies a `path` does not compile the module out, so it does not
/// excuse a missing default location.
fn has_cfg_attribute(attributes: &[syn::Attribute]) -> bool {
    attributes
        .iter()
        .any(|attribute| attribute.path().is_ident("cfg"))
}

/// How a file was reached, because rustc resolves its child modules differently
/// for each. Only a literal `include!` target and a file named by `#[path]` own
/// their directory for plain `mod name;` children; a plain-module file follows
/// the ordinary `foo.rs` → `foo/` or `mod.rs` rule. A file found by the
/// package-tree or inline-`#[path]` directory walk needs no plain-module
/// resolution, because that walk already covers the directory.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Tree,
    Include,
    PathFile,
    PathDirectory,
    Child,
}

impl Reach {
    fn bit(self) -> u8 {
        match self {
            Reach::Tree => 1,
            Reach::Include => 2,
            Reach::PathFile => 4,
            Reach::PathDirectory => 8,
            Reach::Child => 16,
        }
    }

    fn resolves_plain_mods(self) -> bool {
        matches!(self, Reach::Include | Reach::PathFile | Reach::Child)
    }

    fn owns_its_directory(self) -> bool {
        matches!(self, Reach::Include | Reach::PathFile)
    }
}

/// The directory rustc searches for the child modules of the module loaded from
/// `file`: beside a crate root or a `mod.rs`, under a directory named after the
/// stem for any other `foo.rs`.
fn module_directory(file: &Path) -> PathBuf {
    let directory = file.parent().unwrap_or(Path::new("."));
    let stem = file
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    if matches!(stem, "lib" | "main" | "build" | "mod") {
        directory.to_path_buf()
    } else {
        directory.join(stem)
    }
}

/// One parsed source file's literal `include!` targets and literal `#[path]`
/// modules, resolved against that file's position. Plain `mod name;` is resolved
/// only for a file reached outside the package tree (by `include!` or `#[path]`),
/// because the package-tree and inline-directory walks already cover their own
/// directories.
struct IncludeCollector<'a> {
    walk: &'a mut SourceWalk,
    file: String,
    file_directory: PathBuf,
    module_directory: PathBuf,
    inline_depth: usize,
    resolve_plain_mods: bool,
    include_aliases: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for IncludeCollector<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        let candidates = path_attribute_candidates(&item.attrs);
        let name = item.ident.unraw().to_string();
        if let Some((_, items)) = &item.content {
            // An inline module advances the module directory: `<current>/name`
            // by default, `<current>/<candidate>` for a literal `#[path]`. A
            // conditional `#[path]` follows every existing candidate directory
            // and also the default, because a false predicate falls back to it.
            let mut directories = Vec::new();
            if candidates.values.is_empty() {
                directories.push(self.module_directory.join(&name));
            } else if candidates.conditional {
                for candidate in &candidates.values {
                    let path = self.module_directory.join(candidate);
                    if path.is_dir() || path.is_file() {
                        self.walk.walk_path_directory(&path);
                        directories.push(path);
                    }
                }
                directories.push(self.module_directory.join(&name));
            } else {
                for candidate in &candidates.values {
                    let path = self.module_directory.join(candidate);
                    if path.is_dir() || path.is_file() {
                        self.walk.walk_path_directory(&path);
                    }
                    directories.push(path);
                }
            }
            let outer_directory = self.module_directory.clone();
            let outer_depth = self.inline_depth;
            for directory in directories {
                self.module_directory = directory;
                self.inline_depth = outer_depth + 1;
                for child in items {
                    self.visit_item(child);
                }
            }
            self.module_directory = outer_directory;
            self.inline_depth = outer_depth;
        } else {
            // At a file's top level `#[path]` is relative to the file's own
            // directory; inside an inline module it is relative to the advanced
            // module directory.
            let path_base = if self.inline_depth == 0 {
                self.file_directory.clone()
            } else {
                self.module_directory.clone()
            };
            if candidates.values.is_empty() {
                if self.resolve_plain_mods {
                    self.scan_default_module(&name, !is_cfg_gated(&item.attrs));
                }
            } else {
                let mut followed = false;
                for candidate in &candidates.values {
                    let path = path_base.join(candidate);
                    if path.is_file() {
                        self.walk.scan_file(&path, Reach::PathFile);
                        followed = true;
                    }
                }
                if candidates.conditional {
                    if self.resolve_plain_mods {
                        // A live candidate means a missing default cannot ship.
                        let fail_default = !followed && !has_cfg_attribute(&item.attrs);
                        self.scan_default_module(&name, fail_default);
                    }
                } else if !followed && !is_cfg_gated(&item.attrs) {
                    self.walk.missing_path_target(
                        &self.file,
                        &name,
                        &candidates.values,
                        &path_base,
                    );
                }
            }
        }
        // Inline content was traversed above with the advanced module
        // directory; descending again here would resolve every child a second
        // time from the restored directory. File-backed mods have no content,
        // so the default visit only covers their attributes.
        if item.content.is_none() {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_macro(&mut self, invocation: &'ast syn::Macro) {
        let called = invocation
            .path
            .segments
            .last()
            .map(|segment| segment.ident.unraw().to_string());
        if called
            .as_deref()
            .is_some_and(|name| self.include_aliases.contains(name))
        {
            self.collect_include(invocation);
        }
        syn::visit::visit_macro(self, invocation);
    }
}

impl IncludeCollector<'_> {
    /// Resolves a plain `mod name;` declaration (or the default left in force by
    /// a conditional `#[path]`) against the current module directory. Scanned
    /// children use the plain module rule for their own children. A missing
    /// module fails closed only when `fail_closed` says it could not have been
    /// compiled out.
    fn scan_default_module(&mut self, name: &str, fail_closed: bool) {
        let candidates = [
            self.module_directory.join(format!("{name}.rs")),
            self.module_directory.join(name).join("mod.rs"),
        ];
        let mut followed = false;
        for candidate in &candidates {
            if candidate.is_file() {
                self.walk.scan_file(candidate, Reach::Child);
                followed = true;
            }
        }
        if !followed && fail_closed {
            self.walk.missing_module(&self.file, name, &candidates);
        }
    }

    /// Resolves one `include!` invocation's literal target. The argument is
    /// parsed as a comma-separated literal list rather than a single literal, so
    /// an optional trailing comma — `include!("x",)`, and the bracket and brace
    /// forms — still yields the target instead of silently falling through. A
    /// list that parses to zero or several literals, or a string literal
    /// followed by tokens that are not a list, is a malformed include and fails
    /// closed: a literal include the walk cannot read is source it cannot prove
    /// clean. A first token that is not a string literal is a computed include
    /// (`concat!`, `env!`, …), which the module tour states is out of scope.
    fn collect_include(&mut self, invocation: &syn::Macro) {
        match Punctuated::<syn::LitStr, syn::Token![,]>::parse_terminated
            .parse2(invocation.tokens.clone())
        {
            Ok(literals) if literals.len() == 1 => {
                let candidate = self.file_directory.join(literals[0].value());
                if candidate.is_file() {
                    self.walk.scan_file(&candidate, Reach::Include);
                } else {
                    self.walk.missing_include(&candidate);
                }
            }
            Ok(literals) => self.walk.malformed_include(
                &self.file,
                &format!("literal argument list of {} items", literals.len()),
            ),
            Err(_) => {
                if begins_with_string_literal(invocation) {
                    self.walk.malformed_include(
                        &self.file,
                        "a string literal followed by tokens that are not a literal list",
                    );
                }
            }
        }
    }
}

/// Whether an `include!` token stream opens with a string literal. Consulted
/// only after the literal-list parse fails, to tell a malformed literal include
/// from a computed one: `concat!(…)`, `env!(…)` and an identifier all open with
/// something else and stay skipped as documented.
struct LeadingStringLiteral(bool);

impl syn::parse::Parse for LeadingStringLiteral {
    fn parse(input: syn::parse::ParseStream) -> syn::Result<Self> {
        let leading = input.peek(syn::LitStr);
        input.step(|_| Ok(((), syn::buffer::Cursor::empty())))?;
        Ok(Self(leading))
    }
}

fn begins_with_string_literal(invocation: &syn::Macro) -> bool {
    syn::parse2::<LeadingStringLiteral>(invocation.tokens.clone())
        .map(|probe| probe.0)
        .unwrap_or(false)
}

/// Whether a directory walk should skip an entry. Only immediate children of
/// the package root are pruned by name. A nested directory is skipped only when
/// it is the root of an actual path package from `cargo metadata`: that package
/// has its own target walk, so this walk must not duplicate it. A directory with
/// a stray `Cargo.toml` is not a package and is scanned like any other.
fn pruned_directory(entry: &walkdir::DirEntry, package_roots: &BTreeSet<PathBuf>) -> bool {
    if !entry.file_type().is_dir() || entry.depth() == 0 {
        return false;
    }
    if entry.depth() == 1 {
        let name = entry.file_name().to_string_lossy();
        if PACKAGE_ROOT_PRUNED_DIRECTORIES.contains(&name.as_ref()) {
            return true;
        }
    }
    entry
        .path()
        .canonicalize()
        .is_ok_and(|canonical| package_roots.contains(&canonical))
}

/// The whole compiled source surface: every file found by the directory scan
/// plus every literal `include!` target reached from one of them, parsed rather
/// than pattern-matched and token-scanned as Rust whatever its extension.
///
/// `include!` aliases are resolved across the whole scan rather than per file.
/// Each pass collects every `use` binding from every scanned file and merges it
/// into one shared set; a binding whose source leaf is `include` or any name
/// already in the set seeds its bound name. The scan repeats until the set stops
/// growing, so a re-export in one file is visible at a call site in another no
/// matter which file the scan sees first.
struct SourceWalk {
    root: PathBuf,
    package_roots: BTreeSet<PathBuf>,
    seen: BTreeMap<PathBuf, u8>,
    documents: BTreeMap<PathBuf, String>,
    build_scripts: BTreeSet<PathBuf>,
    aliases: BTreeSet<String>,
    bindings: Vec<(String, String)>,
    violations: Vec<String>,
}

impl SourceWalk {
    fn new(root: &Path, targets: &[ScanTarget]) -> Self {
        let build_scripts = targets
            .iter()
            .filter(|target| target.build_script)
            .filter_map(|target| target.own_file.canonicalize().ok())
            .collect();
        let package_roots = targets
            .iter()
            .filter_map(|target| target.package_directory.canonicalize().ok())
            .collect();
        Self {
            root: root.to_path_buf(),
            package_roots,
            seen: BTreeMap::new(),
            documents: BTreeMap::new(),
            build_scripts,
            aliases: BTreeSet::from(["include".to_owned()]),
            bindings: Vec::new(),
            violations: Vec::new(),
        }
    }

    /// Scans every target's own file and package directory, widening the shared
    /// `include!` alias set after each pass, until a pass adds no new alias.
    fn traverse(&mut self, targets: &[ScanTarget]) {
        let directories: BTreeSet<PathBuf> = targets
            .iter()
            .map(|target| target.package_directory.clone())
            .collect();
        loop {
            self.seen.clear();
            self.documents.clear();
            self.bindings.clear();
            self.violations.clear();
            for target in targets {
                self.scan_file(&target.own_file, Reach::Tree);
            }
            for directory in &directories {
                self.walk_directory(directory);
            }
            if !grow_aliases(&mut self.aliases, &self.bindings) {
                break;
            }
        }
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    /// Reads and scans every `.rs` file under a package directory, following
    /// literal `include!` and `#[path]` targets from each one. Symlinked
    /// directories are followed; a loop or walk error fails closed naming the
    /// path. The target's own file is scanned separately, so a target whose
    /// source sits outside its package directory is still read.
    fn walk_directory(&mut self, directory: &Path) {
        if !directory.is_dir() {
            return;
        }
        let mut files = Vec::new();
        let mut errors = Vec::new();
        {
            let package_roots = &self.package_roots;
            for entry in WalkDir::new(directory)
                .follow_links(true)
                .into_iter()
                .filter_entry(|entry| !pruned_directory(entry, package_roots))
            {
                match entry {
                    Ok(entry) => {
                        let path = entry.into_path();
                        if path.is_file()
                            && path.extension().and_then(|ext| ext.to_str()) == Some("rs")
                        {
                            files.push(path);
                        }
                    }
                    Err(err) => {
                        let path = err
                            .path()
                            .map(|path| self.relative(path))
                            .unwrap_or_else(|| self.relative(directory));
                        errors.push(format!(
                            "{path}: could not walk the source tree ({err}); failing closed"
                        ));
                    }
                }
            }
        }
        self.violations.extend(errors);
        for file in files {
            self.scan_file(&file, Reach::Tree);
        }
    }

    /// Reads every `.rs` file under an explicit `#[path]` directory (an inline
    /// module's child directory), without package-root pruning: the declaration
    /// named this tree, so all of it is source. Symlinks are followed and a
    /// loop or walk error fails closed.
    fn walk_path_directory(&mut self, directory: &Path) {
        if directory.is_file() {
            self.scan_file(directory, Reach::PathDirectory);
            return;
        }
        if !directory.is_dir() {
            return;
        }
        let mut files = Vec::new();
        let mut errors = Vec::new();
        for entry in WalkDir::new(directory).follow_links(true) {
            match entry {
                Ok(entry) => {
                    let path = entry.into_path();
                    if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("rs")
                    {
                        files.push(path);
                    }
                }
                Err(err) => {
                    let path = err
                        .path()
                        .map(|path| self.relative(path))
                        .unwrap_or_else(|| self.relative(directory));
                    errors.push(format!(
                        "{path}: could not walk the source tree ({err}); failing closed"
                    ));
                }
            }
        }
        self.violations.extend(errors);
        for file in files {
            self.scan_file(&file, Reach::PathDirectory);
        }
    }

    fn scan_file(&mut self, file: &Path, reach: Reach) {
        let Ok(canonical) = file.canonicalize() else {
            self.violations.push(format!(
                "{}: could not be resolved; failing closed",
                self.relative(file)
            ));
            return;
        };
        // A file can be reached by the package tree and by an `include!`/`#[path]`
        // that needs its plain child modules resolved. Track each reach kind
        // separately so the later reach still runs; duplicate token hits are
        // collapsed when violations are deduplicated.
        let reach_bit = reach.bit();
        match self.seen.entry(canonical.clone()) {
            std::collections::btree_map::Entry::Occupied(mut entry) => {
                if *entry.get() & reach_bit != 0 {
                    return;
                }
                *entry.get_mut() |= reach_bit;
            }
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(reach_bit);
            }
        }
        let relative = self.relative(&canonical);
        let text = match std::fs::read_to_string(&canonical) {
            Ok(text) => text,
            Err(err) => {
                self.violations.push(format!(
                    "{relative}: could not be read ({err}); failing closed"
                ));
                return;
            }
        };
        self.violations
            .extend(if self.build_scripts.contains(&canonical) {
                scan_build_script_source(&relative, &text)
            } else {
                scan_rust_source(&relative, &text)
            });
        self.documents.insert(canonical.clone(), text.clone());

        let parsed = match syn::parse_file(&text) {
            Ok(parsed) => parsed,
            Err(err) => {
                self.violations.push(format!(
                    "{relative}: could not be parsed as Rust ({err}); failing closed"
                ));
                return;
            }
        };

        let file_directory = canonical.parent().unwrap_or(Path::new(".")).to_path_buf();
        let module_directory = if reach.owns_its_directory() {
            file_directory.clone()
        } else {
            module_directory(&canonical)
        };
        collect_file_use_bindings(&parsed, &mut self.bindings);
        let include_aliases = self.aliases.clone();
        let mut collector = IncludeCollector {
            walk: self,
            file: relative,
            file_directory,
            module_directory,
            inline_depth: 0,
            resolve_plain_mods: reach.resolves_plain_mods(),
            include_aliases,
        };
        collector.visit_file(&parsed);
    }

    fn missing_include(&mut self, target: &Path) {
        self.violations.push(format!(
            "{}: literal `include!` target does not exist; failing closed",
            self.relative(target)
        ));
    }

    fn missing_path_target(
        &mut self,
        site: &str,
        name: &str,
        candidates: &[String],
        directory: &Path,
    ) {
        let listed = candidates
            .iter()
            .map(|candidate| self.relative(&directory.join(candidate)))
            .collect::<Vec<_>>()
            .join(", ");
        self.violations.push(format!(
            "{site}: `mod {name}` `#[path]` target does not exist ({listed}); failing closed"
        ));
    }

    fn missing_module(&mut self, site: &str, name: &str, candidates: &[PathBuf]) {
        let listed = candidates
            .iter()
            .map(|candidate| self.relative(candidate))
            .collect::<Vec<_>>()
            .join(", ");
        self.violations.push(format!(
            "{site}: `mod {name}` resolves to no source file ({listed}); failing closed"
        ));
    }

    fn malformed_include(&mut self, site: &str, detail: &str) {
        self.violations.push(format!(
            "{site}: malformed `include!` argument ({detail}); failing closed"
        ));
    }
}

/// The conventional crate targets under `src-tauri`, used by the synthetic
/// directory-scan tests and as the fallback the committed-tree test does not
/// rely on.
fn conventional_targets(root: &Path) -> Vec<ScanTarget> {
    let mut targets = BTreeSet::new();
    let package = root.join("src-tauri");
    let build = package.join("build.rs");
    if build.is_file() {
        targets.insert((build, package.clone(), true));
    }
    for source in ["src-tauri/src/lib.rs", "src-tauri/src/main.rs"] {
        let path = root.join(source);
        if path.is_file() {
            targets.insert((path, package.clone(), false));
        }
    }
    targets
        .into_iter()
        .map(|(path, directory, build_script)| scan_target(path, directory, build_script))
        .collect()
}

/// Every Rust source found under `targets`, keyed by repo-relative path, plus a
/// violation for each file the scan could not prove clean.
fn rust_sources_from_targets(
    root: &Path,
    targets: &[ScanTarget],
) -> (Vec<(String, String)>, Vec<String>) {
    let Ok(root) = root.canonicalize() else {
        return (Vec::new(), Vec::new());
    };
    let mut walk = SourceWalk::new(&root, targets);
    walk.traverse(targets);

    let mut seen_violations = BTreeSet::new();
    let violations: Vec<String> = walk
        .violations
        .into_iter()
        .filter(|violation| seen_violations.insert(violation.clone()))
        .collect();
    let files = walk
        .documents
        .into_iter()
        .map(|(path, text)| {
            let relative = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            (relative, text)
        })
        .collect();
    (files, violations)
}

/// Scans a synthetic tree from its conventional roots and returns every
/// violation the scan produced.
fn scan_root(root: &Path) -> Vec<String> {
    rust_sources_from_targets(root, &conventional_targets(root)).1
}

/// Every file under `relative_root` with one of `extensions`, sorted so the
/// scan order is stable across filesystems.
fn source_files(relative_root: &str, extensions: &[&str]) -> Vec<PathBuf> {
    let root = repo_root().join(relative_root);
    let mut files: Vec<PathBuf> = WalkDir::new(&root)
        .into_iter()
        .map(|entry| entry.unwrap_or_else(|err| panic!("walk {}: {err}", root.display())))
        .filter(|entry| entry.file_type().is_file())
        .map(walkdir::DirEntry::into_path)
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| extensions.contains(&ext))
        })
        .collect();
    files.sort();
    files
}

// ---------------------------------------------------------------------------
// N1: the committed tree carries no network primitive
// ---------------------------------------------------------------------------

#[test]
fn the_committed_tree_scans_clean() {
    let root = repo_root();
    let mut documents = Vec::new();
    let mut violations = Vec::new();
    for path in source_files("src", &["ts", "tsx"]) {
        let relative = path
            .strip_prefix(&root)
            .unwrap_or_else(|_| panic!("{} is outside the repository root", path.display()));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("could not read {}: {err}", path.display()));
        documents.push((relative.to_string_lossy().replace('\\', "/"), text));
    }

    let manifest = read_repo_file(MANIFEST);
    let workspace = workspace_manifest_text();
    violations.extend(scan_manifest_with_workspace(
        MANIFEST,
        &manifest,
        workspace.as_deref(),
    ));
    match cargo_metadata_locked() {
        Ok(metadata) => {
            violations.extend(scan_dependency_graph(MANIFEST, &metadata));
            match path_package_scan_targets(&metadata) {
                Ok(targets) => {
                    let (rust_sources, more) = rust_sources_from_targets(&root, &targets);
                    violations.extend(more);
                    println!(
                        "compiled targets: {}, Rust sources scanned: {}",
                        targets.len(),
                        rust_sources.len()
                    );
                    documents.extend(rust_sources);
                }
                Err(more) => violations.extend(more),
            }
            match path_package_manifests(&metadata) {
                Ok(manifests) => {
                    for path in manifests.iter().filter(|path| *path != MANIFEST) {
                        let text = read_repo_file(path);
                        violations.extend(scan_manifest_with_workspace(
                            path,
                            &text,
                            workspace.as_deref(),
                        ));
                    }
                    println!("manifests scanned: {manifests:?}");
                }
                Err(more) => violations.extend(more),
            }
        }
        Err(more) => violations.extend(more),
    }

    assert!(
        documents.len() >= 40,
        "the scan found only {} source files; it is not covering the shipped tree",
        documents.len()
    );

    let pairs: Vec<(&str, &str)> = documents
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    violations.extend(scan_tree(&pairs));

    assert!(
        violations.is_empty(),
        "the committed tree carries network primitives:\n{}",
        violations.join("\n")
    );

    println!("sources scanned: {} files", documents.len());
}

// ---------------------------------------------------------------------------
// N2: each rule fires on a synthetic mutation
// ---------------------------------------------------------------------------

#[test]
fn a_rust_network_primitive_is_rejected() {
    let violations = scan_rust_source("src-tauri/src/egress.rs", "use std::net::TcpStream;\n");
    assert!(
        violations.iter().any(|line| line.contains("std::net::")),
        "a Rust source with `use std::net::TcpStream;` must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_frontend_fetch_call_is_rejected() {
    let violations = scan_tree(&[("src/api.ts", "const response = await fetch(endpoint);\n")]);
    assert!(
        violations.iter().any(|line| line.contains("fetch(")),
        "a TS source calling `await fetch(` must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_fetch_call_with_a_space_is_rejected() {
    let violations = scan_tree(&[("src/api.ts", "const response = await fetch (endpoint);\n")]);
    assert!(
        violations.iter().any(|line| line.contains("fetch")),
        "`await fetch (endpoint)` must be rejected; got {violations:?}"
    );
}

#[test]
fn an_aliased_fetch_is_rejected() {
    let violations = scan_tree(&[("src/api.ts", "const request = fetch;\n")]);
    assert!(
        violations.iter().any(|line| line.contains("fetch")),
        "an aliased `const request = fetch;` must be rejected; got {violations:?}"
    );
}

#[test]
fn a_window_websocket_is_rejected() {
    let violations = scan_tree(&[(
        "src/socket.ts",
        "const socket = new window.WebSocket(url);\n",
    )]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("new window.WebSocket")),
        "`new window.WebSocket(url)` must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_unix_domain_handoff_is_not_ip_egress() {
    let violations = scan_tree(&[(
        "src-tauri/src/single_instance.rs",
        "use std::os::unix::net::UnixListener;\n",
    )]);
    assert!(
        violations.is_empty(),
        "`std::os::unix::net` is a unix-domain path, not egress, and must be accepted; got {violations:?}"
    );
}

#[test]
fn a_direct_http_dependency_is_rejected_and_named() {
    let manifest = "[dependencies]\nserde = \"1\"\nreqwest = \"0.12\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("[dependencies]") && line.contains("reqwest")),
        "a `reqwest = \"0.12\"` row under [dependencies] must be rejected and named; got {violations:?}"
    );
}

#[test]
fn a_renamed_http_dependency_is_rejected_by_package_name() {
    let manifest =
        "[dependencies]\nserde = \"1\"\nclient = { package = \"reqwest\", version = \"0.13\" }\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations.iter().any(|line| line.contains("reqwest")),
        "a `client = {{ package = \"reqwest\" }}` rename must be rejected naming reqwest; got {violations:?}"
    );
}

#[test]
fn a_target_section_http_dependency_is_rejected() {
    let manifest =
        "[dependencies]\nserde = \"1\"\n\n[target.'cfg(unix)'.dependencies]\nreqwest = \"0.13\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations.iter().any(|line| line.contains("reqwest")),
        "a reqwest row under [target.'cfg(unix)'.dependencies] must be rejected; got {violations:?}"
    );
}

#[test]
fn a_tauri_http_plugin_is_rejected() {
    let manifest = "[dependencies]\nserde = \"1\"\ntauri-plugin-http = \"2\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("tauri-plugin-http")),
        "`tauri-plugin-http = \"2\"` must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_tauri_updater_plugin_is_rejected() {
    let manifest = "[dependencies]\nserde = \"1\"\ntauri-plugin-updater = \"2\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("tauri-plugin-updater")),
        "`tauri-plugin-updater = \"2\"` must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_missing_dependencies_header_is_rejected_by_name() {
    let manifest = "[package]\nname = \"example\"\nversion = \"0.1.0\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("no [dependencies] header")),
        "a manifest with no [dependencies] header must be rejected by name, not skipped; got {violations:?}"
    );
}

#[test]
fn a_duplicate_dependencies_header_is_rejected_by_name() {
    let manifest = "[dependencies]\nserde = \"1\"\n\n[dependencies]\nserde_json = \"1\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("duplicate [dependencies] header")),
        "a manifest with a second plain [dependencies] header must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_dependencies_sub_table_is_scanned_not_skipped() {
    let manifest = "[dependencies.foo]\nversion = \"1\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations.is_empty(),
        "a benign `[dependencies.foo]` sub-table declares `foo` and must scan clean; got {violations:?}"
    );
}

#[test]
fn a_dependencies_sub_table_naming_http_is_rejected() {
    let manifest = "[dependencies.reqwest]\nversion = \"0.13\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("[dependencies.reqwest]") && line.contains("reqwest")),
        "a `[dependencies.reqwest]` sub-table must be rejected naming reqwest; got {violations:?}"
    );
}

#[test]
fn an_unknown_dependencies_section_is_rejected_by_name() {
    let manifest = "[dependencies]\nserde = \"1\"\n\n[extra-dependencies]\nreqwest = \"0.13\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("[extra-dependencies]") && line.contains("failing closed")),
        "a dependencies-suffixed table the scanner does not understand must fail closed by name; got {violations:?}"
    );
}

#[test]
fn a_workspace_inherited_rename_is_rejected() {
    let workspace = "[workspace]\nmembers = []\n\n[workspace.dependencies]\nclient = { package = \"reqwest\" }\n";
    let member = "[dependencies]\nserde = \"1\"\nclient = { workspace = true }\n";
    let violations = scan_manifest_with_workspace(MANIFEST, member, Some(workspace));
    assert!(
        violations.iter().any(|line| line.contains("reqwest")),
        "a workspace-inherited rename must be rejected naming reqwest; got {violations:?}"
    );
}

#[test]
fn an_unresolved_workspace_inheritance_fails_closed() {
    let member = "[dependencies]\nserde = \"1\"\nclient = { workspace = true }\n";
    let violations = scan_manifest(MANIFEST, member);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("client") && line.contains("failing closed")),
        "a workspace-inherited entry with no resolvable workspace must fail closed by name; got {violations:?}"
    );
}

#[test]
fn a_build_only_dependency_is_accepted() {
    let manifest = "[dependencies]\nserde = \"1\"\n\n[build-dependencies]\nureq = \"3\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations.is_empty(),
        "`ureq` under [build-dependencies] is a build-time fact and must be accepted; got {violations:?}"
    );
}

#[test]
fn a_renamed_resolved_dependency_is_rejected_by_package_name() {
    let metadata = r#"{
        "packages": [
            {"id": "root", "name": "heic-image-converter"},
            {"id": "reqwest", "name": "reqwest"}
        ],
        "resolve": {
            "root": "root",
            "nodes": [
                {"id": "root", "deps": [
                    {"name": "client", "pkg": "reqwest", "dep_kinds": [{"kind": null, "target": null}]}
                ]},
                {"id": "reqwest", "deps": []}
            ]
        }
    }"#;
    let violations = scan_dependency_graph(MANIFEST, metadata);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("reqwest") && line.contains("client")),
        "a resolved `client = {{ package = \"reqwest\" }}` edge must be rejected naming reqwest; got {violations:?}"
    );
}

#[test]
fn a_build_only_resolved_edge_is_accepted() {
    let metadata = r#"{
        "packages": [
            {"id": "root", "name": "heic-image-converter"},
            {"id": "ureq", "name": "ureq"}
        ],
        "resolve": {
            "root": "root",
            "nodes": [
                {"id": "root", "deps": [
                    {"name": "ureq", "pkg": "ureq", "dep_kinds": [{"kind": "build", "target": null}]}
                ]},
                {"id": "ureq", "deps": []}
            ]
        }
    }"#;
    let violations = scan_dependency_graph(MANIFEST, metadata);
    assert!(
        violations.is_empty(),
        "a build-kind edge to ureq is a build-time fact and must be accepted; got {violations:?}"
    );
}

#[test]
fn an_unreadable_dependency_graph_fails_closed() {
    let violations = scan_dependency_graph(MANIFEST, "{\"packages\": []}");
    assert!(
        violations
            .iter()
            .any(|line| line.contains("failing closed")),
        "metadata without a resolved root must fail closed by name; got {violations:?}"
    );
}

#[test]
fn only_this_module_file_is_exempt_not_every_file_of_that_name() {
    let violations = scan_rust_source(
        "src-tauri/src/other/network_posture.rs",
        "use std::net::TcpStream;\n",
    );
    assert!(
        !violations.is_empty(),
        "a same-named file outside this module must still be scanned; no file is exempt by name alone"
    );
}

#[test]
fn an_included_source_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src/generated")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "include!(\"generated/egress.rs\");\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/generated/egress.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("egress.rs");

    let violations = scan_root(root);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("generated/egress.rs") && line.contains("std::net::")),
        "an `include!` target must be scanned by path; got {violations:?}"
    );
}

#[test]
fn the_whole_tree_reaches_build_scripts_and_vendored_sources() {
    let metadata = cargo_metadata_locked()
        .unwrap_or_else(|violations| panic!("cargo metadata --locked failed: {violations:?}"));
    let targets = path_package_scan_targets(&metadata)
        .unwrap_or_else(|violations| panic!("could not list scan targets: {violations:?}"));
    let paths: Vec<String> = rust_sources_from_targets(&repo_root(), &targets)
        .0
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    for expected in [
        "src-tauri/build.rs",
        "src-tauri/src/lib.rs",
        "src-tauri/src/codec_artifacts.rs",
        "src-tauri/vendor/heif-rs/build_support.rs",
        "src-tauri/vendor/heif-rs/src/lib.rs",
    ] {
        assert!(
            paths.iter().any(|path| path == expected),
            "the whole-tree scan must read {expected}; scanned {paths:?}"
        );
    }
}

#[test]
fn an_unreferenced_source_file_is_scanned_because_it_is_on_disk() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), "pub fn run() {}\n").expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/unreferenced_egress.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("unreferenced egress");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/unreferenced_egress.rs") && line.contains("std::net::")
        }),
        "a payload in an unreferenced `.rs` file under src/ must be caught by the directory scan; got {violations:?}"
    );
}

#[test]
fn a_path_target_whose_children_land_in_the_wrong_directory_is_scanned_at_its_real_path() {
    // The old module resolver placed `mod egress;` inside a `#[path]`-loaded
    // file under `sibling/holder/` (the file's stem) instead of beside the file,
    // so a benign decoy there hid the real `sibling/egress.rs`.
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[path = \"sibling/holder.rs\"]\nmod sibling;\n",
        ),
        ("src-tauri/src/sibling/holder.rs", "mod egress;\n"),
        (
            "src-tauri/src/sibling/egress.rs",
            "use std::net::TcpStream;\n",
        ),
        (
            "src-tauri/src/sibling/holder/egress.rs",
            "pub fn benign() {}\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/sibling/egress.rs") && line.contains("std::net::")
        }),
        "the real `sibling/egress.rs` must be scanned by its path on disk; got {violations:?}"
    );
    assert!(
        !violations
            .iter()
            .any(|line| line.contains("sibling/holder/egress.rs")),
        "the benign decoy must not be the file the scan flags; got {violations:?}"
    );
}

#[test]
fn a_path_module_in_a_sibling_directory_is_scanned_by_the_whole_tree() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::create_dir_all(root.join("src-tauri/modules")).expect("modules dir");
    std::fs::write(root.join("src-tauri/build.rs"), "fn main() {}\n").expect("build.rs");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "#[path = \"../modules/egress.rs\"]\nmod egress;\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/modules/egress.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("egress.rs");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/modules/egress.rs") && line.contains("std::net::")
        }),
        "a `#[path]` module under a sibling directory must be scanned because it is on disk under the compiled package; got {violations:?}"
    );
}

#[test]
fn a_path_module_beside_src_is_scanned() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[path = \"../modules/egress.rs\"]\nmod egress;\n",
        ),
        ("src-tauri/modules/egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/modules/egress.rs") && line.contains("std::net::")
        }),
        "a `#[path]` module placed beside `src/` must be caught naming its real path; got {violations:?}"
    );
}

#[test]
fn a_path_module_outside_the_package_and_repository_is_followed() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path().join("repo");
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    let outside = directory.path().join("shared");
    std::fs::create_dir_all(&outside).expect("shared dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "#[path = \"../../../shared/egress.rs\"]\nmod egress;\n",
    )
    .expect("lib.rs");
    std::fs::write(outside.join("egress.rs"), "use std::net::TcpStream;\n")
        .expect("outside egress");

    let violations = scan_root(&root);
    assert!(
        violations
            .iter()
            .any(|line| { line.contains("shared/egress.rs") && line.contains("std::net::") }),
        "a literal `#[path]` target outside the package and repository must be followed and scanned; got {violations:?}"
    );
}

#[test]
fn an_ordinary_module_file_under_the_package_is_scanned_without_resolution() {
    let violations = scan_files(&[
        ("src-tauri/src/lib.rs", "mod ordinary;\n"),
        ("src-tauri/src/ordinary.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/ordinary.rs") && line.contains("std::net::")
        }),
        "an ordinary `mod x;` file must be caught by the package-tree walk, not by resolving its name; got {violations:?}"
    );
}

#[test]
fn a_nested_directory_named_fixtures_or_testdata_is_scanned() {
    for name in ["fixtures", "testdata"] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        std::fs::create_dir_all(root.join("src-tauri/src").join(name)).expect("nested dir");
        std::fs::write(root.join("src-tauri/src/lib.rs"), format!("mod {name};\n"))
            .expect("lib.rs");
        std::fs::write(
            root.join("src-tauri/src").join(name).join("mod.rs"),
            "mod egress;\n",
        )
        .expect("mod.rs");
        std::fs::write(
            root.join("src-tauri/src").join(name).join("egress.rs"),
            "use std::net::TcpStream;\n",
        )
        .expect("egress.rs");

        let violations = scan_root(root);
        let expected = format!("src-tauri/src/{name}/egress.rs");
        assert!(
            violations
                .iter()
                .any(|line| line.contains(&expected) && line.contains("std::net::")),
            "a nested `{name}/` directory must be scanned, not pruned by name; got {violations:?}"
        );
    }
}

#[test]
fn a_package_root_tests_directory_is_pruned() {
    let violations = scan_files(&[
        ("src-tauri/src/lib.rs", "pub fn run() {}\n"),
        ("src-tauri/tests/egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations.is_empty(),
        "the package-root `tests/` tree is not shipped and must be pruned; got {violations:?}"
    );
}

#[test]
fn a_stray_nested_manifest_does_not_hide_source() {
    let violations = scan_files(&[
        ("src-tauri/src/lib.rs", "pub mod hidden;\n"),
        (
            "src-tauri/src/hidden/Cargo.toml",
            "[package]\nname = \"stray\"\n",
        ),
        ("src-tauri/src/hidden/mod.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/hidden/mod.rs") && line.contains("std::net::")
        }),
        "a stray `Cargo.toml` must not exempt a nested directory from the scan; got {violations:?}"
    );
}

#[test]
fn a_path_on_an_inline_module_scans_its_child_directory() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path().join("repo");
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    let shared = directory.path().join("inline_shared");
    std::fs::create_dir_all(&shared).expect("shared dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "#[path = \"../../../inline_shared\"]\npub mod holder {\n    pub mod egress;\n}\n",
    )
    .expect("lib.rs");
    std::fs::write(shared.join("egress.rs"), "use std::net::TcpStream;\n").expect("egress.rs");

    let violations = scan_root(&root);
    assert!(
        violations.iter().any(|line| {
            line.contains("inline_shared/egress.rs") && line.contains("std::net::")
        }),
        "a `#[path]` on an inline module must scan every `.rs` under that directory; got {violations:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_symlinked_source_directory_is_scanned() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path().join("repo");
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    let shared = directory.path().join("shared");
    std::fs::create_dir_all(&shared).expect("shared dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), "pub mod linked;\n").expect("lib.rs");
    std::fs::write(shared.join("mod.rs"), "use std::net::TcpStream;\n").expect("mod.rs");
    symlink(&shared, root.join("src-tauri/src/linked")).expect("symlink");

    let violations = scan_root(&root);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("shared/mod.rs") && line.contains("std::net::")),
        "a symlinked source directory must be descended and its files scanned; got {violations:?}"
    );
}

#[cfg(unix)]
#[test]
fn a_symlink_loop_fails_closed() {
    use std::os::unix::fs::symlink;

    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path().join("repo");
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), "pub fn run() {}\n").expect("lib.rs");
    symlink(root.join("src-tauri/src"), root.join("src-tauri/src/loop")).expect("symlink");

    let violations = scan_root(&root);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("failing closed")),
        "a symlink loop must fail closed rather than being skipped; got {violations:?}"
    );
}

#[test]
fn an_ungated_missing_path_module_fails_closed() {
    let violations = scan_files(&[(
        "src-tauri/src/lib.rs",
        "#[path = \"../modules/absent.rs\"]\nmod absent;\n",
    )]);
    assert!(
        violations
            .iter()
            .any(|line| { line.contains("absent.rs") && line.contains("failing closed") }),
        "an ungated `#[path]` module whose target is missing must fail closed naming it; got {violations:?}"
    );
}

#[test]
fn a_gated_missing_path_module_is_skipped() {
    let violations = scan_files(&[(
        "src-tauri/src/lib.rs",
        "#[cfg_attr(windows, path = \"../modules/absent.rs\")]\nmod absent;\n",
    )]);
    assert!(
        violations.is_empty(),
        "a cfg-gated `#[path]` module whose targets are absent may be compiled out and must be skipped; got {violations:?}"
    );
}

#[test]
fn a_cfg_attr_false_default_module_is_scanned_at_the_default_path() {
    // A false cfg_attr predicate falls back to `mod egress;` beside lib.rs; the
    // old resolver followed only the listed `path` candidates and missed it.
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[cfg_attr(windows, path = \"decoy/egress.rs\")]\nmod egress;\n",
        ),
        ("src-tauri/src/egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("src-tauri/src/egress.rs") && line.contains("std::net::")),
        "the default `egress.rs` must be scanned even when a cfg_attr lists an absent decoy; got {violations:?}"
    );
}

#[test]
fn a_conditional_path_in_an_included_file_falls_back_to_the_default_module() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../probe-data/holder.rs\");\n",
        ),
        (
            "probe-data/holder.rs",
            "#[cfg_attr(windows, path = \"decoy.rs\")]\nmod egress;\n",
        ),
        ("probe-data/decoy.rs", "pub fn benign() {}\n"),
        ("probe-data/egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| { line.contains("probe-data/egress.rs") && line.contains("std::net::") }),
        "a false `cfg_attr` predicate leaves the default module in force; the default `probe-data/egress.rs` must be caught; got {violations:?}"
    );
}

#[test]
fn a_conditional_path_in_a_path_reached_file_falls_back_to_the_default_module() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[path = \"../../probe-data/holder.rs\"]\nmod holder;\n",
        ),
        (
            "probe-data/holder.rs",
            "#[cfg_attr(windows, path = \"decoy.rs\")]\nmod egress;\n",
        ),
        ("probe-data/decoy.rs", "pub fn benign() {}\n"),
        ("probe-data/egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| { line.contains("probe-data/egress.rs") && line.contains("std::net::") }),
        "a `#[path]` file whose child `#[path]` is conditional must also scan the default module beside it; got {violations:?}"
    );
}

#[test]
fn a_missing_conditional_path_default_fails_closed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../probe-data/holder.rs\");\n",
        ),
        (
            "probe-data/holder.rs",
            "#[cfg_attr(windows, path = \"absent_decoy.rs\")]\nmod egress;\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("probe-data/egress.rs") && line.contains("failing closed")
        }),
        "a conditional `#[path]` with no candidate and a missing default must fail closed naming it; got {violations:?}"
    );
}

#[test]
fn a_missing_conditional_path_default_in_a_gated_module_is_skipped() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../probe-data/holder.rs\");\n",
        ),
        (
            "probe-data/holder.rs",
            "#[cfg(windows)]\n#[cfg_attr(windows, path = \"decoy.rs\")]\nmod egress;\n",
        ),
        ("probe-data/decoy.rs", "pub fn benign() {}\n"),
    ]);
    assert!(
        violations.is_empty(),
        "a cfg-gated module with a missing conditional-path default may be compiled out and must be skipped; got {violations:?}"
    );
}

#[test]
fn a_path_in_an_inline_module_resolves_against_the_inline_directory() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        (
            "data/holder.rs",
            "mod outer { #[path = \"egress.rs\"] mod deep; }\n",
        ),
        ("data/egress.rs", "pub fn benign() {}\n"),
        ("data/outer/egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("data/outer/egress.rs") && line.contains("std::net::")),
        "a `#[path]` inside an inline module is relative to `<dir>/outer`, so `data/outer/egress.rs` must be caught; got {violations:?}"
    );
}

#[test]
fn a_conditional_path_in_an_inline_module_falls_back_to_the_inline_default() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        (
            "data/holder.rs",
            "mod outer { #[cfg_attr(windows, path = \"decoy.rs\")] mod egress; }\n",
        ),
        ("data/outer/decoy.rs", "pub fn benign() {}\n"),
        ("data/outer/egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("data/outer/egress.rs") && line.contains("std::net::")),
        "a conditional `#[path]` inside an inline module must scan the inline default `data/outer/egress.rs`; got {violations:?}"
    );
}

#[test]
fn nested_inline_modules_advance_the_directory_for_plain_children() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        ("data/holder.rs", "mod a { mod b { mod c; } }\n"),
        ("data/a/b/c.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("data/a/b/c.rs") && line.contains("std::net::")),
        "nested inline modules must compose (`mod a {{ mod b {{ mod c; }} }}` → `data/a/b/c.rs`); got {violations:?}"
    );
}

#[test]
fn a_direct_path_on_an_inline_module_is_relative_to_the_inline_directory() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        (
            "data/holder.rs",
            "mod outer { #[path = \"sub\"] mod inner { mod c; } }\n",
        ),
        ("data/outer/sub/c.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("data/outer/sub/c.rs") && line.contains("std::net::")),
        "a direct `#[path]` on an inline module must resolve under the inline directory (`data/outer/sub`); got {violations:?}"
    );
}

#[test]
fn a_benign_direct_inline_path_tree_is_clean() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        (
            "data/holder.rs",
            "mod outer { #[path = \"egress.rs\"] mod deep; }\n",
        ),
        ("data/outer/egress.rs", "pub fn benign() {}\n"),
    ]);
    assert!(
        violations.is_empty(),
        "a benign inline `#[path]` tree must produce no violations (no re-traversal from the restored directory); got {violations:?}"
    );
}

#[test]
fn a_benign_conditional_inline_path_tree_is_clean() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        (
            "data/holder.rs",
            "mod outer { #[cfg_attr(windows, path = \"decoy.rs\")] mod egress; }\n",
        ),
        ("data/outer/decoy.rs", "pub fn benign() {}\n"),
        ("data/outer/egress.rs", "pub fn benign() {}\n"),
    ]);
    assert!(
        violations.is_empty(),
        "a benign conditional inline `#[path]` tree must produce no violations; got {violations:?}"
    );
}

#[test]
fn a_benign_nested_inline_tree_is_clean() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        ("data/holder.rs", "mod a { mod b { mod c; } }\n"),
        ("data/a/b/c.rs", "pub fn benign() {}\n"),
    ]);
    assert!(
        violations.is_empty(),
        "a benign nested-inline tree must produce no violations; got {violations:?}"
    );
}

#[test]
fn a_malicious_direct_inline_path_reports_one_violation() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        (
            "data/holder.rs",
            "mod outer { #[path = \"egress.rs\"] mod deep; }\n",
        ),
        (
            "data/outer/egress.rs",
            "pub fn egress() { let _ = UdpSocket; }\n",
        ),
    ]);
    assert_eq!(
        violations.len(),
        1,
        "the malicious inline `#[path]` tree must report exactly one violation; got {violations:?}"
    );
    assert!(
        violations[0].contains("data/outer/egress.rs"),
        "the single violation must name the compiled path; got {violations:?}"
    );
}

#[test]
fn a_malicious_conditional_inline_path_reports_one_violation() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/holder.rs\");\n",
        ),
        (
            "data/holder.rs",
            "mod outer { #[cfg_attr(windows, path = \"decoy.rs\")] mod egress; }\n",
        ),
        ("data/outer/decoy.rs", "pub fn benign() {}\n"),
        (
            "data/outer/egress.rs",
            "pub fn egress() { let _ = UdpSocket; }\n",
        ),
    ]);
    assert_eq!(
        violations.len(),
        1,
        "the malicious conditional inline tree must report exactly one violation; got {violations:?}"
    );
    assert!(
        violations[0].contains("data/outer/egress.rs"),
        "the single violation must name the compiled path; got {violations:?}"
    );
}

#[test]
fn a_conditional_path_with_a_live_candidate_and_missing_default_stays_clean() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../probe-data/holder.rs\");\n",
        ),
        (
            "probe-data/holder.rs",
            "#[cfg_attr(windows, path = \"decoy.rs\")]\nmod egress;\n",
        ),
        ("probe-data/decoy.rs", "pub fn benign() {}\n"),
    ]);
    assert!(
        violations.is_empty(),
        "a live conditional-path candidate makes a missing default unshippable, so no violation is reported; got {violations:?}"
    );
}

#[test]
fn a_package_tree_conditional_path_with_a_live_candidate_stays_clean() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "#[cfg_attr(unix, path = \"real_unix.rs\")]\nmod x;\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/real_unix.rs"),
        "pub fn real() {}\n",
    )
    .expect("real_unix.rs");

    let violations = scan_root(root);
    assert!(
        violations.is_empty(),
        "a package-tree file with a live conditional-path candidate and no default must stay clean; got {violations:?}"
    );
}

#[test]
fn a_build_script_sibling_source_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri")).expect("src-tauri dir");
    std::fs::write(
        root.join("src-tauri/build.rs"),
        "mod build_support;\nfn main() {}\n",
    )
    .expect("build.rs");
    std::fs::write(
        root.join("src-tauri/build_support.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("build_support.rs");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/build_support.rs") && line.contains("std::net::")
        }),
        "a build script's package tree must be scanned, so a sibling module is read; got {violations:?}"
    );
}

#[test]
fn an_include_outside_the_source_directory_is_followed() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::create_dir_all(root.join("src-tauri/generated")).expect("generated dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "include!(\"../generated/payload.inc\");\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/generated/payload.inc"),
        "use std::net::TcpStream;\n",
    )
    .expect("payload.inc");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/generated/payload.inc") && line.contains("std::net::")
        }),
        "a literal `include!` target outside the source directory must still be followed; got {violations:?}"
    );
}

#[test]
fn an_included_file_outside_the_package_resolves_its_child_module_beside_it() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/payload.inc\");\n",
        ),
        ("data/payload.inc", "mod child;\n"),
        ("data/child.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("data/child.rs") && line.contains("std::net::")),
        "an included file outside the package must resolve `mod child;` beside itself; got {violations:?}"
    );
}

#[test]
fn a_nested_include_mod_include_chain_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "include!(\"../../data/payload.inc\");\n",
        ),
        ("data/payload.inc", "mod child;\n"),
        ("data/child.rs", "include!(\"nested.inc\");\n"),
        ("data/nested.inc", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("data/nested.inc") && line.contains("std::net::")),
        "an include → mod → include chain outside the package must be followed; got {violations:?}"
    );
}

#[test]
fn a_cross_file_include_alias_resolves_its_child_module_beside_the_include() {
    let violations = scan_files(&[
        ("src-tauri/src/lib.rs", "mod alias;\nmod caller;\n"),
        ("src-tauri/src/alias.rs", "pub use std::include as inc;\n"),
        (
            "src-tauri/src/caller.rs",
            "use crate::alias::inc;\ninc!(\"../../data/payload.inc\");\n",
        ),
        ("data/payload.inc", "mod child;\n"),
        ("data/child.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("data/child.rs") && line.contains("std::net::")),
        "an include reached through a cross-file alias must resolve `mod child;` beside the included file; got {violations:?}"
    );
}

#[test]
fn a_path_module_file_resolves_its_child_module_beside_it() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[path = \"../../generated/holder.rs\"]\nmod holder;\n",
        ),
        ("generated/holder.rs", "mod child;\n"),
        ("generated/child.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("generated/child.rs") && line.contains("std::net::")),
        "a `#[path]`-reached file must resolve its plain `mod child;` beside itself; got {violations:?}"
    );
}

#[test]
fn a_gated_missing_module_in_a_path_reached_file_is_skipped() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[path = \"../../generated/holder.rs\"]\nmod holder;\n",
        ),
        ("generated/holder.rs", "#[cfg(windows)]\nmod absent;\n"),
    ]);
    assert!(
        violations.is_empty(),
        "a cfg-gated plain module whose source is absent may be compiled out and must be skipped; got {violations:?}"
    );
}

#[test]
fn an_ungated_missing_module_in_a_path_reached_file_fails_closed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[path = \"../../generated/holder.rs\"]\nmod holder;\n",
        ),
        ("generated/holder.rs", "mod absent;\n"),
    ]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("generated/absent.rs") && line.contains("failing closed")),
        "an ungated plain module in a `#[path]`-reached file whose source is absent must fail closed naming it; got {violations:?}"
    );
}

#[test]
fn comments_and_computed_includes_do_not_fail_closed() {
    let violations = scan_files(&[(
        "src-tauri/src/lib.rs",
        "// mod fake_comment;\n// include!(\"fake_comment_include.rs\");\nfn inert() { let text = \"mod fake_string;\"; let _ = text; }\ninclude!(concat!(env!(\"OUT_DIR\"), \"/generated.rs\"));\n",
    )]);
    assert!(
        violations.is_empty(),
        "module text in comments or strings and a computed `include!` must not fail closed; got {violations:?}"
    );
}

#[test]
fn a_tsx_frontend_shape_is_rejected() {
    let violations = scan_tree(&[("src/App.tsx", "const response = await fetch (endpoint);\n")]);
    assert!(
        violations.iter().any(|line| line.contains("fetch (")),
        "a `.tsx` source calling `await fetch (` must be rejected by name; got {violations:?}"
    );
}

#[test]
fn the_vendored_heif_declares_ureq_only_at_build_time() {
    let document: Value = toml::from_str(&read_repo_file(VENDOR_MANIFEST))
        .expect("the vendored manifest is valid TOML");
    let build = document
        .get("build-dependencies")
        .and_then(Value::as_table)
        .expect("the vendored manifest declares [build-dependencies]");
    assert!(
        build.contains_key("ureq"),
        "{VENDOR_MANIFEST} must declare `ureq` under [build-dependencies]; the codec download runs at build time"
    );
    let normal = document
        .get("dependencies")
        .and_then(Value::as_table)
        .expect("the vendored manifest declares [dependencies]");
    assert!(
        !normal.contains_key("ureq"),
        "{VENDOR_MANIFEST} must not declare `ureq` under [dependencies]; a normal dependency would link an HTTP client into the shipped binary"
    );
}

#[test]
fn a_vendored_normal_dependency_is_rejected_by_path_and_name() {
    let manifest = read_repo_file(VENDOR_MANIFEST);
    assert!(
        manifest.contains("[dependencies.image]"),
        "the fixture mutation relies on the vendored manifest declaring [dependencies.image]"
    );
    let mutated = manifest.replace(
        "[dependencies.image]",
        "[dependencies.reqwest]\nversion = \"0.13\"\n\n[dependencies.image]",
    );
    let violations = scan_manifest(VENDOR_MANIFEST, &mutated);
    assert!(
        violations.iter().any(|line| {
            line.contains(VENDOR_MANIFEST)
                && line.contains("HTTP-capable")
                && line.contains("reqwest")
        }),
        "a normal `reqwest` dependency in the vendored manifest must fail naming reqwest and the manifest path; got {violations:?}"
    );
}

#[test]
fn the_vendored_manifest_scans_clean_with_ureq_build_only() {
    let violations = scan_manifest(VENDOR_MANIFEST, &read_repo_file(VENDOR_MANIFEST));
    assert!(
        violations.is_empty(),
        "the committed vendored manifest must scan clean, with `ureq` accepted under build-dependencies; got {violations:?}"
    );
}

#[test]
fn the_committed_tree_scans_every_path_package_manifest() {
    let metadata = cargo_metadata_locked()
        .unwrap_or_else(|violations| panic!("cargo metadata --locked failed: {violations:?}"));
    let manifests = path_package_manifests(&metadata).unwrap_or_else(|violations| {
        panic!("could not list path package manifests: {violations:?}")
    });
    for expected in [MANIFEST, VENDOR_MANIFEST] {
        assert!(
            manifests.iter().any(|path| path == expected),
            "the dependency scan must read {expected}; path packages were {manifests:?}"
        );
    }
}

#[test]
fn a_target_scoped_sub_table_dependency_is_rejected() {
    let manifest = "[dependencies]\nserde = \"1\"\n\n[target.'cfg(unix)'.dependencies.reqwest]\nversion = \"0.13\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations.iter().any(|line| line.contains("reqwest")),
        "a `[target.'cfg(unix)'.dependencies.reqwest]` sub-table must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_bracketed_window_fetch_is_rejected() {
    let violations = scan_tree(&[("src/api.ts", "const request = window[\"fetch\"];\n")]);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("window[\"fetch\"]")),
        "`window[\"fetch\"]` must be rejected by name; got {violations:?}"
    );
}

#[test]
fn a_parenthesised_fetch_reference_is_rejected() {
    let violations = scan_tree(&[("src/api.ts", "const request = (fetch);\n")]);
    assert!(
        violations.iter().any(|line| line.contains("(fetch)")),
        "a parenthesised `(fetch)` reference must be rejected by name; got {violations:?}"
    );
}

// ---------------------------------------------------------------------------
// Regression: token-shape bypasses (verifier holes, 2026-12-10)
// ---------------------------------------------------------------------------

#[test]
fn an_include_with_whitespace_before_the_parenthesis_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "include! (\"egress_inc.rs\");\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/egress_inc.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("egress_inc.rs");

    let violations = scan_root(root);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("src-tauri/src/egress_inc.rs") && line.contains("std::net::")),
        "an `include! (\"…\")` with whitespace before `(` must be scanned; got {violations:?}"
    );
}

#[test]
fn a_single_quoted_package_rename_in_the_vendored_manifest_is_rejected() {
    let manifest = read_repo_file(VENDOR_MANIFEST);
    assert!(
        manifest.contains("[dependencies.image]"),
        "the fixture mutation relies on the vendored manifest declaring [dependencies.image]"
    );
    let mutated = manifest.replace(
        "[dependencies.image]",
        "[dependencies]\nclient = { package = 'reqwest', version = \"0.13\" }\n\n[dependencies.image]",
    );
    let violations = scan_manifest(VENDOR_MANIFEST, &mutated);
    assert!(
        violations.iter().any(|line| {
            line.contains(VENDOR_MANIFEST)
                && line.contains("HTTP-capable")
                && line.contains("reqwest")
        }),
        "a single-quoted `package = 'reqwest'` rename in the vendored manifest must fail naming reqwest and the manifest path; got {violations:?}"
    );
}

#[test]
fn a_target_inline_dependencies_table_is_rejected() {
    let manifest = "[dependencies]\nserde = \"1\"\n\n[target.'cfg(unix)']\ndependencies = { reqwest = \"0.13\" }\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations.iter().any(|line| line.contains("reqwest")),
        "an inline `dependencies = {{ reqwest = \"0.13\" }}` under [target.'cfg(unix)'] must be rejected by name; got {violations:?}"
    );
}

// ---------------------------------------------------------------------------
// Regression: AST-walk bypasses (verifier holes, 2026-12-10)
// ---------------------------------------------------------------------------

#[test]
fn every_include_delimiter_and_literal_form_is_scanned() {
    for (shape, declaration, target) in [
        (
            "braces",
            "include! {\"egress_brace.rs\"}\n",
            "egress_brace.rs",
        ),
        (
            "brackets",
            "include![ \"egress_bracket.rs\" ];\n",
            "egress_bracket.rs",
        ),
        (
            "parentheses",
            "include! ( \"egress_paren.rs\" );\n",
            "egress_paren.rs",
        ),
        (
            "raw string",
            "include!(r#\"egress_raw_str.rs\"#);\n",
            "egress_raw_str.rs",
        ),
    ] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
        std::fs::write(root.join("src-tauri/src/lib.rs"), declaration).expect("lib.rs");
        std::fs::write(
            root.join("src-tauri/src").join(target),
            "use std::net::TcpStream;\n",
        )
        .expect("included source");

        let violations = scan_root(root);
        let expected = format!("src-tauri/src/{target}");
        assert!(
            violations
                .iter()
                .any(|line| line.contains(&expected) && line.contains("std::net::")),
            "an `include!` written with {shape} must reach {target}; got {violations:?}"
        );
    }
}

#[test]
fn an_unparsable_rust_source_fails_closed() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), "this is not Rust {{{\n").expect("lib.rs");

    let violations = scan_root(root);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("src-tauri/src/lib.rs") && line.contains("failing closed")),
        "a source that cannot be parsed must fail closed naming the path; got {violations:?}"
    );
}

// ---------------------------------------------------------------------------
// Regression: reachability and conditional-attribute bypasses
// (verifier holes, retry 5, 2026-12-10)
// ---------------------------------------------------------------------------

#[test]
fn an_include_target_with_a_non_rust_extension_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "include!(\"net_include.inc\");\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/net_include.inc"),
        "use std::net::TcpStream;\n",
    )
    .expect("net_include.inc");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/net_include.inc") && line.contains("std::net::")
        }),
        "an `include!` target named `.inc` must be scanned by path, not skipped by extension; got {violations:?}"
    );
}

#[test]
fn a_missing_literal_include_target_fails_closed() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "include!(\"missing_payload.rs\");\n",
    )
    .expect("lib.rs");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/missing_payload.rs")
                && line.contains("does not exist")
                && line.contains("failing closed")
        }),
        "a literal `include!` of a missing file must fail closed naming the target; got {violations:?}"
    );
}

#[test]
fn a_network_primitive_in_a_vendored_target_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("root src dir");
    std::fs::create_dir_all(root.join("src-tauri/vendor/foo/src")).expect("vendor src dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), "pub fn run() {}\n").expect("root lib");
    std::fs::write(
        root.join("src-tauri/vendor/foo/src/lib.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("vendor lib");
    std::fs::write(root.join("src-tauri/vendor/foo/build.rs"), "fn main() {}\n")
        .expect("vendor build");

    let root_json = serde_json::to_string(&root.display().to_string())
        .expect("the temp root path encodes as a JSON string");
    let root_json = root_json
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .expect("serde_json encodes a string with surrounding quotes");
    let metadata = format!(
        r#"{{
            "packages": [
                {{
                    "id": "root",
                    "name": "heic-image-converter",
                    "source": null,
                    "manifest_path": "{root_json}/src-tauri/Cargo.toml",
                    "build": null,
                    "targets": [
                        {{ "src_path": "{root_json}/src-tauri/src/lib.rs" }}
                    ]
                }},
                {{
                    "id": "foo",
                    "name": "foo",
                    "source": null,
                    "manifest_path": "{root_json}/src-tauri/vendor/foo/Cargo.toml",
                    "build": null,
                    "targets": [
                        {{ "src_path": "{root_json}/src-tauri/vendor/foo/src/lib.rs" }}
                    ]
                }}
            ],
            "resolve": {{ "root": "root", "nodes": [] }}
        }}"#
    );

    let targets = path_package_scan_targets(&metadata)
        .unwrap_or_else(|violations| panic!("scan targets failed: {violations:?}"));
    assert!(
        targets
            .iter()
            .any(|target| target.own_file.ends_with("vendor/foo/src/lib.rs")),
        "the vendored crate's lib target must be a scan target; got {targets:?}"
    );
    assert!(
        targets
            .iter()
            .any(|target| target.own_file.ends_with("vendor/foo/build.rs") && target.build_script),
        "a path package's beside-the-manifest `build.rs` must be a build-script target; got {targets:?}"
    );

    let (_, violations) = rust_sources_from_targets(root, &targets);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/vendor/foo/src/lib.rs") && line.contains("std::net::")
        }),
        "a network primitive in a vendored target source must fail naming its path; got {violations:?}"
    );
}

#[test]
fn the_committed_tree_scans_every_path_package_target() {
    let metadata = cargo_metadata_locked()
        .unwrap_or_else(|violations| panic!("cargo metadata --locked failed: {violations:?}"));
    let targets = path_package_scan_targets(&metadata)
        .unwrap_or_else(|violations| panic!("scan targets failed: {violations:?}"));
    for expected in [
        "src-tauri/src/lib.rs",
        "src-tauri/build.rs",
        "src-tauri/vendor/heif-rs/src/lib.rs",
        "src-tauri/vendor/heif-rs/build.rs",
    ] {
        assert!(
            targets
                .iter()
                .any(|target| target.own_file.ends_with(expected)),
            "the scan targets must include {expected}; got {targets:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Regression: qualified include aliases and transport crates
// (verifier holes, rescue attempt, 2026-12-10)
// ---------------------------------------------------------------------------

/// Writes a synthetic crate whose `lib.rs` is `declaration` and which contains a
/// `target` file importing `std::net::TcpStream`, then returns the walk's
/// violations. A followed include must name `target` and the `std::net::` token.
fn scan_include_declaration(declaration: &str, target: &str) -> Vec<String> {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), declaration).expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src").join(target),
        "use std::net::TcpStream;\n",
    )
    .expect("included source");
    scan_root(root)
}

#[test]
fn a_std_qualified_include_macro_is_followed() {
    let target = "egress_qualified_std.rs";
    let violations =
        scan_include_declaration("std::include!(\"egress_qualified_std.rs\");\n", target);
    assert!(
        violations
            .iter()
            .any(|line| line.contains(target) && line.contains("std::net::")),
        "`std::include!(\"…\")` must be followed by its last path segment; got {violations:?}"
    );
}

#[test]
fn a_leading_colon_qualified_include_macro_is_followed() {
    let target = "egress_qualified_leading_colon.rs";
    let violations = scan_include_declaration(
        "::std::include!(\"egress_qualified_leading_colon.rs\");\n",
        target,
    );
    assert!(
        violations
            .iter()
            .any(|line| line.contains(target) && line.contains("std::net::")),
        "`::std::include!(\"…\")` must be followed by its last path segment; got {violations:?}"
    );
}

#[test]
fn an_aliased_include_macro_is_followed() {
    let target = "egress_alias_include.rs";
    let violations = scan_include_declaration(
        "use std::include as inc;\ninc!(\"egress_alias_include.rs\");\n",
        target,
    );
    assert!(
        violations
            .iter()
            .any(|line| line.contains(target) && line.contains("std::net::")),
        "`use std::include as inc; inc!(\"…\")` must follow the alias; got {violations:?}"
    );
}

#[test]
fn an_include_alias_chain_and_group_import_are_followed() {
    for (shape, declaration, target) in [
        (
            "chain",
            "use std::include as inc;\nuse inc as inc2;\ninc2!(\"egress_alias_chain.rs\");\n",
            "egress_alias_chain.rs",
        ),
        (
            "group",
            "use std::{include as inc, fmt};\nconst _FORMAT: fmt::Arguments = format_args!(\"x\");\ninc!(\"egress_alias_group.rs\");\n",
            "egress_alias_group.rs",
        ),
    ] {
        let violations = scan_include_declaration(declaration, target);
        assert!(
            violations
                .iter()
                .any(|line| line.contains(target) && line.contains("std::net::")),
            "an include reached through a {shape} alias must be followed at {target}; got {violations:?}"
        );
    }
}

#[test]
fn a_direct_h2_dependency_is_rejected_by_name() {
    let manifest = "[dependencies]\nserde = \"1\"\nh2 = \"0.4\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("[dependencies]") && line.contains("h2")),
        "a direct `h2 = \"0.4\"` dependency must be rejected by name; got {violations:?}"
    );
}

#[test]
fn every_transport_crate_in_the_deny_set_is_rejected() {
    for package in [
        "h2",
        "http",
        "http-body",
        "http-body-util",
        "tungstenite",
        "tokio-tungstenite",
        "websocket",
        "async-tungstenite",
        "rustls",
        "tokio-rustls",
        "native-tls",
    ] {
        let manifest = format!("[dependencies]\nserde = \"1\"\n{package} = \"1\"\n");
        let violations = scan_manifest(MANIFEST, &manifest);
        assert!(
            violations.iter().any(|line| line.contains(package)),
            "a direct `{package}` dependency must be rejected by name; got {violations:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Regression: cross-file `include!` alias re-exports
// (verifier hole, rescue attempt 2, 2026-12-10)
// ---------------------------------------------------------------------------

/// Writes a synthetic crate from `(repo-relative path, text)` pairs and returns
/// the walk's violations. The pairs build the whole fixture so a module, a
/// re-export and a call site can live in different files.
fn scan_files(files: &[(&str, &str)]) -> Vec<String> {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    for (path, text) in files {
        let full = root.join(path);
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent).expect("fixture directory");
        }
        std::fs::write(full, text).expect("fixture source");
    }
    scan_root(root)
}

const CROSS_FILE_PAYLOAD: &str = "src-tauri/src/egress_payload.inc";

const CROSS_FILE_PAYLOAD_TEXT: &str =
    "pub fn egress() { let _ = std::net::TcpStream::connect(\"93.184.216.34:80\"); }\n";

fn assert_payload_named(violations: &[String], context: &str) {
    assert!(
        violations
            .iter()
            .any(|line| line.contains(CROSS_FILE_PAYLOAD) && line.contains("TcpStream")),
        "{context} must be followed to {CROSS_FILE_PAYLOAD} and fail naming it; got {violations:?}"
    );
}

#[test]
fn an_include_alias_reexported_from_another_file_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod include_via_reexport;\nmod reexport_alias;\n",
        ),
        (
            "src-tauri/src/reexport_alias.rs",
            "pub use std::include as inc;\n",
        ),
        (
            "src-tauri/src/include_via_reexport.rs",
            "use crate::reexport_alias::inc;\ninc!(\"egress_payload.inc\");\n",
        ),
        (CROSS_FILE_PAYLOAD, CROSS_FILE_PAYLOAD_TEXT),
    ]);
    assert_payload_named(
        &violations,
        "`pub use std::include as inc;` in one file and `use crate::reexport_alias::inc; inc!(…)` in another",
    );
}

#[test]
fn a_two_hop_cross_file_include_alias_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod alias_a;\nmod alias_b;\nmod alias_caller;\n",
        ),
        ("src-tauri/src/alias_a.rs", "pub use std::include as a;\n"),
        ("src-tauri/src/alias_b.rs", "pub use crate::a as b;\n"),
        (
            "src-tauri/src/alias_caller.rs",
            "use crate::alias_b::b;\nb!(\"egress_payload.inc\");\n",
        ),
        (CROSS_FILE_PAYLOAD, CROSS_FILE_PAYLOAD_TEXT),
    ]);
    assert_payload_named(
        &violations,
        "a cross-file alias chain (`a` re-exported as `b`)",
    );
}

#[test]
fn an_include_alias_imported_through_a_glob_reexport_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod glob_holder;\nmod glob_caller;\n",
        ),
        (
            "src-tauri/src/glob_holder.rs",
            "pub use std::include as ginc;\n",
        ),
        (
            "src-tauri/src/glob_caller.rs",
            "use crate::glob_holder::*;\nginc!(\"egress_payload.inc\");\n",
        ),
        (CROSS_FILE_PAYLOAD, CROSS_FILE_PAYLOAD_TEXT),
    ]);
    assert_payload_named(
        &violations,
        "an alias bound in one file and imported through `use …::*;` in another",
    );
}

#[test]
fn an_include_alias_declared_in_an_inline_module_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod holder {\n    pub use std::include as im;\n}\nmod inline_caller;\n",
        ),
        (
            "src-tauri/src/inline_caller.rs",
            "use crate::holder::im;\nim!(\"egress_payload.inc\");\n",
        ),
        (CROSS_FILE_PAYLOAD, CROSS_FILE_PAYLOAD_TEXT),
    ]);
    assert_payload_named(
        &violations,
        "an alias re-exported from an inline module in another file",
    );
}

#[test]
fn a_reexported_include_alias_imported_under_a_new_name_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod reexport_alias;\nmod rename_caller;\n",
        ),
        (
            "src-tauri/src/reexport_alias.rs",
            "pub use std::include as inc;\n",
        ),
        (
            "src-tauri/src/rename_caller.rs",
            "use crate::reexport_alias::inc as again;\nagain!(\"egress_payload.inc\");\n",
        ),
        (CROSS_FILE_PAYLOAD, CROSS_FILE_PAYLOAD_TEXT),
    ]);
    assert_payload_named(
        &violations,
        "a re-exported alias imported again under a different name",
    );
}

#[test]
fn a_pub_restricted_include_alias_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod restricted;\nmod restricted_caller;\n",
        ),
        (
            "src-tauri/src/restricted.rs",
            "pub(crate) use std::include as pri;\n",
        ),
        (
            "src-tauri/src/restricted_caller.rs",
            "use crate::restricted::pri;\npri!(\"egress_payload.inc\");\n",
        ),
        (CROSS_FILE_PAYLOAD, CROSS_FILE_PAYLOAD_TEXT),
    ]);
    assert_payload_named(
        &violations,
        "a `pub(crate) use` alias resolved across files",
    );
}

#[test]
fn an_include_reached_through_an_extern_crate_rename_is_followed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "extern crate std as s;\ns::include!(\"egress_payload.inc\");\n",
        ),
        (CROSS_FILE_PAYLOAD, CROSS_FILE_PAYLOAD_TEXT),
    ]);
    assert_payload_named(
        &violations,
        "`extern crate std as s; s::include!(…)` matched by its last path segment",
    );
}

// ---------------------------------------------------------------------------
// Regression: trailing-comma and malformed `include!` argument lists
// (verifier hole, final targeted fix 2026-12-10)
// ---------------------------------------------------------------------------

#[test]
fn a_trailing_comma_in_an_include_literal_list_is_still_followed() {
    for (shape, declaration, target) in [
        (
            "paren",
            "include!(\"egress_trailing_paren.rs\",);\n",
            "egress_trailing_paren.rs",
        ),
        (
            "bracket",
            "include![\"egress_trailing_bracket.rs\",];\n",
            "egress_trailing_bracket.rs",
        ),
        (
            "brace",
            "include! {\"egress_trailing_brace.rs\",}\n",
            "egress_trailing_brace.rs",
        ),
        (
            "qualified",
            "std::include!(\"egress_trailing_qualified.rs\",);\n",
            "egress_trailing_qualified.rs",
        ),
        (
            "raw string with a trailing comma",
            "include!(r#\"egress_trailing_raw.rs\"#,);\n",
            "egress_trailing_raw.rs",
        ),
    ] {
        let violations = scan_include_declaration(declaration, target);
        let expected = format!("src-tauri/src/{target}");
        assert!(
            violations
                .iter()
                .any(|line| line.contains(&expected) && line.contains("std::net::")),
            "an `include!` with a trailing comma written with {shape} delimiters must reach {expected}; got {violations:?}"
        );
    }
}

#[test]
fn a_malformed_multi_literal_include_fails_closed_naming_the_site() {
    let violations = scan_files(&[(
        "src-tauri/src/lib.rs",
        "include!(\"egress_first.rs\", \"egress_second.rs\");\n",
    )]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/lib.rs")
                && line.contains("malformed `include!`")
                && line.contains("failing closed")
        }),
        "an `include!` with more than one literal argument must fail closed naming the site; got {violations:?}"
    );
}

#[test]
fn an_escaped_include_path_is_unescaped_before_resolution() {
    let violations = scan_include_declaration("include!(\"\\u{78}.inc\",);\n", "x.inc");
    assert!(
        violations
            .iter()
            .any(|line| line.contains("src-tauri/src/x.inc") && line.contains("std::net::")),
        "an escaped include path must resolve to the unescaped file `x.inc` and be scanned; got {violations:?}"
    );
}

#[test]
fn a_cross_file_include_alias_with_a_missing_target_fails_closed() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod include_via_reexport;\nmod reexport_alias;\n",
        ),
        (
            "src-tauri/src/reexport_alias.rs",
            "pub use std::include as inc;\n",
        ),
        (
            "src-tauri/src/include_via_reexport.rs",
            "use crate::reexport_alias::inc;\ninc!(\"missing_cross_file_payload.inc\");\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/missing_cross_file_payload.inc")
                && line.contains("does not exist")
                && line.contains("failing closed")
        }),
        "a cross-file alias whose literal target is missing must fail closed naming it; got {violations:?}"
    );
}
