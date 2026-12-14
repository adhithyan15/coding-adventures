//! Conformance and hardware-accuracy test suite for `sim-gameboy-apu-mbc` (`GAME28b`).

#![forbid(unsafe_code)]

use std::mem::size_of;

use sim_gameboy_apu_mbc::{
    advance_frame_sequencer_step, bridge_console_read, bridge_console_step_instruction,
    bridge_console_write, bridge_dispatch_console_interrupt, bridge_sync_console_to_cpu,
    compute_header_checksum, parse_cartridge_header, timer_prescaler_cycles,
    validate_cartridge_bounds, validate_sample_rate, validate_step_budget, ConsoleInterrupt,
    GameBoyApu, GameBoyCartridge, GameBoyConsoleBus, GameBoyTimer, MbcKind, PcmRingBuffer,
    Z80Simulator, DMG_CPU_HZ, FRAME_SEQUENCER_PERIOD_CYCLES, HEADER_CART_TYPE_ADDR,
    HEADER_CHECKSUM_ADDR, HEADER_RAM_SIZE_ADDR, HEADER_ROM_SIZE_ADDR, MAX_RAM_BYTES, MAX_ROM_BYTES,
    MAX_STEP_CYCLES, MIN_ROM_BYTES, REG_DIV, REG_IE, REG_IF, REG_TAC, REG_TIMA, REG_TMA,
    ROM_BANK_SIZE, VECTOR_STAT, VECTOR_TIMER, VECTOR_VBLANK,
};
use z80_simulator::opcodes::{EI, HALT};

fn build_test_rom(cart_type: u8, rom_code: u8, ram_code: u8) -> Vec<u8> {
    let banks = 2usize << u32::from(rom_code);
    let mut rom = vec![0u8; banks * ROM_BANK_SIZE];
    for (bank_idx, chunk) in rom.chunks_mut(ROM_BANK_SIZE).enumerate() {
        chunk[0] = (bank_idx & 0xFF) as u8;
        chunk[1] = ((bank_idx >> 8) & 0xFF) as u8;
    }
    rom[HEADER_CART_TYPE_ADDR] = cart_type;
    rom[HEADER_ROM_SIZE_ADDR] = rom_code;
    rom[HEADER_RAM_SIZE_ADDR] = ram_code;
    let sum = compute_header_checksum(&rom).unwrap();
    rom[HEADER_CHECKSUM_ADDR] = sum;
    rom
}

#[test]
fn test_compact_stack_sizes_and_warrant_ops() {
    assert!(
        size_of::<GameBoyConsoleBus>() <= 8192,
        "GameBoyConsoleBus stack size {} exceeds 8192 B",
        size_of::<GameBoyConsoleBus>()
    );
    assert!(
        size_of::<GameBoyApu>() <= 1024,
        "GameBoyApu stack size {} exceeds 1024 B",
        size_of::<GameBoyApu>()
    );
    assert!(
        size_of::<GameBoyCartridge>() <= 256,
        "GameBoyCartridge stack size {} exceeds 256 B",
        size_of::<GameBoyCartridge>()
    );

    assert_eq!(validate_step_budget(0), Ok(true));
    assert_eq!(validate_step_budget(70_224), Ok(true));
    assert_eq!(validate_step_budget(MAX_STEP_CYCLES), Ok(true));
    assert!(validate_step_budget(MAX_STEP_CYCLES + 1).is_err());

    assert_eq!(validate_sample_rate(8_000), Ok(true));
    assert_eq!(validate_sample_rate(44_100), Ok(true));
    assert_eq!(validate_sample_rate(192_000), Ok(true));
    assert!(validate_sample_rate(7_999).is_err());
    assert!(validate_sample_rate(192_001).is_err());

    assert_eq!(validate_cartridge_bounds(MIN_ROM_BYTES, 0), Ok(true));
    assert_eq!(
        validate_cartridge_bounds(MAX_ROM_BYTES, MAX_RAM_BYTES),
        Ok(true)
    );
    assert!(validate_cartridge_bounds(MIN_ROM_BYTES - 1, 0).is_err());
    assert!(validate_cartridge_bounds(MIN_ROM_BYTES, MAX_RAM_BYTES + 1).is_err());

    assert_eq!(advance_frame_sequencer_step(0), Ok(1));
    assert_eq!(advance_frame_sequencer_step(7), Ok(0));
    assert!(advance_frame_sequencer_step(8).is_err());

    assert_eq!(timer_prescaler_cycles(0), Ok(1024));
    assert_eq!(timer_prescaler_cycles(1), Ok(16));
    assert_eq!(timer_prescaler_cycles(2), Ok(64));
    assert_eq!(timer_prescaler_cycles(3), Ok(256));
    assert!(timer_prescaler_cycles(4).is_err());
}

