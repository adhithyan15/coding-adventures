//! Hostile-input CVE proof suite and deterministic 2,000-case fuzz campaign
//! for `sim-gameboy-apu-mbc` (`GAME28b`).

#![forbid(unsafe_code)]

use sim_gameboy_apu_mbc::{
    advance_frame_sequencer_step, bridge_console_read, bridge_console_write,
    bridge_dispatch_console_interrupt, bridge_sync_console_to_cpu, compute_header_checksum,
    parse_cartridge_header, timer_prescaler_cycles, validate_cartridge_bounds,
    validate_sample_rate, validate_step_budget, ApuMbcError, GameBoyApu, GameBoyCartridge,
    GameBoyConsoleBus, GameBoyTimer, Z80Simulator, HEADER_CART_TYPE_ADDR, HEADER_CHECKSUM_ADDR,
    HEADER_RAM_SIZE_ADDR, HEADER_ROM_SIZE_ADDR, MAX_RAM_BYTES, MAX_ROM_BYTES, MAX_STEP_CYCLES,
    MIN_ROM_BYTES, REG_DIV, REG_IE, REG_IF, REG_TAC, REG_TIMA, REG_TMA, ROM_BANK_SIZE,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }
}

fn valid_rom(cart_type: u8, rom_code: u8, ram_code: u8) -> Vec<u8> {
    let banks = 2usize << u32::from(rom_code);
    let mut rom = vec![0xAAu8; banks * ROM_BANK_SIZE];
    rom[HEADER_CART_TYPE_ADDR] = cart_type;
    rom[HEADER_ROM_SIZE_ADDR] = rom_code;
    rom[HEADER_RAM_SIZE_ADDR] = ram_code;
    rom[HEADER_CHECKSUM_ADDR] = compute_header_checksum(&rom).unwrap();
    rom
}

#[test]
fn hostile_step_budgets_and_atomic_rollback() {
    let mut apu = GameBoyApu::new(44_100).unwrap();
    apu.write_register(0xFF26, 0x80).unwrap();
    apu.step_cycles(4096).unwrap();
    let apu_cycles = apu.total_cycles();
    let apu_seq = apu.frame_sequencer_step();

    let mut timer = GameBoyTimer::new();
    timer.write_register(REG_TAC, 0x05).unwrap();
    timer.step_cycles(100).unwrap();
    let timer_cycles = timer.total_cycles();
    let timer_div = timer.div();

    let mut bus = GameBoyConsoleBus::new_empty();
    bus.step_cycles(456).unwrap();
    let bus_cycles = bus.total_cycles();

    let mut stereo = [0x1234i16; 64];
    for budget in [
        MAX_STEP_CYCLES + 1,
        u64::from(u32::MAX),
        usize::MAX as u64,
        u64::MAX,
    ] {
        assert!(matches!(
            apu.step_cycles(budget),
            Err(ApuMbcError::StepBudgetExceeded { .. })
        ));
        assert_eq!(apu.total_cycles(), apu_cycles);
        assert_eq!(apu.frame_sequencer_step(), apu_seq);

        assert!(matches!(
            apu.step_and_mix_stereo(budget, &mut stereo),
            Err(ApuMbcError::StepBudgetExceeded { .. })
        ));
        assert_eq!(stereo[0], 0x1234);

        assert!(matches!(
            timer.step_cycles(budget),
            Err(ApuMbcError::StepBudgetExceeded { .. })
        ));
        assert_eq!(timer.total_cycles(), timer_cycles);
        assert_eq!(timer.div(), timer_div);

        assert!(matches!(
            bus.step_cycles(budget),
            Err(ApuMbcError::StepBudgetExceeded { .. })
        ));
        assert_eq!(bus.total_cycles(), bus_cycles);
    }
}

