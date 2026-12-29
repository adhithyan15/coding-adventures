//! # Differential and fuzz tests for native C ejection
//!
//! The ejector promises that the C function it writes does what the
//! interpreter would have done. We cannot prove that with a handful of
//! examples, so these tests ask the question thousands of times with programs
//! no person wrote:
//!
//! ```text
//!   random program ──┬──> real VM + recording HAL ──> effect trace, result
//!                    │                                      ║  must be
//!                    └──> eject to C ─> cc ─> run ──> effect trace, result
//! ```
//!
//! Three properties are checked:
//!
//! 1. **Same behaviour.** Same hardware calls, same order, same arguments,
//!    same returned value, and, when a hook is told to fail, the same place
//!    to stop.
//! 2. **Clean C.** The emitted code compiles with a strict warning set as
//!    errors and runs under UBSan and AddressSanitizer without a report.
//! 3. **Fail closed.** Damaged modules never panic the ejector, and a refusal
//!    writes nothing.
//!
//! Randomness comes from a tiny seeded generator below, so every run of this
//! file is identical and a failure message carries the seed that rebuilds the
//! program. A missing C compiler is a test **failure**, never a skip.

use board_vm_asm::Assembler;
use board_vm_eject::native_c::{
    eject_native_c, write_native_header, NativeEjectError, NativeTarget,
};
use board_vm_ir::{
    parse_module, CapabilitySet, Op, CAP_GPIO_CLOSE, CAP_GPIO_OPEN, CAP_GPIO_READ, CAP_GPIO_WRITE,
    CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS,
};
use board_vm_runtime::fast::{FastForm, FastRunError, ProgramId};
use board_vm_runtime::fast::{NoImage, Port, Request, Workspace};
use board_vm_runtime::RunCursor;
use board_vm_runtime::{
    BoardHal, GpioMode, HalError, Level, RunEnd, RunReport, RunStatus, Runtime, RuntimeError, Value,
};

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::Command;

// ---------------------------------------------------------------------------
// Seeded randomness
// ---------------------------------------------------------------------------

/// xorshift64: three shifts and xors give a sequence that looks random and is
/// completely determined by its starting value.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // Zero is the one state xorshift never leaves.
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

// ---------------------------------------------------------------------------
// The simulated board, once in Rust (for the VM) and once in C (for the
// ejected code). The two must be kept in step.
// ---------------------------------------------------------------------------

const EV_OPEN: u8 = 1;
const EV_WRITE: u8 = 2;
const EV_READ: u8 = 3;
const EV_CLOSE: u8 = 4;
const EV_SLEEP: u8 = 5;
const EV_NOW: u8 = 6;

/// How the simulated board behaves for one run.
#[derive(Debug, Clone, Copy)]
struct Board {
    /// The n-th GPIO read returns bit `n % 32` of this.
    levels: u32,
    /// What the C read hook returns for HIGH. Any non-negative, non-zero value
    /// means HIGH; a driver may hand back a masked register bit, not just 1.
    high: i32,
    /// First `now_ms` value; chosen near the top of `u32` to reach wraparound.
    now_base: u32,
    /// Fault injection: the fallible hook call with this index reports a
    /// hardware error. `u32::MAX` means none does.
    fail_at: u32,
}

impl Board {
    fn random(rng: &mut Rng, fail_at: u32) -> Self {
        Self {
            levels: rng.next() as u32,
            high: [1, 1, 2, 0x10, i32::MAX][rng.below(5) as usize],
            now_base: u32::MAX - rng.below(64) as u32,
            fail_at,
        }
    }
}

/// What one execution did: every hardware effect, then how it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Trace {
    events: Vec<(u8, u16, u32)>,
    faulted: bool,
    /// (kind, value) as `bvm_native_result_t` encodes it.
    result: (u8, u32),
}

struct Hal {
    board: Board,
    events: RefCell<Vec<(u8, u16, u32)>>,
    calls: u32,
    reads: u32,
    nows: Cell<u32>,
    /// Pins open when the injected failure happened, and the number of
    /// events recorded up to and including it.
    ///
    /// Since BVM22 the interpreter releases everything a faulted run holds
    /// before it returns, so every HAL call after the injected failure is
    /// the runtime's release, not the program. The ejected C function leaves
    /// that to the firmware around it (see the module documentation of
    /// `native_c`), so the comparison takes the program's part of the trace
    /// and checks the release part on its own: exactly one close per pin
    /// that was open, nothing else.
    open: Vec<u16>,
    failed_after: Option<(usize, Vec<u16>)>,
}

impl Hal {
    fn call(&mut self, kind: u8, pin: u16, arg: u32) -> Result<(), HalError> {
        self.events.borrow_mut().push((kind, pin, arg));
        let index = self.calls;
        self.calls += 1;
        if index == self.board.fail_at {
            self.failed_after = Some((self.events.borrow().len(), self.open.clone()));
            Err(HalError::BoardFault)
        } else {
            match kind {
                EV_OPEN => self.open.push(pin),
                EV_CLOSE => self.open.retain(|&open| open != pin),
                _ => {}
            }
            Ok(())
        }
    }
}

