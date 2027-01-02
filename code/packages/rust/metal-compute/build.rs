use std::{env, path::PathBuf, process::Command};

fn run(command: &mut Command) {
    let status = command.status().expect("start macOS owned-page build tool");
    assert!(
        status.success(),
        "macOS owned-page build failed: {command:?}"
    );
}

fn main() {
    println!("cargo:rerun-if-changed=src/apple/owned_page.m");
    if env::var_os("CARGO_FEATURE_OWNED_PAGE_INGRESS").is_none()
        || env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos")
    {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86_64") => "x86_64",
        _ => panic!("unsupported macOS target for owned page ingress"),
    };
    println!("cargo:rerun-if-env-changed=SDKROOT");
    println!("cargo:rerun-if-env-changed=DEVELOPER_DIR");
    println!("cargo:rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    let dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo OUT_DIR"));
    let object = dir.join("owned_page.o");
    let library = dir.join("libmetal_owned_page.a");
    run(Command::new("xcrun")
        .args([
            "--sdk",
            "macosx",
            "clang",
            "-arch",
            arch,
            "-fobjc-arc",
            "-fblocks",
            "-fvisibility=hidden",
            "-Wall",
            "-Wextra",
            "-Werror",
            "-c",
            "src/apple/owned_page.m",
            "-o",
        ])
        .arg(&object));
    run(Command::new("xcrun")
        .args(["--sdk", "macosx", "ar", "crs"])
        .arg(&library)
        .arg(&object));
    println!("cargo:rustc-link-search=native={}", dir.display());
    println!("cargo:rustc-link-lib=static=metal_owned_page");
    println!("cargo:rustc-link-lib=framework=Foundation");
}
