//! # BVM27 W0: the host half of the measurements
//!
//! BVM27 (live control) chooses its constants from measurements on the three
//! boards. This module drives one *part* of them per call and returns a text
//! log: the host's own lines start with `#HOSTW0`, every other line is what
//! the board sent. `w0_summary.py` reads the logs; nothing is summarised here.
//!
//! | part | what it does | image |
//! | --- | --- | --- |
//! | `stack` | runs a largest upload, a foreground run, a background run and STOP, then reads the board's stack marks | w0 (live for the Uno R4) |
//! | `turn` | starts an endless background run and asks the board to time slice turns | w0 |
//! | `clock`, `tick`, `tx`, `drift` | on-board timers, see core/bench_w0.c | w0 |
//! | `rx` | writes while the board is not reading, and finds what survives | w0 |
//! | `ips` | times foreground runs with a fixed instruction budget | any live |
//! | `upload` | times uploads and pings; finds the size that stops working | any live |

use std::fmt::Write as _;
use std::time::Duration;

use board_vm_asm::{AsmError, Assembler};
use board_vm_client::BoardVmClient;
use board_vm_ir::{CapabilitySet, Op, CAP_GPIO_OPEN, CAP_GPIO_WRITE};
use board_vm_protocol::{RUN_FLAG_BACKGROUND_RUN, RUN_FLAG_RESET_VM_BEFORE_RUN};

use crate::bench::Target;
use crate::link::{chunk_intact, reset_and_sync, Clock, Fallible, Link, SerialPorts};
use crate::workloads::{BOARD_MAX_STACK, LED, MODE_OUTPUT};

type Client<'c> = BoardVmClient<Link<'c>, 512, 768, 768>;

/// The longest module today's client can upload (issue #24181).
const LARGEST_MODULE: usize = 248;
const TRIALS: u32 = 30;

// ----- The programs ----------------------------------------------------------

/// An endless program: `setup` once, then `lap` for ever. `pad` `Nop`s sit
/// before the loop, where they run once, so a module can be made any size
/// without changing its lap.
fn endless(
    pad: usize,
    setup: &dyn Fn(&mut Assembler),
    lap: &dyn Fn(&mut Assembler),
) -> Result<Vec<u8>, AsmError> {
    let mut asm = Assembler::new();
    setup(&mut asm);
    for _ in 0..pad {
        asm.op(Op::Nop);
    }
    let top = asm.label();
    asm.bind(top);
    lap(&mut asm);
    asm.jump(top);
    asm.finish(4, 0, CapabilitySet::blink_mvp(), BOARD_MAX_STACK)
}

/// The shortest lap there is: the backward jump alone.
pub fn spin(pad: usize) -> Result<Vec<u8>, AsmError> {
    endless(pad, &|_| {}, &|_| {})
}

/// Integer work and no HAL call: the fast end of "instructions per second".
pub fn arith() -> Result<Vec<u8>, AsmError> {
    endless(
        0,
        &|asm| {
            asm.op(Op::PushU32(1)).op(Op::LocalSet(0));
        },
        &|asm| {
            asm.op(Op::LocalGet(0))
                .op(Op::PushU8(3))
                .op(Op::AddU32)
                .op(Op::LocalSet(0));
        },
    )
}

/// A long straight-line lap of the cheapest instruction there is. The budget
/// meter is charged a block at a time, so this, not the shortest lap, is where
/// instructions per second peaks, and the foreground instruction cap has to be
/// sized from the peak.
pub fn nops() -> Result<Vec<u8>, AsmError> {
    endless(0, &|_| {}, &|asm| {
        for _ in 0..100 {
            asm.op(Op::Nop);
        }
    })
}

/// A pin loop: one `gpio.write` a lap, the slow end of the calls that return
/// at once.
pub fn pin_loop() -> Result<Vec<u8>, AsmError> {
    endless(
        0,
        &|asm| {
            asm.op(Op::PushU8(LED))
                .op(Op::PushU8(MODE_OUTPUT))
                .op(Op::CallU8(CAP_GPIO_OPEN as u8))
                .op(Op::LocalSet(0));
        },
        &|asm| {
            asm.op(Op::LocalGet(0))
                .op(Op::PushTrue)
                .op(Op::CallU8(CAP_GPIO_WRITE as u8));
        },
    )
}

/// A [`spin`] module of exactly `len` bytes.
pub fn sized(len: usize) -> Fallible<Vec<u8>> {
    let bare = spin(0).map_err(|e| format!("{e:?}"))?.len();
    // A module's length fields grow by a byte past 127 code bytes, so the
    // padding that reaches `len` is searched for rather than computed.
    for pad in len.saturating_sub(bare + 4)..=len {
        let module = spin(pad).map_err(|e| format!("{e:?}"))?;
        if module.len() == len {
            return Ok(module);
        }
    }
    Err(format!("no spin module of {len} bytes (the smallest is {bare})").into())
}

