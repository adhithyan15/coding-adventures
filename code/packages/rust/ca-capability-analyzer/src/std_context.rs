//! Read-only lexical inspection of a package with a named Cargo extern receipt.
//!
//! This inspection emits candidate module scopes, not a capability verdict.
//! The normal scan does not use the receipt or change any findings.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use crate::cargo::analyze_cargo_toml;
use crate::manifest::JsonValue;
use crate::parser::{explicit_std_os_string_sites, explicit_std_root_modules, Edition, StdOsStringUse};
use crate::scanner::MAX_FILE_SIZE_BYTES;
use crate::sha256::sha256_hex;

const MAX_RECEIPT_BYTES: u64 = 1024 * 1024;

/// Lexical modules under a single direct crate-root `extern crate std` declaration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StdRootInspection {
    pub head: String,
    pub source_sha256: String,
    pub modules: Vec<String>,
    pub module: Option<StdModuleInspection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StdModuleInspection {
    pub source: String,
    pub sha256: String,
    pub sites: Vec<StdSpanInspection>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StdSpanInspection {
    pub operation: &'static str,
    pub line: usize,
    pub col: usize,
    pub start_char: usize,
    pub end_char: usize,
}

fn read_regular(path: &Path, limit: u64) -> Result<String, String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > limit {
        return Err("expected a bounded regular file".into());
    }
    let mut bytes = Vec::new();
    File::open(path).map_err(|e| e.to_string())?.take(limit + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("input grew beyond the size limit".into());
    }
    String::from_utf8(bytes).map_err(|e| e.to_string())
}

fn text<'a>(value: &'a JsonValue, field: &str) -> Result<&'a str, String> {
    value.get(field).and_then(JsonValue::as_str).ok_or_else(|| format!("missing extern receipt field {field}"))
}

fn is_hex(value: &str, size: usize) -> bool {
    value.len() == size && value.bytes().all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
}

fn check_input(value: &JsonValue, relative: &str, bytes: &[u8]) -> Result<String, String> {
    let digest = value.get("inputs_sha256").ok_or("missing extern receipt inputs").and_then(|input| {
        input.get(relative).and_then(JsonValue::as_str).ok_or("missing bound extern receipt input")
    })?;
    if !is_hex(digest, 64) || sha256_hex(bytes) != digest {
        return Err(format!("extern receipt input differs: {relative}"));
    }
    Ok(digest.to_string())
}

fn extern_names(receipt: &JsonValue) -> Result<BTreeSet<&str>, String> {
    let names = receipt.get("extern_names").and_then(JsonValue::as_array).ok_or("missing extern receipt names")?;
    let bindings = receipt.get("extern_bindings").and_then(JsonValue::as_array).ok_or("missing extern receipt bindings")?;
    let mut externs = BTreeSet::new();
    for name in names {
        let name = name.as_str().ok_or("invalid external binding name")?;
        if name.is_empty() || !name.bytes().all(|ch| ch.is_ascii_alphanumeric() || ch == b'_') || !externs.insert(name) {
            return Err("invalid or repeated external binding name".into());
        }
    }
    let mut binding_names = BTreeSet::new();
    let mut conditions = BTreeSet::new();
    for binding in bindings {
        let name = text(binding, "name")?;
        let kind = match binding.get("kind") {
            Some(JsonValue::Null) => None,
            Some(JsonValue::String(kind)) if matches!(kind.as_str(), "dev" | "build") => Some(kind.as_str()),
            _ => return Err("invalid extern receipt dependency kind".into()),
        };
        let target = match binding.get("target") {
            Some(JsonValue::Null) => None,
            Some(JsonValue::String(target)) if !target.is_empty() => Some(target.as_str()),
            _ => return Err("invalid extern receipt dependency target".into()),
        };
        if !conditions.insert((name, kind, target)) {
            return Err("repeated extern receipt dependency condition".into());
        }
        binding_names.insert(name);
    }
    if externs != binding_names {
        return Err("extern receipt name and binding sets differ".into());
    }
    Ok(externs)
}

