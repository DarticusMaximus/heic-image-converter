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
//! - Rust source: every file reachable from the crate roots `src/lib.rs`,
//!   `src/main.rs` and `build.rs` through `mod`, `#[path]` and `include!` is
//!   scanned, so a `build.rs` child module and a `#[path]` sibling module are
//!   covered.
//! - Frontend: the TypeScript sources under `src/` are scanned for fetch,
//!   WebSocket, XHR, beacon and EventSource shapes.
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
/// the shipped binary. Matched against the graph's package name, so a rename
/// cannot hide the crate.
const DENIED_PACKAGES: [&str; 18] = [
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

/// Routes each `(path, text)` pair to the rule its extension selects. A
/// `Cargo.toml` is not routed here: the dependency tables are scanned by
/// `scan_manifest`, because a manifest needs a structural parse, not a token
/// search.
fn scan_tree(files: &[(&str, &str)]) -> Vec<String> {
    let own = own_source_path();
    let mut violations = Vec::new();
    for (path, text) in files {
        match Path::new(path).extension().and_then(|ext| ext.to_str()) {
            Some("rs") if *path != own => {
                violations.extend(scan_tokens(path, text, &RUST_TOKENS));
            }
            Some("ts" | "tsx") => {
                violations.extend(scan_tokens(path, text, &FRONTEND_TOKENS));
            }
            _ => {}
        }
    }
    violations
}

// ---------------------------------------------------------------------------
// Manifests
// ---------------------------------------------------------------------------

/// The section name, the `key = value` rows declared directly under it, and the
/// raw body. A table header runs its section to the next header, so rows are
/// read where they actually sit rather than by scanning the whole file.
struct Section {
    name: String,
    entries: Vec<(String, String)>,
    body: String,
}

fn manifest_sections(text: &str) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let name = trimmed.trim_matches(['[', ']']).trim().to_owned();
            sections.push(Section {
                name,
                entries: Vec::new(),
                body: String::new(),
            });
            continue;
        }
        let Some(section) = sections.last_mut() else {
            continue;
        };
        section.body.push_str(line);
        section.body.push('\n');
        if !line.starts_with(' ') && !line.starts_with('\t') {
            if let Some((key, value)) = line.split_once('=') {
                let key = key.trim().trim_matches('"').to_owned();
                section.entries.push((key, value.trim().to_owned()));
            }
        }
    }
    sections
}

/// The quoted literal in `rest`, e.g. the value in `= "1.2"` or `#[path = "x"]`.
fn quoted_value(rest: &str) -> Option<&str> {
    let start = rest.find('"')?;
    let tail = &rest[start + 1..];
    let end = tail.find('"')?;
    Some(&tail[..end])
}

/// The `package = "…"` rename in an inline table, when one is present.
fn inline_package(value: &str) -> Option<&str> {
    let mut rest = value;
    while let Some(index) = rest.find("package") {
        let after = &rest[index + "package".len()..];
        if let Some(assignment) = after.trim_start().strip_prefix('=') {
            return quoted_value(assignment.trim_start());
        }
        rest = &after[1.min(after.len())..];
        if rest.is_empty() {
            break;
        }
    }
    None
}

fn declares_workspace(value: &str) -> bool {
    value
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect::<String>()
        .contains("workspace=true")
}

/// The segments of a table name, splitting on `.` outside quoted strings so
/// `target.'cfg(unix)'.dependencies` keeps its cfg key intact.
fn section_segments(name: &str) -> Option<Vec<String>> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    for character in name.chars() {
        match quote {
            Some(open) => {
                if character == open {
                    quote = None;
                }
                current.push(character);
            }
            None => match character {
                '"' | '\'' => {
                    quote = Some(character);
                    current.push(character);
                }
                '.' => segments.push(std::mem::take(&mut current)),
                _ => current.push(character),
            },
        }
    }
    if quote.is_some() {
        return None;
    }
    segments.push(current);
    Some(
        segments
            .into_iter()
            .map(|segment| segment.trim().trim_matches(['"', '\'']).to_owned())
            .collect(),
    )
}

