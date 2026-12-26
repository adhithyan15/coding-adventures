//! SM26a: the shim rows that model the C runtime pin the sources they were
//! read from. When a file changes, this fails until the rows are re-read.

use coding_adventures_sha256::sha256_hex;

#[test]
fn the_modelled_runtime_sources_are_unchanged() {
    for (name, source, pin) in [
        (
            "twig_runtime.c",
            include_bytes!("../../twig-aot/runtime/twig_runtime.c").as_slice(),
            "549684045dbddc8f3c812f5b144b5f83c57bfa34007d944f7301a0854cde85ad",
        ),
        (
            "dynval_runtime.c",
            include_bytes!("../../twig-aot/runtime/dynval_runtime.c").as_slice(),
            "05b606b1703f6e4de321497ad0f1c09cc7eb8e8c82e70f26c9a887a98eee3828",
        ),
    ] {
        assert_eq!(sha256_hex(source), pin, "{name} changed: re-read src/shims.rs against it");
    }
}
