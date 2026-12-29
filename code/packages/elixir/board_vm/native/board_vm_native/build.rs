// build.rs — linker flags for the board_vm_native NIF.
//
// Erlang NIFs are loaded by the ERTS with erlang:load_nif/2, and the `enif_*`
// symbols they call are provided by the ERTS at run time:
//
// - macOS: `-undefined dynamic_lookup` resolves them at load time;
// - Linux: ELF shared objects may leave symbols undefined by default;
// - Windows: nothing to link; erl-nif-bridge calls through the callback table
//   the BEAM passes to nif_init.

fn main() {
    // The unit tests (`cargo test`) are an executable, with no BEAM to supply
    // `enif_*`. None of them reaches a symbol that needs it; say so to the
    // Linux linker, which otherwise refuses the ones it keeps.
    //
    // It is the test executable that needs this, not the library (a Linux
    // shared object may leave symbols undefined anyway). Cargo has no link
    // argument for unit tests alone: `rustc-link-arg-tests` covers only
    // `tests/`, and `-cdylib` would miss the one thing that needs it. So it is
    // given only to a `panic-probe` build, which is what `BUILD` tests with:
    // the release library is linked without it.
    let testing = std::env::var_os("CARGO_FEATURE_PANIC_PROBE").is_some();
    if testing && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg=-Wl,--unresolved-symbols=ignore-all");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rustc-cdylib-link-arg=-undefined");
        println!("cargo:rustc-cdylib-link-arg=dynamic_lookup");
    }
}
