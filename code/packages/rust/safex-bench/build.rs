//! Links the system libraries behind the two optional engines.
//!
//! Without the `pcre2` and `re2` features this does nothing, so building the
//! whole workspace needs no extra library. The prefixes default to Homebrew's
//! and can be overridden with `PCRE2_PREFIX` and `RE2_PREFIX`.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn run(command: &mut Command) {
    let status = command.status().expect("could not start the C++ toolchain");
    assert!(status.success(), "{command:?} failed");
}

fn prefix(name: &str, default: &str) -> String {
    println!("cargo:rerun-if-env-changed={name}");
    env::var(name).unwrap_or_else(|_| default.to_owned())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/re2_shim.cc");
    if env::var_os("CARGO_FEATURE_PCRE2").is_some() {
        let at = prefix("PCRE2_PREFIX", "/opt/homebrew");
        println!("cargo:rustc-link-search=native={at}/lib");
        println!("cargo:rustc-link-lib=pcre2-8");
    }
    if env::var_os("CARGO_FEATURE_RE2").is_some() {
        let at = prefix("RE2_PREFIX", "/opt/homebrew");
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
        let object = out.join("re2_shim.o");
        let archive = out.join("libre2_shim.a");
        run(Command::new("c++")
            .args([
                "-std=c++17",
                "-O3",
                "-DNDEBUG",
                "-fPIC",
                "-c",
                "src/re2_shim.cc",
            ])
            .arg(format!("-I{at}/include"))
            .arg("-o")
            .arg(&object));
        run(Command::new("ar").arg("crs").arg(&archive).arg(&object));
        println!("cargo:rustc-link-search=native={}", out.display());
        println!("cargo:rustc-link-lib=static=re2_shim");
        println!("cargo:rustc-link-search=native={at}/lib");
        println!("cargo:rustc-link-lib=re2");
        let cxx = if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
            "c++"
        } else {
            "stdc++"
        };
        println!("cargo:rustc-link-lib={cxx}");
    }
}
