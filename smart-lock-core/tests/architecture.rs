//! Architecture fitness tests for `smart-lock-core`.
//!
//! These tests encode load-bearing architectural invariants. If they fail,
//! the crate has drifted from its design contract.

use std::fs;
use std::path::PathBuf;

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &str) -> String {
    let p = crate_root().join(path);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("failed to read {}: {e}", p.display()))
}

#[test]
fn lib_rs_declares_no_std() {
    let src = read("src/lib.rs");
    assert!(
        src.contains("#![cfg_attr(not(test), no_std)]") || src.contains("#![no_std]"),
        "smart-lock-core/src/lib.rs must declare no_std (via #![no_std] or #![cfg_attr(not(test), no_std)])"
    );
}

#[test]
fn cargo_toml_has_no_dependency_on_firmware() {
    let toml = read("Cargo.toml");
    let forbidden = ["smart-lock ", "smart-lock=", "smart-lock\"", "firmware"];
    for needle in forbidden {
        assert!(
            !toml.contains(needle),
            "smart-lock-core must not depend on firmware crate (found `{needle}` in Cargo.toml)"
        );
    }
}

#[test]
fn no_required_external_dependencies() {
    let toml = read("Cargo.toml");
    let deps_section = extract_section(&toml, "[dependencies]");
    for line in deps_section.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        assert!(
            line.contains("optional = true"),
            "smart-lock-core dependencies must all be optional to preserve no_std portability; \
             offending line: `{line}`"
        );
    }
}

/// Extract lines under a TOML section header until the next section header.
fn extract_section<'a>(toml: &'a str, header: &str) -> &'a str {
    let Some(start) = toml.find(header) else {
        return "";
    };
    let after_header = &toml[start + header.len()..];
    let end = after_header
        .find("\n[")
        .map(|i| i + 1)
        .unwrap_or(after_header.len());
    &after_header[..end]
}