#[test]
fn test_apu_frame_sequencer_power_wave_ram_and_decimation() {
    let mut apu = GameBoyApu::new(48_000).unwrap();
    assert!(!apu.is_powered_on());

    // Pre-write Wave RAM while APU is powered off -> must still work and persist
    for i in 0..16u16 {
        apu.write_register(0xFF30 + i, 0xF0 | (i as u8)).unwrap();
    }
    // Writes to $FF10..=$FF25 while powered off are ignored
    apu.write_register(0xFF24, 0x77).unwrap();
    assert_eq!(apu.read_register(0xFF24).unwrap(), 0x00);

    // Power on ($FF26 bit 7 = 1)
    apu.write_register(0xFF26, 0x80).unwrap();
    assert!(apu.is_powered_on());
    assert_eq!(apu.frame_sequencer_step(), 0);
    assert_eq!(apu.read_register(0xFF26).unwrap(), 0xF0);

    // Configure master volume & stereo panning
    apu.write_register(0xFF24, 0x77).unwrap();
    apu.write_register(0xFF25, 0xFF).unwrap();

    // Verify 512 Hz 8-step frame sequencer advances every 8,192 cycles
    for expected_step in 1..=7u8 {
        apu.step_cycles(u64::from(FRAME_SEQUENCER_PERIOD_CYCLES))
            .unwrap();
        assert_eq!(apu.frame_sequencer_step(), expected_step);
    }
    apu.step_cycles(u64::from(FRAME_SEQUENCER_PERIOD_CYCLES))
        .unwrap();
    assert_eq!(apu.frame_sequencer_step(), 0);

    // Power off ($FF26 bit 7 = 0): zeroes $FF10..=$FF25, preserves Wave RAM $FF30..=$FF3F
    apu.write_register(0xFF26, 0x00).unwrap();
    assert!(!apu.is_powered_on());
    assert_eq!(apu.read_register(0xFF24).unwrap(), 0x00);
    assert_eq!(apu.read_register(0xFF25).unwrap(), 0x00);
    for i in 0..16u16 {
        assert_eq!(apu.read_register(0xFF30 + i).unwrap(), 0xF0 | (i as u8));
    }

    // Re-power and synthesize CH1 pulse wave into stereo buffer + PcmRingBuffer + PcmAudio
    apu.write_register(0xFF26, 0x80).unwrap();
    apu.write_register(0xFF24, 0x77).unwrap();
    apu.write_register(0xFF25, 0x10).unwrap(); // CH1 left only!
    apu.write_register(0xFF11, 0x80).unwrap(); // 50% duty
    apu.write_register(0xFF12, 0xF0).unwrap(); // volume 15, no env
    apu.write_register(0xFF13, 0x00).unwrap();
    apu.write_register(0xFF14, 0x87).unwrap(); // trigger, freq = 0x700

    let mut stereo = [0i16; 4096];
    let frames = apu
        .step_and_mix_stereo(u64::from(DMG_CPU_HZ / 64), &mut stereo)
        .unwrap();
    assert_eq!(frames, 750);
    // CH1 panned left-only: left channel non-zero, right channel zero!
    let mut left_energy: i64 = 0;
    let mut right_energy: i64 = 0;
    for frame in 0..frames {
        left_energy += i64::from(stereo[frame * 2].abs());
        right_energy += i64::from(stereo[frame * 2 + 1].abs());
    }
    assert!(left_energy > 0);
    assert_eq!(right_energy, 0);

    // Also test internal FIFO -> PcmRingBuffer and PcmAudio export
    apu.step_cycles(40_960).unwrap();
    let mut ring = PcmRingBuffer::<2048>::empty();
    let pushed = apu.drain_into_ring_buffer(&mut ring);
    assert!(pushed > 400);
    assert_eq!(ring.len(), pushed * 2);

    apu.step_cycles(20_480).unwrap();
    let pcm = apu.drain_to_pcm_audio().unwrap();
    assert_eq!(pcm.format().channel_count(), 2);
    assert_eq!(pcm.format().integer_sample_rate().unwrap(), 48_000);
    assert!(pcm.sample_count() > 200);
}

