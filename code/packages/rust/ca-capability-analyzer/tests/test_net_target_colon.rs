mod common;

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use coding_adventures_ca_capability_analyzer::{
    check_module_on_disk, generate_module_source, load_manifest, write_module_to_disk,
};
use common::Pkg;

fn network_manifest(targets: &[&str]) -> String {
    let caps = targets
        .iter()
        .map(|target| {
            format!(
                r#"{{"category":"net","action":"connect","target":"{target}","justification":"Need network access."}}"#
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"version":1,"package":"rust/net-target-test","capabilities":[{caps}],"justification":"Network target generator test."}}"#
    )
}

#[test]
fn colon_targets_generate_unique_compilable_witnesses_and_stay_deterministic() {
    let package = Pkg::with(
        "net_colon_compile",
        &[(
            "required_capabilities.json",
            &network_manifest(&[
                "api.example:443",
                "api-example:443",
                "api-example443",
                "api-example443FromNetTarget1",
            ]),
        )],
    );
    let manifest = load_manifest(package.dir()).unwrap();
    let generated = generate_module_source(&manifest.package, Some(&manifest));

    let legacy_name = "pub struct NetConnectApiExample443Cap;";
    assert_eq!(
        generated.matches(legacy_name).count(),
        1,
        "legacy witness keeps its name"
    );
    let renamed: Vec<_> = generated
        .lines()
        .filter(|line| line.starts_with("pub struct NetConnectApiExample443FromNetTarget"))
        .collect();
    assert_eq!(
        renamed.len(),
        3,
        "two new names plus the legacy collision control"
    );
    let unique_names: BTreeSet<_> = renamed
        .iter()
        .map(|line| {
            line.strip_prefix("pub struct ")
                .unwrap()
                .trim_end_matches(';')
        })
        .collect();
    assert_eq!(unique_names.len(), renamed.len());
    assert_ne!(renamed[1], renamed[2]);
    assert!(generated.contains("pub struct NetConnectApiExample443FromNetTarget1Cap;"));
    assert!(generated.contains("pub struct NetConnectApiExample443FromNetTarget2Cap;"));
    assert!(generated.contains("pub struct NetConnectApiExample443FromNetTarget3Cap;"));

    write_module_to_disk(package.dir()).unwrap();
    let generated_path = package.path("src/capabilities.rs");
    let first = fs::read(&generated_path).unwrap();
    assert!(check_module_on_disk(package.dir()).unwrap());
    write_module_to_disk(package.dir()).unwrap();
    assert_eq!(
        fs::read(&generated_path).unwrap(),
        first,
        "output is byte deterministic"
    );

    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let output = Command::new(rustc)
        .arg("--crate-type=lib")
        .arg("--edition=2021")
        .arg("-Dnon-camel-case-types")
        .arg(&generated_path)
        .arg("-o")
        .arg(package.path("generated.rlib"))
        .output()
        .expect("run rustc on the actual generated module");
    assert!(
        output.status.success(),
        "generated module must compile: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn non_colliding_legacy_witness_bytes_are_unchanged() {
    let package = Pkg::with(
        "net_legacy_bytes",
        &[(
            "required_capabilities.json",
            &network_manifest(&["api-example443"]),
        )],
    );
    let manifest = load_manifest(package.dir()).unwrap();
    let generated = generate_module_source(&manifest.package, Some(&manifest));
    assert_eq!(
        generated,
        concat!(
            "// Generated from required_capabilities.json. Do not edit.\n",
            "// Package: rust/net-target-test\n",
            "// Declared capabilities:\n",
            "//   - net:connect:api-example443\n",
            "\n",
            "#![deny(unsafe_code)]\n",
            "\n",
            "/// Package capability authority token.\n",
            "///\n",
            "/// Exposes only the capabilities explicitly authorized in required_capabilities.json.\n",
            "#[derive(Debug)]\n",
            "pub struct PackageCapabilities {\n",
            "    pub(crate) cap_net_connect_0: NetConnectApiExample443Cap,\n",
            "}\n",
            "\n",
            "/// Authority witness for `net:connect:api-example443`.\n",
            "#[derive(Debug, Clone, Copy)]\n",
            "pub struct NetConnectApiExample443Cap;\n",
            "\n",
        )
    );
}

#[test]
fn native_cli_accepts_network_colons_and_refuses_controls() {
    let accepted = Pkg::with(
        "net_colon_cli",
        &[(
            "required_capabilities.json",
            &network_manifest(&["127.0.0.1:4170", "api.example.test:443"]),
        )],
    );
    let binary = env!("CARGO_BIN_EXE_ca-capability-analyzer-rs");
    let generated = Command::new(binary)
        .args([
            "--dir",
            accepted.dir().to_str().unwrap(),
            "--generate-module",
        ])
        .output()
        .unwrap();
    assert!(
        generated.status.success(),
        "CLI rejected valid net targets: {}",
        String::from_utf8_lossy(&generated.stderr)
    );
    let checked = Command::new(binary)
        .args(["--dir", accepted.dir().to_str().unwrap(), "--check-module"])
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "CLI check rejected generated module: {}",
        String::from_utf8_lossy(&checked.stderr)
    );

    for (tag, manifest) in [
        (
            "nonnet_colon",
            r#"{"version":1,"package":"rust/x","capabilities":[{"category":"fs","action":"read","target":"/tmp/a:b","justification":"Need filesystem."}],"justification":"Control manifest."}"#,
        ),
        (
            "net_bad_punct",
            r#"{"version":1,"package":"rust/x","capabilities":[{"category":"net","action":"connect","target":"host:443@evil","justification":"Need network access."}],"justification":"Control manifest."}"#,
        ),
    ] {
        let rejected = Pkg::with(tag, &[("required_capabilities.json", manifest)]);
        let result = Command::new(binary)
            .args(["--dir", rejected.dir().to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(
            result.status.code(),
            Some(2),
            "{tag} must retain exit-2 refusal"
        );
    }
}

#[test]
fn runtime_matcher_distinguishes_loopback_from_foreign_hosts() {
    assert!(capability_cage::match_target(
        "127.0.0.1:*",
        "127.0.0.1:4170"
    ));
    assert!(!capability_cage::match_target(
        "127.0.0.1:*",
        "192.0.2.1:4170"
    ));
    assert!(capability_cage::match_target(
        "api.example.test:443",
        "api.example.test:443"
    ));
    assert!(!capability_cage::match_target(
        "api.example.test:443",
        "api.example.test:80"
    ));
    assert!(!capability_cage::match_target(
        "api.example.test:443",
        "other.example.test:443"
    ));
}
