//! # Collecting trials and the live edit loop
//!
//! Board-agnostic: the caller passes the ports, the clock, the line
//! settings and the name the board must report. Results come back as text
//! (the raw log the analysis reads); writing files is the caller's job.

use std::fmt::Write as _;
use std::time::Duration;

use board_vm_client::BoardVmClient;
use board_vm_protocol::RunStatus;

use crate::link::{chunk_intact, reset_and_sync, Clock, Fallible, LineSettings, Link, SerialPorts};
use crate::recording::{run_reference, run_value_code, Event, VM_BUDGET};
use crate::workloads;

/// What the host needs to know about the board under test: data, not code.
#[derive(Debug, Clone)]
pub struct Target {
    /// The name the firmware reports in its boot chunk ("board=<name>").
    pub name: String,
    pub line: LineSettings,
}

fn exchange<T>(result: Result<T, board_vm_client::ClientError>) -> Fallible<T> {
    result.map_err(|e| format!("board exchange failed: {e:?}").into())
}

/// The trace chunk that follows a live RUN, failing at once if the board
/// restarted instead.
fn next_trace(link: &mut Link<'_>, clock: &dyn Clock, deadline: Duration) -> Fallible<Vec<u8>> {
    loop {
        if clock.now() >= deadline {
            return Err("no trace before the deadline".into());
        }
        let chunk = link.next_text()?;
        if chunk.starts_with(b"#BVMTRACE") {
            return Ok(chunk);
        }
        if chunk.starts_with(b"#BVMRESET") {
            return Err("the board restarted during the run".into());
        }
    }
}

fn text(chunk: &[u8]) -> String {
    String::from_utf8_lossy(chunk).into_owned()
}

/// A log larger than this is a board that will not stop talking. The
/// biggest real one (30 traces of 1,000 events) is about 1 MiB.
const MAX_LOG: usize = 64 << 20;

/// How long one collection may take in all: generous for the slowest real
/// workload (30 pulse trials of 1.5 s each), short enough that a board
/// sending endless chunks fails the run instead of hanging it.
fn collect_deadline(clock: &dyn Clock, trials: u32) -> Duration {
    clock.now() + Duration::from_secs(60) + Duration::from_secs(10) * trials
}

/// Append a board chunk to the log, refusing what would corrupt it.
///
/// The host's own lines in the log start with "#HOST". The analysis tells
/// them apart from the board's by that prefix alone, so a board line with
/// it (a fault, or a hostile board) could pose as the host's account of a
/// trial and still pass the board's checksum. Such a chunk ends the run.
fn push_board_text(
    log: &mut String,
    chunk: &[u8],
    clock: &dyn Clock,
    deadline: Duration,
) -> Fallible<()> {
    let body = text(chunk);
    if body.lines().any(|line| line.starts_with("#HOST")) {
        return Err("the board sent a line that looks like one of the host's".into());
    }
    if log.len() + body.len() > MAX_LOG {
        return Err("the board sent more than 64 MiB in one collection".into());
    }
    if clock.now() >= deadline {
        return Err("the collection ran past its deadline".into());
    }
    log.push_str(&body);
    Ok(())
}

