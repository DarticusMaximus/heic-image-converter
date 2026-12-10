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
//! - Rust source: each crate is parsed into an AST and walked from every
//!   compiled target of every path package (`cargo metadata`'s `targets[].src_path`,
//!   including test targets) plus each package's build script. Every file the
//!   walk reaches through `mod` (inline or file-backed), `#[path]` (including a
//!   `path` nested in `cfg_attr`), or a literal `include!` is read, parsed with
//!   `syn` and token-scanned as Rust **regardless of its file extension**, so an
//!   `#[path = "payload.inc"]` target is covered. Child modules are resolved
//!   the way rustc resolves them: beside a crate root or a `mod.rs`, under a
//!   stem-named directory for an ordinary `foo.rs`, beside the included file for
//!   a file reached by `include!` (an included file owns its directory, whatever
//!   its extension or nesting depth), and under the literal path for a `#[path]`
//!   on an inline module. Every `path` a declaration carries — direct or nested
//!   in `cfg_attr`, including several cfg-selected alternatives — is followed
//!   when it exists, because the configuration is not evaluated; the default
//!   location is followed too, since a false predicate falls back to it. An
//!   ungated `mod` that resolves to no source file fails closed naming the
//!   candidates; one carrying `#[cfg]`/`#[cfg_attr]` may have been compiled out
//!   and is skipped. `include!` is recognised by
//!   the last segment of its path, so `std::include!` and `::std::include!` are
//!   followed too, and a `use ...::include as alias;` binding marks `alias!` the
//!   same way. Alias resolution is global across the walk: every `use`/`pub use`
//!   binding reached in any file contributes to one shared set, resolved to a
//!   fixpoint, so a re-export in one file marks the alias at a call site in
//!   another (including a name imported through a glob re-export). It is
//!   deliberately over-approximating and does not resolve module paths; the
//!   worst case is a user macro named like an alias whose literal argument is
//!   read and fails closed. Files are deduplicated by
//!   canonical path and reach kind, so a file reached both as a module and as an
//!   `include!` target is walked under both directory rules. A reached file that
//!   cannot be read or parsed, and a literal
//!   `include!` whose target does not exist, fail the gate rather than being
//!   skipped. `include!` is parsed as a comma-separated literal list, so an
//!   optional trailing comma is followed. A list that yields zero or several
//!   literals, or a string literal followed by tokens that are not a list, is
//!   malformed and fails closed rather than being skipped.
//!   Not covered: code produced by macro expansion (a `macro_rules!`
//!   body that emits `mod`/`include!`, or a build-script-written file), and an
//!   `include!` whose argument is computed (`concat!`, `env!`, …) rather than a
//!   string literal. Source the static parse cannot name is source this tripwire
//!   cannot certify. A package's build script is scanned the same way, with one
//!   documented exception: it may use an HTTP client its package declares under
//!   `[build-dependencies]`, which the manifest rule already accepts as a
//!   build-time fact. This tree declares `ureq` for the vendored codec download,
//!   so `ureq` is accepted in a declared build script and nowhere else; every
//!   other token, and every module a build script declares, is scanned in full.
//! - Frontend: the TypeScript sources under `src/` are scanned for fetch,
//!   WebSocket, XHR, beacon and EventSource shapes in a separate pass.
//!
//! It does not read `src/index.html`, CSS `url(…)` values, or FFI calls such as
//! `libc::socket` and `getaddrinfo` reached through a dependency. The runtime
//! audit over the packaged artifact is authoritative; this gate is a cheap
//! regression tripwire for the common case, not certification of the runtime
//! claim.
//!
//! The scanner is a pure function over `(path, text)` pairs, so every rule is
//! testable without touching the real files. The dependency graph is checked as
//! a pure function over `cargo metadata` JSON, so a rename is testable without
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

/// A walk root: a compiled target's source or a package's build script. A build
/// script is scanned like any other Rust file except that it may use an HTTP
/// client its package declares under `[build-dependencies]` — see
/// `scan_build_script_source`.
#[derive(Debug)]
struct WalkRoot {
    path: PathBuf,
    build_script: bool,
}

impl WalkRoot {
    fn source(path: PathBuf) -> Self {
        Self {
            path,
            build_script: false,
        }
    }

    fn build_script(path: PathBuf) -> Self {
        Self {
            path,
            build_script: true,
        }
    }
}