// ----- Talking to the board ----------------------------------------------------

fn ok<T>(what: &str, r: Result<T, board_vm_client::ClientError>) -> Fallible<T> {
    r.map_err(|e| format!("{what}: {e:?}").into())
}

/// RUN, then take the trace chunk the live loop sends after it: every RUN
/// reads the clock through the traced hook, so a RUN never leaves the trace
/// empty. Unread, those chunks would pile up and fail a later exchange.
fn run(
    client: &mut Client<'_>,
    log: &mut String,
    flags: u8,
    budget: u32,
) -> Fallible<board_vm_client::RunReportInfo> {
    let report = ok("run", client.run(1, flags, budget, 0))?;
    chunk(client.transport_mut(), log, "#BVMTRACE")?;
    Ok(report)
}

/// STOP a background run. It reads the clock too, so a trace follows.
fn stop(client: &mut Client<'_>, log: &mut String) -> Fallible<()> {
    ok("stop", client.stop())?;
    chunk(client.transport_mut(), log, "#BVMTRACE")?;
    Ok(())
}

/// The next text chunk starting with `prefix`; others are logged and passed
/// over, and a restart of the board ends the measurement.
fn chunk(link: &mut Link<'_>, log: &mut String, prefix: &str) -> Fallible<String> {
    for _ in 0..64 {
        let chunk = String::from_utf8_lossy(&link.next_text()?).into_owned();
        if chunk.starts_with(prefix) {
            // These figures size safety constants: a damaged digit must end
            // the measurement, not pass as a number.
            if !chunk_intact(chunk.as_bytes()) {
                return Err(format!("the {prefix} chunk failed its #SUM").into());
            }
            return Ok(chunk);
        }
        if chunk.starts_with("#BVMRESET") {
            return Err("the board restarted".into());
        }
        log.push_str("#HOSTW0 skipped=");
        log.push_str(chunk.lines().next().unwrap_or(""));
        log.push('\n');
    }
    Err(format!("no {prefix} chunk").into())
}

/// Send "#M <command>" and log the whole answering chunk.
fn board_timer(
    link: &mut Link<'_>,
    log: &mut String,
    what: &str,
    n: u64,
    wait: Duration,
) -> Fallible<()> {
    let old = link.timeout;
    link.timeout = wait;
    link.send_line(&format!("#M {what} {n}\n"))?;
    let answer = chunk(link, log, &format!("#BVMW0 {what}"));
    link.timeout = old;
    log.push_str(&answer?);
    Ok(())
}

fn boot_line(link: &mut Link<'_>, log: &mut String) -> Fallible<()> {
    link.send_line("#I\n")?;
    let boot = chunk(link, log, "#BVMBOOT")?;
    log.push_str(&boot);
    Ok(())
}

/// Write `len` pattern bytes 'A'..'Z' while the board is not reading. Returns
/// (bytes the host got rid of in the first `early`, total time in µs).
fn pour(
    link: &mut Link<'_>,
    clock: &dyn Clock,
    len: usize,
    early: Duration,
) -> Fallible<(usize, u128)> {
    let bytes: Vec<u8> = (0..len).map(|i| b'A' + (i % 26) as u8).collect();
    let start = clock.now();
    let (mut sent, mut at_early) = (0, 0);
    while sent < len {
        match link.write_some(&bytes[sent..]) {
            Ok(n) => sent += n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) => {}
            Err(e) => return Err(e.into()),
        }
        if clock.now() - start <= early {
            at_early = sent;
        }
        if clock.now() - start > Duration::from_secs(60) {
            return Err(format!("the host could write only {sent} of {len}").into());
        }
    }
    Ok((at_early, (clock.now() - start).as_micros()))
}

/// One receive test: `len` bytes into a board that is not reading for
/// `stall_ms`. Returns the bytes that survived.
fn rx_once(
    link: &mut Link<'_>,
    clock: &dyn Clock,
    log: &mut String,
    len: usize,
    stall_ms: u64,
) -> Fallible<usize> {
    link.send_line(&format!("#M rx {stall_ms}\n"))?;
    chunk(link, log, "#BVMW0 rxready")?;
    let (early, us) = pour(link, clock, len, Duration::from_millis(stall_ms / 2))?;
    let answer = chunk(link, log, "#BVMW0 rx got")?;
    let got: usize = field(&answer, "got").ok_or("no got=")?;
    let in_order: usize = field(&answer, "in_order").ok_or("no in_order=")?;
    writeln!(
        log,
        "#HOSTW0 rx len={len} got={got} in_order={in_order} stall_ms={stall_ms} \
         host_write_us={us} host_accepted_early={early}"
    )?;
    Ok(got)
}