/// Reset the board, check it runs the expected build, run `trials` trials
/// and return every chunk it sent, plus the host's own measurements.
pub fn collect(
    ports: &dyn SerialPorts,
    clock: &dyn Clock,
    target: &Target,
    port: &str,
    mode: &str,
    name: &str,
    trials: u32,
) -> Fallible<String> {
    let module = workloads::by_name(name)
        .ok_or("unknown workload")?
        .map_err(|e| format!("{e:?}"))?;
    let (mut link, boot) = reset_and_sync(ports, clock, port, target.line)?;
    let deadline = collect_deadline(clock, trials);
    let mut log = format!(
        "#HOSTMETA board={} mode={mode} wl={name} trials={trials} module_len={} baud={}\n",
        target.name,
        module.len(),
        target.line.baud
    );
    push_board_text(&mut log, &boot, clock, deadline)?;
    let boot = text(&boot);
    if !boot.contains(&format!("board={} mode={mode} ", target.name)) {
        return Err(format!("board is running a different build: {}", boot.trim_end()).into());
    }

    if mode == "live" {
        let mut client: BoardVmClient<Link<'_>, 512, 768, 768> = BoardVmClient::new(link);
        exchange(client.hello(0xB20_0001))?;
        let start = clock.now();
        exchange(client.upload_program(1, &module))?;
        writeln!(log, "#HOSTUPLOAD us={}", (clock.now() - start).as_micros())?;
        for trial in 0..trials {
            let start = clock.now();
            let report = exchange(client.run(1, 0, VM_BUDGET, 0))?;
            let host_us = (clock.now() - start).as_micros();
            let chunk = next_trace(client.transport_mut(), clock, deadline)?;
            let (kind, value) = run_value_code(&report.returns);
            let status = (report.status != RunStatus::Halted) as u8;
            push_board_text(&mut log, &chunk, clock, deadline)?;
            writeln!(
                log,
                "#HOST trial={trial} status={status} kind={kind} value={value} insns={} \
                 host_us={host_us} elapsed_ms={}",
                report.instructions_executed, report.elapsed_ms
            )?;
            clock.sleep(Duration::from_millis(20));
        }
    } else {
        link.send_line(&format!("#T {trials}\n"))?;
        loop {
            if clock.now() >= deadline {
                return Err("the collection ran past its deadline".into());
            }
            let chunk = link.next_text()?;
            if chunk.starts_with(b"#BVMRESET") {
                return Err("the board restarted during the run".into());
            }
            if chunk.starts_with(b"#BVMERR") {
                return Err(
                    format!("the board refused the command: {}", text(&chunk).trim_end()).into(),
                );
            }
            if chunk.starts_with(b"#BVMBOOT") {
                continue; // a late answer to a repeated "#I"
            }
            let done = chunk.starts_with(b"#BVMDONE");
            push_board_text(&mut log, &chunk, clock, deadline)?;
            if done {
                break;
            }
        }
    }
    Ok(log)
}

/// The live edit loop: per edit, assemble a changed program, upload it, run
/// it and wait for its trace. Returns CSV rows.
pub fn live_iterate(
    ports: &dyn SerialPorts,
    clock: &dyn Clock,
    target: &Target,
    port: &str,
    edits: u16,
) -> Fallible<String> {
    live_sweep(ports, clock, target, port, edits, workloads::edit)
}