#[test]
fn test_apu_ch1_sweep_overflow_negate_to_add_dac_off_and_ch3_ch4() {
    let mut apu = GameBoyApu::new(44_100).unwrap();
    apu.write_register(0xFF26, 0x80).unwrap();
    apu.write_register(0xFF24, 0x77).unwrap();
    apu.write_register(0xFF25, 0xFF).unwrap();

    // 1. CH1 DAC off when NR12 & 0xF8 == 0
    apu.write_register(0xFF11, 0x80).unwrap();
    apu.write_register(0xFF12, 0x07).unwrap(); // DAC off
    apu.write_register(0xFF14, 0x80).unwrap();
    assert_eq!(apu.active_channel_mask() & 0x01, 0);

    // 2. CH1 sweep > 2047 overflow mute on trigger
    apu.write_register(0xFF10, 0x11).unwrap(); // pace=1, add, shift=1 (+50%)
    apu.write_register(0xFF12, 0xF0).unwrap(); // DAC on
    apu.write_register(0xFF13, 0xFF).unwrap();
    apu.write_register(0xFF14, 0x85).unwrap(); // freq = 0x5FF (1535); 1535 + 767 = 2302 > 2047 -> muted!
    assert_eq!(apu.active_channel_mask() & 0x01, 0);

    // 3. CH1 negate-to-add quirk: trigger with negate=1, clock sweep, then clear negate -> immediate mute!
    apu.write_register(0xFF10, 0x19).unwrap(); // pace=1, negate=1 (bit 3), shift=1
    apu.write_register(0xFF12, 0xF0).unwrap();
    apu.write_register(0xFF13, 0x00).unwrap();
    apu.write_register(0xFF14, 0x84).unwrap(); // freq = 0x400 (1024), active!
    assert_eq!(apu.active_channel_mask() & 0x01, 0x01);
    // Advance 3 frame sequencer ticks (steps 0, 1, 2 -> step 2 clocks sweep with negate)
    apu.step_cycles(3 * u64::from(FRAME_SEQUENCER_PERIOD_CYCLES))
        .unwrap();
    assert_eq!(apu.active_channel_mask() & 0x01, 0x01);
    assert_eq!(apu.ch1_frequency(), 512);
    // Clear NR10 bit 3 (negate -> add) after negate was used -> immediately disables CH1!
    apu.write_register(0xFF10, 0x11).unwrap();
    assert_eq!(apu.active_channel_mask() & 0x01, 0);

    // 4. CH2 + CH3 Wave + CH4 LFSR (15-bit and 7-bit)
    apu.write_register(0xFF16, 0x40).unwrap();
    apu.write_register(0xFF17, 0xF1).unwrap();
    apu.write_register(0xFF19, 0x84).unwrap();
    assert_eq!(apu.active_channel_mask() & 0x02, 0x02);

    apu.write_register(0xFF30, 0xF0).unwrap();
    apu.write_register(0xFF1A, 0x80).unwrap(); // CH3 DAC on
    apu.write_register(0xFF1C, 0x20).unwrap(); // 100% volume
    apu.write_register(0xFF1E, 0x87).unwrap();
    assert_eq!(apu.active_channel_mask() & 0x04, 0x04);

    // CH4 7-bit LFSR seeded 0x7FFF (never 0)
    apu.write_register(0xFF21, 0xF0).unwrap();
    apu.write_register(0xFF22, 0x08).unwrap(); // divisor 8, shift 0, 7-bit width
    apu.write_register(0xFF23, 0x80).unwrap();
    assert_eq!(apu.active_channel_mask() & 0x08, 0x08);
    assert_eq!(apu.ch4_lfsr(), 0x7FFF);
    apu.step_cycles(64).unwrap();
    assert_ne!(apu.ch4_lfsr(), 0);
    assert_ne!(apu.ch4_lfsr(), 0x7FFF);
}

