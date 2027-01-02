//! The demo ROM images, each with the pin trace it must give. Clock numbers are worked out by
//! hand from the listings in `src/demos.rs` (one clock per one-byte instruction, two per
//! two-byte one), not read back from the model.

use ingot4m_sim::{demos, Ingot4m, Pin, PinChange, RunOutcome};

fn changes(chip: &Ingot4m, pin: Pin) -> Vec<(u64, u8)> {
    chip.pin_log()
        .iter()
        .filter(|c| c.pin == pin)
        .map(|c| (c.clock, c.to))
        .collect()
}

#[test]
fn blink_toggles_every_548_clocks() {
    let mut chip = Ingot4m::new(&demos::blink()).unwrap();
    assert_eq!(chip.run(2_000).unwrap(), RunOutcome::StepLimit);
    let trace = changes(&chip, Pin::RomPortOut);
    assert!(trace.len() >= 3, "{trace:?}");
    // LDM (1), CMA (2), WRR (3).
    for (i, &(clock, value)) in trace.iter().enumerate() {
        assert_eq!(clock, 3 + 548 * i as u64);
        assert_eq!(value, if i % 2 == 0 { 15 } else { 0 });
    }
    assert!(changes(&chip, Pin::RamPortOut).is_empty());
}

#[test]
fn button_follows_the_pins_two_clocks_late() {
    let mut chip = Ingot4m::new(&demos::button()).unwrap();
    // Pressed before the first step (clock 0). Turn n is RDR at clock 4n + 1, WRR at
    // 4n + 2 and JUN at 4n + 3 and 4n + 4. The first RDR runs in clock 1 and still sees the
    // old level; the second runs in clock 5 and sees the new one, which WRR latches at 6.
    chip.set_rdr_bit(0, true).unwrap();
    chip.run(6).unwrap();
    assert_eq!(changes(&chip, Pin::RomPortOut), [(6, 1)]);
    // Released at clock 8: the RDR of clock 9 still sees 1, the one of clock 13 sees 0.
    assert_eq!(chip.clock(), 8);
    chip.set_rdr_bit(0, false).unwrap();
    chip.run(6).unwrap();
    assert_eq!(changes(&chip, Pin::RomPortOut), [(6, 1), (14, 0)]);
    assert_eq!(
        chip.pin_log()[0],
        PinChange {
            clock: 0,
            pin: Pin::RdrInput,
            from: 0,
            to: 1
        }
    );
    assert_eq!(chip.output(Pin::RomPortOut), Some(0));
    assert_eq!(chip.output(Pin::RdrInput), None);
    assert_eq!(chip.output(Pin::TestInput), None);
}

#[test]
fn bcd_counter_counts_00_to_99_and_wraps() {
    let mut chip = Ingot4m::new(&demos::bcd_counter()).unwrap();
    let mut shown = Vec::new();
    while shown.len() < 205 {
        // The number on the pins each time WMP has just shown the ones digit.
        if chip.step().unwrap().opcode == Some(0xE1) {
            shown.push(10 * u32::from(chip.rom_port()) + u32::from(chip.ram_port()));
        }
    }
    let want: Vec<u32> = (0..205).map(|n| n % 100).collect();
    // The tens digit is written after the ones wrap and before the next WMP.
    assert_eq!(shown, want);
    assert_eq!(chip.output(Pin::RamPortOut), Some(chip.ram_port()));
}

#[test]
fn keypad_scan_encodes_one_key_none_and_several() {
    let mut chip = Ingot4m::new(&demos::keypad()).unwrap();
    for (pins, code) in [
        (0b0001, 1),
        (0b0010, 2),
        (0b0100, 3),
        (0b1000, 4),
        (0b0000, 0),
        (0b0110, 15),
    ] {
        chip.set_rdr_pins(pins).unwrap();
        // Two turns of 5 clocks: enough to pass the synchroniser.
        chip.run(8).unwrap();
        assert_eq!(chip.ram_port(), code, "pins {pins:04b}");
    }
    let codes: Vec<u8> = changes(&chip, Pin::RamPortOut)
        .iter()
        .map(|c| c.1)
        .collect();
    assert_eq!(codes, [1, 2, 3, 4, 0, 15]);
}