fn field(text: &str, key: &str) -> Option<usize> {
    text.split_whitespace()
        .find_map(|word| word.strip_prefix(key)?.strip_prefix('='))?
        .parse()
        .ok()
}

/// How long the board must stay away for `len` bytes to arrive meanwhile.
fn stall_for(len: usize, baud: u32) -> u64 {
    1500 + len as u64 * 10_000 / baud as u64
}

// ----- The parts -----------------------------------------------------------------

pub fn measure(
    ports: &dyn SerialPorts,
    clock: &dyn Clock,
    target: &Target,
    port: &str,
    part: &str,
) -> Fallible<String> {
    let (mut link, boot) = reset_and_sync(ports, clock, port, target.line)?;
    let mut log = format!("#HOSTW0 part={part} board={}\n", target.name);
    log.push_str(&String::from_utf8_lossy(&boot));
    let mut client: Client<'_> = BoardVmClient::new({
        link.timeout = Duration::from_secs(30);
        link
    });
    ok("hello", client.hello(0xB27_0000))?;
    let asm = |m: Result<Vec<u8>, AsmError>| -> Fallible<Vec<u8>> {
        m.map_err(|e| format!("{e:?}").into())
    };
    match part {
        "stack" => {
            ok("upload", client.upload_program(1, &sized(LARGEST_MODULE)?))?;
            run(&mut client, &mut log, 0, 100_000)?;
            ok("upload", client.upload_program(1, &asm(pin_loop())?))?;
            run(&mut client, &mut log, 0, 10_000)?;
            ok("upload", client.upload_program(1, &asm(spin(0))?))?;
            run(&mut client, &mut log, RUN_FLAG_BACKGROUND_RUN, 1)?;
            ok("ping", client.ping())?;
            stop(&mut client, &mut log)?;
            boot_line(client.transport_mut(), &mut log)?;
        }
        "turn" => {
            for len in [0, LARGEST_MODULE] {
                let module = if len == 0 { asm(spin(0))? } else { sized(len)? };
                ok("upload", client.upload_program(1, &module))?;
                run(&mut client, &mut log, RUN_FLAG_BACKGROUND_RUN, 1)?;
                writeln!(log, "#HOSTW0 turn module_len={}", module.len())?;
                board_timer(
                    client.transport_mut(),
                    &mut log,
                    "turn",
                    1000,
                    Duration::from_secs(60),
                )?;
                stop(&mut client, &mut log)?;
            }
        }
        "clock" | "tick" => {
            let n = if part == "clock" { 1000 } else { 100 };
            board_timer(
                client.transport_mut(),
                &mut log,
                part,
                n,
                Duration::from_secs(60),
            )?;
        }
        "tx" => {
            for trial in 0..TRIALS {
                let start = clock.now();
                board_timer(
                    client.transport_mut(),
                    &mut log,
                    "tx",
                    4096,
                    Duration::from_secs(30),
                )?;
                writeln!(
                    log,
                    "#HOSTW0 tx trial={trial} n=4096 host_us={}",
                    (clock.now() - start).as_micros()
                )?;
            }
        }
        "drift" => {
            let link = client.transport_mut();
            for trial in 0..3 {
                link.send_line("#M drift 10000\n")?;
                chunk(link, &mut log, "#BVMW0 driftstart")?;
                let start = clock.now();
                chunk(link, &mut log, "#BVMW0 driftend")?;
                writeln!(
                    log,
                    "#HOSTW0 drift trial={trial} board_ms=10000 host_us={}",
                    (clock.now() - start).as_micros()
                )?;
            }
        }
        "rx" => {
            let link = client.transport_mut();
            let baud = target.line.baud;
            for len in [64, 128, 256, 512, 1024, 2048, 4096, 4608, 8192, 16384] {
                let got = rx_once(link, clock, &mut log, len, stall_for(len, baud))?;
                writeln!(log, "#HOSTW0 sweep len={len} lost={}", len - got.min(len))?;
            }
            // The largest length with nothing lost, by bisection.
            let (mut good, mut bad) = (0usize, 16384usize);
            let got = rx_once(link, clock, &mut log, bad, stall_for(bad, baud))?;
            if got == bad {
                writeln!(log, "#HOSTW0 rx_boundary none_lost_up_to={bad}")?;
                good = bad;
            } else {
                while bad - good > 1 {
                    let mid = (good + bad) / 2;
                    if rx_once(link, clock, &mut log, mid, stall_for(mid, baud))? == mid {
                        good = mid;
                    } else {
                        bad = mid;
                    }
                }
            }
            for _ in 0..TRIALS {
                rx_once(link, clock, &mut log, good, stall_for(good, baud))?;
            }
            writeln!(log, "#HOSTW0 rx_boundary largest_lossless={good}")?;
        }
        "ips" => {
            for (name, module) in [
                ("spin", asm(spin(0))?),
                ("arith", asm(arith())?),
                ("pin", asm(pin_loop())?),
                ("nops", asm(nops())?),
            ] {
                ok("upload", client.upload_program(1, &module))?;
                // RESET_VM_BEFORE_RUN on every run: today a foreground run that
                // ends at its budget keeps the handles it opened, so the pin
                // loop would fail with "runtime rejected program" on the 17th.
                // Size the budget for a run of about one second.
                let mut budget = 50_000u32;
                for _ in 0..3 {
                    let report = run(&mut client, &mut log, RUN_FLAG_RESET_VM_BEFORE_RUN, budget)?;
                    let ms = report.elapsed_ms.max(1) as u64;
                    budget =
                        (report.instructions_executed as u64 * 1000 / ms).min(20_000_000) as u32;
                }
                for trial in 0..TRIALS {
                    let start = clock.now();
                    let report = ok(
                        "run",
                        client.run(1, RUN_FLAG_RESET_VM_BEFORE_RUN, budget, 0),
                    )?;
                    let host_us = (clock.now() - start).as_micros();
                    // Outside the timing: the trace follows the report.
                    chunk(client.transport_mut(), &mut log, "#BVMTRACE")?;
                    writeln!(
                        log,
                        "#HOSTW0 ips program={name} trial={trial} budget={budget} insns={} \
                         elapsed_ms={} host_us={host_us} status={:?}",
                        report.instructions_executed, report.elapsed_ms, report.status
                    )?;
                }
            }
        }
        "upload" => {
            let smallest = asm(spin(0))?.len();
            for len in [smallest, 128, LARGEST_MODULE] {
                let module = if len == smallest {
                    asm(spin(0))?
                } else {
                    sized(len)?
                };
                for trial in 0..TRIALS {
                    let start = clock.now();
                    ok("upload", client.upload_program(1, &module))?;
                    writeln!(
                        log,
                        "#HOSTW0 upload len={} trial={trial} us={}",
                        module.len(),
                        (clock.now() - start).as_micros()
                    )?;
                }
            }
            for trial in 0..TRIALS {
                let start = clock.now();
                ok("ping", client.ping())?;
                writeln!(
                    log,
                    "#HOSTW0 ping trial={trial} us={}",
                    (clock.now() - start).as_micros()
                )?;
            }
            // Last, because a refused upload leaves nothing to rely on.
            let too_long = sized(LARGEST_MODULE + 1)?;
            let outcome = client.upload_program(1, &too_long).map(|_| "accepted");
            writeln!(
                log,
                "#HOSTW0 upload_over len={} outcome={outcome:?}",
                too_long.len()
            )?;
        }
        _ => return Err(format!("unknown part {part}").into()),
    }
    writeln!(log, "#HOSTW0 done")?;
    Ok(log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sized_modules_have_exactly_the_asked_length() {
        for len in [128, LARGEST_MODULE, LARGEST_MODULE + 1] {
            assert_eq!(sized(len).unwrap().len(), len);
        }
        assert!(sized(3).is_err());
    }

    #[test]
    fn the_endless_programs_assemble() {
        for module in [spin(0), arith(), pin_loop(), nops()] {
            assert!(module.unwrap().len() <= LARGEST_MODULE);
        }
    }

    #[test]
    fn fields_are_read_from_board_lines() {
        let line = "#BVMW0 rx got=12 in_order=7\n#SUM 1\n";
        assert_eq!(field(line, "got"), Some(12));
        assert_eq!(field(line, "in_order"), Some(7));
        assert_eq!(field(line, "absent"), None);
    }

    /// A link that hands out one prepared reply.
    struct Replay(Vec<u8>);

    impl crate::link::ByteLink for Replay {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.len().min(buf.len());
            buf[..n].copy_from_slice(&self.0[..n]);
            self.0.drain(..n);
            Ok(n)
        }
        fn write_all(&mut self, _: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn take(reply: Vec<u8>) -> Fallible<String> {
        let clock = crate::os::SystemClock::new();
        let mut link = Link::new(Box::new(Replay(reply)), &clock);
        chunk(&mut link, &mut String::new(), "#BVMW0 rx")
    }

    #[test]
    fn a_chunk_with_a_bad_sum_ends_the_measurement() {
        let mut good = crate::link::seal(b"#BVMW0 rx got=512\n");
        good.push(0);
        assert!(take(good.clone()).is_ok());
        let at = good.iter().position(|&b| b == b'5').unwrap();
        good[at] = b'4';
        assert!(take(good).is_err());
    }

    #[test]
    fn a_longer_write_gets_a_longer_stall() {
        assert!(stall_for(16_384, 115_200) > 1500 + 1400);
    }
}