impl BoardHal for Hal {
    // BVM22 release operations. This fake drives no real pins, so there is
    // nothing to return to a safe state.
    const PIN_COUNT: u16 = 256;
    fn pwm_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn dac_release(&mut self, _pin: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn spi_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn uart_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn can_close(&mut self, _token: u32) -> Result<(), HalError> {
        Ok(())
    }
    fn fault_stop(&mut self) -> bool {
        true
    }

    /// No buses: nothing for a bus to hold.
    fn bus_lines(&self, _kind: board_vm_runtime::BusKind, _bus: u16) -> board_vm_runtime::BusLines {
        board_vm_runtime::BusLines::NONE
    }

    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
    }
    fn gpio_open(&mut self, pin: u16, mode: GpioMode) -> Result<u32, HalError> {
        let mode = match mode {
            GpioMode::Input => 0,
            GpioMode::Output => 1,
            GpioMode::InputPullup => 2,
            GpioMode::InputPulldown => 3,
        };
        self.call(EV_OPEN, pin, mode).map(|()| u32::from(pin))
    }
    fn gpio_write(&mut self, token: u32, level: Level) -> Result<(), HalError> {
        self.call(EV_WRITE, token as u16, u32::from(level == Level::High))
    }
    fn gpio_read(&mut self, token: u32) -> Result<Level, HalError> {
        let level = (self.board.levels >> (self.reads % 32)) & 1;
        self.reads += 1;
        let recorded = if self.calls == self.board.fail_at {
            0
        } else {
            level
        };
        self.call(EV_READ, token as u16, recorded)?;
        Ok(if level == 1 { Level::High } else { Level::Low })
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.call(EV_CLOSE, token as u16, 0)
    }
    fn sleep_ms(&mut self, duration_ms: u16) -> Result<(), HalError> {
        self.call(EV_SLEEP, 0, u32::from(duration_ms))
    }
    fn now_ms(&self) -> u32 {
        let n = self.nows.get();
        self.nows.set(n + 1);
        let now = self.board.now_base.wrapping_add(n.wrapping_mul(7));
        self.events.borrow_mut().push((EV_NOW, 0, now));
        now
    }
}

const C_HOOKS: &str = r#"
#include <stddef.h>
#include <stdio.h>

static uint32_t calls, reads, nows, levels, now_base, fail_at;
static int32_t high;

static void ev(unsigned kind, unsigned pin, uint32_t arg) {
  printf("%u %u %lu\n", kind, pin, (unsigned long)arg);
}
static int failing(void) { return calls++ == fail_at; }

int32_t bvm_hook_gpio_open(uint16_t pin, uint8_t mode) {
  ev(1u, pin, mode);
  return failing() ? -1 : 0;
}
int32_t bvm_hook_gpio_write(uint16_t pin, uint8_t level) {
  ev(2u, pin, level);
  return failing() ? -1 : 0;
}
int32_t bvm_hook_gpio_read(uint16_t pin) {
  uint32_t level = (levels >> (reads++ % 32u)) & 1u;
  if (failing()) {
    ev(3u, pin, 0u);
    return -1;
  }
  ev(3u, pin, level);
  return level ? high : 0;
}
int32_t bvm_hook_gpio_close(uint16_t pin) {
  ev(4u, pin, 0u);
  return failing() ? -1 : 0;
}
int32_t bvm_hook_sleep_ms(uint16_t duration_ms) {
  ev(5u, 0u, duration_ms);
  return failing() ? -1 : 0;
}
uint32_t bvm_hook_now_ms(void) {
  uint32_t now = now_base + nows++ * 7u;
  ev(6u, 0u, now);
  return now;
}
"#;

/// Run a module on the real interpreter, sized like the ejection target.
/// `None` means it did not finish within `budget`.
fn run_vm(module: &[u8], board: Board, budget: u32, label: &str) -> Option<Trace> {
    let code = parse_module(module).expect("admitted modules parse").code;
    let mut runtime = new_runtime(board);
    let outcome = runtime.run_code(code, budget);
    trace_of(runtime, outcome, module, board, label)
}

fn new_runtime(board: Board) -> Runtime<Hal, 16, 4> {
    Runtime::new(Hal {
        board,
        events: RefCell::default(),
        calls: 0,
        reads: 0,
        nows: Cell::new(0),
        open: Vec::new(),
        failed_after: None,
    })
}

/// What `run_fast` translates.
const PROGRAM: ProgramId = ProgramId {
    slot: 0,
    generation: 1,
};

/// The third leg (BVM25): the same module through the fast form's translator
/// and loop, on the same simulated board. `None` when the module has no
/// image, which is normal for a program without a loop or with a type the
/// translator cannot prove.
fn run_fast(module: &[u8], board: Board, budget: u32, label: &str) -> Option<Trace> {
    let parsed = parse_module(module).expect("admitted modules parse");
    let mut runtime = new_runtime(board);
    let mut words = vec![0; 2048];
    let mut fast = FastForm::new(&mut words);
    let mut workspace = Box::new(Workspace::new());
    let request = Request {
        slot: 0,
        generation: 1,
        module: &parsed,
        capabilities: CapabilitySet::blink_mvp(),
        port: Port::for_max_stack(16, Hal::PIN_COUNT),
    };
    match fast.translate(request, &mut workspace) {
        Ok(_) => {}
        Err(reason) => {
            assert_ne!(reason, NoImage::ImageCheckFailed, "{label}: {module:02X?}");
            return None;
        }
    }
    // Budgets are finite here: a mutated module may loop for ever.
    let refused = runtime.fast_refusal(&fast, PROGRAM, &parsed, budget, RunEnd::FOREGROUND);
    assert_eq!(refused, None, "{label}");
    let outcome = runtime
        .run_module_fast_slice(
            &mut fast,
            PROGRAM,
            &parsed,
            &mut workspace,
            &mut RunCursor::new(),
            budget,
            RunEnd::FOREGROUND,
        )
        .map_err(|error| match error {
            FastRunError::Run(error) => error,
            FastRunError::CursorInvalidated => panic!("{label}: nothing was paused"),
        });
    trace_of(runtime, outcome, module, board, label)
}

