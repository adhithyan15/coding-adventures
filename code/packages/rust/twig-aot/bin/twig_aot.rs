//! `twig-aot` CLI — compile a Twig source file to a native executable.
//!
//! ## Usage
//!
//! ```text
//! twig-aot <FILE.twig> [-o <OUT>] [--target <TRIPLE>]
//! twig-aot --help
//! twig-aot --version
//! ```
//!
//! `--target` selects the output platform:
//! - `auto` (default) — picks the build host's platform.
//! - `macos-arm64` — Apple Silicon Mach-O executable (requires macOS host).
//! - `linux-x86_64` — Linux ELF64 executable (requires Linux host in V1).
//! - `windows-x86_64` — Windows PE executable (requires Windows host in V1).
//!
//! Argument parsing is driven by [`cli_builder`] — the JSON spec lives
//! in `twig_aot.cli.json` next to this binary's source.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cli_builder::parser::Parser;
use cli_builder::utf8_args;
use cli_builder::spec_loader::load_spec_from_str;
use cli_builder::types::ParserOutput;
use cli_builder::write_output;

/// CLI specification embedded at compile time.
static CLI_SPEC: &str = include_str!("../twig_aot.cli.json");

/// Output target the CLI dispatches to.
///
/// Resolution order:
/// 1. If `--target <triple>` is given, use it.
/// 2. Otherwise (or with `--target auto`), pick the build host's
///    triple via `cfg(target_os)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    MacosArm64,
    LinuxX86_64,
    WindowsX86_64,
}

impl Target {
    /// Parse a `--target` value.  `auto` (or unspecified) picks the host.
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "auto" => Ok(Self::host()),
            "macos-arm64"    | "aarch64-apple-darwin"     => Ok(Self::MacosArm64),
            "linux-x86_64"   | "x86_64-unknown-linux-gnu" => Ok(Self::LinuxX86_64),
            "windows-x86_64" | "x86_64-pc-windows-msvc"   => Ok(Self::WindowsX86_64),
            other => Err(format!(
                "unknown target {other:?}; expected one of: auto, \
                 macos-arm64, linux-x86_64, windows-x86_64")),
        }
    }

    /// Resolve to the build host's target.  Unsupported hosts fall
    /// through to `MacosArm64` so we don't fail to compile the CLI
    /// itself; the actual dispatch below errors with a clear message.
    fn host() -> Self {
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        { Self::MacosArm64 }
        #[cfg(target_os = "linux")]
        { Self::LinuxX86_64 }
        #[cfg(target_os = "windows")]
        { Self::WindowsX86_64 }
        #[cfg(not(any(
            all(target_os = "macos", target_arch = "aarch64"),
            target_os = "linux",
            target_os = "windows",
        )))]
        { Self::MacosArm64 }
    }
}

fn main() -> ExitCode {
    let spec = match load_spec_from_str(CLI_SPEC) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("twig-aot: invalid embedded CLI spec: {e:?}");
            return ExitCode::from(2);
        }
    };
    let parser = Parser::new(spec);

    // Not `args()`: that panics on an argument that is not UTF-8.
    let parsed = utf8_args(
        std::env::args_os().enumerate().map(|(position, arg)| {
            arg.into_string()
                .map_err(|bad| (position, bad.to_string_lossy().into_owned()))
        }),
    ).and_then(|args| parser.parse(&args));
    let outcome = match parsed {
        Ok(o)  => o,
        Err(e) => {
            eprintln!("twig-aot: {e:?}");
            return ExitCode::from(2);
        }
    };

    let result = match outcome {
        // `print!` would panic if the reader has closed the pipe.
        ParserOutput::Help(h)    => { return ExitCode::from(write_output(&mut std::io::stdout(), &h.text)); }
        ParserOutput::Version(v) => {
            let line = format!("{}\n", v.version);
            return ExitCode::from(write_output(&mut std::io::stdout(), &line));
        }
        ParserOutput::Parse(r)   => r,
    };

    let input_str = match result.arguments.get("input").and_then(|v| v.as_str()) {
        Some(s) => s.to_string(),
        None    => { eprintln!("twig-aot: missing input file"); return ExitCode::from(2); }
    };
    let input = PathBuf::from(&input_str);
    let output = result.flags.get("output").and_then(|v| v.as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| input.with_extension(""));

    let target_str = result.flags.get("target")
        .and_then(|v| v.as_str())
        .unwrap_or("auto");
    let target = match Target::parse(target_str) {
        Ok(t) => t,
        Err(e) => { eprintln!("twig-aot: {e}"); return ExitCode::from(2); }
    };

    let emit_object = result.flags.get("emit_object")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let outcome = if emit_object {
        emit_object_dispatch(target, &input, &output)
    } else {
        dispatch(target, &input, &output)
    };
    match outcome {
        Ok(())   => ExitCode::SUCCESS,
        Err(msg) => { eprintln!("twig-aot: {msg}"); ExitCode::from(1) }
    }
}

