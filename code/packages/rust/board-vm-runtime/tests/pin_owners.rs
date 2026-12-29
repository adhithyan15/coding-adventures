//! # One owner per pin (BVM22)
//!
//! A pin can be taken by a GPIO handle, by a bus as one of its lines, by a
//! PWM or DAC output, or by `spi.transfer` as a chip select. Each of those
//! owners is undriven by its own release, and a release does not know about
//! the others: a bus's close undrives its lines and its chip select under a
//! GPIO handle, a GPIO close undrives a PWM output, and so on. So the runtime
//! lets a pin have one owner at a time:
//!
//! | first owner \ second | GPIO | PWM | DAC | a bus line | chip select |
//! |----------------------|------|-----|-----|------------|-------------|
//! | GPIO                 | busy | busy| busy| busy       | busy        |
//! | PWM                  | busy | ok  | busy| busy       | busy        |
//! | DAC                  | busy | busy| ok  | busy       | busy        |
//! | a bus line           | busy | busy| busy| busy       | busy        |
//! | chip select          | busy | busy| busy| busy       | ok          |
//!
//! "ok" is the same output again (a second duty, sample or transfer). Every
//! "busy" is `ResourceBusy`, decided before the HAL is asked, and the fault's
//! release still undrives the first owner.
//!
//! [`OwnerHal`] gives every bus a line on pin 5, so each pair is tested on
//! that one pin: I2C bus 0 is pins 5 and 6, SPI bus 0 is 5, 9 and 10, UART
//! bus 0 is 5 and 7, CAN bus 0 is 5 and 8. SPI bus 1 (30, 31, 32) is the bus
//! a chip select on pin 5 is used with.

use std::collections::BTreeSet;

use board_vm_ir::{encode_op, CapabilitySet, Module, Op, *};
use board_vm_runtime::{
    BoardHal, BusKind, BusLines, ByteBuffer, GpioMode, HalError, Level, RunCursor, RunEnd,
    RunStatus, Runtime, RuntimeError, RuntimeErrorKind,
};

/// The pin every owner in the table competes for.
const PIN: u16 = 5;

/// A board whose buses all have a line on [`PIN`]. It records what is
/// driven, so a test can see that a refused second owner changed nothing
/// and that the release undrove the first.
#[derive(Default)]
struct OwnerHal {
    /// Calls that take or use something (not the releases).
    calls: u32,
    /// What is open or driven: ("gpio" | "pwm" | "dac" | a bus, number).
    driven: BTreeSet<(&'static str, u32)>,
}

impl OwnerHal {
    fn take(&mut self, what: &'static str, id: u32) -> Result<u32, HalError> {
        self.calls += 1;
        self.driven.insert((what, id));
        Ok(id)
    }