fn trace_of(
    mut runtime: Runtime<Hal, 16, 4>,
    outcome: Result<RunReport, RuntimeError>,
    module: &[u8],
    board: Board,
    label: &str,
) -> Option<Trace> {
    let mut events = runtime.hal_mut().events.take();
    match runtime.hal_mut().failed_after.take() {
        Some((program_events, mut open_at_fault)) => {
            let mut released: Vec<u16> = events[program_events..]
                .iter()
                .map(|&(kind, pin, _)| {
                    assert_eq!(kind, EV_CLOSE, "{label}: the release made a non-close call");
                    pin
                })
                .collect();
            released.sort_unstable();
            open_at_fault.sort_unstable();
            assert_eq!(
                released, open_at_fault,
                "{label}: the release must close exactly the pins open at the fault"
            );
            events.truncate(program_events);
        }
        None => assert!(
            runtime.hal().open.is_empty(),
            "{label}: an admitted program ended with a pin open"
        ),
    }
    let (faulted, result) = match outcome {
        Ok(report) if report.status == RunStatus::BudgetExceeded => return None,
        Ok(report) => (
            false,
            match report.return_value {
                Value::Bool(b) => (1, u32::from(b)),
                Value::U8(v) => (2, u32::from(v)),
                Value::U16(v) => (3, u32::from(v)),
                Value::U32(v) => (4, v),
                Value::Unit => (0, 0),
                other => panic!("{label}: admitted program returned {other:?}"),
            },
        ),
        Err(error) => {
            // The only fault an admitted program may hit is the one we
            // injected. Anything else (type, stack, handle) is precisely what
            // admission promises cannot happen.
            assert!(
                runtime.hal().calls > board.fail_at,
                "{label}: the VM faulted on an admitted program: {error:?}\n{module:02X?}"
            );
            (true, (0, 0))
        }
    };
    Some(Trace {
        events,
        faulted,
        result,
    })
}

// ---------------------------------------------------------------------------
// The C compiler
// ---------------------------------------------------------------------------

const WARNINGS: &[&str] = &[
    "-std=c11",
    "-Wall",
    "-Wextra",
    "-Wconversion",
    "-Wsign-conversion",
    "-Wshadow",
    "-Wcast-qual",
    "-Wpedantic",
    "-Werror",
];

/// A fresh scratch directory under Cargo's target directory.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("native-c-{name}"));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("clear old scratch directory");
    }
    fs::create_dir_all(&dir).expect("create scratch directory");
    let mut header = String::new();
    write_native_header(&mut header).unwrap();
    fs::write(dir.join("bvm_native.h"), header).unwrap();
    dir
}