/// The compiled roots of every path package (`source` is null): each target's
/// `src_path`, including test targets, plus the package's build script (the
/// metadata `build` path when set, otherwise a beside-the-manifest `build.rs`).
/// The root crate is a path package too, so this subsumes its three conventional
/// roots and adds the vendored crate's lib, tests and build script.
fn path_package_target_roots(metadata_json: &str) -> Result<Vec<WalkRoot>, Vec<String>> {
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

    let mut roots = BTreeSet::new();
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
        let Some(targets) = package.get("targets").and_then(serde_json::Value::as_array) else {
            return Err(vec![format!(
                "{manifest_path}: a path package has no targets; failing closed"
            )]);
        };
        if targets.is_empty() {
            return Err(vec![format!(
                "{manifest_path}: a path package has an empty target list; failing closed"
            )]);
        }
        for target in targets {
            let Some(src_path) = target.get("src_path").and_then(serde_json::Value::as_str) else {
                return Err(vec![format!(
                    "{manifest_path}: a target has no source path; failing closed"
                )]);
            };
            let is_build_script = target
                .get("kind")
                .and_then(serde_json::Value::as_array)
                .is_some_and(|kinds| {
                    kinds
                        .iter()
                        .any(|kind| kind.as_str() == Some("custom-build"))
                });
            let root = if is_build_script {
                WalkRoot::build_script(PathBuf::from(src_path))
            } else {
                WalkRoot::source(PathBuf::from(src_path))
            };
            roots.insert((root.path.clone(), root.build_script));
        }

        match package.get("build").and_then(serde_json::Value::as_str) {
            Some(build) => {
                roots.insert((PathBuf::from(build), true));
            }
            None => {
                if let Some(directory) = Path::new(manifest_path).parent() {
                    let candidate = directory.join("build.rs");
                    if candidate.is_file() {
                        roots.insert((candidate, true));
                    }
                }
            }
        }
    }

    if !saw_path_package {
        return Err(vec![format!(
            "{MANIFEST}: `cargo metadata` reported no path packages; failing closed"
        )]);
    }
    if roots.is_empty() {
        return Err(vec![format!(
            "{MANIFEST}: `cargo metadata` reported no path package targets; failing closed"
        )]);
    }
    Ok(roots
        .into_iter()
        .map(|(path, build_script)| WalkRoot { path, build_script })
        .collect())
}

// ---------------------------------------------------------------------------
// Source walk
// ---------------------------------------------------------------------------

/// Every literal in a `#[path = "…"]` attribute, including any supplied through
/// `cfg_attr` (`#[cfg_attr(unix, path = "x.rs")]`), returned as a list rather
/// than a single value. `syn` hands the attribute back as a structured meta tree,
/// so neither quote style nor spacing can hide it, and a nested `cfg_attr` is
/// descended rather than left unread. All alternatives are returned because a
/// set of cfg-selected paths has no single correct answer without evaluating the
/// configuration; following every candidate that exists is the safe
/// over-approximation for a tripwire.
fn path_attribute_candidates(attributes: &[syn::Attribute]) -> Vec<String> {
    let mut candidates = Vec::new();
    for attribute in attributes {
        collect_meta_path_values(&attribute.meta, &mut candidates);
    }
    candidates
}

/// Collects every `path = "…"` value inside one `syn::Meta`, descending
/// `cfg_attr` lists recursively. `cfg_attr(predicate, …)` puts its predicate
/// first and its conditional attributes after it, so the predicate is skipped.
fn collect_meta_path_values(meta: &syn::Meta, candidates: &mut Vec<String>) {
    match meta {
        syn::Meta::NameValue(named) if named.path.is_ident("path") => {
            if let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(literal),
                ..
            }) = &named.value
            {
                candidates.push(literal.value());
            }
        }
        syn::Meta::List(list) if list.path.is_ident("cfg_attr") => {
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return;
            };
            for meta in nested.iter().skip(1) {
                collect_meta_path_values(meta, candidates);
            }
        }
        _ => {}
    }
}

/// Whether a module declaration is gated by `#[cfg(…)]` or `#[cfg_attr(…)]`, so
/// a missing source file may mean the module was compiled out rather than lost.
fn is_cfg_gated(attributes: &[syn::Attribute]) -> bool {
    attributes
        .iter()
        .any(|attribute| attribute.path().is_ident("cfg") || attribute.path().is_ident("cfg_attr"))
}

