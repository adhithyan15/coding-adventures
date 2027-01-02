//! The places where the chip differs from the CPU oracle, the pins, reset, and refusals.

use ingot4m_sim::{
    Config, Ingot4m, InputSync, Pin, PortWiring, RunOutcome, SimError, PIN_LOG_CAPACITY, ROM_BYTES,
};
use intel4004_simulator::Intel4004Error;

const DIRECT: Config = Config {
    wiring: PortWiring::Pins,
    sync: InputSync::Direct,
};

fn run_to_halt(rom: &[u8]) -> Ingot4m {
    let mut chip = Ingot4m::with_config(rom, DIRECT).unwrap();
    assert_eq!(chip.run(10_000).unwrap(), RunOutcome::Halted);
    chip
}

#[test]
fn rom_sizes_are_checked() {
    assert!(matches!(Ingot4m::new(&[]), Err(SimError::EmptyRom)));
    assert!(matches!(
        Ingot4m::new(&vec![0; ROM_BYTES + 1]),
        Err(SimError::RomTooLarge { bytes: 257 })
    ));
    assert!(Ingot4m::new(&[0; ROM_BYTES]).is_ok());
}

#[test]
fn out_of_range_inputs_are_refused_and_change_nothing() {
    let mut chip = Ingot4m::new(&[0x01]).unwrap();
    assert_eq!(
        chip.set_rdr_pins(16),
        Err(SimError::ValueOutOfRange { value: 16 })
    );
    assert_eq!(
        chip.set_rdr_bit(4, true),
        Err(SimError::NoSuchPin { bit: 4 })
    );
    assert!(chip.pin_log().is_empty());
}

#[test]
fn errors_say_what_happened() {
    use std::error::Error;
    let mut chip = Ingot4m::new(&[0x40, 0x00]).unwrap();
    // JUN 0x100: outside the ROM.
    let mut bad = Ingot4m::new(&[0x41, 0x00]).unwrap();
    let e = bad.step().unwrap_err();
    assert!(e.source().is_some());
    for (err, word) in [
        (e, "left the ROM"),
        (SimError::EmptyRom, "empty"),
        (SimError::RomTooLarge { bytes: 300 }, "300"),
        (SimError::ValueOutOfRange { value: 99 }, "99"),
        (SimError::NoSuchPin { bit: 7 }, "7"),
    ] {
        assert!(err.to_string().contains(word), "{err}");
    }
    assert!(SimError::EmptyRom.source().is_none());
    assert!(chip.step().is_ok());
}

/// Every way of leaving the ROM is an error that leaves state and clock as they were.
#[test]
fn leaving_the_rom_is_refused_without_side_effects() {
    let at_end = |prefix: &[u8], last: &[u8]| {
        let mut rom = vec![0u8; ROM_BYTES];
        rom[..prefix.len()].copy_from_slice(prefix);
        rom[ROM_BYTES - last.len()..].copy_from_slice(last);
        rom
    };
    // (image, steps that succeed first)
    let cases: [(Vec<u8>, usize); 6] = [
        // falls off the end after NOPs
        (vec![0x00], ROM_BYTES),
        // JCN's second byte is past the end
        (at_end(&[0x40, 0xFF], &[0x14]), 1),
        // FIN at 0xFF reads page 1 (finding F1)
        (at_end(&[0x40, 0xFF], &[0x30]), 1),
        // JIN at 0xFF jumps into page 1
        (at_end(&[0x40, 0xFF], &[0x31]), 1),
        // JMS to page 15
        (vec![0x5F, 0x00], 0),
        // an undefined byte at 0xFF advances past the end; the next fetch is refused
        (at_end(&[0x40, 0xFF], &[0x02]), 2),
    ];
    for (rom, ok_steps) in cases {
        let mut chip = Ingot4m::new(&rom).unwrap();
        for _ in 0..ok_steps {
            chip.step().unwrap();
        }
        let (state, clock) = (chip.snapshot(), chip.clock());
        assert!(matches!(chip.step(), Err(SimError::Core(_))), "{rom:02X?}");
        assert_eq!((chip.snapshot(), chip.clock()), (state, clock));
        assert!(chip.run(1).is_err());
    }
}

#[test]
fn undefined_bytes_are_one_byte_nops() {
    for byte in (0x02..=0x0Fu8).chain([0xFE, 0xFF]) {
        let mut chip = Ingot4m::new(&[byte, 0x01]).unwrap();
        let report = chip.step().unwrap();
        assert_eq!(
            (report.opcode, report.clocks, report.operand),
            (Some(byte), 1, None)
        );
        let mut want = Ingot4m::new(&[byte]).unwrap().snapshot();
        want.pc = 1;
        assert_eq!(chip.snapshot(), want);
    }
}

