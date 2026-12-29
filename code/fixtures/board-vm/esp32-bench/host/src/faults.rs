//! # Fault tests: a program that runs out of something (issue #24200)
//!
//! An interpreter on a board has three classic ways to die: deep recursion,
//! a full stack, and full memory. Espruino, for one, reboots on deep
//! recursion. Board VM must instead answer a **typed error** and stay
//! **controllable**: the next HELLO is answered, and the next program runs.
//!
//! ```text
//!   for each case:   upload --> (refused?) --> run --> (error? budget?)
//!                      then:   HELLO           must be answered
//!                      then:   run `toggle`    must halt (nothing leaked)
//! ```
//!
//! The same cases run against the fake board in the unit tests (the real
//! `board-vm-device` and runtime over a recording HAL) and, with
//! `bvm-bench faults`, against a flashed live image.
//!
//! ## What each case can and cannot show
//!
//! * **Recursion.** The bytecode has no instruction that calls bytecode:
//!   `CALL` names a board capability and `RETURN` ends the run. A program
//!   therefore cannot recurse at all. The nearest attempts are a `CALL` to
//!   an id that is no capability (refused) and a jump to itself for ever
//!   (stopped by the instruction budget).
//! * **Stack.** The validator computes the stack's depth before anything
//!   runs, so overflow is refused at upload rather than met at run time.
//! * **Memory.** Nothing allocates at run time. What can be exhausted is the
//!   program store (refused at PROGRAM_BEGIN). A loop that opens one pin
//!   again and again is stopped by the second open (the pin is busy), and the
//!   run's end releases what it held. It does not fill the handle table: the
//!   bench image opens only two pins. A full table is tested on the host, in
//!   `board-vm-runtime/tests/faulting_hal.rs`.
//!
//! The limits differ by board (ESP32 and Pico: 32 stack values, 8,192
//! program bytes; Uno R4: 16 and 4,096), so every case exceeds the largest.

use std::fmt::Write as _;
use std::time::Duration;

use board_vm_asm::Assembler;
use board_vm_client::{BoardVmClient, ClientError};
use board_vm_ir::{Op, CAP_GPIO_OPEN, MODULE_MAGIC, MODULE_VERSION};
use board_vm_protocol::RunStatus;

use crate::bench::Target;
use crate::link::{reset_and_sync, Clock, Fallible, Link, SerialPorts};
use crate::recording::VM_BUDGET;
use crate::workloads;

/// Error codes of the wire protocol (BVM01), as `board-vm-device` sends them.
pub const PAYLOAD_TOO_LARGE: u16 = 0x0004;
pub const INVALID_PROGRAM: u16 = 0x0200;
pub const INVALID_BYTECODE: u16 = 0x0201;

/// Instructions the endless loop may run before the board must stop it.
const SPIN_BUDGET: u32 = 100_000;

/// Larger than every board's program store.
const TOO_BIG: usize = 20_000;

/// How one program must end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// PROGRAM_BEGIN or PROGRAM_END answered this error.
    UploadRefused(u16),
    /// RUN answered this error.
    RunRefused(u16),
    /// RUN reported that the instruction budget ended it.
    BudgetExceeded,
    /// RUN halted normally.
    Halted,
}

pub struct Case {
    pub name: &'static str,
    pub module: Vec<u8>,
    pub expect: Outcome,
}

/// Wrap code in a module header **without** validating it: these programs are
/// meant to be refused by the board, so the assembler must not refuse first.
///
/// ```text
///   "BVM1" version flags max_stack 0 | uleb code_len | code | const_len=0
/// ```
fn module(max_stack: u8, asm: &Assembler) -> Fallible<Vec<u8>> {
    let code = asm.assemble_code().map_err(|e| format!("{e:?}"))?;
    let mut out = Vec::from(MODULE_MAGIC);
    out.extend_from_slice(&[MODULE_VERSION, 0, max_stack, 0]);
    let mut len = code.len();
    while len >= 0x80 {
        out.push((len & 0x7f) as u8 | 0x80);
        len >>= 7;
    }
    out.push(len as u8);
    out.extend_from_slice(&code);
    out.push(0);
    Ok(out)
}