/// Run `cc`, failing the test (never skipping) if it is absent or unhappy.
fn cc(dir: &Path, args: &[&str]) {
    let output = Command::new("cc")
        .current_dir(dir)
        .args(WARNINGS)
        .args(args)
        .output()
        .unwrap_or_else(|e| {
            panic!("a C compiler named `cc` is required by this test and could not be run: {e}")
        });
    assert!(
        output.status.success(),
        "cc {args:?} failed in {}:\n{}",
        dir.display(),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn eject(module: &[u8], name: &str) -> Result<String, NativeEjectError> {
    let mut c = String::new();
    match eject_native_c(module, name, &NativeTarget::ESP32_BENCH, &mut c) {
        Ok(_) => Ok(c),
        Err(error) => {
            assert!(c.is_empty(), "refusal {error:?} wrote output:\n{c}");
            Err(error)
        }
    }
}

/// One execution to compare.
struct Case {
    module: Vec<u8>,
    program: usize,
    board: Board,
    expected: Trace,
    label: String,
}

/// Compile every ejected function into one sanitised executable, run all the
/// cases and compare each with what the VM did.
///
/// Returns how many of the cases the fast form also ran (and agreed on).
fn compare_native(dir_name: &str, programs: &[String], cases: &[Case]) -> usize {
    assert!(!cases.is_empty(), "nothing to compare in {dir_name}");
    let mut fast_ran = 0;
    for case in cases {
        if let Some(fast) = run_fast(&case.module, case.board, 1_000_000, &case.label) {
            assert_eq!(
                fast, case.expected,
                "{} (left: fast form, right: VM), {:?}\n{:02X?}",
                case.label, case.board, case.module
            );
            fast_ran += 1;
        }
    }
    let dir = scratch(dir_name);
    let mut source = String::from("#include \"bvm_native.h\"\n");
    source.push_str(C_HOOKS);
    for program in programs {
        source.push_str(program);
    }
    source.push_str(
        "static const struct { bvm_native_result_t (*run)(void); uint32_t levels; int32_t high;\n\
         uint32_t now_base; uint32_t fail_at; } cases[] = {\n",
    );
    for case in cases {
        let b = case.board;
        writeln!(
            source,
            "  {{p{}, {}u, {}, {}u, {}u}},",
            case.program, b.levels, b.high, b.now_base, b.fail_at
        )
        .unwrap();
    }
    source.push_str(
        "};\n\
         int main(void) {\n\
         \x20 for (size_t i = 0; i < sizeof cases / sizeof cases[0]; i++) {\n\
         \x20   calls = reads = nows = 0u;\n\
         \x20   levels = cases[i].levels; high = cases[i].high;\n\
         \x20   now_base = cases[i].now_base; fail_at = cases[i].fail_at;\n\
         \x20   bvm_native_result_t r = cases[i].run();\n\
         \x20   printf(\"end %u %u %lu\\n\", (unsigned)r.status, (unsigned)r.kind, (unsigned long)r.value);\n\
         \x20 }\n\
         \x20 return 0;\n\
         }\n",
    );
    fs::write(dir.join("all.c"), source).unwrap();
    cc(
        &dir,
        &[
            "-O1",
            "-fsanitize=undefined,address",
            "-fno-sanitize-recover=all",
            "all.c",
            "-o",
            "all.bin",
        ],
    );
    let output = Command::new(dir.join("all.bin"))
        .output()
        .expect("run the compiled programs");
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "native run in {} failed ({}):\n{}",
        dir.display(),
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut lines = stdout.lines();
    for case in cases {
        let mut events = Vec::new();
        let actual = loop {
            let line = lines
                .next()
                .unwrap_or_else(|| panic!("{}: output ended early", case.label));
            let mut words = line.split(' ');
            let first = words.next().unwrap();
            let numbers: Vec<u32> = words.map(|w| w.parse().unwrap()).collect();
            if first == "end" {
                break Trace {
                    events,
                    faulted: numbers[0] == 1,
                    result: (numbers[1] as u8, numbers[2]),
                };
            }
            events.push((first.parse().unwrap(), numbers[0] as u16, numbers[1]));
        };
        assert_eq!(
            actual, case.expected,
            "{} (left: C, right: VM), {:?}\nC:\n{}",
            case.label, case.board, programs[case.program]
        );
    }
    fast_ran
}

// ---------------------------------------------------------------------------
// The program generator
// ---------------------------------------------------------------------------
//
// Random *bytes* would almost all be refused and teach us nothing about the
// lowering. So we generate random *structured* programs that respect the
// rules the ejector enforces, and now and then bend one on purpose.
//
// Local slots: 0..=3 integers, 4..=5 loop counters, 6 the handle for GPIO2,
// 7 the handle for GPIO4.

const OPEN: Op = Op::CallU8(CAP_GPIO_OPEN as u8);
const WRITE: Op = Op::CallU8(CAP_GPIO_WRITE as u8);
const READ: Op = Op::CallU8(CAP_GPIO_READ as u8);
const CLOSE: Op = Op::CallU8(CAP_GPIO_CLOSE as u8);
const SLEEP: Op = Op::CallU8(CAP_TIME_SLEEP_MS as u8);
const NOW: Op = Op::CallU8(CAP_TIME_NOW_MS as u8);
const PINS: [u8; 2] = [2, 4];

struct Gen {
    rng: Rng,
    asm: Assembler,
    /// Which pins are open at this point of the program.
    open: [bool; 2],
    loops: u8,
}

impl Gen {
    fn op(&mut self, op: Op) {
        self.asm.op(op);
    }

    fn literal(&mut self) {
        const EDGES: [u32; 12] = [
            0,
            1,
            31,
            32,
            33,
            255,
            256,
            65535,
            65536,
            0x7FFF_FFFF,
            0x8000_0000,
            u32::MAX,
        ];
        let v = if self.rng.chance(60) {
            EDGES[self.rng.below(12) as usize]
        } else {
            self.rng.next() as u32
        };
        match self.rng.below(3) {
            0 => self.op(Op::PushU8(v as u8)),
            1 => self.op(Op::PushU16(v as u16)),
            _ => self.op(Op::PushU32(v)),
        }
    }

    fn binary(&mut self) {
        const OPS: [Op; 8] = [
            Op::AddU32,
            Op::SubU32,
            Op::MulU32,
            Op::AndU32,
            Op::OrU32,
            Op::XorU32,
            Op::ShlU32,
            Op::ShrU32,
        ];
        let op = OPS[self.rng.below(8) as usize];
        self.op(op);
    }

    /// Code that leaves exactly one integer on the stack.
    fn int(&mut self, depth: u8) {
        let choice = if depth >= 3 {
            self.rng.below(3)
        } else {
            self.rng.below(10)
        };
        match choice {
            0 => self.literal(),
            1 => {
                let l = self.rng.below(4) as u8;
                self.op(Op::LocalGet(l));
            }
            2 => {
                if self.rng.chance(30) {
                    self.op(NOW);
                } else {
                    self.literal();
                }
            }
            3 | 4 => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.binary();
            }
            5 => {
                self.int(depth + 1);
                self.op(Op::Dup);
                self.binary();
            }
            6 => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.op(Op::Over);
                self.binary();
                self.binary();
            }
            7 => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.op(Op::Swap);
                self.binary();
            }
            8 => {
                self.boolean(depth + 1);
                self.op(Op::BoolToU32);
            }
            _ => {
                self.int(depth + 1);
                self.int(depth + 1);
                self.op(Op::Drop);
                self.op(Op::Nop);
            }
        }
    }

    /// Code that leaves exactly one boolean on the stack.
    fn boolean(&mut self, depth: u8) {
        let open = self.open_pin();
        match self.rng.below(if depth >= 3 { 1 } else { 5 }) {
            0 => {
                let v = if self.rng.chance(50) {
                    Op::PushTrue
                } else {
                    Op::PushFalse
                };
                self.op(v);
            }
            1 | 2 => {
                self.int(depth + 1);
                self.int(depth + 1);
                let cmp = if self.rng.chance(50) {
                    Op::EqU32
                } else {
                    Op::LtU32
                };
                self.op(cmp);
            }
            3 => {
                self.int(depth + 1);
                self.op(Op::NezU32);
            }
            _ => match open {
                Some(i) => {
                    self.op(Op::LocalGet(6 + i as u8));
                    self.op(READ);
                }
                None => self.op(Op::PushTrue),
            },
        }
    }

    fn pick(&mut self, want_open: bool) -> Option<usize> {
        let matching: Vec<usize> = (0..2).filter(|&i| self.open[i] == want_open).collect();
        if matching.is_empty() {
            None
        } else {
            Some(matching[self.rng.below(matching.len() as u64) as usize])
        }
    }

    fn open_pin(&mut self) -> Option<usize> {
        self.pick(true)
    }

    fn open_call(&mut self, i: usize) {
        let mode = self.rng.below(4) as u8;
        self.op(Op::PushU8(PINS[i]));
        self.op(Op::PushU8(mode));
        self.op(OPEN);
    }

    fn close_local(&mut self, i: usize) {
        self.op(Op::LocalGet(6 + i as u8));
        self.op(CLOSE);
        // Overwrite the stale handle so paths agree again. Sometimes forget,
        // which the ejector may have to refuse.
        if self.rng.chance(97) {
            self.op(Op::PushU8(0));
            self.op(Op::LocalSet(6 + i as u8));
        }
    }

    /// Open a free pin, keep its handle only on the stack, shuffle it around
    /// with DUP / SWAP / OVER (the C has no variable for a handle, so these
    /// are where a lowering could move the wrong value), then close it.
    fn stack_handle(&mut self, i: usize) {
        let target = self.rng.below(4) as u8;
        match self.rng.below(4) {
            0 => {
                self.open_call(i);
                self.op(Op::Dup);
                self.boolean(1);
                self.op(WRITE);
                self.op(Op::Dup);
                self.op(READ);
                self.op(Op::BoolToU32);
                self.op(Op::LocalSet(target));
                self.op(CLOSE);
            }
            1 => {
                self.open_call(i);
                self.int(1);
                self.op(Op::Swap);
                self.op(CLOSE);
                self.op(Op::LocalSet(target));
            }
            2 => {
                self.int(1);
                self.open_call(i);
                self.op(Op::Swap);
                self.op(Op::LocalSet(target));
                self.op(CLOSE);
            }
            _ => {
                self.open_call(i);
                self.int(1);
                self.op(Op::Over);
                self.op(CLOSE);
                self.op(Op::LocalSet(target));
                self.op(Op::Drop);
            }
        }
    }

    /// Leave the program from inside a branch.
    fn early_exit(&mut self) {
        for i in 0..2 {
            if self.open[i] {
                self.close_local(i);
            }
        }
        if self.rng.chance(50) {
            self.int(1);
            self.op(Op::ReturnTop);
        } else {
            self.op(Op::Halt);
        }
    }

    fn statements(&mut self, count: u64, nesting: u8) {
        for _ in 0..count {
            self.statement(nesting);
        }
    }

    /// One statement; it leaves the stack and the set of open pins as it
    /// found them, except for the top-level open/close toggle.
    fn statement(&mut self, nesting: u8) {
        match self.rng.below(if nesting >= 2 { 6 } else { 12 }) {
            0 => {
                let l = self.rng.below(4) as u8;
                self.int(0);
                self.op(Op::LocalSet(l));
            }
            1 => match self.open_pin() {
                Some(i) => {
                    self.op(Op::LocalGet(6 + i as u8));
                    self.boolean(0);
                    self.op(WRITE);
                }
                None => {
                    if let Some(i) = self.pick(false) {
                        self.stack_handle(i);
                    }
                }
            },
            2 => {
                if self.rng.chance(92) {
                    let v = self.rng.next();
                    let op = if v & 1 == 0 {
                        Op::PushU8((v >> 8) as u8)
                    } else {
                        Op::PushU16((v >> 8) as u16)
                    };
                    self.op(op);
                } else {
                    // Width depends on the path taken so far: may be refused.
                    let l = self.rng.below(4) as u8;
                    self.op(Op::LocalGet(l));
                }
                self.op(SLEEP);
            }
            3 => {
                let l = self.rng.below(4) as u8;
                if let Some(i) = self.open_pin() {
                    self.op(Op::LocalGet(6 + i as u8));
                    self.op(READ);
                    self.op(Op::BoolToU32);
                } else {
                    self.op(NOW);
                }
                self.op(Op::LocalSet(l));
            }
            4 => {
                if let Some(i) = self.pick(false) {
                    self.stack_handle(i);
                }
            }
            5 => {
                // A label reached by falling through whose only jump sits in
                // dead code, and a jump over that dead code.
                let here = self.asm.label();
                let after = self.asm.label();
                self.asm.bind(here);
                self.op(Op::Nop);
                self.asm.jump(after);
                self.asm.jump(here);
                self.asm.bind(after);
            }
            6 => {
                // if / else
                let otherwise = self.asm.label();
                let end = self.asm.label();
                self.boolean(0);
                self.asm.jump_if_false(otherwise);
                let n = 1 + self.rng.below(2);
                self.bracketed(n, nesting);
                self.asm.jump(end);
                self.asm.bind(otherwise);
                let n = self.rng.below(2);
                self.bracketed(n, nesting);
                self.asm.bind(end);
            }
            7 | 8 => self.counted_loop(nesting),
            9 => {
                // Top level only: inside a branch this would leave the two
                // paths disagreeing about what is open.
                if nesting == 0 {
                    if self.rng.chance(50) {
                        if let Some(i) = self.pick(false) {
                            self.open_call(i);
                            self.op(Op::LocalSet(6 + i as u8));
                            self.open[i] = true;
                        }
                    } else if let Some(i) = self.open_pin() {
                        self.close_local(i);
                        self.open[i] = false;
                    }
                }
            }
            10 => {
                let skip = self.asm.label();
                self.boolean(0);
                self.asm.jump_if_true(skip);
                self.early_exit();
                self.asm.bind(skip);
            }
            _ => self.bracketed_open(nesting),
        }
    }

    fn bracketed(&mut self, count: u64, nesting: u8) {
        self.statements(count, nesting + 1);
    }

    /// open; some statements; close.
    fn bracketed_open(&mut self, nesting: u8) {
        let Some(i) = self.pick(false) else { return };
        self.open_call(i);
        self.op(Op::LocalSet(6 + i as u8));
        self.open[i] = true;
        let n = 1 + self.rng.below(2);
        self.bracketed(n, nesting);
        self.close_local(i);
        self.open[i] = false;
    }

    /// A loop of 1..=4 turns, tested either at the bottom or at the top.
    fn counted_loop(&mut self, nesting: u8) {
        if self.loops >= 2 {
            return;
        }
        let counter = 4 + self.loops;
        self.loops += 1;
        let turns = 1 + self.rng.below(4) as u8;
        self.op(Op::PushU8(turns));
        self.op(Op::LocalSet(counter));
        let top = self.asm.label();
        let exit = self.asm.label();
        let test_first = self.rng.chance(50);
        self.asm.bind(top);
        if test_first {
            self.op(Op::LocalGet(counter));
            self.op(Op::NezU32);
            self.asm.jump_if_false(exit);
        }
        let n = 1 + self.rng.below(2);
        self.bracketed(n, nesting);
        self.op(Op::LocalGet(counter));
        self.op(Op::PushU8(1));
        self.op(Op::SubU32);
        self.op(Op::LocalSet(counter));
        if test_first {
            self.asm.jump(top);
        } else {
            self.op(Op::LocalGet(counter));
            self.op(Op::NezU32);
            self.asm.jump_if_true(top);
        }
        self.asm.bind(exit);
        self.loops -= 1;
    }

    fn program(mut self) -> Option<Vec<u8>> {
        for l in 0..4 {
            let v = self.rng.next() as u32;
            self.op(Op::PushU32(v));
            self.op(Op::LocalSet(l));
        }
        for l in 4..8 {
            self.op(Op::PushU8(0));
            self.op(Op::LocalSet(l));
        }
        let n = 2 + self.rng.below(6);
        self.statements(n, 0);
        for i in 0..2 {
            if self.open[i] {
                self.close_local(i);
                self.open[i] = false;
            }
        }
        match self.rng.below(10) {
            0..=3 => {
                self.int(0);
                self.op(Op::ReturnTop);
            }
            4 | 5 => {
                self.boolean(0);
                self.op(Op::ReturnTop);
            }
            6 => {
                self.literal();
                self.op(Op::ReturnTop);
            }
            7 => self.op(Op::Halt),
            8 => {
                // Jump to the very end of the code.
                let end = self.asm.label();
                self.asm.jump(end);
                self.asm.bind(end);
            }
            _ => {} // fall off the end
        }
        // A branch further than 8 signed bits can reach makes the assembler
        // refuse; the caller just tries another seed.
        self.asm.finish(16, 0, CapabilitySet::blink_mvp(), 16).ok()
    }
}