pub fn live_sweep(
    ports: &dyn SerialPorts,
    clock: &dyn Clock,
    target: &Target,
    port: &str,
    edits: u16,
    make_edit: fn(u16) -> Result<Vec<u8>, board_vm_asm::AsmError>,
) -> Fallible<String> {
    let (link, boot) = reset_and_sync(ports, clock, port, target.line)?;
    if !text(&boot).contains(&format!("board={} mode=live ", target.name)) {
        return Err("board is not running the live build".into());
    }
    let recorder_off = text(&boot)
        .split_ascii_whitespace()
        .any(|word| word == "recorder=none");
    let mut client: BoardVmClient<Link<'_>, 512, 768, 768> = BoardVmClient::new(link);
    exchange(client.hello(0xB20_0002))?;
    let mut log =
        String::from("edit,module_bytes,assemble_us,upload_us,run_us,total_us,upload_to_trace_us,translate_cycles,ran_in,verification,trace_ok\n");
    for e in 0..edits {
        // The edit is "saved" here: everything after is the tool's latency.
        let t0 = clock.now();
        let module = make_edit(e).map_err(|err| format!("{err:?}"))?;
        let t1 = clock.now();
        exchange(client.upload_program(1, &module))?;
        let t2 = clock.now();
        let report = exchange(client.run(1, 0, VM_BUDGET, 0))?;
        let deadline = clock.now() + Duration::from_secs(60);
        let received = if recorder_off {
            None
        } else {
            Some(next_trace(client.transport_mut(), clock, deadline)?)
        };
        let t3 = clock.now();
        let chunk = match received {
            Some(trace) => trace,
            None => {
                // Timing stopped at RUN_REPORT. Read route and translation
                // metadata with the observer command after that endpoint.
                let link = client.transport_mut();
                link.send_line("#I\n")?;
                loop {
                    if clock.now() >= deadline {
                        return Err("live route metadata timed out".into());
                    }
                    let chunk = link.next_text()?;
                    if chunk.starts_with(b"#BVMBOOT") {
                        break chunk;
                    }
                    if chunk.starts_with(b"#BVMRESET") {
                        return Err("board reset after the live run".into());
                    }
                }
            }
        };
        // Validate after stopping the clock. The timestamps measure arrival
        // of the trace that subsequently passes the full virtual oracle.
        let (effects, ret, instructions) = run_reference(&module)?;
        let trace = text(&chunk);
        let mut lines = trace.lines();
        let header = lines.next().unwrap_or_default();
        let field = |key: &str| {
            header.split_ascii_whitespace().find_map(|word| {
                let (name, value) = word.split_once('=')?;
                (name == key).then_some(value)
            })
        };
        let recorded: Option<Vec<Event>> = lines
            .take_while(|line| !line.starts_with("#SUM "))
            .map(|line| {
                let mut parts = line.split_ascii_whitespace();
                let event = (
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                    parts.next()?.parse().ok()?,
                );
                let _: u32 = parts.next()?.parse().ok()?;
                let _: u32 = parts.next()?.parse().ok()?;
                parts.next().is_none().then_some(event)
            })
            .collect();
        // The live protocol samples now_ms around execution. Its trace
        // includes these observer events even though the edit never
        // requests a clock reading. Check the raw count before projection.
        let observed = recorded.as_ref().map(|events| {
            events
                .iter()
                .copied()
                .filter(|(kind, _, _)| *kind != 6)
                .collect::<Vec<_>>()
        });
        let translate_cycles = field("translate_cycles")
            .and_then(|value| value.parse::<u32>().ok())
            .map(|value| value.to_string())
            .unwrap_or_default();
        let route = match field("ran_in") {
            Some("fast") => "fast",
            Some("stack") => "stack",
            _ => "",
        };
        let effect_check = if recorder_off {
            ("report", true)
        } else if let Some(digest) = field("effect_digest") {
            let expected = effects
                .iter()
                .fold(2166136261u32, |hash, (kind, pin, arg)| {
                    [
                        *kind,
                        pin.to_le_bytes()[0],
                        pin.to_le_bytes()[1],
                        arg.to_le_bytes()[0],
                        arg.to_le_bytes()[1],
                    ]
                    .into_iter()
                    .fold(hash, |hash, byte| {
                        (hash ^ u32::from(byte)).wrapping_mul(16777619)
                    })
                });
            (
                "digest",
                field("overflow") == Some("0")
                    && field("n").and_then(|n| n.parse().ok()) == Some(effects.len())
                    && digest.parse::<u32>().ok() == Some(expected)
                    && recorded.as_ref().is_some_and(Vec::is_empty),
            )
        } else {
            (
                "trace",
                field("overflow") == Some("0")
                    && field("n").and_then(|n| n.parse().ok()) == recorded.as_ref().map(Vec::len)
                    && observed.as_ref() == Some(&effects),
            )
        };
        let (verification, agrees) = effect_check;
        let ok = chunk_intact(&chunk)
            && agrees
            && report.status == RunStatus::Halted
            && run_value_code(&report.returns) == ret
            && report.instructions_executed == instructions;
        if !ok {
            let first_difference = observed.as_ref().and_then(|events| {
                events
                    .iter()
                    .zip(&effects)
                    .position(|(actual, expected)| actual != expected)
            });
            eprintln!(
                "edit {e}: seal={} overflow={:?} traced_events={:?}/{} first_difference={:?} status={:?} return={:?}/{:?} instructions={}/{}",
                chunk_intact(&chunk),
                field("overflow"),
                observed.as_ref().map(Vec::len),
                effects.len(),
                first_difference,
                report.status,
                run_value_code(&report.returns),
                ret,
                report.instructions_executed,
                instructions,
            );
        }
        writeln!(
            log,
            "{e},{},{},{},{},{},{},{translate_cycles},{route},{verification},{ok}",
            module.len(),
            (t1 - t0).as_micros(),
            (t2 - t1).as_micros(),
            (t3 - t2).as_micros(),
            (t3 - t0).as_micros(),
            (t3 - t1).as_micros(),
        )?;
    }
    Ok(log)
}
