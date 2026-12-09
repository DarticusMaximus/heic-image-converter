//! The webview content-security policy the packaged app ships under.
//!
//! `src-tauri/tauri.conf.json` carries two policies: `app.security.csp` for a
//! `tauri build` binary and `app.security.devCsp` for `tauri dev`. Production
//! must name no development origin, and the dev policy must stay the exact
//! string that shipped before the split.
//!
//! Both are read as text here rather than through Tauri's config types on
//! purpose: the artifact check matches the policy's bytes inside the built
//! executable, and that comparison is only well-defined for a string policy.
//! The file is resolved from `CARGO_MANIFEST_DIR`, the same way the other
//! committed-file suites do it.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The only network origin the shipped policy may name: Tauri's IPC endpoint on
/// Windows. It contains `localhost`, so it is exempted before the host scan.
const ALLOWED_IPC_ORIGIN: &str = "http://ipc.localhost";

/// The single policy string that shipped before the split. `devCsp` must stay
/// byte-identical to it so a `tauri dev` launch keeps the exact policy it had.
const PRE_CHANGE_CSP: &str = "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ipc: http://ipc.localhost ws://localhost:1420 http://localhost:1420";

fn config_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tauri.conf.json")
}

/// Parses the committed config, naming the file and the parser error on failure
/// so a broken config is never reported as a mystery.
fn read_config() -> Value {
    let path = config_path();
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("could not read {}: {err}", path.display()));
    serde_json::from_str(&text)
        .unwrap_or_else(|err| panic!("{} is not valid JSON: {err}", path.display()))
}

/// The `app.security` object, where both policies live.
fn security_section(config: &Value) -> &Value {
    config
        .get("app")
        .and_then(|app| app.get("security"))
        .unwrap_or_else(|| panic!("tauri.conf.json has no app.security object"))
}

/// Reads one policy as a string. A missing key or a directive-map object is a
/// failure naming the file and the offending value: the artifact byte-match
/// depends on the value being a plain string.
fn policy_text(security: &Value, key: &str) -> String {
    let value = security.get(key).unwrap_or_else(|| {
        panic!(
            "tauri.conf.json: app.security.{key} is missing; both the production and development policies must be set"
        )
    });
    value.as_str().map(str::to_owned).unwrap_or_else(|| {
        panic!(
            "tauri.conf.json: app.security.{key} is {value}; a directive-map object is not allowed because the artifact check matches the policy bytes"
        )
    })
}

/// Splits a policy into its directives: `;`-separated, each trimmed, split on
/// the first space, and the sources split on whitespace. The map keeps each
/// directive's source order, so a reordered source is a change.
fn directive_map(policy: &str) -> BTreeMap<String, Vec<String>> {
    let mut directives = BTreeMap::new();
    for directive in policy.split(';') {
        let directive = directive.trim();
        if directive.is_empty() {
            continue;
        }
        let (name, sources): (&str, Vec<String>) = match directive.split_once(' ') {
            Some((name, sources)) => (
                name,
                sources.split_whitespace().map(str::to_owned).collect(),
            ),
            None => (directive, Vec::new()),
        };
        if directives.insert(name.to_owned(), sources).is_some() {
            panic!("tauri.conf.json: the policy repeats the `{name}` directive");
        }
    }
    directives
}

fn sources(list: &[&str]) -> Vec<String> {
    list.iter().map(|source| (*source).to_owned()).collect()
}

/// Why `source` may not appear in a shipping policy, or `None` when it is
/// allowed. `directive` is needed for the two position-dependent allowances.
fn banned_source(directive: &str, source: &str) -> Option<String> {
    if directive == "connect-src" && source == ALLOWED_IPC_ORIGIN {
        return None;
    }
    if source.contains("localhost") {
        return Some(format!("the development host `{source}`"));
    }
    if source.contains("127.0.0.1") || source.contains("::1") {
        return Some(format!("the loopback address `{source}`"));
    }
    if source == "'unsafe-eval'" {
        return Some(format!("`{source}`"));
    }
    if source.contains('*') {
        return Some(format!("the wildcard `{source}`"));
    }
    if source.starts_with("ws:") || source.starts_with("wss:") {
        return Some(format!("the websocket origin `{source}`"));
    }
    if source.starts_with("http:") || source.starts_with("https:") {
        return Some(format!("the network origin `{source}`"));
    }
    if source.starts_with("data:") && directive != "img-src" {
        return Some(format!("`{source}` outside `img-src`"));
    }
    None
}

