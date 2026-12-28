//! # bvm-bench: the host side of the BVM20 benchmark
//!
//! ```text
//! bvm-bench emit <dir> [workload...]
//!     For each workload write <wl>.bvm (module bytes), <wl>.c (native C
//!     ejected from those bytes), <wl>.vmtrace (the effect trace from the
//!     Rust VM with a recording HAL) and bvm_native.h.
//!
//! bvm-bench collect <board> <port> <mode> <workload> <trials> <out>
//!     Reset the board, check its build, run the workload <trials> times and
//!     save every chunk it sent. Live mode uploads the module and sends RUN
//!     frames; the other modes send "#T <n>".
//!
//! bvm-bench live-iterate <board> <port> <edits> <out>
//!     The live edit loop; one CSV row per edit.
//!
//! bvm-bench touch <port>       open at 1200 baud and drop DTR (Pico: enter
//!                              the USB bootloader)
//! bvm-bench resolve <port> [s] print the device path, waiting up to s seconds
//! ```
//!
//! <port> is a device path or `usb:<vid>:<pid>`. This file is the
//! application boundary: it is the only place that names boards, reads the
//! command line, touches the filesystem or picks the OS serial ports and
//! clock. Everything below it takes those as injected interfaces.

mod bench;
#[cfg(test)]
mod fake;
mod link;
mod os;
mod recording;
#[cfg(test)]
mod tests;
mod workloads;

use std::fs;
use std::path::Path;
use std::time::Duration;

use board_vm_eject::native_c::{eject_native_c, write_native_header, NativeTarget};

use bench::Target;
use link::{resolve, Fallible, LineSettings, SerialPorts};
use os::{OsPorts, SystemClock};

/// The boards this bench knows how to talk to: line settings only.
///
/// The ESP32 DevKit's auto-reset circuit reads DTR/RTS as GPIO0/EN, so both
/// stay released there. The Pico's USB CDC firmware sends only while DTR is
/// asserted. The Uno R4 WiFi's USB bridge forwards the baud to its UART.
fn target(name: &str) -> Fallible<Target> {
    let line = match name {
        "esp32" => LineSettings {
            baud: 921_600,
            dtr: false,
            rts: false,
        },
        "uno_r4" => LineSettings {
            baud: 115_200,
            dtr: true,
            rts: true,
        },
        "pico" => LineSettings {
            baud: 115_200,
            dtr: true,
            rts: true,
        },
        _ => return Err(format!("unknown board {name}").into()),
    };
    Ok(Target {
        name: name.to_string(),
        line,
    })
}

fn emit(dir: &Path, names: &[String]) -> Fallible<()> {
    fs::create_dir_all(dir)?;
    let mut header = String::new();
    write_native_header(&mut header)?;
    fs::write(dir.join("bvm_native.h"), header)?;
    for name in names {
        let module = workloads::by_name(name)
            .ok_or_else(|| format!("unknown workload {name}"))?
            .map_err(|e| format!("{name}: {e:?}"))?;
        let mut c = String::from("#include \"bvm_native.h\"\n\n");
        let summary = eject_native_c(
            &module,
            "bench_workload",
            &NativeTarget::ESP32_BENCH,
            &mut c,
        )
        .map_err(|e| format!("{name}: ejection refused: {e:?}"))?;
        fs::write(dir.join(format!("{name}.bvm")), &module)?;
        fs::write(dir.join(format!("{name}.c")), c)?;
        fs::write(
            dir.join(format!("{name}.vmtrace")),
            recording::vm_trace(&module)?,
        )?;
        println!("{name}: module {} bytes, {summary:?}", module.len());
    }
    Ok(())
}

fn main() -> Fallible<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ports = OsPorts;
    let clock = SystemClock::new();
    match args.first().map(String::as_str) {
        Some("emit") if args.len() >= 2 => {
            let names: Vec<String> = if args.len() > 2 {
                args[2..].to_vec()
            } else {
                workloads::NAMES.iter().map(|s| s.to_string()).collect()
            };
            emit(Path::new(&args[1]), &names)
        }
        Some("collect") if args.len() == 7 => {
            let log = bench::collect(
                &ports,
                &clock,
                &target(&args[1])?,
                &args[2],
                &args[3],
                &args[4],
                args[5].parse()?,
            )?;
            Ok(fs::write(&args[6], log)?)
        }
        Some("live-iterate") if args.len() == 5 => {
            let log = bench::live_iterate(
                &ports,
                &clock,
                &target(&args[1])?,
                &args[2],
                args[3].parse()?,
            )?;
            Ok(fs::write(&args[4], log)?)
        }
        Some("touch") if args.len() == 2 => {
            let path = resolve(&ports, &clock, &args[1], Duration::from_secs(5))?;
            drop(ports.open(
                &path,
                LineSettings {
                    baud: 1200,
                    dtr: false,
                    rts: true,
                },
            )?);
            Ok(())
        }
        Some("resolve") if args.len() >= 2 => {
            let wait = args.get(2).map(|s| s.parse()).transpose()?.unwrap_or(0);
            println!(
                "{}",
                resolve(&ports, &clock, &args[1], Duration::from_secs(wait))?
            );
            Ok(())
        }
        _ => Err("usage: bvm-bench emit <dir> [wl...] \
                  | collect <board> <port> <mode> <wl> <trials> <out> \
                  | live-iterate <board> <port> <edits> <out> | touch <port> \
                  | resolve <port> [seconds]"
            .into()),
    }
}