#[test]
fn clocks_per_instruction_and_the_halted_idle_clock() {
    // NOP, JUN 3, FIM P0, FIN P1, JIN is not reached: HLT.
    let mut chip = Ingot4m::new(&[0x00, 0x40, 0x03, 0x20, 0x07, 0x32, 0x71, 0x08, 0x01]).unwrap();
    let mut clocks = Vec::new();
    while !chip.halted() {
        clocks.push(chip.step().unwrap().clocks);
    }
    // FIN is one byte and two clocks; ISZ falls through or jumps to the HLT at 8.
    assert_eq!(clocks, [1, 2, 2, 2, 2, 1]);
    let before = chip.snapshot();
    let report = chip.step().unwrap();
    assert_eq!((report.opcode, report.clocks, report.address), (None, 1, 9));
    assert_eq!(chip.snapshot(), before);
    assert_eq!(chip.run(5).unwrap(), RunOutcome::Halted);
}

#[test]
fn test_pin_low_makes_the_condition_true() {
    // JCN C, 05 ; LDM 1 ; HLT ; NOP ; 05: LDM 2 ; HLT
    let rom = |c: u8| [0x10 | c, 0x05, 0xD1, 0x01, 0x00, 0xD2, 0x01];
    for c in [0x1, 0x9, 0x3, 0x5, 0xB] {
        for test_high in [false, true] {
            let mut chip = Ingot4m::with_config(&rom(c), DIRECT).unwrap();
            chip.set_test_pin(test_high);
            chip.run(10).unwrap();
            // ACC is 0 and CY is clear: bit 2 is true by itself, bit 1 is false.
            let any = !test_high || c & 0x4 != 0;
            let jumps = any != (c & 0x8 != 0);
            assert_eq!(
                chip.snapshot().acc,
                if jumps { 2 } else { 1 },
                "C={c:X} TEST={test_high}"
            );
        }
    }
}

#[test]
fn test_pin_is_sampled_in_the_second_clock_through_two_flops() {
    // loop: JCN 9, loop (spin while TEST is high) ; HLT
    let mut chip = Ingot4m::new(&[0x19, 0x00, 0x01]).unwrap();
    chip.set_test_pin(false);
    // The first JCN samples in clock 2: after one edge stage 2 still holds the old level.
    chip.step().unwrap();
    assert_eq!(chip.snapshot().pc, 0);
    chip.step().unwrap();
    assert_eq!(chip.snapshot().pc, 2);
}

#[test]
fn jcn_taken_by_the_pin_past_the_rom_is_refused() {
    let mut rom = vec![0u8; ROM_BYTES];
    rom[..2].copy_from_slice(&[0x40, 0xFE]);
    // JCN at 0xFE: the target page is that of 0x100.
    rom[0xFE] = 0x11;
    let mut chip = Ingot4m::with_config(&rom, DIRECT).unwrap();
    chip.set_test_pin(false);
    chip.step().unwrap();
    let before = chip.snapshot();
    assert_eq!(
        chip.step(),
        Err(SimError::Core(Intel4004Error::AddressOutOfRange {
            address: 0x100,
            capacity: ROM_BYTES
        }))
    );
    assert_eq!(chip.snapshot(), before);
}

/// `JCN` with the invert bit at the end of the ROM, in all four cases. At `0xFF` there is no
/// second byte, so it is refused whatever `TEST` reads. At `0xFE` a fall-through is legal and
/// leaves the `PC` at `0x100`, like any instruction that ends on the last byte; only the next
/// fetch is refused. A taken jump there targets page 1 and is refused.
#[test]
fn inverted_jcn_at_the_end_of_the_rom() {
    let at = |address: u8, test_high: bool| {
        let mut rom = vec![0u8; ROM_BYTES];
        rom[..2].copy_from_slice(&[0x40, address]);
        rom[usize::from(address)] = 0x19;
        let mut chip = Ingot4m::with_config(&rom, DIRECT).unwrap();
        chip.set_test_pin(test_high);
        chip.step().unwrap();
        chip
    };
    let refused = |chip: &mut Ingot4m, error: Intel4004Error| {
        let (state, clock) = (chip.snapshot(), chip.clock());
        assert_eq!(chip.step(), Err(SimError::Core(error)));
        assert_eq!((chip.snapshot(), chip.clock()), (state, clock));
    };
    let past_the_end = Intel4004Error::AddressOutOfRange {
        address: ROM_BYTES,
        capacity: ROM_BYTES,
    };

    for test_high in [false, true] {
        let truncated = Intel4004Error::TruncatedInstruction { address: 0xFF };
        refused(&mut at(0xFF, test_high), truncated);
    }

    // TEST low: the condition is true, inverted, so it falls through.
    let mut chip = at(0xFE, false);
    chip.step().unwrap();
    assert_eq!(chip.snapshot().pc, 0x100);
    refused(&mut chip, past_the_end.clone());

    // TEST high: the condition is false, inverted, so the jump is taken.
    refused(&mut at(0xFE, true), past_the_end);
}