const DEPENDENCY_KINDS: [&str; 3] = ["dependencies", "dev-dependencies", "build-dependencies"];

/// A recognised dependency table. `dependency` is the crate a
/// `[dependencies.name]` sub-table declares; `None` for the plain table.
struct DependencyTable {
    kind: &'static str,
    dependency: Option<String>,
}

/// Classifies a table name. `Ok(None)` is an unrelated table, `Ok(Some(..))` a
/// dependency table this parser reads (plain, per-crate sub-table, `target.` or
/// `workspace.` scoped), and `Err(())` a dependencies-suffixed name it cannot
/// read, which the caller fails closed on rather than skipping.
fn dependency_table(name: &str) -> Result<Option<DependencyTable>, ()> {
    let Some(segments) = section_segments(name) else {
        return if name.contains("dependencies") {
            Err(())
        } else {
            Ok(None)
        };
    };
    let Some(index) = segments
        .iter()
        .position(|segment| DEPENDENCY_KINDS.contains(&segment.as_str()))
    else {
        return if segments
            .last()
            .is_some_and(|segment| segment.contains("dependencies"))
        {
            Err(())
        } else {
            Ok(None)
        };
    };
    let kind = match segments[index].as_str() {
        "dependencies" => "dependencies",
        "dev-dependencies" => "dev-dependencies",
        "build-dependencies" => "build-dependencies",
        _ => unreachable!("the index selected a recognised kind"),
    };
    let scope = &segments[..index];
    let scoped_target = scope.len() == 2 && scope[0] == "target";
    let scoped_workspace = scope.len() == 1 && scope[0] == "workspace";
    let rest = &segments[index + 1..];
    if (!scope.is_empty() && !scoped_target && !scoped_workspace) || rest.len() > 1 {
        return Err(());
    }
    Ok(Some(DependencyTable {
        kind,
        dependency: rest.first().cloned(),
    }))
}

/// The `[workspace.dependencies]` entries, keyed by the name a member inherits.
fn workspace_dependencies(text: &str) -> BTreeMap<String, String> {
    let mut inherited = BTreeMap::new();
    for section in manifest_sections(text) {
        if section.name != "workspace.dependencies" {
            continue;
        }
        for (key, value) in section.entries {
            let package = inline_package(&value).unwrap_or(key.as_str()).to_owned();
            inherited.insert(key, package);
        }
    }
    inherited
}

/// Reads every dependency-bearing table, failing closed: a missing or duplicate
/// `[dependencies]` header, a `dependencies.<name>` sub-table, and a table whose
/// name this parser does not recognise are each a named failure. A table the
/// parser cannot understand is a table whose dependencies were never checked, so
/// silence would be the worst outcome.
fn scan_manifest(path: &str, text: &str) -> Vec<String> {
    scan_manifest_with_workspace(path, text, None)
}