/// How a file was reached, because rustc resolves its child modules differently
/// for each: a compiled target root and a file spliced in by `include!` own
/// their directory (children sit beside them), while a file loaded through `mod`
/// or `#[path]` follows the stem-named or `mod.rs` rule.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    Root,
    Module,
    Include,
}

impl Reach {
    /// One bit per reach kind, so a file reached several ways is walked under
    /// each directory rule rather than only the first.
    fn bit(self) -> u8 {
        match self {
            Reach::Root => 1,
            Reach::Module => 2,
            Reach::Include => 4,
        }
    }

    fn owns_its_directory(self) -> bool {
        matches!(self, Reach::Root | Reach::Include)
    }
}

/// The directory rustc searches for the child modules of the module loaded from
/// `file`: beside a crate root (`lib.rs`, `main.rs`, `build.rs`) or a `mod.rs`,
/// and under a directory named after the stem for any other `foo.rs`.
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

/// One parsed source file's module declarations and `include!` calls, resolved
/// against that file's position. Inline modules push their directory segment, so
/// `mod outer { mod inner; }` in `lib.rs` reaches `outer/inner.rs`, the way rustc
/// resolves it.
struct ModuleCollector<'a> {
    walk: &'a mut SourceWalk,
    file: String,
    file_directory: PathBuf,
    module_directory: PathBuf,
    path_base: PathBuf,
    include_aliases: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for ModuleCollector<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        let name = item.ident.unraw().to_string();
        if let Some((_, items)) = &item.content {
            let outer_module_directory = self.module_directory.clone();
            let outer_path_base = self.path_base.clone();
            // An inline module normally owns a directory named after itself, but
            // `#[path = "…"]` on an inline module retargets its children (rustc
            // appends the literal verbatim to the current module directory).
            // Every cfg-selected alternative is followed, plus the default base,
            // because a false predicate falls back to the default.
            let mut bases = vec![outer_module_directory.join(&name)];
            for path in path_attribute_candidates(&item.attrs) {
                bases.push(outer_module_directory.join(path));
            }
            for base in bases {
                self.module_directory = base.clone();
                self.path_base = base;
                for child in items {
                    self.visit_item(child);
                }
            }
            self.module_directory = outer_module_directory;
            self.path_base = outer_path_base;
            return;
        }

        let gated = is_cfg_gated(&item.attrs);
        let paths = path_attribute_candidates(&item.attrs);
        let candidates: Vec<PathBuf> = if paths.is_empty() {
            vec![
                self.module_directory.join(format!("{name}.rs")),
                self.module_directory.join(&name).join("mod.rs"),
            ]
        } else {
            paths
                .into_iter()
                .map(|path| self.path_base.join(path))
                .collect()
        };
        let mut followed = false;
        for candidate in &candidates {
            if candidate.is_file() {
                self.walk.visit_file(candidate, Reach::Module);
                followed = true;
            }
        }
        if !followed && !gated {
            self.walk.missing_module(&self.file, &name, &candidates);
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

impl ModuleCollector<'_> {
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
                    self.walk.visit_file(&candidate, Reach::Include);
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

/// Every Rust source reachable from the walk's roots, parsed rather than
/// pattern-matched and token-scanned as Rust whatever its extension. A file that
/// cannot be resolved, read or parsed is recorded as a violation: source we
/// cannot prove clean is source we cannot certify.
///
/// `include!` aliases are resolved across the whole walk rather than per file.
/// Each pass collects every `use` binding from every reached file and merges it
/// into one shared set; a binding whose source leaf is `include` or any name
/// already in the set seeds its bound name. The walk repeats until the set stops
/// growing, so a re-export in one file is visible at a call site in another no
/// matter which file the walk reaches first.
struct SourceWalk {
    root: PathBuf,
    seen: BTreeMap<PathBuf, u8>,
    documents: BTreeMap<PathBuf, String>,
    build_scripts: BTreeSet<PathBuf>,
    aliases: BTreeSet<String>,
    bindings: Vec<(String, String)>,
    violations: Vec<String>,
}

impl SourceWalk {
    fn new(root: &Path, roots: &[WalkRoot]) -> Self {
        let build_scripts = roots
            .iter()
            .filter(|root| root.build_script)
            .filter_map(|root| root.path.canonicalize().ok())
            .collect();
        Self {
            root: root.to_path_buf(),
            seen: BTreeMap::new(),
            documents: BTreeMap::new(),
            build_scripts,
            aliases: BTreeSet::from(["include".to_owned()]),
            bindings: Vec::new(),
            violations: Vec::new(),
        }
    }

    /// Walks every root repeatedly, widening the shared `include!` alias set
    /// after each pass, until a pass adds no new alias.
    fn traverse(&mut self, roots: &[WalkRoot]) {
        loop {
            self.seen.clear();
            self.bindings.clear();
            for root in roots {
                if root.path.is_file() {
                    self.visit_file(&root.path, Reach::Root);
                }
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

    fn visit_file(&mut self, file: &Path, reach: Reach) {
        let Ok(canonical) = file.canonicalize() else {
            self.violations.push(format!(
                "{}: could not be resolved; failing closed",
                self.relative(file)
            ));
            return;
        };
        // A file can be reached both as a module and as an `include!` target, and
        // the two reaches resolve its child modules differently. Track each
        // reach kind separately so both directory rules are followed; the token
        // scan runs again but duplicate violations are collapsed later.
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
        // A compiled target root and a file reached by a literal `include!` own
        // their directory for child `mod`s: children sit beside them, like a
        // `mod.rs`, never under a stem-named subdirectory. A file reached through
        // `mod`/`#[path]` keeps the normal rules.
        let child_directory = if reach.owns_its_directory() {
            file_directory.clone()
        } else {
            module_directory(&canonical)
        };
        collect_file_use_bindings(&parsed, &mut self.bindings);
        let include_aliases = self.aliases.clone();
        let mut collector = ModuleCollector {
            walk: self,
            file: relative.clone(),
            file_directory: file_directory.clone(),
            module_directory: child_directory,
            path_base: file_directory,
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

/// The conventional crate roots under `src-tauri`. Used by the synthetic-walk
/// tests and as the fallback the committed-tree test does not rely on.
fn conventional_roots(root: &Path) -> Vec<WalkRoot> {
    [
        ("src-tauri/build.rs", true),
        ("src-tauri/src/main.rs", false),
        ("src-tauri/src/lib.rs", false),
    ]
    .into_iter()
    .map(|(entry, build_script)| (root.join(entry), build_script))
    .filter(|(path, _)| path.is_file())
    .map(|(path, build_script)| WalkRoot { path, build_script })
    .collect()
}

/// Every Rust source reachable from the crate roots, keyed by repo-relative path,
/// plus a violation for each file the walk could not prove clean.
fn rust_sources(root: &Path) -> (Vec<(String, String)>, Vec<String>) {
    rust_sources_from_roots(root, &conventional_roots(root))
}

/// Walks every `root` (a compiled target's source or a build script) and returns
/// the reached documents keyed by repo-relative path, plus the walk's own
/// violations.
fn rust_sources_from_roots(
    root: &Path,
    roots: &[WalkRoot],
) -> (Vec<(String, String)>, Vec<String>) {
    let Ok(root) = root.canonicalize() else {
        return (Vec::new(), Vec::new());
    };
    let mut walk = SourceWalk::new(&root, roots);
    walk.traverse(roots);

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

/// Walks `root` and returns every violation the walk produced. The walk itself
/// token-scans each reached file as Rust, so no extension filter stands between
/// a reached file and the rules.
fn scan_root(root: &Path) -> Vec<String> {
    rust_sources(root).1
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
    let (mut documents, mut violations) = rust_sources(&root);
    for path in source_files("src", &["ts", "tsx"]) {
        let relative = path
            .strip_prefix(&root)
            .unwrap_or_else(|_| panic!("{} is outside the repository root", path.display()));
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("could not read {}: {err}", path.display()));
        documents.push((relative.to_string_lossy().replace('\\', "/"), text));
    }
    assert!(
        documents.len() >= 40,
        "the walk found only {} source files; the scan is not covering the shipped tree",
        documents.len()
    );

    let pairs: Vec<(&str, &str)> = documents
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();

    let manifest = read_repo_file(MANIFEST);
    let workspace = workspace_manifest_text();
    violations.extend(scan_tree(&pairs));
    violations.extend(scan_manifest_with_workspace(
        MANIFEST,
        &manifest,
        workspace.as_deref(),
    ));
    match cargo_metadata_locked() {
        Ok(metadata) => {
            violations.extend(scan_dependency_graph(MANIFEST, &metadata));
            match path_package_target_roots(&metadata) {
                Ok(roots) => {
                    let (reached, more) = rust_sources_from_roots(&root, &roots);
                    violations.extend(more);
                    println!(
                        "compiled target roots: {}, sources reached: {}",
                        roots.len(),
                        reached.len()
                    );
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
fn the_source_walk_reaches_build_scripts_and_path_modules() {
    let paths: Vec<String> = rust_sources(&repo_root())
        .0
        .into_iter()
        .map(|(path, _)| path)
        .collect();
    for expected in [
        "src-tauri/build.rs",
        "src-tauri/src/lib.rs",
        "src-tauri/src/codec_artifacts.rs",
        "src-tauri/vendor/heif-rs/build_support.rs",
    ] {
        assert!(
            paths.iter().any(|path| path == expected),
            "the module walk must reach {expected}; walked {paths:?}"
        );
    }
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
fn a_path_module_in_a_sibling_directory_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::create_dir_all(root.join("src-tauri/modules")).expect("modules dir");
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
        violations
            .iter()
            .any(|line| line.contains("src-tauri/modules/egress.rs") && line.contains("std::net::")),
        "a `#[path]` module under a sibling directory must be scanned by path; got {violations:?}"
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
fn a_build_script_child_module_is_scanned() {
    for shape in ["sibling", "mod-rs"] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        std::fs::create_dir_all(root.join("src-tauri")).expect("src-tauri dir");
        std::fs::write(root.join("src-tauri/build.rs"), "mod egress;\n").expect("build.rs");
        let (path, relative) = if shape == "sibling" {
            (root.join("src-tauri/egress.rs"), "src-tauri/egress.rs")
        } else {
            std::fs::create_dir_all(root.join("src-tauri/egress")).expect("module dir");
            (
                root.join("src-tauri/egress/mod.rs"),
                "src-tauri/egress/mod.rs",
            )
        };
        std::fs::write(&path, "use std::net::TcpStream;\n").expect("egress module");

        let violations = scan_root(root);
        assert!(
            violations
                .iter()
                .any(|line| line.contains(relative) && line.contains("std::net::")),
            "a `build.rs` child module in the {shape} shape must be scanned at {relative}; got {violations:?}"
        );
    }
}

#[test]
fn a_nested_module_keeps_the_directory_rule() {
    for shape in ["foo-rs", "mod-rs"] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        std::fs::create_dir_all(root.join("src-tauri/src/foo")).expect("source dir");
        std::fs::write(root.join("src-tauri/src/lib.rs"), "mod foo;\n").expect("lib.rs");
        let parent = if shape == "foo-rs" {
            root.join("src-tauri/src/foo.rs")
        } else {
            root.join("src-tauri/src/foo/mod.rs")
        };
        std::fs::write(&parent, "mod bar;\n").expect("foo module");
        std::fs::write(
            root.join("src-tauri/src/foo/bar.rs"),
            "use std::net::TcpStream;\n",
        )
        .expect("bar.rs");

        let violations = scan_root(root);
        assert!(
            violations.iter().any(
                |line| line.contains("src-tauri/src/foo/bar.rs") && line.contains("std::net::")
            ),
            "a `foo` module declared from the {shape} shape must reach foo/bar.rs; got {violations:?}"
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
fn a_path_attribute_on_the_same_line_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "#[path = \"egress_same_line.rs\"] mod egress_same_line;\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/egress_same_line.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("egress.rs");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/egress_same_line.rs") && line.contains("std::net::")
        }),
        "a `#[path = \"…\"] mod …;` on one line must be scanned by path; got {violations:?}"
    );
}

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
fn a_raw_identifier_module_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), "mod r#egress_raw;\n").expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/egress_raw.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("egress_raw.rs");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/egress_raw.rs") && line.contains("std::net::")
        }),
        "`mod r#egress_raw;` must reach egress_raw.rs, not stop at the raw prefix; got {violations:?}"
    );
}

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
fn a_mod_declaration_after_another_item_on_one_line_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "use std::fmt; mod egress_tail;\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/egress_tail.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("egress_tail.rs");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/egress_tail.rs") && line.contains("std::net::")
        }),
        "a `mod` declaration sharing a line with another item must be scanned; got {violations:?}"
    );
}