#[test]
fn the_shipped_policy_is_exactly_the_five_directives() {
    let config = read_config();
    let shipped = directive_map(&policy_text(security_section(&config), "csp"));

    let expected = BTreeMap::from([
        (
            "connect-src".to_owned(),
            sources(&["'self'", "ipc:", "http://ipc.localhost"]),
        ),
        ("default-src".to_owned(), sources(&["'self'"])),
        ("img-src".to_owned(), sources(&["'self'", "data:"])),
        ("script-src".to_owned(), sources(&["'self'"])),
        (
            "style-src".to_owned(),
            sources(&["'self'", "'unsafe-inline'"]),
        ),
    ]);

    assert_eq!(
        shipped, expected,
        "the shipped csp must be exactly the five directives; any added, dropped, or reordered source is a policy change that needs a decision"
    );
}

#[test]
fn the_shipped_policy_names_no_development_or_network_origin() {
    let config = read_config();
    let policy = policy_text(security_section(&config), "csp");

    let violations: Vec<String> = directive_map(&policy)
        .iter()
        .flat_map(|(directive, sources)| {
            sources.iter().filter_map(move |source| {
                banned_source(directive, source)
                    .map(|reason| format!("{directive} allows {reason}"))
            })
        })
        .collect();

    assert!(
        violations.is_empty(),
        "the shipped csp names a development or network origin:\n{}",
        violations.join("\n")
    );
}

#[test]
fn the_development_policy_is_the_shipped_policy_plus_the_vite_origins() {
    let config = read_config();
    let security = security_section(&config);
    let shipped = directive_map(&policy_text(security, "csp"));
    let development = directive_map(&policy_text(security, "devCsp"));

    assert_eq!(
        development.keys().collect::<Vec<&String>>(),
        shipped.keys().collect::<Vec<&String>>(),
        "the development policy must carry the same directive set as the shipped policy"
    );

    for (directive, expected) in &shipped {
        if directive == "connect-src" {
            continue;
        }
        assert_eq!(
            development.get(directive),
            Some(expected),
            "the development `{directive}` must equal the shipped directive; only `connect-src` may differ"
        );
    }

    let mut expected = shipped
        .get("connect-src")
        .unwrap_or_else(|| panic!("the shipped csp has no `connect-src` directive"))
        .clone();
    expected.push("ws://localhost:1420".to_owned());
    expected.push("http://localhost:1420".to_owned());
    assert_eq!(
        development.get("connect-src"),
        Some(&expected),
        "the development connect-src must be the shipped list followed by `ws://localhost:1420` and `http://localhost:1420`"
    );
}

#[test]
fn the_development_policy_is_the_string_that_shipped_before_this_feature() {
    let config = read_config();
    assert_eq!(
        policy_text(security_section(&config), "devCsp"),
        PRE_CHANGE_CSP,
        "devCsp must stay byte-identical to the policy that shipped before the split so `tauri dev` keeps the exact policy it had"
    );
}

#[test]
fn asset_csp_injection_stays_enabled() {
    let config = read_config();
    let security = security_section(&config);

    match security.get("dangerousDisableAssetCspModification") {
        None => {}
        Some(Value::Bool(false)) => {}
        Some(other) => panic!(
            "tauri.conf.json: app.security.dangerousDisableAssetCspModification is {other}; asset CSP injection must stay enabled so Tauri injects its nonces and hashes"
        ),
    }

    match security.get("pattern") {
        None => {}
        Some(Value::String(pattern)) if pattern == "brownfield" => {}
        Some(other) => panic!(
            "tauri.conf.json: app.security.pattern is {other}; only the `brownfield` pattern (or no key) keeps Tauri's asset CSP injection"
        ),
    }
}

#[test]
fn both_policies_are_plain_strings() {
    let config = read_config();
    let security = security_section(&config);

    for key in ["csp", "devCsp"] {
        let value = security.get(key).unwrap_or_else(|| {
            panic!(
                "tauri.conf.json: app.security.{key} is missing; both policies must be JSON strings for the artifact byte-match"
            )
        });
        assert!(
            value.is_string(),
            "tauri.conf.json: app.security.{key} is {value}; both policies must be JSON strings because the artifact check matches their bytes"
        );
    }
}