    fn release(&mut self, what: &'static str, id: u32) -> Result<(), HalError> {
        self.driven.remove(&(what, id));
        Ok(())
    }
}

impl BoardHal for OwnerHal {
    const PIN_COUNT: u16 = 64;
    fn pwm_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.release("pwm", pin.into())
    }
    fn dac_release(&mut self, pin: u16) -> Result<(), HalError> {
        self.release("dac", pin.into())
    }
    fn led_matrix_release(&mut self) -> Result<(), HalError> {
        Ok(())
    }
    fn i2c_close(&mut self, token: u32) -> Result<(), HalError> {
        self.release("i2c", token)
    }
    /// The bus's close undrives its chip selects too.
    fn spi_close(&mut self, token: u32) -> Result<(), HalError> {
        self.driven.retain(|(what, _)| *what != "cs");
        self.release("spi", token)
    }
    fn uart_close(&mut self, token: u32) -> Result<(), HalError> {
        self.release("uart", token)
    }
    fn can_close(&mut self, token: u32) -> Result<(), HalError> {
        self.release("can", token)
    }
    fn fault_stop(&mut self) -> bool {
        self.driven.clear();
        true
    }
    fn bus_lines(&self, kind: BusKind, bus: u16) -> BusLines {
        match (kind, bus) {
            (BusKind::I2c, 0) => BusLines::new(&[PIN, 6]),
            (BusKind::Spi, 0) => BusLines::new(&[PIN, 9, 10]),
            (BusKind::Spi, 1) => BusLines::new(&[30, 31, 32]),
            (BusKind::Uart, 0) => BusLines::new(&[PIN, 7]),
            (BusKind::Can, 0) => BusLines::new(&[PIN, 8]),
            _ => BusLines::NONE,
        }
    }
    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::blink_mvp()
            .with_pwm()
            .with_adc()
            .with_dac()
            .with_i2c()
            .with_spi()
            .with_uart()
            .with_can()
    }
    fn gpio_open(&mut self, pin: u16, _mode: GpioMode) -> Result<u32, HalError> {
        self.take("gpio", pin.into())
    }
    fn gpio_write(&mut self, _token: u32, _level: Level) -> Result<(), HalError> {
        Ok(())
    }
    fn gpio_read(&mut self, _token: u32) -> Result<Level, HalError> {
        Ok(Level::Low)
    }
    fn gpio_close(&mut self, token: u32) -> Result<(), HalError> {
        self.release("gpio", token)
    }
    fn pwm_write(&mut self, pin: u16, _duty: u16) -> Result<(), HalError> {
        self.take("pwm", pin.into()).map(|_| ())
    }
    fn adc_read(&mut self, _pin: u16) -> Result<u16, HalError> {
        self.calls += 1;
        Ok(512)
    }
    fn dac_write_u12(&mut self, pin: u16, _sample: u16) -> Result<(), HalError> {
        self.take("dac", pin.into()).map(|_| ())
    }
    fn i2c_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.take("i2c", bus.into())
    }
    fn spi_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.take("spi", bus.into())
    }
    fn spi_transfer(
        &mut self,
        _token: u32,
        cs_pin: u16,
        _write_bytes: &[u8],
        _read_len: u8,
    ) -> Result<ByteBuffer, HalError> {
        self.take("cs", cs_pin.into())?;
        Ok(ByteBuffer::from_slice(&[0]).unwrap())
    }
    fn uart_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.take("uart", bus.into())
    }
    fn can_open(&mut self, bus: u16) -> Result<u32, HalError> {
        self.take("can", bus.into())
    }
    fn sleep_ms(&mut self, _duration_ms: u16) -> Result<(), HalError> {
        Ok(())
    }
    fn now_ms(&self) -> u32 {
        0
    }

    fn read_clock_ms(&self) -> Result<u32, HalError> {
        Ok(self.now_ms())
    }
}

type Vm = Runtime<OwnerHal, 16, 8>;

/// Each way to take a pin, as a program fragment that leaves the stack as
/// it found it. A handle goes into local `local`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Gpio,
    Pwm,
    Dac,
    I2c,
    Spi,
    Uart,
    Can,
    ChipSelect,
}

const OWNERS: [Owner; 8] = [
    Owner::Gpio,
    Owner::Pwm,
    Owner::Dac,
    Owner::I2c,
    Owner::Spi,
    Owner::Uart,
    Owner::Can,
    Owner::ChipSelect,
];

impl Owner {
    /// Whether a pin `first` holds may be taken again by `self`.
    fn shares_with(self, first: Owner) -> bool {
        self == first && matches!(self, Owner::Pwm | Owner::Dac | Owner::ChipSelect)
    }