pub fn cases() -> Fallible<Vec<Case>> {
    // Recursion: the only CALL there is names a capability; 0x7F00 is none.
    let mut call = Assembler::new();
    call.op(Op::CallU16(0x7F00)).op(Op::Halt);

    // ... and the only way to repeat is a backward jump.
    let mut spin = Assembler::new();
    let top = spin.label();
    spin.bind(top).jump(top);

    // Stack: a loop that pushes and never pops. It declares 16 values, which
    // every board allows, so only the growth can be what is refused.
    let mut grow = Assembler::new();
    let top = grow.label();
    grow.bind(top).op(Op::PushU8(1)).jump(top);

    // Stack: a program that says it needs more than any board has.
    let mut declared = Assembler::new();
    declared.op(Op::Halt);

    // Memory: a program store overflow. Size is all that matters.
    let big = vec![0; TOO_BIG];

    // Resources: open the same output again and again, never closing. The
    // second open finds the pin busy. (The handle table itself cannot be
    // filled on the bench image, which lets a program open two pins only.)
    let mut handles = Assembler::new();
    let top = handles.label();
    handles
        .bind(top)
        .op(Op::PushU8(workloads::LED))
        .op(Op::PushU8(workloads::MODE_OUTPUT))
        .op(Op::CallU8(CAP_GPIO_OPEN as u8))
        .op(Op::Drop)
        .jump(top);

    let case = |name, module, expect| Case {
        name,
        module,
        expect,
    };
    Ok(vec![
        case(
            "recursion-call",
            module(1, &call)?,
            Outcome::UploadRefused(INVALID_BYTECODE),
        ),
        case("endless-loop", module(1, &spin)?, Outcome::BudgetExceeded),
        case(
            "stack-growth",
            module(16, &grow)?,
            Outcome::UploadRefused(INVALID_BYTECODE),
        ),
        case(
            "stack-declared",
            module(255, &declared)?,
            Outcome::UploadRefused(INVALID_BYTECODE),
        ),
        case(
            "program-too-large",
            big,
            Outcome::UploadRefused(PAYLOAD_TOO_LARGE),
        ),
        case(
            "pin-reopen",
            module(2, &handles)?,
            Outcome::RunRefused(INVALID_PROGRAM),
        ),
    ])
}

type Client<'c> = BoardVmClient<Link<'c>, 512, 768, 768>;

/// The board's answer as an outcome, or why it is none (no answer, a garbled
/// one): that is never a pass.
fn board_error(error: ClientError) -> Result<u16, String> {
    match error {
        ClientError::Board(board) => Ok(board.code),
        other => Err(format!("no typed answer: {other:?}")),
    }
}

fn outcome(client: &mut Client<'_>, module: &[u8], budget: u32) -> Result<Outcome, String> {
    if let Err(error) = client.upload_program(1, module) {
        return Ok(Outcome::UploadRefused(board_error(error)?));
    }
    match client.run(1, 0, budget, 0) {
        Err(error) => Ok(Outcome::RunRefused(board_error(error)?)),
        Ok(report) => match report.status {
            RunStatus::Halted => Ok(Outcome::Halted),
            RunStatus::BudgetExceeded => Ok(Outcome::BudgetExceeded),
            other => Err(format!("unexpected run status {other:?}")),
        },
    }
}

/// Run `cases` on a board already greeted. Returns one line per case and
/// whether all passed. Stops at the first case after which the board is not
/// controllable: nothing later would mean anything.
pub fn run_cases(client: &mut Client<'_>, cases: &[Case]) -> Fallible<(String, bool)> {
    let good = workloads::toggle().map_err(|e| format!("{e:?}"))?;
    let (mut log, mut passed) = (String::new(), true);
    for (i, case) in cases.iter().enumerate() {
        let budget = match case.expect {
            Outcome::BudgetExceeded => SPIN_BUDGET,
            _ => VM_BUDGET,
        };
        let got = outcome(client, &case.module, budget);
        let typed = got == Ok(case.expect);
        // Controllable: HELLO answered, then a good program halts. No reset
        // is asked for, so a pin the case left held would make it fail.
        let hello = client.hello(0xFA_0000 + i as u32).map(drop);
        let after = match &hello {
            Ok(()) => outcome(client, &good, VM_BUDGET),
            Err(e) => Err(format!("HELLO not answered: {e:?}")),
        };
        let controllable = after == Ok(Outcome::Halted);
        passed &= typed && controllable;
        writeln!(
            log,
            "fault case={} result={} expect={:?} got={got:?} hello={} after={after:?}",
            case.name,
            if typed && controllable {
                "pass"
            } else {
                "FAIL"
            },
            case.expect,
            if hello.is_ok() { "ok" } else { "none" },
        )?;
        if !controllable {
            writeln!(log, "fault stopped: the board is not controllable")?;
            break;
        }
    }
    Ok((log, passed))
}