#[test]
fn test_timer_div_reset_falling_edge_quirk_and_irq() {
    let mut timer = GameBoyTimer::new();

    // TAC = 0x05 (enabled, clock select 1 = 262,144 Hz = 16 T-cycles, bit 3)
    timer.write_register(REG_TMA, 0xAA).unwrap();
    timer.write_register(REG_TIMA, 0xFE).unwrap();
    timer.write_register(REG_TAC, 0x05).unwrap();

    // Step 16 cycles -> 1 tick -> TIMA = 0xFF, no IRQ yet
    assert!(!timer.step_cycles(16).unwrap());
    assert_eq!(timer.read_register(REG_TIMA).unwrap(), 0xFF);

    // Step 8 cycles -> sys_counter = 24 (bit 3 is 1!). Write $FF04 (DIV reset) ->
    // falling edge immediately increments TIMA 0xFF -> 0x00, reloads TMA (0xAA), sets Timer IRQ!
    assert!(!timer.step_cycles(8).unwrap());
    assert_eq!(timer.sys_counter() & 0x08, 0x08);
    timer.write_register(REG_DIV, 0x42).unwrap();
    assert_eq!(timer.sys_counter(), 0);
    assert_eq!(timer.read_register(REG_TIMA).unwrap(), 0xAA);
    assert!(timer.take_timer_irq());
    assert!(!timer.take_timer_irq());

    // DIV increments every 256 T-cycles
    timer.hard_reset();
    timer.step_cycles(512).unwrap();
    assert_eq!(timer.read_register(REG_DIV).unwrap(), 2);
}