    /// Take `pin` (buses: their bus 0, which has a line on [`PIN`]).
    fn ops(self, pin: u16, local: u8) -> Vec<Op> {
        let open = |bus: u16, capability: u16| {
            vec![
                Op::PushU16(bus),
                Op::CallU16(capability),
                Op::LocalSet(local),
            ]
        };
        match self {
            Owner::Gpio => vec![
                Op::PushU16(pin),
                Op::PushU8(1),
                Op::CallU16(CAP_GPIO_OPEN),
                Op::LocalSet(local),
            ],
            Owner::Pwm => vec![Op::PushU16(pin), Op::PushU16(1), Op::CallU16(CAP_PWM_WRITE)],
            Owner::Dac => vec![
                Op::PushU16(pin),
                Op::PushU16(1),
                Op::CallU16(CAP_DAC_WRITE_U12),
            ],
            Owner::I2c => open(0, CAP_I2C_OPEN),
            Owner::Spi => open(0, CAP_SPI_OPEN),
            Owner::Uart => open(0, CAP_UART_OPEN),
            Owner::Can => open(0, CAP_CAN_OPEN),
            Owner::ChipSelect => {
                let mut ops = open(1, CAP_SPI_OPEN);
                ops.extend(transfer(pin, local));
                ops
            }
        }
    }
}

/// A transfer on the SPI handle in `local` with chip select `pin`.
fn transfer(pin: u16, local: u8) -> Vec<Op> {
    vec![
        Op::LocalGet(local),
        Op::PushU16(pin),
        Op::PushBytes { offset: 0, len: 1 },
        Op::PushU8(1),
        Op::CallU16(CAP_SPI_TRANSFER),
        Op::Drop,
    ]
}

fn assemble(ops: &[Op]) -> Vec<u8> {
    let mut code = Vec::new();
    for &op in ops {
        let mut buffer = [0u8; 8];
        let len = encode_op(op, &mut buffer).expect("opcode fits");
        code.extend_from_slice(&buffer[..len]);
    }
    code
}

fn run(vm: &mut Vm, ops: &[Op], end: RunEnd) -> Result<RunStatus, RuntimeError> {
    let mut ops = ops.to_vec();
    ops.push(Op::Halt);
    let code = assemble(&ops);
    let module = Module {
        flags: 0,
        max_stack: 16,
        code: &code,
        const_pool: &[0x9f],
    };
    let admitted = vm.hal().capabilities();
    vm.run_admitted_module_slice(&module, admitted, &mut RunCursor::new(), 1_000, end)
        .map(|report| report.status)
}

const KEEP: RunEnd = RunEnd {
    background: false,
    keep: true,
};

/// Every ordered pair of owners on one pin, as the table at the top says.
#[test]
fn every_pair_of_owners_of_one_pin_follows_the_table() {
    for first in OWNERS {
        // The HAL calls the first owner alone makes.
        let mut alone = Vm::new(OwnerHal::default());
        assert_eq!(
            run(&mut alone, &first.ops(PIN, 0), RunEnd::FOREGROUND),
            Ok(RunStatus::Halted)
        );
        let first_calls = alone.hal().calls;
        for second in OWNERS {
            let name = format!("{first:?} then {second:?}");
            let mut ops = first.ops(PIN, 0);
            // A second chip select is a second transfer on the same bus.
            if first == Owner::ChipSelect && second == Owner::ChipSelect {
                ops.extend(transfer(PIN, 0));
            } else {
                ops.extend(second.ops(PIN, 1));
            }
            let mut vm = Vm::new(OwnerHal::default());
            let result = run(&mut vm, &ops, RunEnd::FOREGROUND);
            if second.shares_with(first) {
                assert_eq!(result, Ok(RunStatus::Halted), "{name}");
            } else {
                let error = result.expect_err(&name);
                assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy, "{name}");
                // The refused owner never reached the HAL; a chip select's
                // own (free) bus was opened first.
                let opened_first = u32::from(second == Owner::ChipSelect);
                assert_eq!(vm.hal().calls, first_calls + opened_first, "{name}");
            }
            // Either way the run's release undrove everything.
            assert!(vm.hal().driven.is_empty(), "{name}: {:?}", vm.hal().driven);
            assert!(!vm.holds_resources(), "{name}");
        }
    }
}

