//! SM26a: the shim rows of `llvm-ir-machine` that model the C runtime pin the
//! sources they were read from. When a file changes, this fails until the
//! rows are re-read.
//!
//! ## Why the pins live here and not beside the rows
//!
//! The build tool reruns a package's tests when the package, or something it
//! depends on in `Cargo.toml`, changes. `llvm-ir-machine` depends on nothing
//! (SM20), so a pin there was not rerun by a change to the very file it pins.
//! `lang-aot` owns the print runtime and depends on `twig-aot`, which depends
//! on `gc-core-capi`: every pinned file is upstream of this crate.
//!
//! ```text
//!   gc-core-capi ──▶ twig-aot ──▶ lang-aot (this test)
//!    twig_compat.rs   runtime/*.c   PRINT_RUNTIME_C
//! ```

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
        (
            "gc-core-capi/src/twig_compat.rs",
            include_bytes!("../../gc-core-capi/src/twig_compat.rs").as_slice(),
            "d70945b7b3f8d6911bc1c7161625db671a1ce61afb42376e177e8e9e7ac26e1f",
        ),
    ] {
        assert_eq!(sha256_hex(source), pin, "{name} changed: re-read llvm-ir-machine/src/shims.rs against it");
    }
}

/// `__print_i64` and `__print_str` live as a C string inside `lang-aot`'s
/// harnesses. Every copy must be the one the rows were read from.
#[test]
fn the_modelled_print_runtime_is_unchanged() {
    for (name, source) in [
        ("op_conformance.rs", include_str!("op_conformance.rs")),
        ("llvm_ir_machine_differential.rs", include_str!("llvm_ir_machine_differential.rs")),
        ("lang_matrix.rs", include_str!("lang_matrix.rs")),
    ] {
        let (_, after) = source.split_once("const PRINT_RUNTIME_C: &str").expect(name);
        let (_, literal) = after.split_once('"').expect(name);
        // The literal ends at the first `";` that closes the statement.
        let (literal, _) = literal.split_once("\";\n").expect(name);
        assert_eq!(sha256_hex(literal.as_bytes()), "5968487e6397a6c2e57a73e6af6637001bdc1324d2cffa91d2e257e461a96f5d", "{name}: re-read the print rows of llvm-ir-machine/src/shims.rs against it");
    }
}