/// `text` with every control character but the newline escaped.
///
/// The log holds the board's own boot chunk, and a board (or a corrupted
/// line) can put terminal escape sequences in it: clear the screen, retitle
/// the window, write the clipboard (OSC 52). The file keeps the bytes as
/// they came; only what is printed goes through here.
pub fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_control() && c != '\n' {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

/// Reset a board running the live image and put every case to it.
pub fn faults(
    ports: &dyn SerialPorts,
    clock: &dyn Clock,
    target: &Target,
    port: &str,
) -> Fallible<(String, bool)> {
    let (mut link, boot) = reset_and_sync(ports, clock, port, target.line)?;
    let boot = String::from_utf8_lossy(&boot).into_owned();
    if !boot.contains(&format!("board={} mode=live ", target.name)) {
        return Err("board is not running the live build".into());
    }
    link.timeout = Duration::from_secs(30);
    let mut client: Client<'_> = BoardVmClient::new(link);
    client
        .hello(0xFA_FFFF)
        .map_err(|e| format!("board exchange failed: {e:?}"))?;
    let (log, passed) = run_cases(&mut client, &cases()?)?;
    Ok((format!("{boot}{log}"), passed))
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::*;
    use crate::fake::{FakeBoard, FakeClock, Faults, FAKE_PATH};
    use crate::link::LineSettings;

    fn target() -> Target {
        Target {
            name: "fake".into(),
            line: LineSettings {
                baud: 115_200,
                dtr: true,
                rts: true,
            },
        }
    }

    fn board(faults: Faults) -> (Rc<FakeClock>, FakeBoard) {
        let clock = Rc::new(FakeClock::default());
        let module = workloads::toggle().unwrap();
        let board = FakeBoard::new(clock.clone(), "live", "any", module).with_faults(faults);
        (clock, board)
    }

    #[test]
    fn every_case_gets_a_typed_answer_and_leaves_the_board_controllable() {
        let (clock, board) = board(Faults::default());
        let (log, passed) = faults(&board, &*clock, &target(), FAKE_PATH).unwrap();
        assert!(passed, "{log}");
        for case in cases().unwrap() {
            let line = format!("fault case={} result=pass ", case.name);
            assert!(log.contains(&line), "{line}\n{log}");
        }
    }

    /// Negative control: a wrong expectation must fail, so the comparison
    /// is really made.
    #[test]
    fn an_answer_that_is_not_the_expected_one_fails() {
        let (clock, board) = board(Faults::default());
        let (link, _) = reset_and_sync(&board, &*clock, FAKE_PATH, target().line).unwrap();
        let mut client: Client<'_> = BoardVmClient::new(link);
        client.hello(1).unwrap();
        let mut all = cases().unwrap();
        all[0].expect = Outcome::Halted;
        all[5].expect = Outcome::RunRefused(PAYLOAD_TOO_LARGE);
        let (log, passed) = run_cases(&mut client, &all).unwrap();
        assert!(!passed);
        assert_eq!(log.matches("result=FAIL").count(), 2, "{log}");
    }

    /// Negative control: a board that vanishes is not "controllable".
    #[test]
    fn a_board_that_stops_answering_fails_and_ends_the_run() {
        let (clock, board) = board(Faults {
            vanish_on_run_frame: true,
            ..Faults::default()
        });
        let (log, passed) = faults(&board, &*clock, &target(), FAKE_PATH).unwrap();
        assert!(!passed, "{log}");
        assert!(log.contains("not controllable"), "{log}");
        assert_eq!(log.matches("result=").count(), 1, "{log}");
    }

    #[test]
    fn what_a_board_sends_cannot_drive_the_terminal() {
        // ESC sequences, an OSC with its BEL, a carriage return, and the
        // one-byte C1 form of CSI.
        let hostile = "#BVMBOOT \x1b[2J\x1b]52;c;aGk=\x07\r\u{9b}31m ok\nnext\n";
        let shown = printable(hostile);
        assert!(
            shown.chars().all(|c| c == '\n' || !c.is_control()),
            "{shown:?}"
        );
        assert_eq!(
            shown,
            "#BVMBOOT \\u{1b}[2J\\u{1b}]52;c;aGk=\\u{7}\\r\\u{9b}31m ok\nnext\n"
        );
        assert_eq!(printable("plain µs text\n"), "plain µs text\n");
    }

    #[test]
    fn another_mode_is_refused() {
        let clock = Rc::new(FakeClock::default());
        let module = workloads::toggle().unwrap();
        let board = FakeBoard::new(clock.clone(), "native", "toggle", module);
        assert!(faults(&board, &*clock, &target(), FAKE_PATH).is_err());
    }
}