#[test]
fn hostile_sample_rates_stereo_buffers_and_apu_power_off() {
    for bad_rate in [0u32, 1, 7_999, 192_001, u32::MAX] {
        assert!(matches!(
            GameBoyApu::new(bad_rate),
            Err(ApuMbcError::InvalidSampleRate { .. })
        ));
    }

    let mut apu = GameBoyApu::new(48_000).unwrap();
    apu.write_register(0xFF26, 0x80).unwrap();
    apu.write_register(0xFF30, 0xA5).unwrap();

    // Odd-length stereo slice must fail atomically
    let mut odd = [0x777i16; 3];
    assert!(matches!(
        apu.step_and_mix_stereo(480, &mut odd),
        Err(ApuMbcError::InvalidStereoBufferLength { length: 3 })
    ));
    assert_eq!(apu.total_cycles(), 0);
    assert_eq!(odd, [0x777; 3]);

    // Undersized stereo slice for 70,224 cycles must fail atomically without touching buffer or state
    let mut tiny = [0x555i16; 2];
    assert!(matches!(
        apu.step_and_mix_stereo(70_224, &mut tiny),
        Err(ApuMbcError::BufferTooSmall { .. })
    ));
    assert_eq!(apu.total_cycles(), 0);
    assert_eq!(tiny, [0x555; 2]);

    // Power off preserves Wave RAM while zeroing NR10..NR51
    apu.write_register(0xFF24, 0x77).unwrap();
    apu.write_register(0xFF26, 0x00).unwrap();
    assert_eq!(apu.read_register(0xFF24).unwrap(), 0x00);
    assert_eq!(apu.read_register(0xFF30).unwrap(), 0xA5);

    // OOB APU & Timer registers
    assert!(apu.read_register(0xFF0F).is_err());
    assert!(apu.write_register(0xFF40, 0).is_err());

    // predict_stereo_frames must never overflow/panic even on u64::MAX at 192 kHz (CWE-190)
    let apu_192k = GameBoyApu::new(192_000).unwrap();
    let expected_threshold = ((96_076_792_050_571u128 * 192_000u128) / 4_194_304u128) as usize;
    assert_eq!(
        apu_192k.predict_stereo_frames(96_076_792_050_571),
        expected_threshold
    );
    let expected_max = {
        let raw = (u128::from(u64::MAX) * 192_000u128) / 4_194_304u128;
        if raw > usize::MAX as u128 {
            usize::MAX
        } else {
            raw as usize
        }
    };
    assert_eq!(apu_192k.predict_stereo_frames(u64::MAX), expected_max);
}

#[test]
fn hostile_cartridge_headers_bounds_and_mbc3_rtc_overflow() {
    // 1. Truncated headers
    for len in [0usize, 10, 0x014F, MIN_ROM_BYTES - 1] {
        let img = vec![0u8; len];
        assert!(matches!(
            GameBoyCartridge::from_rom(&img),
            Err(ApuMbcError::TruncatedHeader { .. })
        ));
    }

    // 2. Oversized ROM (> 8 MiB) rejected before allocation (CWE-400)
    let huge = vec![0u8; MAX_ROM_BYTES + 1];
    assert!(matches!(
        parse_cartridge_header(&huge),
        Err(ApuMbcError::InvalidCartridgeBounds { .. })
    ));

    // 3. Bad checksum
    let mut bad_csum = valid_rom(0x00, 0x00, 0x00);
    bad_csum[HEADER_CHECKSUM_ADDR] ^= 0xFF;
    assert!(matches!(
        GameBoyCartridge::from_rom(&bad_csum),
        Err(ApuMbcError::InvalidHeaderChecksum { .. })
    ));

    // 4. Unsupported cartridge type, ROM size code, RAM size code, size mismatch
    let bad_type = valid_rom(0xFF, 0x00, 0x00);
    assert!(matches!(
        GameBoyCartridge::from_rom(&bad_type),
        Err(ApuMbcError::UnsupportedCartridgeType { cart_type: 0xFF })
    ));

    let mut bad_rom_code = vec![0u8; MIN_ROM_BYTES];
    bad_rom_code[HEADER_ROM_SIZE_ADDR] = 0x52;
    bad_rom_code[HEADER_CHECKSUM_ADDR] = compute_header_checksum(&bad_rom_code).unwrap();
    assert!(matches!(
        GameBoyCartridge::from_rom(&bad_rom_code),
        Err(ApuMbcError::UnsupportedRomSizeCode { code: 0x52 })
    ));

    let mut bad_ram_code = vec![0u8; MIN_ROM_BYTES];
    bad_ram_code[HEADER_CART_TYPE_ADDR] = 0x1B;
    bad_ram_code[HEADER_RAM_SIZE_ADDR] = 0x06;
    bad_ram_code[HEADER_CHECKSUM_ADDR] = compute_header_checksum(&bad_ram_code).unwrap();
    assert!(matches!(
        GameBoyCartridge::from_rom(&bad_ram_code),
        Err(ApuMbcError::UnsupportedRamSizeCode { code: 0x06 })
    ));

    let mut truncated_declared = valid_rom(0x01, 0x02, 0x00); // declares 128 KiB
    truncated_declared.truncate(MIN_ROM_BYTES); // slice is 32 KiB
    assert!(matches!(
        GameBoyCartridge::from_rom(&truncated_declared),
        Err(ApuMbcError::RomSizeMismatch { .. })
    ));

    // 5. MBC capability mismatches (e.g. MBC1 w/ 4 MiB or 128 KiB RAM, MBC2 w/ RAM code != 0)
    let mbc1_oversized_rom = valid_rom(0x01, 0x07, 0x00);
    assert!(matches!(
        GameBoyCartridge::from_rom(&mbc1_oversized_rom),
        Err(ApuMbcError::CartridgeCapabilityMismatch { .. })
    ));
    let mbc2_bad_ram = valid_rom(0x05, 0x00, 0x02);
    assert!(matches!(
        GameBoyCartridge::from_rom(&mbc2_bad_ram),
        Err(ApuMbcError::CartridgeCapabilityMismatch { .. })
    ));

    // 6. MBC3 RTC u64::MAX advancement completes in O(1) without overflow or panic
    let rom3 = valid_rom(0x10, 0x01, 0x02);
    let mut cart3 = GameBoyCartridge::from_rom(&rom3).unwrap();
    cart3.rtc_advance_seconds(u64::MAX);
    assert!(cart3.rtc_live().day_carry());
    assert!(cart3.rtc_live().day_counter() < 512);
    assert!(cart3.rtc_live().seconds < 60);
    assert!(cart3.rtc_live().minutes < 60);
    assert!(cart3.rtc_live().hours < 24);
}