/// `--emit-object` path: writes the relocatable object file + runtime
/// archive to disk without invoking a linker.  Works from any host
/// regardless of `target` because object emission doesn't need the
/// target's toolchain; only linking does.
fn emit_object_dispatch(target: Target, input: &Path, output: &Path) -> Result<(), String> {
    use twig_aot::EmitObjectTarget;
    let emit_target = match target {
        Target::MacosArm64    => EmitObjectTarget::MacosArm64,
        Target::LinuxX86_64   => EmitObjectTarget::LinuxX86_64,
        Target::WindowsX86_64 => EmitObjectTarget::WindowsX86_64,
    };
    let emitted = twig_aot::emit_object_to_disk(input, output, emit_target)
        .map_err(|e| format!("{e}"))?;

    // Tell the user what landed and how to link it on the target host.
    eprintln!("twig-aot: emitted object: {}", emitted.object_path.display());
    match emitted.runtime_archive_path {
        Some(p) => {
            eprintln!("twig-aot: emitted runtime archive: {}", p.display());
            eprintln!("twig-aot: link on the target host with:");
            match emit_target {
                EmitObjectTarget::LinuxX86_64 => {
                    eprintln!("  cc -o <exe> {} {} -lc -lm",
                        emitted.object_path.display(), p.display());
                }
                EmitObjectTarget::WindowsX86_64 => {
                    eprintln!("  link.exe /OUT:<exe>.exe /ENTRY:main /SUBSYSTEM:CONSOLE \\");
                    eprintln!("           {} {} libcmt.lib legacy_stdio_definitions.lib",
                        emitted.object_path.display(), p.display());
                }
                EmitObjectTarget::MacosArm64 => {
                    eprintln!("  ld -arch arm64 -platform_version macos 15.0 15.0 -e _main \\");
                    eprintln!("     -lSystem -o <exe> {} {}",
                        emitted.object_path.display(), p.display());
                }
            }
        }
        None => {
            eprintln!("twig-aot: NOTE: runtime archive for {emit_target:?} \
                       was not built on this host (1-byte stub).  Build \
                       twig-aot on a {emit_target:?} host or rebuild the \
                       runtime from `twig-aot/runtime/twig_runtime.c` on \
                       the target machine.");
        }
    }
    Ok(())
}

/// Route to the right `compile_file_*` entry point for `target`.
///
/// Each branch is cfg-gated to the matching host OS — `twig-aot`'s V1
/// supports only host-targets-host AOT.  On a non-matching host the
/// branch returns a clear error.  Cross-OS compilation is tracked as
/// a separate follow-up.
fn dispatch(target: Target, input: &Path, output: &Path) -> Result<(), String> {
    match target {
        Target::MacosArm64 => {
            #[cfg(unix)]
            { twig_aot::compile_file_macos_arm64(input, output)
                  .map_err(|e| format!("{e}")) }
            #[cfg(not(unix))]
            { let _ = (input, output);
              Err("--target=macos-arm64 requires a Unix host (macOS or \
                   Linux with cross-toolchain — cross-toolchain not yet \
                   supported)".into()) }
        }
        Target::LinuxX86_64 => {
            #[cfg(target_os = "linux")]
            { twig_aot::compile_file_linux_x86_64(input, output)
                  .map_err(|e| format!("{e}")) }
            #[cfg(not(target_os = "linux"))]
            { let _ = (input, output);
              Err("--target=linux-x86_64 requires a Linux x86-64 host \
                   in V1 (cross-OS compilation is a separate follow-up)".into()) }
        }
        Target::WindowsX86_64 => {
            #[cfg(target_os = "windows")]
            { twig_aot::compile_file_windows_x86_64(input, output)
                  .map_err(|e| format!("{e}")) }
            #[cfg(not(target_os = "windows"))]
            { let _ = (input, output);
              Err("--target=windows-x86_64 requires a Windows x86-64 host \
                   in V1 (cross-OS compilation is a separate follow-up)".into()) }
        }
    }
}