/// The program belonging to `seed`, if it assembles.
fn generate(seed: u64) -> Option<Vec<u8>> {
    Gen {
        rng: Rng::new(seed),
        asm: Assembler::new(),
        open: [false; 2],
        loops: 0,
    }
    .program()
}

fn kind_of(error: &NativeEjectError) -> String {
    let debug = format!("{error:?}");
    debug
        .split(['(', ' '])
        .next()
        .unwrap_or_default()
        .to_string()
}

// ---------------------------------------------------------------------------
// Property 1 and 2: ejected C behaves like the VM and is clean
// ---------------------------------------------------------------------------

#[test]
fn random_programs_behave_the_same_ejected_as_interpreted() {
    const FIRST_SEED: u64 = 0x5EED_0000;
    const PROGRAMS: usize = 600;
    const BATCH: usize = 100;
    // The refusals this generator is able to provoke, all documented: a
    // path-dependent width used where the width matters, and a stale handle
    // left on one path only.
    const DOCUMENTED: [&str; 3] = ["TypeMismatch", "MergeConflict", "UnsupportedReturn"];

    let mut seed = FIRST_SEED;
    let mut generated = 0usize;
    let mut accepted = 0usize;
    let mut unassembled = 0usize;
    let mut faulted_cases = 0usize;
    let mut effects_seen = [0usize; 7];
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut batch_number = 0;
    let (mut fast_ran, mut compared) = (0usize, 0usize);
    let mut programs = Vec::new();
    let mut cases = Vec::new();

    while generated < PROGRAMS {
        seed += 1;
        let Some(module) = generate(seed) else {
            unassembled += 1;
            continue;
        };
        generated += 1;
        let name = format!("p{}", programs.len());
        match eject(&module, &name) {
            Ok(c) => {
                accepted += 1;
                let mut rng = Rng::new(seed ^ 0xB0A2D);
                let clean = Board::random(&mut rng, u32::MAX);
                let label = format!("seed {seed:#x}");
                let expected = run_vm(&module, clean, 1_000_000, &label)
                    .unwrap_or_else(|| panic!("{label}: generated program did not halt"));
                let calls = expected
                    .events
                    .iter()
                    .filter(|event| event.0 != EV_NOW)
                    .count() as u64;
                for event in &expected.events {
                    effects_seen[usize::from(event.0)] += 1;
                }
                cases.push(Case {
                    module: module.clone(),
                    program: programs.len(),
                    board: clean,
                    expected,
                    label,
                });
                // The same program again with one hardware call failing.
                if calls > 0 {
                    let board = Board {
                        fail_at: rng.below(calls) as u32,
                        ..clean
                    };
                    let label = format!("seed {seed:#x} failing call {}", board.fail_at);
                    let expected = run_vm(&module, board, 1_000_000, &label).unwrap();
                    assert!(expected.faulted, "{label}: the fault was not reached");
                    faulted_cases += 1;
                    cases.push(Case {
                        module: module.clone(),
                        program: programs.len(),
                        board,
                        expected,
                        label,
                    });
                }
                programs.push(c);
            }
            Err(error) => {
                let kind = kind_of(&error);
                assert!(
                    DOCUMENTED.contains(&kind.as_str()),
                    "seed {seed:#x}: unexpected refusal {error:?}\n{module:02X?}"
                );
                *refused.entry(kind).or_default() += 1;
            }
        }
        if programs.len() == BATCH || (generated == PROGRAMS && !programs.is_empty()) {
            fast_ran += compare_native(&format!("random-{batch_number}"), &programs, &cases);
            compared += cases.len();
            batch_number += 1;
            programs.clear();
            cases.clear();
        }
    }

    println!(
        "generated {generated}, accepted {accepted}, refused {refused:?}, \
         fault-injected runs {faulted_cases}, seeds that did not assemble {unassembled}"
    );
    // A generator that stopped producing, say, reads would make the
    // comparison pass while checking less than it claims.
    assert!(
        effects_seen[1..].iter().all(|&count| count > 100),
        "some effect is barely exercised: {effects_seen:?}"
    );
    println!("the fast form ran {fast_ran} of {compared} three-way cases");
    // The fast leg must not quietly stop taking part. Only a program with a
    // loop has an image, and only about a third of these have one.
    assert!(
        fast_ran * 100 >= compared * 30,
        "the fast form ran only {fast_ran} of {compared} cases"
    );
    assert!(
        accepted * 100 > generated * 80,
        "only {accepted} of {generated} accepted; refusals: {refused:?}"
    );
}