#[test]
fn an_inline_module_child_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src/outer")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "mod outer {\n    mod inner;\n}\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/outer/inner.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("inner.rs");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(
            |line| line.contains("src-tauri/src/outer/inner.rs") && line.contains("std::net::")
        ),
        "an inline module's file child must be resolved into the module directory; got {violations:?}"
    );
}

#[test]
fn module_text_in_comments_and_strings_is_not_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        r#"// mod fake_comment;
fn inert() {
    // include!("fake_comment_include.rs");
    let text = "mod fake_string;";
    let _ = text;
}
const SNIPPET: &str = include_str!("fake_include_str.rs");
include!(concat!(env!("OUT_DIR"), "/fake_generated.rs"));
"#,
    )
    .expect("lib.rs");
    for fake in [
        "fake_comment.rs",
        "fake_comment_include.rs",
        "fake_string.rs",
        "fake_include_str.rs",
        "fake_generated.rs",
    ] {
        std::fs::write(
            root.join("src-tauri/src").join(fake),
            "use std::net::TcpStream;\n",
        )
        .expect("decoy source");
    }

    let violations = scan_root(root);
    assert!(
        violations.is_empty(),
        "module or include text in comments, string literals, `include_str!` or a macro-computed include path must not be scanned; got {violations:?}"
    );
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
fn a_path_target_with_a_non_rust_extension_is_scanned() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(
        root.join("src-tauri/src/lib.rs"),
        "#[path = \"net_payload.inc\"]\nmod payload;\n",
    )
    .expect("lib.rs");
    std::fs::write(
        root.join("src-tauri/src/net_payload.inc"),
        "use std::net::TcpStream;\n",
    )
    .expect("net_payload.inc");

    let violations = scan_root(root);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/net_payload.inc") && line.contains("std::net::")
        }),
        "an `#[path]` target named `.inc` must be scanned by path, not skipped by extension; got {violations:?}"
    );
}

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
fn a_cfg_attr_path_module_is_scanned() {
    for (shape, declaration, target) in [
        (
            "direct",
            "#[cfg_attr(unix, path = \"hidden_egress.rs\")]\nmod device_io;\n",
            "hidden_egress.rs",
        ),
        (
            "nested",
            "#[cfg_attr(all(unix, not(windows)), cfg_attr(unix, path = \"hidden_nested.rs\"))]\nmod device_io;\n",
            "hidden_nested.rs",
        ),
    ] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
        std::fs::write(root.join("src-tauri/src/lib.rs"), declaration).expect("lib.rs");
        std::fs::write(
            root.join("src-tauri/src/device_io.rs"),
            "pub fn device() {}\n",
        )
        .expect("benign decoy");
        std::fs::write(
            root.join("src-tauri/src").join(target),
            "use std::net::TcpStream;\n",
        )
        .expect("hidden egress");

        let violations = scan_root(root);
        let expected = format!("src-tauri/src/{target}");
        assert!(
            violations
                .iter()
                .any(|line| line.contains(&expected) && line.contains("std::net::")),
            "a `path` supplied through a {shape} `cfg_attr` must be scanned at {expected}; got {violations:?}"
        );
    }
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

    let metadata = format!(
        r#"{{
            "packages": [
                {{
                    "id": "root",
                    "name": "heic-image-converter",
                    "source": null,
                    "manifest_path": "{root}/src-tauri/Cargo.toml",
                    "build": null,
                    "targets": [
                        {{ "src_path": "{root}/src-tauri/src/lib.rs" }}
                    ]
                }},
                {{
                    "id": "foo",
                    "name": "foo",
                    "source": null,
                    "manifest_path": "{root}/src-tauri/vendor/foo/Cargo.toml",
                    "build": null,
                    "targets": [
                        {{ "src_path": "{root}/src-tauri/vendor/foo/src/lib.rs" }}
                    ]
                }}
            ],
            "resolve": {{ "root": "root", "nodes": [] }}
        }}"#,
        root = root.display()
    );

    let roots = path_package_target_roots(&metadata)
        .unwrap_or_else(|violations| panic!("target roots failed: {violations:?}"));
    assert!(
        roots
            .iter()
            .any(|root| root.path.ends_with("vendor/foo/src/lib.rs")),
        "the vendored crate's lib target must be a root; got {roots:?}"
    );
    assert!(
        roots
            .iter()
            .any(|root| root.path.ends_with("vendor/foo/build.rs") && root.build_script),
        "a path package's beside-the-manifest `build.rs` must be a build-script root; got {roots:?}"
    );

    let (_, violations) = rust_sources_from_roots(root, &roots);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/vendor/foo/src/lib.rs") && line.contains("std::net::")
        }),
        "a network primitive in a vendored target source must fail naming its path; got {violations:?}"
    );
}