#[test]
fn rdr_reads_pins_or_loops_back() {
    // LDM 9 ; WRR ; CLB ; RDR ; HLT
    let rom = [0xD9, 0xE2, 0xF0, 0xEA, 0x01];
    let mut chip = Ingot4m::with_config(&rom, DIRECT).unwrap();
    chip.set_rdr_pins(6).unwrap();
    chip.run(10).unwrap();
    assert_eq!((chip.snapshot().acc, chip.rom_port()), (6, 9));

    let mut chip = Ingot4m::with_config(
        &rom,
        Config {
            wiring: PortWiring::LoopBack,
            sync: InputSync::Direct,
        },
    )
    .unwrap();
    chip.set_rdr_pins(6).unwrap();
    chip.run(10).unwrap();
    assert_eq!((chip.snapshot().acc, chip.rom_port()), (9, 9));
}

/// One RAM chip: `DCL` is latched and then ignored (ING04 section 7, R1).
#[test]
fn dcl_is_latched_and_ignored() {
    // FIM P0,0x12 ; SRC P0 ; LDM 7 ; WRM ; WR1 ; LDM 2 ; DCL ; CLB ; RDM ; WMP ; HLT
    let chip = run_to_halt(&[
        0x20, 0x12, 0x21, 0xD7, 0xE0, 0xE5, 0xD2, 0xFD, 0xF0, 0xE9, 0xE1, 0x01,
    ]);
    let s = chip.snapshot();
    assert_eq!((s.ram[1][2], s.status[1][1]), (7, 7));
    assert_eq!((s.acc, s.dcl, s.ram_port), (7, 2, 7));
    assert_eq!((s.src_register, s.src_character), (1, 2));
    assert!(chip.bank_ignored());
    assert!(!run_to_halt(&[0xD0, 0xFD, 0x01]).bank_ignored());
}

#[test]
fn reset_clears_the_chip_and_keeps_rom_and_pins() {
    // LDM 5 ; WRR ; WMP ; SRC P0 ; WRM ; DCL ; JMS 0x0A .. 0x0A: HLT
    let rom = [0xD5, 0xE2, 0xE1, 0x21, 0xE0, 0xFD, 0x50, 0x0A, 0, 0, 0x01];
    let mut chip = Ingot4m::with_config(&rom, DIRECT).unwrap();
    chip.set_rdr_pins(3).unwrap();
    chip.set_test_pin(false);
    chip.run(100).unwrap();
    let clock = chip.clock();
    chip.clear_pin_log();
    chip.reset();
    let mut fresh = Ingot4m::new(&rom).unwrap().snapshot();
    assert_eq!(chip.snapshot(), fresh);
    assert_eq!(chip.clock(), clock);
    assert!(!chip.bank_ignored());
    let log: Vec<_> = chip
        .pin_log()
        .iter()
        .map(|c| (c.pin, c.from, c.to))
        .collect();
    assert_eq!(log, [(Pin::RomPortOut, 5, 0), (Pin::RamPortOut, 5, 0)]);
    // The same program runs again, and the pins were not reset.
    chip.run(100).unwrap();
    fresh = chip.snapshot();
    assert_eq!((fresh.rom_port, fresh.ram_port, fresh.halted), (5, 5, true));
}

#[test]
fn the_pin_log_is_bounded() {
    // loop: CMA ; WRR ; JUN loop: one change a turn.
    let mut chip = Ingot4m::new(&[0xF4, 0xE2, 0x40, 0x00]).unwrap();
    chip.run(3 * (PIN_LOG_CAPACITY + 10)).unwrap();
    assert_eq!(chip.pin_log().len(), PIN_LOG_CAPACITY);
    assert_eq!(chip.pin_log_dropped(), 10);
    chip.clear_pin_log();
    assert_eq!((chip.pin_log().len(), chip.pin_log_dropped()), (0, 0));
}

/// Random ROM images and random pin traffic: every step succeeds or is refused, never panics,
/// and the values stay in range.
#[test]
fn hostile_images_never_panic() {
    let mut x = 0x2545_F491_4F6C_DD1Du64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 32) as u8
    };
    for _ in 0..600 {
        let len = 1 + usize::from(next());
        let rom: Vec<u8> = (0..len).map(|_| next()).collect();
        let mut chip = Ingot4m::new(&rom).unwrap();
        for _ in 0..300 {
            chip.set_rdr_pins(next() & 0xF).unwrap();
            chip.set_test_pin(next() & 1 == 0);
            if chip.step().is_err() {
                break;
            }
            let s = chip.snapshot();
            assert!(s.acc < 16 && s.pc <= 256 && s.sp < 3);
            assert!(s.rom_port < 16 && s.ram_port < 16);
        }
    }
}