/// Shapes a random generator reaches rarely or never. Each one is also a
/// regression test: several of these once produced C that did not compile
/// cleanly, or disagreed with the VM.
fn edge_programs() -> Vec<(&'static str, Vec<u8>)> {
    let finish = |asm: &Assembler| asm.finish(16, 0, CapabilitySet::blink_mvp(), 16).unwrap();
    let mut out = Vec::new();

    out.push(("empty", finish(&Assembler::new())));

    // No hardware call at all, so nothing can jump to `fault:`.
    let mut asm = Assembler::new();
    asm.op(Op::PushU32(u32::MAX))
        .op(Op::PushU32(u32::MAX))
        .op(Op::MulU32)
        .op(Op::PushU8(3))
        .op(Op::SubU32)
        .op(Op::ReturnTop);
    out.push(("no_hooks", finish(&asm)));

    // `now_ms` cannot fail either.
    let mut asm = Assembler::new();
    asm.op(NOW).op(Op::ReturnTop);
    out.push(("only_now", finish(&asm)));

    // A label whose only jump is unreachable.
    let mut asm = Assembler::new();
    let here = asm.label();
    let after = asm.label();
    asm.bind(here)
        .op(Op::Nop)
        .jump(after)
        .jump(here)
        .bind(after);
    out.push(("dead_jump", finish(&asm)));

    // A HIGH level reported as a register bit must still convert to 1.
    let mut asm = Assembler::new();
    asm.op(Op::PushU8(2))
        .op(Op::PushU8(0))
        .op(OPEN)
        .op(Op::Dup)
        .op(READ)
        .op(Op::BoolToU32)
        .op(Op::Swap)
        .op(CLOSE)
        .op(Op::ReturnTop);
    out.push(("read_to_u32", finish(&asm)));

    // Reopening one pin more times than the VM's 8-bit handle generation can
    // count.
    let mut asm = Assembler::new();
    asm.op(Op::PushU16(600)).op(Op::LocalSet(0));
    let top = asm.label();
    asm.bind(top);
    asm.op(Op::PushU8(4)).op(Op::PushU8(1)).op(OPEN).op(CLOSE);
    asm.op(Op::LocalGet(0))
        .op(Op::PushU8(1))
        .op(Op::SubU32)
        .op(Op::LocalSet(0));
    asm.op(Op::LocalGet(0)).op(Op::NezU32).jump_if_true(top);
    out.push(("reopen_loop", finish(&asm)));

    out
}