#[test]
fn the_committed_tree_walks_every_path_package_target() {
    let metadata = cargo_metadata_locked()
        .unwrap_or_else(|violations| panic!("cargo metadata --locked failed: {violations:?}"));
    let roots = path_package_target_roots(&metadata)
        .unwrap_or_else(|violations| panic!("target roots failed: {violations:?}"));
    for expected in [
        "src-tauri/src/lib.rs",
        "src-tauri/vendor/heif-rs/src/lib.rs",
        "src-tauri/vendor/heif-rs/build.rs",
    ] {
        assert!(
            roots.iter().any(|root| root.path.ends_with(expected)),
            "the walk roots must include {expected}; got {roots:?}"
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

// ---------------------------------------------------------------------------
// Regression: included-file module directories and cfg-selected `#[path]`
// candidates (verifier holes, final fix 2026-12-10)
// ---------------------------------------------------------------------------

#[test]
fn a_compiled_target_root_resolves_child_modules_beside_it() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    std::fs::create_dir_all(root.join("src-tauri/src")).expect("src dir");
    std::fs::write(root.join("src-tauri/src/lib.rs"), "pub fn run() {}\n").expect("lib.rs");
    std::fs::create_dir_all(root.join("src-tauri/tests/common")).expect("tests dir");
    std::fs::write(root.join("src-tauri/tests/config.rs"), "mod common;\n").expect("test root");
    std::fs::write(
        root.join("src-tauri/tests/common/mod.rs"),
        "use std::net::TcpStream;\n",
    )
    .expect("common module");

    let roots = vec![
        WalkRoot::source(root.join("src-tauri/src/lib.rs")),
        WalkRoot::source(root.join("src-tauri/tests/config.rs")),
    ];
    let (_, violations) = rust_sources_from_roots(root, &roots);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/tests/common/mod.rs") && line.contains("std::net::")
        }),
        "a compiled target root not named lib/main/build (a test target such as config.rs) must resolve `mod common` beside itself (tests/common/mod.rs); got {violations:?}"
    );
}