/// Owners of different pins never conflict.
#[test]
fn owners_of_different_pins_never_conflict() {
    for first in OWNERS {
        for second in [Owner::Gpio, Owner::Pwm, Owner::Dac, Owner::ChipSelect] {
            let mut ops = first.ops(PIN, 0);
            if first == Owner::ChipSelect && second == Owner::ChipSelect {
                ops.extend(transfer(40, 0));
            } else {
                ops.extend(second.ops(40, 1));
            }
            let mut vm = Vm::new(OwnerHal::default());
            assert_eq!(
                run(&mut vm, &ops, RunEnd::FOREGROUND),
                Ok(RunStatus::Halted),
                "{first:?} on {PIN}, {second:?} on 40"
            );
        }
    }
}

/// A chip select is held while its bus is open, across a halt with keep,
/// and free once the release has closed the bus.
#[test]
fn a_chip_select_is_held_until_no_spi_bus_is_open() {
    let mut vm = Vm::new(OwnerHal::default());
    assert_eq!(
        run(&mut vm, &Owner::ChipSelect.ops(PIN, 0), KEEP),
        Ok(RunStatus::Halted)
    );
    let refused = run(&mut vm, &Owner::Gpio.ops(PIN, 1), KEEP).unwrap_err();
    assert_eq!(refused.kind, RuntimeErrorKind::ResourceBusy);
    // That fault released the kept bus, and with it the chip select.
    assert!(!vm.holds_resources());
    assert_eq!(
        run(&mut vm, &Owner::Gpio.ops(PIN, 0), RunEnd::FOREGROUND),
        Ok(RunStatus::Halted)
    );
}

/// A kept GPIO handle blocks a later run's open of its pin, and that fault
/// releases the kept output: "open, write, keep" twice needs a reset (or a
/// close) between the runs.
#[test]
fn a_kept_handle_blocks_a_reopen_in_the_next_run() {
    let mut vm = Vm::new(OwnerHal::default());
    let open = Owner::Gpio.ops(PIN, 0);
    assert_eq!(run(&mut vm, &open, KEEP), Ok(RunStatus::Halted));
    let refused = run(&mut vm, &open, KEEP).unwrap_err();
    assert_eq!(refused.kind, RuntimeErrorKind::ResourceBusy);
    assert!(vm.hal().driven.is_empty());
    assert_eq!(run(&mut vm, &open, KEEP), Ok(RunStatus::Halted));
    vm.release_all().unwrap();
    assert!(vm.hal().driven.is_empty());
}

#[test]
fn bus_lines_hold_up_to_four_pins() {
    let lines = BusLines::new(&[1, 2, 3, 4]);
    assert_eq!(lines.pins(), &[1, 2, 3, 4]);
    assert!(lines.contains(4) && !lines.contains(5));
    assert_eq!(BusLines::NONE.pins(), &[] as &[u16]);
    assert!(!BusLines::NONE.contains(0));
}

/// Dropping a line would let a second owner take it, so a fifth is refused.
#[test]
#[should_panic(expected = "at most four lines")]
fn a_fifth_bus_line_is_refused() {
    let _ = BusLines::new(&[1, 2, 3, 4, 5]);
}