#[test]
fn edge_programs_behave_the_same_including_every_failing_call() {
    let mut programs = Vec::new();
    let mut cases = Vec::new();
    for (name, module) in edge_programs() {
        let index = programs.len();
        programs.push(eject(&module, &format!("p{index}")).unwrap());
        let board = Board {
            levels: u32::MAX,
            high: 0x10,
            now_base: u32::MAX,
            fail_at: u32::MAX,
        };
        // Fail the first, second, third... call until there is none left.
        for fail_at in std::iter::once(u32::MAX).chain(0..8) {
            let board = Board { fail_at, ..board };
            let label = format!("{name} failing call {fail_at}");
            let expected = run_vm(&module, board, 1_000_000, &label).unwrap();
            cases.push(Case {
                module: module.clone(),
                program: index,
                board,
                expected,
                label,
            });
        }
    }
    let fast_ran = compare_native("edges", &programs, &cases);
    println!("the fast form ran {fast_ran} of {} edge cases", cases.len());
    assert!(fast_ran > 0, "no edge program ran on the fast form");
}

/// The sanitised build above compiles the emitted code next to a harness. A
/// firmware build sees only the header and the function, at a higher
/// optimisation level (which enables more of the compiler's flow warnings).
#[test]
fn header_and_each_ejected_file_are_warning_clean_on_their_own() {
    let dir = scratch("standalone");
    fs::write(dir.join("header.c"), "#include \"bvm_native.h\"\n").unwrap();
    cc(&dir, &["-O2", "-c", "header.c"]);

    let mut modules: Vec<(String, Vec<u8>)> = edge_programs()
        .into_iter()
        .map(|(name, module)| (name.to_string(), module))
        .collect();
    modules.extend((1..=60u64).filter_map(|i| {
        let seed = 0x0A11_0000 + i;
        generate(seed).map(|module| (format!("seed_{seed:x}"), module))
    }));
    let mut compiled = 0;
    for (name, module) in modules {
        let Ok(c) = eject(&module, "program") else {
            continue;
        };
        let file = format!("{name}.c");
        fs::write(dir.join(&file), format!("#include \"bvm_native.h\"\n{c}")).unwrap();
        cc(&dir, &["-O2", "-c", &file]);
        compiled += 1;
    }
    assert!(compiled > 40, "only {compiled} files compiled");
}