fn scan_manifest_with_workspace(path: &str, text: &str, workspace: Option<&str>) -> Vec<String> {
    let sections = manifest_sections(text);
    let mut violations: BTreeSet<String> = BTreeSet::new();

    let plain = sections
        .iter()
        .filter(|section| section.name == "dependencies")
        .count();
    match plain {
        0 | 1 => {}
        count => {
            violations.insert(format!(
                "{path}: duplicate [dependencies] header ({count} tables); exactly one is allowed"
            ));
        }
    }

    let inherited = workspace.map(workspace_dependencies);

    let mut normal_tables = 0usize;
    for section in &sections {
        let table = match dependency_table(&section.name) {
            Ok(Some(table)) => table,
            Ok(None) => continue,
            Err(()) => {
                violations.insert(format!(
                    "{path}: [{}] is a dependencies table the scanner does not understand; failing closed",
                    section.name
                ));
                continue;
            }
        };

        if table.kind != "dependencies" {
            continue;
        }
        normal_tables += 1;

        let declared_rows: Vec<(&str, &str)> = match table.dependency.as_deref() {
            Some(name) => vec![(name, section.body.as_str())],
            None => section
                .entries
                .iter()
                .map(|(key, value)| (key.as_str(), value.as_str()))
                .collect(),
        };

        for (key, value) in declared_rows {
            let declared = inline_package(value).unwrap_or(key);
            if is_denied_package(declared) {
                if declared == key {
                    violations.insert(format!(
                        "{path}: [{}] names HTTP-capable package `{declared}`",
                        section.name
                    ));
                } else {
                    violations.insert(format!(
                        "{path}: [{}] names `{key}` resolving to HTTP-capable package `{declared}`",
                        section.name
                    ));
                }
            }
            if declares_workspace(value) {
                match inherited.as_ref().and_then(|map| map.get(key)) {
                    Some(package) if is_denied_package(package) => {
                        violations.insert(format!(
                            "{path}: [{}] `{key}` inherits HTTP-capable package `{package}` from the workspace manifest",
                            section.name
                        ));
                    }
                    Some(_) => {}
                    None => {
                        violations.insert(format!(
                            "{path}: [{}] `{key}` inherits from a workspace manifest that could not be resolved; failing closed",
                            section.name
                        ));
                    }
                }
            }
        }

        for denied in DENIED_PACKAGES {
            let spaced = format!("package = \"{denied}\"");
            let tight = format!("package=\"{denied}\"");
            if section.body.contains(&spaced) || section.body.contains(&tight) {
                violations.insert(format!(
                    "{path}: [{}] renames HTTP-capable package `{denied}`",
                    section.name
                ));
            }
        }
    }

    if normal_tables == 0 {
        violations.insert(format!(
            "{path}: no [dependencies] header; the direct dependency table is missing"
        ));
    }

    violations.into_iter().collect()
}

/// True when `name` is declared under `table`, in either the `key = …` form or
/// the `[table.name]` sub-table form.
fn declares(sections: &[Section], table: &str, name: &str) -> bool {
    let sub_table = format!("{table}.{name}");
    sections.iter().any(|section| {
        (section.name == table && section.entries.iter().any(|(key, _)| key == name))
            || section.name == sub_table
    })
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
        if manifest_sections(&text)
            .iter()
            .any(|section| section.name == "workspace")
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

// ---------------------------------------------------------------------------
// Source walk
// ---------------------------------------------------------------------------

/// `(path attribute, module name)` for every `mod name;` declaration.
fn module_declarations(text: &str) -> Vec<(Option<String>, String)> {
    let mut declarations = Vec::new();
    let mut pending_path: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("#[") {
            if let Some(rest) = trimmed.strip_prefix("#[path") {
                pending_path = quoted_value(rest).map(str::to_owned);
            }
            continue;
        }
        if let Some(name) = module_name(trimmed) {
            declarations.push((pending_path.take(), name));
            continue;
        }
        pending_path = None;
    }
    declarations
}

fn module_name(line: &str) -> Option<String> {
    let index = line.find("mod ")?;
    let before = &line[..index];
    if !before.is_empty() && !before.ends_with(' ') && !before.ends_with(')') {
        return None;
    }
    let after = &line[index + "mod ".len()..];
    let name: String = after
        .chars()
        .take_while(|character| character.is_alphanumeric() || *character == '_')
        .collect();
    if name.is_empty() {
        return None;
    }
    let rest = after[name.len()..].trim_start();
    rest.starts_with(';').then_some(name)
}

/// The literal paths in `include!("…")`. A macro-computed path (an `OUT_DIR`
/// file) is not in the committed tree and is not followed.
fn include_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = text;
    while let Some(index) = rest.find("include!(") {
        let after = rest[index + "include!(".len()..].trim_start();
        if let Some(literal) = after.strip_prefix('"') {
            if let Some(end) = literal.find('"') {
                targets.push(literal[..end].to_owned());
            }
        }
        rest = &rest[index + "include!(".len()..];
    }
    targets
}