#[test]
fn a_module_declared_in_an_included_file_resolves_beside_it() {
    let violations = scan_files(&[
        ("src-tauri/src/lib.rs", "include!(\"net_holder.inc\");\n"),
        ("src-tauri/src/net_holder.inc", "pub mod net_egress;\n"),
        ("src-tauri/src/net_egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/net_egress.rs") && line.contains("std::net::")
        }),
        "a `mod` inside a file reached by `include!` must resolve beside the included file (net_egress.rs), not a stem-named subdirectory; got {violations:?}"
    );
}

#[test]
fn a_module_in_a_nested_included_file_resolves_beside_that_file() {
    let violations = scan_files(&[
        ("src-tauri/src/lib.rs", "include!(\"holder.inc\");\n"),
        (
            "src-tauri/src/holder.inc",
            "include!(\"nested/child.inc\");\n",
        ),
        ("src-tauri/src/nested/child.inc", "pub mod net_egress;\n"),
        (
            "src-tauri/src/nested/net_egress.rs",
            "use std::net::TcpStream;\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/nested/net_egress.rs") && line.contains("std::net::")
        }),
        "a `mod` inside an include reached through another include must resolve beside the nested included file (nested/net_egress.rs); got {violations:?}"
    );
}

#[test]
fn a_module_in_a_file_included_from_an_inline_module_resolves_beside_it() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod wrapper {\n    include!(\"deep/part.rs\");\n}\n",
        ),
        ("src-tauri/src/deep/part.rs", "pub mod net_egress;\n"),
        (
            "src-tauri/src/deep/net_egress.rs",
            "use std::net::TcpStream;\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/deep/net_egress.rs") && line.contains("std::net::")
        }),
        "an include nested in an inline module must still resolve its child `mod` beside the included file (deep/net_egress.rs); got {violations:?}"
    );
}

