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
//! bvm-bench faults <board> <port> <out>
//!     Live image only: programs that run out of stack, store or handles
//!     must each get a typed error and leave the board controllable
//!     (faults.rs). Exits non-zero if any does not.
//!
//! bvm-bench w0 <board> <port> <part> <out>
//!     BVM27 W0's measurements (w0.rs): stack, turn, clock, tick, ips,
//!     upload, rx, tx or drift.
//!
//! bvm-bench espruino-put <board>-espruino <port> <name>=<file>...
//! bvm-bench espruino-setup <board>-espruino <port>
//!     BVM21: put files in an Espruino board's Storage and reboot it; switch
//!     its radios off.
//!
//! bvm-bench info <board> <port> <out>
//!     BVM21: save the board's boot chunk ("#I") without resetting it, to
//!     read its facts after a run (the Uno R4's stack high-water marks).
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
mod espruino;
#[cfg(test)]
mod espruino_linux_tests;
#[cfg(test)]
mod espruino_tests;
#[cfg(test)]
mod fake;
mod faults;
mod link;
mod os;
mod rawrepl;
#[cfg(test)]
mod rawrepl_tests;
mod recording;
#[cfg(test)]
mod tests;
mod w0;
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
///
/// `<board>-mpy` is the same board running MicroPython with the bvmbench
/// module (BVM21): it reports the same board name, but its console, which
/// carries the bench protocol there, runs at MicroPython's 115,200 baud.
/// `esp32-espruino` is the ESP32 running Espruino with the bvmbench library,
/// whose console runs at 115,200 baud too.
fn target(name: &str) -> Fallible<Target> {
    let interpreter = name
        .strip_suffix("-mpy")
        .or_else(|| name.strip_suffix("-espruino"));
    if let Some(board) = interpreter {
        let mut target = target(board)?;
        target.line.baud = 115_200;
        return Ok(target);
    }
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
        if name == "sensor_loop" {
            // NativeTarget::ESP32_BENCH is GPIO-only. The sensor C arm is handwritten.
            let trace = recording::vm_trace(&module)?;
            fs::write(dir.join("sensor_loop.bvm"), &module)?;
            fs::write(dir.join("sensor_loop.vmtrace"), trace)?;
            println!("{name}: module {} bytes, I2C", module.len());
            continue;
        }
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

/// The `<board-name>=<local-file>` arguments, each file read.
fn read_specs(specs: &[String]) -> Fallible<Vec<(String, Vec<u8>)>> {
    specs
        .iter()
        .map(|spec| {
            let (name, file) = spec
                .split_once('=')
                .ok_or_else(|| format!("{spec}: expected <board-name>=<local-file>"))?;
            Ok((name.to_string(), fs::read(file)?))
        })
        .collect()
}

fn borrowed(files: &[(String, Vec<u8>)]) -> Vec<(&str, &[u8])> {
    files
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect()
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
        // BVM27 W0: one group of measurements from a "w0" (or, for the
        // parts that need no instrumentation, a live) image.
        Some("w0") if args.len() == 5 => {
            let log = w0::measure(&ports, &clock, &target(&args[1])?, &args[2], &args[3])?;
            Ok(fs::write(&args[4], log)?)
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
        Some("live-sweep") if args.len() == 6 => {
            let make_edit = match args[3].as_str() {
                "toggle" => workloads::edit,
                "mix" => workloads::mix_edit,
                _ => return Err("live-sweep workload must be toggle or mix".into()),
            };
            let log = bench::live_sweep(
                &ports,
                &clock,
                &target(&args[1])?,
                &args[2],
                args[4].parse()?,
                make_edit,
            )?;
            Ok(fs::write(&args[5], log)?)
        }
        Some("virtual-sensor-sweep") if args.len() == 3 => {
            let log = recording::sensor::live_sweep(args[1].parse()?)?;
            Ok(fs::write(&args[2], log)?)
        }
        Some("faults") if args.len() == 4 => {
            let target = target(&args[1])?;
            let (log, passed) = faults::faults(&ports, &clock, &target, &args[2])?;
            fs::write(&args[3], &log)?;
            print!("{}", faults::printable(&log));
            if passed {
                Ok(())
            } else {
                Err("a fault case failed".into())
            }
        }
        // BVM21: write files to a MicroPython board through its raw REPL and
        // soft-reset it, e.g. `mpy-put esp32-mpy <port> main.py=main.py`.
        Some("mpy-put") if args.len() >= 4 => {
            let target = target(&args[1])?;
            let path = resolve(&ports, &clock, &args[2], Duration::from_secs(5))?;
            let owned = read_specs(&args[3..])?;
            let mut link = ports.open(&path, target.line)?;
            rawrepl::put_files(
                &mut *link,
                &clock,
                &borrowed(&owned),
                Duration::from_secs(10),
            )?;
            Ok(())
        }
        // BVM21: reboot a MicroPython board into its ROM loader to flash it
        // (MicroPython's Pico build ignores the 1200-baud touch).
        Some("mpy-bootloader") if args.len() == 3 => {
            let target = target(&args[1])?;
            let path = resolve(&ports, &clock, &args[2], Duration::from_secs(5))?;
            let mut link = ports.open(&path, target.line)?;
            rawrepl::enter_bootloader(&mut *link, &clock, Duration::from_secs(10))?;
            Ok(())
        }
        // BVM21: write files to an Espruino board's Storage through its REPL
        // and reboot it, e.g.
        // `espruino-put esp32-espruino <port> .bootcde=boot.js`.
        Some("espruino-put") if args.len() >= 4 => {
            let target = target(&args[1])?;
            let path = resolve(&ports, &clock, &args[2], Duration::from_secs(5))?;
            let owned = read_specs(&args[3..])?;
            let mut link = ports.open(&path, target.line)?;
            let sent = espruino::put_files(
                &mut *link,
                &clock,
                &borrowed(&owned),
                Duration::from_secs(10),
            )?;
            // Always said: the sweep records it, and refuses a silent upload.
            eprintln!(
                "espruino-put: took {} attempt(s), {} restart(s)",
                sent.attempts, sent.restarts
            );
            Ok(())
        }
        // BVM21: switch an Espruino ESP32's radios off (stored on the board).
        Some("espruino-setup") if args.len() == 3 => {
            let target = target(&args[1])?;
            let path = resolve(&ports, &clock, &args[2], Duration::from_secs(5))?;
            let mut link = ports.open(&path, target.line)?;
            espruino::disable_radios(&mut *link, &clock, Duration::from_secs(20))?;
            Ok(())
        }
        Some("info") if args.len() == 4 => {
            let target = target(&args[1])?;
            let boot = link::ask_boot(&ports, &clock, &args[2], target.line)?;
            Ok(fs::write(&args[3], boot)?)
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
                  | faults <board> <port> <out> \
                  | info <board> <port> <out> \
                  | live-iterate <board> <port> <edits> <out> \
                  | live-sweep <board> <port> <toggle|mix> <edits> <out> \
                  | mpy-put <board>-mpy <port> <name>=<file>... \
                  | mpy-bootloader <board>-mpy <port> \
                  | espruino-put <board>-espruino <port> <name>=<file>... \
                  | espruino-setup <board>-espruino <port> | touch <port> \
                  | resolve <port> [seconds]"
            .into()),
    }
}