#[test]
fn test_cartridge_mbc1_mbc2_mbc3_rtc_and_mbc5() {
    // 1. MBC1 (1 MiB = 64 banks, rom_code 0x05; 32 KiB RAM = ram_code 0x03)
    let rom1 = build_test_rom(0x03, 0x05, 0x03);
    let hdr1 = parse_cartridge_header(&rom1).unwrap();
    assert_eq!(hdr1.mbc_kind, MbcKind::Mbc1);
    assert_eq!(hdr1.rom_banks, 64);
    assert_eq!(hdr1.ram_bytes, 32_768);
    let mut mbc1 = GameBoyCartridge::from_rom(&rom1).unwrap();
    // Bank 0 -> 1 quirk
    mbc1.write_rom_control(0x2000, 0x00).unwrap();
    assert_eq!(mbc1.read_rom(0x4000).unwrap(), 1);
    // Writing 0x20 sets high=1 (0x01 << 5) and low 0 -> 1 => bank 0x21 (33)!
    mbc1.write_rom_control(0x4000, 0x01).unwrap();
    mbc1.write_rom_control(0x2000, 0x00).unwrap();
    assert_eq!(mbc1.read_rom(0x4000).unwrap(), 0x21);
    // Simple vs Advanced mode for $0000..=$3FFF and RAM banking
    assert_eq!(mbc1.read_rom(0x0000).unwrap(), 0);
    mbc1.write_rom_control(0x6000, 0x01).unwrap();
    assert_eq!(mbc1.read_rom(0x0000).unwrap(), 0x20);
    mbc1.write_rom_control(0x0000, 0x0A).unwrap();
    mbc1.write_ram(0xA000, 0x55).unwrap();
    assert_eq!(mbc1.read_ram(0xA000).unwrap(), 0x55);
    mbc1.write_rom_control(0x4000, 0x02).unwrap();
    assert_eq!(mbc1.read_ram(0xA000).unwrap(), 0x00);

    // 2. MBC2 (256 KiB = 16 banks, rom_code 0x03, ram_code 0x00 -> built-in 512x4-bit RAM)
    let rom2 = build_test_rom(0x06, 0x03, 0x00);
    let mut mbc2 = GameBoyCartridge::from_rom(&rom2).unwrap();
    // addr & 0x0100 == 0 enables RAM; addr & 0x0100 != 0 selects ROM bank
    mbc2.write_rom_control(0x0000, 0x0A).unwrap();
    mbc2.write_rom_control(0x0100, 0x05).unwrap();
    assert_eq!(mbc2.read_rom(0x4000).unwrap(), 5);
    mbc2.write_ram(0xA005, 0xAB).unwrap();
    // 4-bit storage + 512-byte mirror ($A205 == $A005) with upper nibble 0xF0
    assert_eq!(mbc2.read_ram(0xA005).unwrap(), 0xFB);
    assert_eq!(mbc2.read_ram(0xA205).unwrap(), 0xFB);

    // 3. MBC3 + Caller-clocked RTC (2 MiB, 32 KiB RAM)
    let rom3 = build_test_rom(0x10, 0x06, 0x03);
    let mut mbc3 = GameBoyCartridge::from_rom(&rom3).unwrap();
    mbc3.write_rom_control(0x0000, 0x0A).unwrap();
    // Advance live RTC by 512 days + 3661 seconds -> sets day_carry (bit 7 of DH) and wraps day to 0!
    mbc3.rtc_advance_seconds(512 * 86_400 + 3_661);
    // Before latching, latched registers still read 0
    mbc3.write_rom_control(0x4000, 0x08).unwrap();
    assert_eq!(mbc3.read_ram(0xA000).unwrap(), 0);
    // Latch via $00 -> $01
    mbc3.write_rom_control(0x6000, 0x00).unwrap();
    mbc3.write_rom_control(0x6000, 0x01).unwrap();
    assert_eq!(mbc3.read_ram(0xA000).unwrap(), 1); // S = 1
    mbc3.write_rom_control(0x4000, 0x09).unwrap();
    assert_eq!(mbc3.read_ram(0xA000).unwrap(), 1); // M = 1
    mbc3.write_rom_control(0x4000, 0x0A).unwrap();
    assert_eq!(mbc3.read_ram(0xA000).unwrap(), 1); // H = 1
    mbc3.write_rom_control(0x4000, 0x0C).unwrap();
    assert_eq!(mbc3.read_ram(0xA000).unwrap() & 0x80, 0x80); // DH carry set!

    // 4. MBC5 (8 MiB = 512 banks, rom_code 0x08; 128 KiB RAM = ram_code 0x04)
    let rom5 = build_test_rom(0x1B, 0x08, 0x04);
    let mut mbc5 = GameBoyCartridge::from_rom(&rom5).unwrap();
    // Bank 0 IS valid at $4000..=$7FFF!
    mbc5.write_rom_control(0x2000, 0x00).unwrap();
    mbc5.write_rom_control(0x3000, 0x00).unwrap();
    assert_eq!(mbc5.read_rom(0x4000).unwrap(), 0);
    // 9-bit bank 0x12C (300)
    mbc5.write_rom_control(0x2000, 0x2C).unwrap();
    mbc5.write_rom_control(0x3000, 0x01).unwrap();
    assert_eq!(mbc5.read_rom(0x4000).unwrap(), 0x2C);
    assert_eq!(mbc5.read_rom(0x4001).unwrap(), 0x01);
    // 4-bit RAM bank 15
    mbc5.write_rom_control(0x0000, 0x0A).unwrap();
    mbc5.write_rom_control(0x4000, 0x0F).unwrap();
    mbc5.write_ram(0xA000, 0x7E).unwrap();
    assert_eq!(mbc5.read_ram(0xA000).unwrap(), 0x7E);
}

