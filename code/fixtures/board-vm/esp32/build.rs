fn main() {
    #[cfg(feature = "embedded-boot")]
    stage_boot_program();
}

#[cfg(feature = "embedded-boot")]
fn stage_boot_program() {
    use std::{env, fs, io::Read, path::PathBuf};

    use board_vm_eject::admit_native_gpio_write;

    const MODULE_ENV: &str = "BVM_ESP32_EMBEDDED_MODULE";
    println!("cargo:rerun-if-env-changed={MODULE_ENV}");
    let input = PathBuf::from(env::var_os(MODULE_ENV).expect("select a BVM1 boot module"));
    println!("cargo:rerun-if-changed={}", input.display());

    // The canonical finite GPIO module is much smaller than this bound.
    let mut bytes = Vec::new();
    fs::File::open(&input)
        .expect("open the boot module")
        .take(256)
        .read_to_end(&mut bytes)
        .expect("read the boot module");
    let effect = admit_native_gpio_write(&bytes).expect("expected a canonical finite GPIO write");
    assert_eq!(effect.pin(), 2, "embedded boot only supports onboard GPIO2");

    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output directory"));
    fs::write(output.join("embedded-module.bvm"), bytes).expect("stage exact boot module bytes");
}