fn collect_rust_modules(file: &Path, seen: &mut BTreeMap<PathBuf, String>) {
    let Ok(canonical) = file.canonicalize() else {
        return;
    };
    if seen.contains_key(&canonical) {
        return;
    }
    let Ok(text) = std::fs::read_to_string(&canonical) else {
        return;
    };
    seen.insert(canonical.clone(), text.clone());

    let directory = canonical.parent().unwrap_or(Path::new("."));
    let stem = canonical
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    // `lib.rs`, `main.rs` and `build.rs` are crate roots: rustc resolves their
    // child modules in the root file's parent directory, not in a `build/`
    // directory named after the stem. `mod.rs` is a module file whose children
    // also live beside it; any other `foo.rs` owns a `foo/` directory.
    let children_beside = matches!(stem, "lib" | "main" | "build") || stem == "mod";
    let module_directory = if children_beside {
        directory.to_path_buf()
    } else {
        directory.join(stem)
    };

    for (path_attribute, name) in module_declarations(&text) {
        let candidates: Vec<PathBuf> = match path_attribute {
            Some(path) => vec![directory.join(path)],
            None => vec![
                module_directory.join(format!("{name}.rs")),
                module_directory.join(&name).join("mod.rs"),
            ],
        };
        if let Some(found) = candidates.iter().find(|candidate| candidate.is_file()) {
            collect_rust_modules(found, seen);
        }
    }

    for target in include_targets(&text) {
        let candidate = directory.join(&target);
        if candidate.is_file() {
            collect_rust_modules(&candidate, seen);
        }
    }
}

/// Every Rust source reachable from the crate roots, keyed by repo-relative path.
fn rust_sources(root: &Path) -> Vec<(String, String)> {
    let Ok(root) = root.canonicalize() else {
        return Vec::new();
    };
    let mut seen: BTreeMap<PathBuf, String> = BTreeMap::new();
    for entry in [
        "src-tauri/build.rs",
        "src-tauri/src/main.rs",
        "src-tauri/src/lib.rs",
    ] {
        let path = root.join(entry);
        if path.is_file() {
            collect_rust_modules(&path, &mut seen);
        }
    }
    seen.into_iter()
        .map(|(path, text)| {
            let relative = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            (relative, text)
        })
        .collect()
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
    let mut documents = rust_sources(&root);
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
    let mut violations = scan_tree(&pairs);
    violations.extend(scan_manifest_with_workspace(
        MANIFEST,
        &manifest,
        workspace.as_deref(),
    ));
    match cargo_metadata_locked() {
        Ok(metadata) => {
            violations.extend(scan_dependency_graph(MANIFEST, &metadata));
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
    let violations = scan_tree(&[("src-tauri/src/egress.rs", "use std::net::TcpStream;\n")]);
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
    let violations = scan_tree(&[(
        "src-tauri/src/other/network_posture.rs",
        "use std::net::TcpStream;\n",
    )]);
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

    let documents = rust_sources(root);
    let pairs: Vec<(&str, &str)> = documents
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let violations = scan_tree(&pairs);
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

    let documents = rust_sources(root);
    let pairs: Vec<(&str, &str)> = documents
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    let violations = scan_tree(&pairs);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("generated/egress.rs") && line.contains("std::net::")),
        "an `include!` target must be scanned by path; got {violations:?}"
    );
}

#[test]
fn the_vendored_heif_declares_ureq_only_at_build_time() {
    let sections = manifest_sections(&read_repo_file(VENDOR_MANIFEST));
    assert!(
        declares(&sections, "build-dependencies", "ureq"),
        "{VENDOR_MANIFEST} must declare `ureq` under [build-dependencies]; the codec download runs at build time"
    );
    assert!(
        !declares(&sections, "dependencies", "ureq"),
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

        let documents = rust_sources(root);
        let pairs: Vec<(&str, &str)> = documents
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let violations = scan_tree(&pairs);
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

        let documents = rust_sources(root);
        let pairs: Vec<(&str, &str)> = documents
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let violations = scan_tree(&pairs);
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
