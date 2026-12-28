//! Verify the runtime allocation contract with a GC substitute that records
//! requests and can refuse an allocation without exhausting the host.
#![cfg(all(unix, target_pointer_width = "64"))]

use std::path::Path;
use std::process::Command;

#[test]
fn array_allocation_contract() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let runtime = root.join("runtime");
    let tmp = tempfile::tempdir().expect("tempdir");
    let driver = tmp.path().join("array_alloc");
    let compiler = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let compiled = Command::new(compiler)
        .args(["-std=gnu11", "-Wall", "-Wextra", "-I"])
        .arg(&runtime)
        .arg(root.join("tests/fixtures/array_allocation.c"))
        .arg(runtime.join("twig_runtime.c"))
        .arg("-o")
        .arg(&driver)
        .output()
        .expect("build C contract test");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );

    let ok = Command::new(&driver).output().expect("run C contract test");
    assert!(ok.status.success(), "{ok:?}");
    for (mode, stdout, stderr) in [
        ("negative", "before", "trap: Trap.Bounds\n"),
        ("negative-ref", "before", "trap: Trap.Bounds\n"),
        ("overflow", "before", "HeapLimitExceeded\n"),
        ("overflow-ref", "before", "HeapLimitExceeded\n"),
        ("refused", "before allocate", "HeapLimitExceeded\n"),
        ("refused-ref", "before allocate", "HeapLimitExceeded\n"),
    ] {
        let output = Command::new(&driver).arg(mode).output().expect("run fault case");
        assert!(!output.status.success(), "{mode}");
        assert_eq!(output.stdout, stdout.as_bytes(), "{mode}");
        assert_eq!(output.stderr, stderr.as_bytes(), "{mode}");
    }
}