/// Security round 2, item 4: an ADC read releases its pin when it is done,
/// so on a pin another owner holds it would undrive that owner. It is
/// refused with `ResourceBusy` before the HAL is asked, after every owner;
/// on a free pin it reads, and it holds nothing afterwards.
#[test]
fn an_adc_read_on_a_held_pin_is_refused() {
    let adc = |pin: u16| vec![Op::PushU16(pin), Op::CallU16(CAP_ADC_READ), Op::Drop];
    for first in OWNERS {
        let mut alone = Vm::new(OwnerHal::default());
        run(&mut alone, &first.ops(PIN, 0), RunEnd::FOREGROUND).unwrap();
        let first_calls = alone.hal().calls;

        let mut ops = first.ops(PIN, 0);
        ops.extend(adc(PIN));
        let mut vm = Vm::new(OwnerHal::default());
        let error = run(&mut vm, &ops, RunEnd::FOREGROUND).unwrap_err();
        assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy, "{first:?}");
        assert_eq!(vm.hal().calls, first_calls, "{first:?}: the ADC was read");
        assert!(vm.hal().driven.is_empty(), "{first:?}");

        // Another pin reads.
        let mut ops = first.ops(PIN, 0);
        ops.extend(adc(40));
        let mut vm = Vm::new(OwnerHal::default());
        assert_eq!(
            run(&mut vm, &ops, RunEnd::FOREGROUND),
            Ok(RunStatus::Halted),
            "{first:?}"
        );
        assert_eq!(vm.hal().calls, first_calls + 1, "{first:?}");
    }
    // A read holds nothing: every owner may take the pin after it.
    for second in OWNERS {
        let mut ops = adc(PIN);
        ops.extend(second.ops(PIN, 0));
        let mut vm = Vm::new(OwnerHal::default());
        assert_eq!(
            run(&mut vm, &ops, RunEnd::FOREGROUND),
            Ok(RunStatus::Halted),
            "{second:?}"
        );
    }
}

/// Every line of a bus is held, not only its first. The pairs above all
/// meet on [`PIN`], which is each bus's first line, so a check that looked
/// at one line would pass them; here the other owner takes each line in
/// turn: SCK is the third line of SPI bus 0 (pin 10), SDA's partner the
/// second of I2C bus 0 (pin 6), and so on. In both orders the second owner
/// is refused with `ResourceBusy` before the HAL is asked.
#[test]
fn every_line_of_a_bus_is_held_not_only_the_first() {
    let buses = [
        (Owner::I2c, &[PIN, 6][..]),
        (Owner::Spi, &[PIN, 9, 10][..]),
        (Owner::Uart, &[PIN, 7][..]),
        (Owner::Can, &[PIN, 8][..]),
    ];
    for (bus, lines) in buses {
        for &line in lines {
            for pin_owner in [Owner::Gpio, Owner::Pwm, Owner::Dac] {
                for pin_first in [true, false] {
                    let (first, second) = if pin_first {
                        (pin_owner.ops(line, 0), bus.ops(PIN, 1))
                    } else {
                        (bus.ops(PIN, 0), pin_owner.ops(line, 1))
                    };
                    let name = if pin_first {
                        format!("{pin_owner:?} on {line}, then {bus:?}")
                    } else {
                        format!("{bus:?}, then {pin_owner:?} on {line}")
                    };
                    let mut ops = first.clone();
                    ops.extend(second);
                    let mut vm = Vm::new(OwnerHal::default());
                    let error = run(&mut vm, &ops, RunEnd::FOREGROUND).expect_err(&name);
                    assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy, "{name}");
                    assert_eq!(
                        vm.hal().calls,
                        1,
                        "{name}: the second owner reached the HAL"
                    );
                    assert!(vm.hal().driven.is_empty(), "{name}");
                }
            }
        }
    }
}

/// A chip select on any line of an open bus is refused too: SPI bus 1's
/// transfer may not use SPI bus 0's SCK (pin 10) as its chip select.
#[test]
fn a_chip_select_on_any_line_of_an_open_bus_is_refused() {
    for line in [PIN, 9, 10] {
        let mut ops = Owner::Spi.ops(PIN, 0);
        ops.extend(Owner::ChipSelect.ops(line, 1));
        let mut vm = Vm::new(OwnerHal::default());
        let error = run(&mut vm, &ops, RunEnd::FOREGROUND).unwrap_err();
        assert_eq!(error.kind, RuntimeErrorKind::ResourceBusy, "line {line}");
        // Bus 0 and bus 1 opened; the transfer never ran.
        assert_eq!(vm.hal().calls, 2, "line {line}");
    }
}