#[test]
fn test_integrated_console_bus_oam_dma_and_z80_timer_vblank_stat_irqs() {
    let mut rom = build_test_rom(0x00, 0x00, 0x00);
    // Place sprite payload in cartridge ROM $0200..$02A0 for OAM DMA test
    for i in 0..160u8 {
        rom[0x0200 + usize::from(i)] = i.wrapping_add(0x10);
    }
    let cart = GameBoyCartridge::from_rom(&rom).unwrap();
    let mut bus = GameBoyConsoleBus::new(cart, 44_100).unwrap();
    let mut cpu = Z80Simulator::new(65_536);
    cpu.regs.sp = 0xFFFE;

    // WRAM <-> Echo RAM & HRAM
    bridge_console_write(&mut bus, &mut cpu, 0xC123, 0xA7).unwrap();
    assert_eq!(bridge_console_read(&bus, 0xE123), 0xA7);
    bridge_console_write(&mut bus, &mut cpu, 0xFF90, 0x5C).unwrap();
    assert_eq!(bridge_console_read(&bus, 0xFF90), 0x5C);

    // $FF46 OAM DMA directly from cartridge ROM $0200 into PPU OAM
    bridge_console_write(&mut bus, &mut cpu, 0xFF46, 0x02).unwrap();
    assert_eq!(bus.ppu.ppu_read_oam_direct(0).unwrap(), 0x10);
    assert_eq!(bus.ppu.ppu_read_oam_direct(159).unwrap(), 0xAF);

    // Program Z80: EI; HALT at $0100; enable Timer IRQ (bit 2) in IE ($FFFF = 0x04)
    cpu.mem.write_byte(0x0100, EI);
    cpu.mem.write_byte(0x0101, HALT);
    cpu.pc = 0x0100;
    cpu.mem.write_byte(usize::from(REG_IE), 0x04);

    bridge_console_step_instruction(&mut bus, &mut cpu, 4).unwrap();
    bridge_console_step_instruction(&mut bus, &mut cpu, 4).unwrap();
    assert!(cpu.halted);

    // Configure Timer to overflow after 16 cycles -> dispatches Timer vector ($0050)!
    bridge_console_write(&mut bus, &mut cpu, REG_TMA, 0x80).unwrap();
    bridge_console_write(&mut bus, &mut cpu, REG_TIMA, 0xFF).unwrap();
    bridge_console_write(&mut bus, &mut cpu, REG_TAC, 0x05).unwrap();
    bus.step_cycles(16).unwrap();
    bridge_sync_console_to_cpu(&mut bus, &mut cpu);
    let irq = bridge_dispatch_console_interrupt(&mut bus, &mut cpu);
    assert_eq!(irq, Some(ConsoleInterrupt::Timer));
    assert_eq!(cpu.pc, VECTOR_TIMER);
    assert!(!cpu.halted);

    // Also verify VBlank ($0040) and STAT ($0048) vectors
    cpu.iff1 = true;
    cpu.pc = 0x0300;
    cpu.mem.write_byte(usize::from(REG_IE), 0x03);
    cpu.mem.write_byte(usize::from(REG_IF), 0x01);
    bridge_sync_console_to_cpu(&mut bus, &mut cpu);
    assert_eq!(
        bridge_dispatch_console_interrupt(&mut bus, &mut cpu),
        Some(ConsoleInterrupt::VBlank)
    );
    assert_eq!(cpu.pc, VECTOR_VBLANK);

    cpu.iff1 = true;
    cpu.pc = 0x0400;
    cpu.mem.write_byte(usize::from(REG_IF), 0x02);
    bridge_sync_console_to_cpu(&mut bus, &mut cpu);
    assert_eq!(
        bridge_dispatch_console_interrupt(&mut bus, &mut cpu),
        Some(ConsoleInterrupt::Stat)
    );
    assert_eq!(cpu.pc, VECTOR_STAT);
}