// ---------------------------------------------------------------------------
// Property 3: damaged modules
// ---------------------------------------------------------------------------

/// Damage a module. Editing raw bytes mostly tests the header parser, so
/// half of the time we edit inside the code section and write a matching
/// length again, which gets the damage through to the analyser.
fn mutate(rng: &mut Rng, module: &[u8]) -> Vec<u8> {
    let damage = |rng: &mut Rng, bytes: &mut Vec<u8>| {
        for _ in 0..1 + rng.below(4) {
            let at = rng.below(bytes.len() as u64 + 1) as usize;
            match rng.below(5) {
                0 => bytes.insert(at, rng.next() as u8),
                1 if at < bytes.len() => {
                    bytes.remove(at);
                }
                2 if at < bytes.len() => bytes[at] ^= 1 << rng.below(8),
                // Small values are often valid opcodes, locals and offsets.
                3 if at < bytes.len() => bytes[at] = rng.below(0x70) as u8,
                4 => bytes.truncate(at.max(bytes.len() / 2)),
                _ => bytes.push(rng.next() as u8),
            }
        }
    };
    if rng.chance(50) {
        let mut bytes = module.to_vec();
        damage(rng, &mut bytes);
        return bytes;
    }
    let parsed = parse_module(module).expect("the base module is valid");
    let mut code = parsed.code.to_vec();
    damage(rng, &mut code);
    let mut bytes = module[..8].to_vec();
    let mut length = code.len() as u32;
    loop {
        let more = if length > 0x7F { 0x80 } else { 0 };
        bytes.push((length & 0x7F) as u8 | more);
        length >>= 7;
        if length == 0 {
            break;
        }
    }
    bytes.extend_from_slice(&code);
    bytes.push(0); // empty constant pool
    bytes
}

#[test]
fn mutated_modules_never_panic_and_are_refused_cleanly_or_agree_with_the_vm() {
    const SEED: u64 = 0xF022;
    const MUTANTS: usize = 40_000;
    const COMPARED: usize = 300;
    let mut rng = Rng::new(SEED);
    let bases: Vec<Vec<u8>> = (1..=80u64)
        .filter_map(|i| generate(0xBA5E_0000 + i))
        .chain(edge_programs().into_iter().map(|(_, module)| module))
        .collect();

    let mut admitted = 0usize;
    let mut refused: BTreeMap<String, usize> = BTreeMap::new();
    let mut programs = Vec::new();
    let mut cases = Vec::new();
    for round in 0..MUTANTS {
        let base = &bases[rng.below(bases.len() as u64) as usize];
        let module = mutate(&mut rng, base);
        let name = format!("p{}", programs.len());
        // `eject` itself asserts that a refusal wrote nothing.
        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _ = parse_module(&module);
            eject(&module, &name)
        }))
        .unwrap_or_else(|_| panic!("seed {SEED:#x} round {round}: panic on {module:02X?}"));
        match outcome {
            Ok(c) => {
                admitted += 1;
                if programs.len() < COMPARED && module != *base {
                    let label = format!("seed {SEED:#x} round {round} {module:02X?}");
                    let board = Board::random(&mut rng, u32::MAX);
                    // A mutant may loop for ever; native code has no budget,
                    // so only mutants the VM saw finish are run natively.
                    if let Some(expected) = run_vm(&module, board, 20_000, &label) {
                        cases.push(Case {
                            module: module.clone(),
                            program: programs.len(),
                            board,
                            expected,
                            label,
                        });
                        programs.push(c);
                    }
                }
            }
            Err(error) => *refused.entry(kind_of(&error)).or_default() += 1,
        }
    }
    println!(
        "mutants {MUTANTS}, admitted {admitted}, compared natively {}, refused {refused:?}",
        cases.len()
    );
    assert!(cases.len() >= 100, "too few mutants reached the compiler");
    let fast_ran = compare_native("mutants", &programs, &cases);
    println!(
        "the fast form ran {fast_ran} of {} mutant cases",
        cases.len()
    );
    assert!(fast_ran > 0, "no mutant ran on the fast form");
}

#[test]
fn a_refusal_leaves_existing_output_untouched() {
    let mut rng = Rng::new(0x0FF);
    let base = generate(0xBA5E_0001)
        .or_else(|| generate(0xBA5E_0002))
        .unwrap();
    let mut refusals = 0;
    for _ in 0..2_000 {
        let module = mutate(&mut rng, &base);
        let mut out = String::from("earlier output\n");
        if eject_native_c(&module, "f", &NativeTarget::ESP32_BENCH, &mut out).is_err() {
            refusals += 1;
            assert_eq!(out, "earlier output\n", "{module:02X?}");
        }
    }
    assert!(refusals > 100);
}