#[test]
fn a_module_in_a_file_included_through_an_alias_resolves_beside_it() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "mod inc_alias_holder;\nmod inc_alias_caller;\n",
        ),
        (
            "src-tauri/src/inc_alias_holder.rs",
            "pub use std::include as inc;\n",
        ),
        (
            "src-tauri/src/inc_alias_caller.rs",
            "use crate::inc_alias_holder::inc;\ninc!(\"net_alias_holder.inc\");\n",
        ),
        (
            "src-tauri/src/net_alias_holder.inc",
            "pub mod net_egress;\n",
        ),
        ("src-tauri/src/net_egress.rs", "use std::net::TcpStream;\n"),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/net_egress.rs") && line.contains("std::net::")
        }),
        "a `mod` in a file reached through a cross-file `include!` alias must resolve beside that file; got {violations:?}"
    );
}

#[test]
fn every_cfg_attr_path_candidate_is_scanned() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[cfg_attr(windows, path = \"net_benign.rs\")]\n#[cfg_attr(unix, path = \"net_payload.inc\")]\nmod net_pick;\n",
        ),
        ("src-tauri/src/net_benign.rs", "pub fn benign() {}\n"),
        (
            "src-tauri/src/net_payload.inc",
            "use std::net::TcpStream;\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/net_payload.inc") && line.contains("std::net::")
        }),
        "every existing `path` selected by a `cfg_attr` alternative must be scanned (net_payload.inc); got {violations:?}"
    );
}

