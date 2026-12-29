//! Build the C half of the Pico bench: the shared bench core plus, for the
//! native and hand-written builds, the workload function. The sources come
//! from the staged sketch directory build.sh prepares (BVM_BENCH_STAGE), so
//! the Pico compiles exactly the files the Arduino boards compile.
//!
//! The compiler is the Arm GCC the Arduino Uno R4 core ships with
//! (BVM_ARM_GCC_BIN), at -Os like every other board.

use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    fs::copy(here.join("memory.x"), out.join("memory.x")).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rustc-link-arg-bins=-Tlink.x");

    println!("cargo:rerun-if-env-changed=BVM_BENCH_STAGE");
    println!("cargo:rerun-if-env-changed=BVM_ARM_GCC_BIN");
    let stage = PathBuf::from(env::var_os("BVM_BENCH_STAGE").expect("set BVM_BENCH_STAGE"));
    let bin = PathBuf::from(env::var_os("BVM_ARM_GCC_BIN").expect("set BVM_ARM_GCC_BIN"));
    let mut sources = vec![stage.join("bench_core.c")];
    if stage.join("bench_workload.c").exists() {
        sources.push(stage.join("bench_workload.c"));
    }
    if stage.join("bench_w0.c").exists() {
        sources.push(stage.join("bench_w0.c"));
    }
    let mut objects = Vec::new();
    for src in &sources {
        println!("cargo:rerun-if-changed={}", src.display());
        let obj = out.join(src.file_stem().unwrap()).with_extension("o");
        let status = Command::new(bin.join("arm-none-eabi-gcc"))
            .args(["-mcpu=cortex-m0plus", "-mthumb", "-Os", "-std=gnu11"])
            .args(["-ffunction-sections", "-fdata-sections", "-ffreestanding"])
            .args(["-Wall", "-Wextra", "-Werror"])
            .arg("-I")
            .arg(&stage)
            .arg("-c")
            .arg(src)
            .arg("-o")
            .arg(&obj)
            .status()
            .expect("run arm-none-eabi-gcc");
        assert!(status.success(), "compiling {}", src.display());
        objects.push(obj);
    }
    let lib = out.join("libbench_c.a");
    let _ = fs::remove_file(&lib);
    let status = Command::new(bin.join("arm-none-eabi-ar"))
        .arg("crs")
        .arg(&lib)
        .args(&objects)
        .status()
        .expect("run arm-none-eabi-ar");
    assert!(status.success());
    println!("cargo:rustc-link-lib=static=bench_c");
}