#[test]
fn hostile_fuzz_2000_seeded_cases() {
    let mut rng = SplitMix64(0xBB67_AE85_84CA_A73B);
    let rom = valid_rom(0x1B, 0x02, 0x03); // MBC5 128 KiB ROM / 32 KiB RAM
    let cart = GameBoyCartridge::from_rom(&rom).unwrap();
    let mut bus = GameBoyConsoleBus::new(cart, 44_100).unwrap();
    let mut cpu = Z80Simulator::new(65_536);
    let mut stereo = [0i16; 1024];

    for case in 0..2_000usize {
        match case % 7 {
            0 => {
                // Random APU MMIO + Wave RAM reads/writes
                let addr = 0xFF0E + (rng.next_u16() % 54);
                let val = rng.next_u8();
                let _ = bus.apu.write_register(addr, val);
                let _ = bus.apu.read_register(addr);
            }
            1 => {
                // Random Timer MMIO + DIV reset glitch
                let addr = REG_DIV + (rng.next_u16() % 6);
                let val = rng.next_u8();
                let _ = bus.timer.write_register(addr, val);
                let _ = bus.timer.read_register(addr);
                let _ = bus.timer.write_register(REG_TIMA, rng.next_u8());
                let _ = bus.timer.write_register(REG_TMA, rng.next_u8());
                let _ = bus.timer.write_register(REG_TAC, rng.next_u8());
            }
            2 => {
                // Random Cartridge ROM/RAM/MBC control + OOB probes
                let addr = rng.next_u16();
                let val = rng.next_u8();
                let _ = bus.cartridge.write_rom_control(addr, val);
                let _ = bus.cartridge.read_rom(addr);
                let _ = bus.cartridge.write_ram(addr, val);
                let _ = bus.cartridge.read_ram(addr);
                if (rng.next_u8() & 7) == 0 {
                    bus.cartridge.rtc_advance_seconds(rng.next_u64());
                }
            }
            3 => {
                // Random full bus reads/writes and step budgets
                let addr = rng.next_u16();
                let val = rng.next_u8();
                let _ = bridge_console_write(&mut bus, &mut cpu, addr, val);
                let _ = bridge_console_read(&bus, addr);
                let cycles = if (rng.next_u8() & 15) == 0 {
                    MAX_STEP_CYCLES + u64::from(rng.next_u16()) + 1
                } else {
                    u64::from(rng.next_u16() % 512)
                };
                let prev_total = bus.total_cycles();
                let res = bus.step_cycles(cycles);
                if cycles > MAX_STEP_CYCLES {
                    assert!(res.is_err());
                    assert_eq!(bus.total_cycles(), prev_total);
                } else {
                    assert!(res.is_ok());
                }
            }
            4 => {
                // Random Z80 IRQ bridge sync & dispatch
                cpu.iff1 = (rng.next_u8() & 1) != 0;
                cpu.mem.write_byte(usize::from(REG_IE), rng.next_u8());
                cpu.mem.write_byte(usize::from(REG_IF), rng.next_u8());
                bridge_sync_console_to_cpu(&mut bus, &mut cpu);
                let _ = bridge_dispatch_console_interrupt(&mut bus, &mut cpu);
            }
            5 => {
                // Random stereo mixing & buffer lengths
                let cycles = u64::from(rng.next_u16() % 1024);
                let len = usize::from(rng.next_u16() % 512);
                let _ = bus.apu.step_and_mix_stereo(cycles, &mut stereo[..len]);
            }
            _ => {
                // Warrant ops + header parser fuzzing
                let _ = validate_step_budget(rng.next_u64());
                let _ = validate_sample_rate(rng.next_u64() as u32);
                let _ = validate_cartridge_bounds(
                    usize::from(rng.next_u16()) * 256,
                    usize::from(rng.next_u16()) * 4,
                );
                let _ = advance_frame_sequencer_step(rng.next_u8());
                let _ = timer_prescaler_cycles(rng.next_u8());
                let hdr_len = usize::from(rng.next_u16() % 600);
                let mut junk = vec![0u8; hdr_len];
                for b in &mut junk {
                    *b = rng.next_u8();
                }
                let _ = parse_cartridge_header(&junk);
            }
        }
    }

    const { assert!(MAX_RAM_BYTES <= MAX_ROM_BYTES) };
    assert!(bus.cartridge.ram_slice().len() <= MAX_RAM_BYTES);
}