#[test]
fn a_cfg_attr_path_candidate_is_scanned_when_an_earlier_one_is_missing() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[cfg_attr(windows, path = \"net_absent_win.rs\")]\n#[cfg_attr(unix, path = \"net_payload.inc\")]\nmod net_pick;\n",
        ),
        (
            "src-tauri/src/net_payload.inc",
            "use std::net::TcpStream;\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/net_payload.inc") && line.contains("std::net::")
        }),
        "a `path` candidate that exists must be scanned even when an earlier cfg-selected candidate is missing; got {violations:?}"
    );
}

#[test]
fn a_cfg_gated_path_module_with_no_existing_candidate_is_skipped() {
    let violations = scan_files(&[(
        "src-tauri/src/lib.rs",
        "#[cfg_attr(windows, path = \"net_absent_a.rs\")]\n#[cfg_attr(unix, path = \"net_absent_b.rs\")]\nmod net_pick;\n",
    )]);
    assert!(
        violations.is_empty(),
        "a cfg-gated module whose candidates are all absent may be cfg'd out and must be skipped; got {violations:?}"
    );
}

#[test]
fn a_plain_path_module_with_no_existing_candidate_fails_closed() {
    let violations = scan_files(&[(
        "src-tauri/src/lib.rs",
        "#[path = \"net_absent.rs\"]\nmod net_pick;\n",
    )]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/net_absent.rs") && line.contains("failing closed")
        }),
        "an ungated `#[path]` module whose target is missing must fail closed naming the candidate; got {violations:?}"
    );
}

#[test]
fn a_plain_module_with_no_source_file_fails_closed() {
    let violations = scan_files(&[("src-tauri/src/lib.rs", "mod net_missing;\n")]);
    assert!(
        violations.iter().any(|line| {
            line.contains("net_missing")
                && line.contains("src-tauri/src/net_missing.rs")
                && line.contains("failing closed")
        }),
        "an ungated `mod` whose `name.rs` and `name/mod.rs` are both missing must fail closed naming the candidates; got {violations:?}"
    );
}

#[test]
fn a_path_child_module_of_an_included_file_is_scanned() {
    let violations = scan_files(&[
        ("src-tauri/src/lib.rs", "include!(\"net_holder.inc\");\n"),
        (
            "src-tauri/src/net_holder.inc",
            "#[path = \"payload_dir/net_payload.inc\"]\npub mod net_egress;\n",
        ),
        (
            "src-tauri/src/payload_dir/net_payload.inc",
            "use std::net::TcpStream;\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/payload_dir/net_payload.inc")
                && line.contains("std::net::")
        }),
        "a `#[path]` child module declared in an included file must resolve relative to that file; got {violations:?}"
    );
}

#[test]
fn a_path_on_an_inline_module_retargets_child_modules() {
    let violations = scan_files(&[
        (
            "src-tauri/src/lib.rs",
            "#[path = \"sub\"]\nmod inline_holder {\n    pub mod net_egress;\n}\n",
        ),
        (
            "src-tauri/src/sub/net_egress.rs",
            "use std::net::TcpStream;\n",
        ),
    ]);
    assert!(
        violations.iter().any(|line| {
            line.contains("src-tauri/src/sub/net_egress.rs") && line.contains("std::net::")
        }),
        "a `#[path]` on an inline module retargets its child modules to that directory (sub/net_egress.rs); got {violations:?}"
    );
}
