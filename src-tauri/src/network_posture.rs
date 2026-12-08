//! A static tripwire for network primitives in the shipped tree.
//!
//! Scope: this scan reads the Rust sources under `src-tauri/src/`, the
//! TypeScript sources under `src/`, the `[dependencies]` table of
//! `src-tauri/Cargo.toml`, and the vendored `heif-rs` manifest. It does not read
//! `src/index.html`, CSS `url(…)` values, or FFI calls such as `libc::socket`
//! and `getaddrinfo` reached through a dependency. The runtime audit over the
//! packaged artifact is authoritative; this gate is a cheap regression tripwire
//! for the common case, not certification of the runtime claim.
//!
//! The scanner is a pure function over `(path, text)` pairs, so every rule is
//! testable without touching the real files. The committed files are read
//! through `CARGO_MANIFEST_DIR`, the same way the other committed-file suites do
//! it.

use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// The project manifest, whose `[dependencies]` table is the direct dependency
/// set that links into the shipped binary.
const MANIFEST: &str = "src-tauri/Cargo.toml";

/// The vendored HEIC wrapper's manifest, where `ureq` is a build-time fact.
const VENDOR_MANIFEST: &str = "src-tauri/vendor/heif-rs/Cargo.toml";

const RUST_TOKENS: [&str; 14] = [
    "std::net::",
    "tokio::net::",
    "TcpListener",
    "TcpStream",
    "UdpSocket",
    "reqwest",
    "ureq",
    "hyper::",
    "isahc",
    "attohttpc",
    "curl::",
    "surf::",
    "minreq",
    "socket2",
];

const FRONTEND_TOKENS: [&str; 5] = [
    "fetch(",
    "XMLHttpRequest",
    "new WebSocket",
    "navigator.sendBeacon",
    "EventSource(",
];

const DEPENDENCY_TOKENS: [&str; 10] = [
    "reqwest",
    "ureq",
    "hyper",
    "isahc",
    "attohttpc",
    "curl",
    "surf",
    "minreq",
    "awc",
    "http-client",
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
/// module is excluded from its own scan rather than exempting those lines.
fn is_network_posture(path: &str) -> bool {
    path == "network_posture.rs" || path.ends_with("/network_posture.rs")
}

/// Routes each `(path, text)` pair to the rule its extension selects. A
/// `Cargo.toml` is not routed here: the dependency table is scanned by
/// `scan_manifest`, because a manifest needs a structural parse, not a token
/// search.
fn scan_tree(files: &[(&str, &str)]) -> Vec<String> {
    let mut violations = Vec::new();
    for (path, text) in files {
        match Path::new(path).extension().and_then(|ext| ext.to_str()) {
            Some("rs") if !is_network_posture(path) => {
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

/// The section name and the keys declared directly under it, in file order.
/// A table header runs its section to the next header, so keys are read where
/// they actually sit rather than by scanning the whole file.
fn manifest_sections(text: &str) -> Vec<(String, Vec<String>)> {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let name = line.trim_matches(['[', ']']).to_owned();
            sections.push((name, Vec::new()));
            continue;
        }
        if let Some((key, _)) = line.split_once('=') {
            if let Some((_, keys)) = sections.last_mut() {
                keys.push(key.trim().to_owned());
            }
        }
    }
    sections
}

/// Reads the direct dependency table, failing closed: a missing header, a
/// second header, and a `[dependencies.<name>]` sub-table are each a named
/// failure. A table the parser cannot find is a table whose dependencies were
/// never checked, so silence would be the worst outcome.
fn scan_manifest(path: &str, text: &str) -> Vec<String> {
    let sections = manifest_sections(text);
    let mut violations = Vec::new();

    let plain: Vec<&(String, Vec<String>)> = sections
        .iter()
        .filter(|(name, _)| name == "dependencies")
        .collect();

    match plain.len() {
        0 => violations.push(format!(
            "{path}: no [dependencies] header; the direct dependency table is missing"
        )),
        1 => {
            for key in &plain[0].1 {
                if DEPENDENCY_TOKENS.contains(&key.as_str()) {
                    violations.push(format!("{path}: [dependencies] names `{key}`"));
                }
            }
        }
        count => violations.push(format!(
            "{path}: duplicate [dependencies] header ({count} tables); exactly one is allowed"
        )),
    }

    for (name, _) in &sections {
        if let Some(sub) = name.strip_prefix("dependencies.") {
            violations.push(format!(
                "{path}: [dependencies.{sub}] sub-table is not a plain dependency entry"
            ));
        }
    }

    violations
}

/// True when `name` is declared under `table`, in either the `key = …` form or
/// the `[table.name]` sub-table form.
fn declares(sections: &[(String, Vec<String>)], table: &str, name: &str) -> bool {
    let sub_table = format!("{table}.{name}");
    sections.iter().any(|(section, keys)| {
        (section == table && keys.iter().any(|key| key == name))
            || section.as_str() == sub_table.as_str()
    })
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
    let mut files = source_files("src-tauri/src", &["rs"]);
    files.extend(source_files("src", &["ts", "tsx"]));
    assert!(
        files.len() >= 40,
        "the walk found only {} source files; the scan is not covering the shipped tree",
        files.len()
    );

    let mut documents: Vec<(String, String)> = Vec::new();
    for path in &files {
        let relative = path
            .strip_prefix(&root)
            .unwrap_or_else(|_| panic!("{} is outside the repository root", path.display()));
        let text = std::fs::read_to_string(path)
            .unwrap_or_else(|err| panic!("could not read {}: {err}", path.display()));
        documents.push((relative.to_string_lossy().replace('\\', "/"), text));
    }
    let pairs: Vec<(&str, &str)> = documents
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();

    let mut violations = scan_tree(&pairs);
    let manifest = read_repo_file(MANIFEST);
    violations.extend(scan_manifest(MANIFEST, &manifest));

    assert!(
        violations.is_empty(),
        "the committed tree carries network primitives:\n{}",
        violations.join("\n")
    );

    println!("sources scanned: {} files", files.len());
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
fn a_dependencies_sub_table_is_rejected_by_name() {
    let manifest = "[dependencies.foo]\nversion = \"1\"\n";
    let violations = scan_manifest(MANIFEST, manifest);
    assert!(
        violations
            .iter()
            .any(|line| line.contains("[dependencies.foo]")),
        "a [dependencies.foo] sub-table must be rejected by name; got {violations:?}"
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
