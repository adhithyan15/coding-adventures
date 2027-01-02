//! VOS-005 PR#2: the machine loop against a fake CPU.
//!
//! Every claim is executed: halt propagation, budget fail-closed (the
//! machine comes back intact and resumable), zero-budget stepping
//! nothing, tick advance with bus visibility (the fake writes each
//! step's tick to RAM), and tick exhaustion halting instead of wrapping.

use emu_core::{
    bus_access, machine_step, Access, Bus, BusMap, BusRange, BusReply, BusRequest, Cpu, Device,
    Machine, Perms, RamDevice, StepOutcome, Width, MAX_DEVICES, MAX_RANGES,
};

/// The test harness's bounded run: repetition with a runtime budget.
/// Class C admits no loops, so this lives here (harness, not image),
/// exactly where the board and scheduler loops will live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TestOutcome {
    Halted,
    BudgetExhausted,
}

fn run(mut m: Machine<FakeCpu>, budget: u64) -> (Machine<FakeCpu>, TestOutcome) {
    let mut remaining = budget;
    while remaining > 0 {
        remaining -= 1;
        let (next, outcome) = machine_step(m);
        m = next;
        if outcome == StepOutcome::Halt {
            return (m, TestOutcome::Halted);
        }
    }
    (m, TestOutcome::BudgetExhausted)
}

/// A CPU that counts down `remaining` steps, writing each step's tick to
/// RAM address 0, then halts. The blank state halts immediately.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FakeCpu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FakeState {
    steps: u64,
    remaining: u64,
}

impl FakeState {
    const fn with_budget(remaining: u64) -> FakeState {
        FakeState {
            steps: 0,
            remaining,
        }
    }
}

impl Cpu for FakeCpu {
    type Device = RamDevice;
    type State = FakeState;

    fn init() -> Self::State {
        FakeState::with_budget(0)
    }

    fn step(
        cpu: Self::State,
        bus: Bus<RamDevice>,
        tick: u64,
    ) -> (Self::State, Bus<RamDevice>, StepOutcome) {
        if cpu.remaining == 0 {
            return (cpu, bus, StepOutcome::Halt);
        }
        let req = BusRequest::new(0, Access::Store, 0, Width::new(1).unwrap(), tick);
        let (bus, reply) = bus_access(bus, req, tick);
        assert!(
            matches!(reply, BusReply::Done { .. }),
            "the fake's RAM write must land, got {reply:?}"
        );
        (
            FakeState {
                steps: cpu.steps + 1,
                remaining: cpu.remaining - 1,
            },
            bus,
            StepOutcome::Continue,
        )
    }
}

fn ram_bus() -> Bus<RamDevice> {
    let mut map = BusMap::empty();
    let ranges = [BusRange::new(0, 0, 256, 0, Perms::new(true, true))];
    for i in 0..MAX_RANGES {
        match ranges.get(i) {
            Some(r) => map = BusMap::admit(map, *r).unwrap(),
            None => break,
        }
    }
    Bus::new(map, [RamDevice::init(); MAX_DEVICES])
}

fn read_byte(bus: Bus<RamDevice>, addr: u64) -> u64 {
    let req = BusRequest::new(0, Access::Load, addr, Width::new(1).unwrap(), 0);
    let (_, reply) = bus_access(bus, req, 0);
    match reply {
        BusReply::Done { data, .. } => data,
        BusReply::Fault(fault) => panic!("expected a value, got fault {fault:?}"),
    }
}

#[test]
fn halt_propagates_and_stops_the_run() {
    let m = Machine::<FakeCpu>::new(FakeState::with_budget(2), ram_bus());
    let (m, outcome) = run(m, 100);
    assert_eq!(outcome, TestOutcome::Halted);
    assert_eq!(m.cpu().steps, 2);
    // Two continuing steps plus the halting invocation.
    assert_eq!(m.tick(), 3);
}

#[test]
fn budget_exhaustion_returns_the_machine_intact_and_resumable() {
    let m = Machine::<FakeCpu>::new(FakeState::with_budget(10), ram_bus());
    let (m, outcome) = run(m, 3);
    assert_eq!(outcome, TestOutcome::BudgetExhausted);
    assert_eq!(m.cpu().steps, 3);
    assert_eq!(m.tick(), 3);
    // Resuming continues where it stopped: seven more continuing steps
    // plus the halting invocation.
    let (m, outcome) = run(m, 100);
    assert_eq!(outcome, TestOutcome::Halted);
    assert_eq!(m.cpu().steps, 10);
    assert_eq!(m.tick(), 11);
}

#[test]
fn zero_budget_steps_nothing() {
    let m = Machine::<FakeCpu>::new(FakeState::with_budget(5), ram_bus());
    let (m, outcome) = run(m, 0);
    assert_eq!(outcome, TestOutcome::BudgetExhausted);
    assert_eq!(m.cpu().steps, 0);
    assert_eq!(m.tick(), 0);
}

#[test]
fn blank_cpu_halts_immediately() {
    let m = Machine::<FakeCpu>::new(FakeCpu::init(), ram_bus());
    let (m, outcome) = run(m, 100);
    assert_eq!(outcome, TestOutcome::Halted);
    assert_eq!(m.cpu().steps, 0);
    assert_eq!(m.tick(), 1);
}

#[test]
fn each_step_hands_its_tick_to_the_cpu_and_the_bus() {
    let m = Machine::<FakeCpu>::new(FakeState::with_budget(3), ram_bus());
    let (m, outcome) = run(m, 4);
    assert_eq!(outcome, TestOutcome::Halted);
    // The last write wins: three steps wrote ticks 0, 1, 2; the fourth
    // invocation halted without writing.
    assert_eq!(read_byte(m.bus(), 0), 2);
    assert_eq!(m.tick(), 4);
}

#[test]
fn tick_exhaustion_halts_instead_of_wrapping() {
    let m = Machine::<FakeCpu>::with_tick(FakeState::with_budget(10), ram_bus(), u64::MAX);
    let (m, outcome) = machine_step(m);
    assert_eq!(outcome, StepOutcome::Halt);
    assert_eq!(m.tick(), u64::MAX);
    assert_eq!(m.cpu().steps, 1);
}