/// Inspect the explicit crate root of the named target. Receipt authenticity and
/// the actual build context must be established by the caller. No result here
/// permits excluding a finding or certifies Rust item or trait resolution.
pub fn inspect_std_root(package: &Path, context: &Path) -> Result<Option<StdRootInspection>, String> {
    let receipt = JsonValue::parse(&read_regular(context, MAX_RECEIPT_BYTES)?)?;
    if text(&receipt, "schema")? != "mosaic-rust-extern-context-v1" {
        return Err("unsupported extern receipt schema".into());
    }
    let head = text(&receipt, "head")?;
    if !is_hex(head, 40) {
        return Err("invalid extern receipt commit".into());
    }
    let crate_dir = text(&receipt, "crate")?;
    if !(crate_dir.starts_with("code/packages/") || crate_dir.starts_with("code/programs/"))
        || crate_dir.split('/').any(|part| part.is_empty() || part == "." || part == "..")
        || !crate_dir.bytes().all(|ch| ch.is_ascii_alphanumeric() || b"/._-".contains(&ch))
    {
        return Err("invalid extern receipt package path".into());
    }
    let package = package.canonicalize().map_err(|e| e.to_string())?;
    let depth = crate_dir.split('/').count();
    let checkout = package.ancestors().nth(depth).ok_or("invalid package checkout path")?;
    if checkout.join(crate_dir) != package || context.canonicalize().map_err(|e| e.to_string())?.starts_with(checkout) {
        return Err("extern receipt must be outside the named package checkout".into());
    }
    let manifest = format!("{crate_dir}/Cargo.toml");
    let source = format!("{crate_dir}/src/lib.rs");
    if text(&receipt, "source")? != source || text(&receipt, "manifest")? != manifest {
        return Err("extern receipt does not identify the conventional library root".into());
    }
    let cargo = analyze_cargo_toml(&package)?;
    let edition = Edition::parse(text(&receipt, "edition")?);
    if edition != cargo.edition || !cargo.findings.is_empty() || !matches!(edition, Edition::E2018 | Edition::E2021 | Edition::E2024) {
        return Ok(None);
    }
    let manifest_bytes = read_regular(&package.join("Cargo.toml"), MAX_RECEIPT_BYTES)?;
    check_input(&receipt, &manifest, manifest_bytes.as_bytes())?;
    let source_path = package.join("src/lib.rs");
    if source_path.canonicalize().map_err(|e| e.to_string())? != source_path {
        return Err("redirected library root".into());
    }
    let body = read_regular(&source_path, MAX_FILE_SIZE_BYTES)?;
    let source_sha256 = check_input(&receipt, &source, body.as_bytes())?;
    if extern_names(&receipt)?.contains("std") {
        return Ok(None);
    }
    let Some(modules) = explicit_std_root_modules(&body, edition)? else {
        return Ok(None);
    };
    let module = match receipt.get("module_source") {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::String(relative)) => {
            let host = text(&receipt, "host")?;
            let native_target = match receipt.get("resolution_target") {
                Some(JsonValue::Null) => host,
                Some(JsonValue::String(target)) => target,
                _ => return Err("invalid native target for a named module inspection".into()),
            };
            if !host.contains("-linux-") || native_target != host {
                return Ok(None);
            }
            let prefix = format!("{crate_dir}/src/");
            let Some(name) = relative.strip_prefix(&prefix).and_then(|file| file.strip_suffix(".rs")) else {
                return Err("extern receipt does not name a conventional module file".into());
            };
            if !modules.iter().any(|module| module == name) {
                return Ok(None);
            }
            let alternate = package.join("src").join(name).join("mod.rs");
            match fs::symlink_metadata(alternate) {
                Ok(_) => return Ok(None),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error.to_string()),
            }
            let path = checkout.join(relative);
            if path.canonicalize().map_err(|e| e.to_string())? != path {
                return Err("redirected library module".into());
            }
            let source = read_regular(&path, MAX_FILE_SIZE_BYTES)?;
            let sha256 = check_input(&receipt, relative, source.as_bytes())?;
            let Some(sites) = explicit_std_os_string_sites(&source, edition)? else {
                return Ok(None);
            };
            Some(StdModuleInspection {
                source: relative.clone(), sha256,
                sites: sites.into_iter().map(|site| StdSpanInspection {
                    operation: match site.kind {
                        StdOsStringUse::ValueType => "os-string-type",
                        StdOsStringUse::FromText => "os-string-from-text",
                        StdOsStringUse::FromUnixBytes => "os-string-from-unix-bytes",
                    },
                    line: site.line, col: site.col, start_char: site.start_char, end_char: site.end_char,
                }).collect(),
            })
        }
        Some(_) => return Err("invalid named extern receipt module".into()),
    };
    Ok(Some(StdRootInspection { head: head.to_string(), source_sha256, modules, module }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_direct_root_declaration_and_explicit_module_inventory() {
        let root = "//! A crate.\nextern crate std;\npub mod argv;\nmod error;\npub use error::{First, Second};";
        let modules = explicit_std_root_modules(root, Edition::E2021).unwrap().unwrap();
        assert_eq!(modules, ["argv", "error"]);
    }

    #[test]
    fn typed_sites_require_exact_ufcs_and_recognized_unix_scope() {
        let source = r#"
            fn collect<I>() where I: IntoIterator<Item = ::std::ffi::OsString> {}
            #[cfg(all(test, unix))]
            mod tests {
                #[test]
                fn marker() {
                    let _known = <::std::ffi::OsString as ::std::convert::From<&::std::primitive::str>>::from("ordinary");
                    let _bytes = <::std::ffi::OsString as ::std::os::unix::ffi::OsStringExt>::from_vec(vec![1]);
                    let _macro = stringify!(<::std::ffi::OsString as ::std::convert::From<&::std::primitive::str>>::from);
                    let _unknown = <::std::ffi::OsString as LocalTrait>::make;
                    let _bare_type = <::std::ffi::OsString as ::std::convert::From<&str>>::from;
                }
            }
        "#;
        let sites = explicit_std_os_string_sites(source, Edition::E2021).unwrap().unwrap();
        let operations: Vec<_> = sites.iter().map(|site| site.kind).collect();
        assert_eq!(operations, [
            StdOsStringUse::ValueType, StdOsStringUse::ValueType, StdOsStringUse::FromText,
            StdOsStringUse::ValueType, StdOsStringUse::FromUnixBytes,
        ]);
        let span = &sites[2];
        let exact: String = source.chars().skip(span.start_char).take(span.end_char - span.start_char).collect();
        assert_eq!(exact, "<::std::ffi::OsString as ::std::convert::From<&::std::primitive::str>>::from");
    }

    #[test]
    fn typed_sites_decline_unproved_cfg_and_bindings() {
        for source in [
            "\u{feff}fn marker() {}",
            "#[cfg(unix)] mod tests {}",
            "#[cfg_attr(test, no_std)] mod tests {}",
            "mod std {}",
            "use example::*;",
            "macro_rules! example { () => {} }",
        ] {
            assert!(explicit_std_os_string_sites(source, Edition::E2021).unwrap().is_none());
        }
        let outside = "fn x() { let _ = <::std::ffi::OsString as ::std::os::unix::ffi::OsStringExt>::from_vec; }";
        assert!(explicit_std_os_string_sites(outside, Edition::E2021).unwrap().unwrap().is_empty());
    }

    #[test]
    fn refuses_unproved_root_names_and_macro_scope() {
        for root in [
            "pub mod argv;",
            "extern crate std; mod std; pub mod argv;",
            "extern crate std; use helper::Candidate as std; pub mod argv;",
            "extern crate std; use helper::*; pub mod argv;",
            "extern crate std; helper!(); pub mod argv;",
            "#[cfg(feature = \"other\")] extern crate std; pub mod argv;",
            "extern crate std; #[path = \"alternate.rs\"] pub mod argv;",
            "extern crate std; pub mod argv {}",
            "extern crate std; pub mod r#argv;",
        ] {
            assert!(explicit_std_root_modules(root, Edition::E2021).unwrap().is_none());
        }
        assert!(explicit_std_root_modules("extern crate std; mod argv;", Edition::Unknown).unwrap().is_none());
    }
}
