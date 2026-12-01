//! # Conformance & Hardware Accuracy Suite for `sim-nes-apu-mappers` (`GAME27b`)
//!
//! Verifies:
//! - Ricoh 2A03 Pulse 1 & 2 (4 duty cycles, 11-bit timer, length, envelope,
//!   sweep Pulse 1 one's-complement vs Pulse 2 two's-complement negate quirk,
//!   muting when period `< 8` or target `> 0x7FF`).
//! - Triangle (32-step sequence, 7-bit linear counter reload/control, length).
//! - Noise (15-bit LFSR seeded `1`, mode bit-1 32,767-step vs mode bit-6
//!   93-step metallic loop, 16-entry NTSC period table).
//! - DMC (`$4010`–`$4013`, 7-bit DAC clamped `±2`, `$C000 + A*64`, `$FFFF -> $8000`
//!   wrap, loop & IRQ flags, bounded `DmcMemoryReader` returning DMA stall cycles).
//! - `$4015` status & `$4017` 4-step (60 Hz + Frame IRQ) / 5-step (48 Hz,
//!   immediate quarter+half clock, no IRQ).
//! - Non-linear pulse + TND mixer (`mix_2a03_nonlinear`), zero-guarded, finite,
//!   deterministic downsampling (`8_000..=192_000` Hz), `pcm-audio` export, and
//!   `audio-mixer-realtime` ring buffer & mixing.
//! - Hardened iNES loader (16K/32K NROM, 512B trainer, MMC1, MMC3, CHR-RAM).
//! - Mappers `NROM` (0), `MMC1` (1), and `MMC3` (4) with PPU A12 rising-edge
//!   scanline IRQ wired to `Ppu2C02` + `ChrBus`.
//! - `NesConsoleBus` (`size_of <= 8 KiB`, 2 KiB RAM mirrors, `$4014` OAM DMA,
//!   controllers, 6502 NMI + APU/MMC3 IRQ + DMC DMA execution).

#![forbid(unsafe_code)]

use audio_mixer_realtime::{PcmRingBuffer, RealtimeMixerState, UNITY_GAIN_Q16};
use mos6502_simulator::opcodes::BRK_OPCODE;
use sim_nes_apu_mappers::{
    advance_dmc_address, build_ines_rom, compute_dmc_sample_addr, export_apu_to_pcm_audio,
    mix_2a03_nonlinear, mix_apu_with_realtime_mixer, parse_ines_rom,
    push_apu_samples_to_ring_buffer, step_frame_counter_mode, validate_apu_step_budget,
    validate_ines_header_counts, validate_sample_rate, Apu2A03, Cartridge, ClosureDmcReader,
    MapperKind, NesConsoleBus, NullDmcReader, PulseChannel, SliceDmcReader, DMC_RATE_TABLE,
    INES_TRAINER_SIZE, LENGTH_TABLE, MAX_APU_STEP_CYCLES, MAX_SAMPLE_RATE_HZ, MIN_SAMPLE_RATE_HZ,
    NOISE_PERIOD_TABLE, NTSC_CPU_CLOCK_HZ, PULSE_DUTY_TABLE, TRIANGLE_SEQUENCE,
};
use sim_nes_ppu::{ChrBus, MirroringMode, Ppu2C02};

#[test]
fn pulse_sweep_negate_quirk_muting_duties_and_envelope() {
    // Authentic Pulse 1 (one's-complement) vs Pulse 2 (two's-complement) negate quirk.
    let mut p1 = PulseChannel::new(true);
    p1.timer_period = 100;
    p1.sweep_negate = true;
    p1.sweep_shift = 1; // delta = 50
    assert_eq!(p1.sweep_target_period(), 49);

    let mut p2 = PulseChannel::new(false);
    p2.timer_period = 100;
    p2.sweep_negate = true;
    p2.sweep_shift = 1;
    assert_eq!(p2.sweep_target_period(), 50);

    // Muting when period < 8 or target > 0x7FF.
    p1.enabled = true;
    p1.length_counter = 10;
    p1.constant_volume = true;
    p1.volume_or_period = 12;
    p1.duty = 2;
    p1.duty_pos = 1; // duty bit = 1
    p1.timer_period = 7;
    assert!(p1.is_sweep_muted());
    assert_eq!(p1.output(), 0);

    p1.timer_period = 0x700;
    p1.sweep_negate = false;
    p1.sweep_shift = 2; // 0x700 + 0x1C0 = 0x8C0 > 0x7FF -> muted!
    assert!(p1.is_sweep_muted());
    assert_eq!(p1.output(), 0);

    // Duty cycle waveform verification on live APU.
    for (duty_idx, pattern) in PULSE_DUTY_TABLE.iter().enumerate() {
        let mut apu = Apu2A03::new_apu(44_100).unwrap();
        let mut reader = NullDmcReader;
        apu.apu_mmio_write(0x4015, 0x01);
        apu.apu_mmio_write(0x4000, ((duty_idx as u8) << 6) | 0x3F); // halt + const vol 15
        apu.apu_mmio_write(0x4002, 10); // period = 10 >= 8
        apu.apu_mmio_write(0x4003, 0x08); // reload length, duty_pos = 0
        for expected in pattern {
            assert_eq!(apu.pulse1().output(), expected * 15);
            apu.apu_step_cycles(22, &mut reader).unwrap(); // 11 APU cycles -> 1 duty step
        }
    }

    // Envelope decay under 4-step frame counter.
    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    let mut reader = NullDmcReader;
    apu.apu_mmio_write(0x4015, 0x01);
    apu.apu_mmio_write(0x4000, 0x80); // 50% duty, envelope mode, period = 0
    apu.apu_mmio_write(0x4002, 20);
    apu.apu_mmio_write(0x4003, 0x08);
    apu.apu_step_cycles(4_000, &mut reader).unwrap(); // quarter-frame 1: env_start -> decay = 15
    assert_eq!(apu.pulse1().env_decay, 15);
    apu.apu_step_cycles(4_000, &mut reader).unwrap(); // quarter-frame 2: decay = 14
    assert_eq!(apu.pulse1().env_decay, 14);
}

#[test]
fn triangle_32_step_and_linear_counter_control() {
    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    let mut reader = NullDmcReader;

    apu.apu_mmio_write(0x4015, 0x04);
    apu.apu_mmio_write(0x4008, 0x83); // control=1 (halt length & keep reload), linear=3
    apu.apu_mmio_write(0x400A, 0x04); // period = 4 (5 CPU cycles per step)
    apu.apu_mmio_write(0x400B, 0x08); // length load + linear_reload_flag = true

    // Clock one quarter frame via $4017 5-step immediate tick to load linear_counter = 3.
    apu.apu_mmio_write(0x4017, 0x80);
    assert_eq!(apu.triangle().linear_counter, 3);

    // Step through 32 triangle waveform steps (5 CPU cycles per step).
    for expected in TRIANGLE_SEQUENCE {
        assert_eq!(apu.triangle().output(), expected);
        apu.apu_step_cycles(5, &mut reader).unwrap();
    }

    // Clear control flag -> linear counter decrements to 0 and mutes triangle.
    apu.apu_mmio_write(0x4008, 0x03);
    apu.apu_mmio_write(0x400B, 0x08);
    apu.apu_step_cycles(4_000, &mut reader).unwrap(); // loads 3, clears reload flag
    assert_eq!(apu.triangle().linear_counter, 3);
    apu.apu_step_cycles(16_000, &mut reader).unwrap(); // 3 more quarter-frames (7457, 11186, 18641 in 5-step mode) -> 0
    assert_eq!(apu.triangle().linear_counter, 0);
    assert_eq!(apu.triangle().output(), 0);
}

#[test]
fn noise_lfsr_seeded_1_and_short_vs_long_modes() {
    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    let mut reader = NullDmcReader;
    assert_eq!(apu.noise().lfsr, 1);

    // Mode 1 (short 93-step metallic loop, bit 6 tap).
    apu.apu_mmio_write(0x4015, 0x08);
    apu.apu_mmio_write(0x400C, 0x3F);
    apu.apu_mmio_write(0x400E, 0x80); // mode=1, period[0] = 4 CPU cycles
    apu.apu_mmio_write(0x400F, 0x08);

    // Every APU cycle = 2 CPU cycles; timer_value starts at 4 -> 5 APU cycles (10 CPU cycles) per shift.
    let initial_lfsr = apu.noise().lfsr;
    assert_eq!(initial_lfsr, 1);
    for step in 1..=93usize {
        apu.apu_step_cycles(10, &mut reader).unwrap();
        assert_ne!(apu.noise().lfsr, 0);
        if step < 93 {
            assert_ne!(apu.noise().lfsr, initial_lfsr);
        }
    }
    assert_eq!(apu.noise().lfsr, initial_lfsr);

    // Mode 0 (long 32,767-step sequence, bit 1 tap): does NOT repeat at step 93.
    apu.apu_hard_reset();
    apu.apu_mmio_write(0x4015, 0x08);
    apu.apu_mmio_write(0x400E, 0x00); // mode=0, period[0] = 4
    apu.apu_mmio_write(0x400F, 0x08);
    for _ in 0..93 {
        apu.apu_step_cycles(10, &mut reader).unwrap();
        assert_ne!(apu.noise().lfsr, 0);
    }
    assert_ne!(apu.noise().lfsr, 1);
    assert_eq!(NOISE_PERIOD_TABLE[15], 4068);
}

#[test]
fn dmc_dac_clamping_wrap_ffff_to_8000_loop_and_irq() {
    assert_eq!(compute_dmc_sample_addr(0xFF), 0xFFC0);
    assert_eq!(advance_dmc_address(0xFFFF), Ok(0x8000));
    assert_eq!(advance_dmc_address(0xFFFE), Ok(0xFFFF));

    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    // Program DMC starting at $FFC0 ($4012 = 0xFF) with length 81 bytes ($4013 = 5 -> 5*16+1 = 81).
    // Fetching 81 bytes crosses $FFFF -> $8000 wrap!
    let mut visited_addrs = Vec::new();
    let mut reader = ClosureDmcReader(|addr| {
        visited_addrs.push(addr);
        0xFF // all 1 bits -> increments DAC by +2 up to 127
    });

    apu.apu_mmio_write(0x4010, 0x8F); // IRQ enabled, no loop, fastest rate (54 CPU cycles/bit)
    apu.apu_mmio_write(0x4011, 120); // initial DAC = 120
    apu.apu_mmio_write(0x4012, 0xFF); // $FFC0
    apu.apu_mmio_write(0x4013, 0x05); // 81 bytes -> 64 bytes to $FFFF + 17 bytes starting at $8000
    apu.apu_mmio_write(0x4015, 0x10); // start DMC

    let rep = apu.apu_step_cycles(40_000, &mut reader).unwrap();
    assert!(visited_addrs.contains(&0xFFFF));
    assert!(visited_addrs.contains(&0x8000));
    assert_eq!(visited_addrs.len(), 81);
    assert_eq!(rep.dmc_dma_stall_cycles, 81 * 4);
    assert!(apu.dmc_irq());
    // DAC clamped safely at 126 (started 120 + 2*n <= 127, never exceeds 127).
    assert!(apu.dmc().output() <= 127);

    // $4015 write clears DMC IRQ; $4015 read does NOT clear DMC IRQ.
    assert_eq!(apu.apu_mmio_read(0x4015) & 0x80, 0x80);
    assert!(apu.dmc_irq());
    apu.apu_mmio_write(0x4015, 0x00);
    assert!(!apu.dmc_irq());

    // Loop mode restarts without firing IRQ.
    let slice_data = [0x00u8; 64]; // all 0 bits -> decrements DAC down to >= 0
    let mut sreader = SliceDmcReader::new(&slice_data, 0xC000);
    apu.apu_mmio_write(0x4010, 0xCF); // IRQ enable + loop
    apu.apu_mmio_write(0x4011, 0x04);
    apu.apu_mmio_write(0x4012, 0x00); // $C000
    apu.apu_mmio_write(0x4013, 0x00); // 1 byte
    apu.apu_mmio_write(0x4015, 0x10);
    apu.apu_step_cycles(5_000, &mut sreader).unwrap();
    assert!(!apu.dmc_irq());
    assert!(apu.dmc().bytes_remaining > 0);
    assert_eq!(DMC_RATE_TABLE[15], 54);
}

#[test]
fn frame_counter_4step_irq_and_5step_no_irq() {
    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    let mut reader = NullDmcReader;

    // 4-step mode with IRQ enabled ($4017 = 0x00) raises frame_irq at cycle 14,915.
    apu.apu_mmio_write(0x4017, 0x00);
    apu.apu_step_cycles(14_914, &mut reader).unwrap();
    assert!(!apu.frame_irq());
    apu.apu_step_cycles(1, &mut reader).unwrap();
    assert!(apu.frame_irq());
    assert!(apu.apu_irq_pending());
    // Reading $4015 reports bit 6 and clears frame_irq.
    let status = apu.apu_mmio_read(0x4015);
    assert_ne!(status & 0x40, 0);
    assert!(!apu.frame_irq());

    // 5-step mode ($4017 = 0x80) clocks quarter+half immediately and never raises IRQ.
    apu.apu_mmio_write(0x4015, 0x01);
    apu.apu_mmio_write(0x4003, 0x08); // LENGTH_TABLE[1] = 254
    assert_eq!(apu.pulse1().length_counter, LENGTH_TABLE[1]);
    apu.apu_mmio_write(0x4017, 0x80); // immediate half-frame decrements length 254 -> 253
    assert_eq!(apu.pulse1().length_counter, 253);
    apu.apu_step_cycles(40_000, &mut reader).unwrap();
    assert!(!apu.frame_irq());
}

#[test]
fn nonlinear_mixer_downsampling_and_pcm_audio_bridge() {
    assert_eq!(mix_2a03_nonlinear(0, 0, 0, 0, 0), 0.0);
    let full = mix_2a03_nonlinear(15, 15, 15, 15, 127);
    assert!(full.is_finite() && full > 0.5 && full <= 1.0);

    // Deterministic downsampling across boundary sample rates (8 kHz and 192 kHz).
    for rate in [MIN_SAMPLE_RATE_HZ, 44_100, 48_000, MAX_SAMPLE_RATE_HZ] {
        let mut apu = Apu2A03::new_apu(rate).unwrap();
        let mut reader = NullDmcReader;
        apu.apu_mmio_write(0x4015, 0x0F);
        apu.apu_mmio_write(0x4000, 0xBF);
        apu.apu_mmio_write(0x4002, 0x60);
        apu.apu_mmio_write(0x4003, 0x08);

        let mut i16_buf = vec![0i16; 40_000];
        let rep = apu
            .apu_render_i16(NTSC_CPU_CLOCK_HZ / 10, &mut reader, &mut i16_buf)
            .unwrap();
        let expected_samples = (rate / 10) as usize;
        assert!((rep.samples_written as isize - expected_samples as isize).abs() <= 1);
        assert!(i16_buf[..rep.samples_written].iter().any(|&s| s != 0));

        let pcm = export_apu_to_pcm_audio(&i16_buf[..rep.samples_written], rate).unwrap();
        assert_eq!(pcm.sample_count(), rep.samples_written);

        // Realtime mixer & ring buffer integration
        let mut ring = PcmRingBuffer::<32_768>::empty();
        let pushed = push_apu_samples_to_ring_buffer(&i16_buf[..128], &mut ring).unwrap();
        assert_eq!(pushed, 128);

        let mut mixer = RealtimeMixerState::new(rate).unwrap();
        mixer.allocate_voice(1, 0, UNITY_GAIN_Q16, false).unwrap();
        let mut mixed = [0i16; 128];
        let sources: [&[i16]; 1] = [&i16_buf[..128]];
        let n = mix_apu_with_realtime_mixer(&mut mixer, &sources, &mut mixed).unwrap();
        assert_eq!(n, 128);
    }
}

#[test]
fn ines_loader_nrom_mmc1_and_mmc3_banking_plus_a12_irq() {
    // 1. NROM (16 KiB mirrored + 512B trainer + CHR-RAM)
    let mut prg16 = vec![0u8; 16 * 1024];
    prg16[0x3FFC] = 0x00;
    prg16[0x3FFD] = 0x80;
    let rom_nrom = build_ines_rom(0, MirroringMode::Vertical, true, &prg16, &[]).unwrap();
    let parsed = parse_ines_rom(&rom_nrom).unwrap();
    assert_eq!(parsed.header.mapper_id, 0);
    assert!(parsed.trainer.is_some());
    assert_eq!(parsed.trainer.as_ref().unwrap().len(), INES_TRAINER_SIZE);
    let mut cart0 = Cartridge::from_ines_rom(parsed).unwrap();
    assert!(cart0.uses_chr_ram());
    assert_eq!(cart0.cpu_read(0xFFFC), 0x00);
    assert_eq!(cart0.cpu_read(0xFFFD), 0x80);
    cart0.chr_write(0x0010, 0x42);
    assert_eq!(cart0.chr_read(0x0010), 0x42);

    // 2. MMC1 (Mapper 1): 4x16 KiB PRG, 4x8 KiB CHR, 5-bit shift register & bit-7 reset
    let mut prg64 = vec![0u8; 64 * 1024];
    for bank in 0..4usize {
        prg64[bank * 16_384] = (bank as u8) + 0xA0;
    }
    let mut chr32 = vec![0u8; 32 * 1024];
    for bank_4k in 0..8usize {
        chr32[bank_4k * 4_096] = (bank_4k as u8) + 0x10;
    }
    let rom_mmc1 = build_ines_rom(1, MirroringMode::Horizontal, false, &prg64, &chr32).unwrap();
    let mut cart1 = Cartridge::from_ines_bytes(&rom_mmc1).unwrap();
    assert_eq!(cart1.mapper_kind(), MapperKind::Mmc1);
    // Default PRG mode 3: $C000 fixed to last bank (bank 3 -> 0xA3)
    assert_eq!(cart1.cpu_read(0xC000), 0xA3);
    // Write control = 0x1E (4K CHR mode, PRG mode 3, Vertical mirroring = 2)
    for bit in 0..5u8 {
        cart1.cpu_write(0x8000, (0x1E >> bit) & 1);
    }
    assert_eq!(cart1.mirroring(), MirroringMode::Vertical);
    // Select PRG bank 2 at $8000
    for bit in 0..5u8 {
        cart1.cpu_write(0xE000, (0x02 >> bit) & 1);
    }
    assert_eq!(cart1.cpu_read(0x8000), 0xA2);
    // Select CHR bank 5 at $1000
    for bit in 0..5u8 {
        cart1.cpu_write(0xC000, (0x05 >> bit) & 1);
    }
    assert_eq!(cart1.chr_read(0x1000), 0x15);
    // Bit-7 reset restores PRG mode 3
    cart1.cpu_write(0x8000, 0x80);
    assert_eq!(cart1.cpu_read(0xC000), 0xA3);

    // 3. MMC3 (Mapper 4): PRG/CHR banking + PPU A12 rising-edge scanline IRQ wired to Ppu2C02!
    let mut prg_mmc3 = vec![0u8; 64 * 1024]; // 8 x 8 KiB banks
    for bank8 in 0..8usize {
        prg_mmc3[bank8 * 8_192] = (bank8 as u8) + 0xB0;
    }
    let mut chr_mmc3 = vec![0u8; 32 * 1024]; // 32 x 1 KiB banks
    for bank1 in 0..32usize {
        chr_mmc3[bank1 * 1_024] = (bank1 as u8) + 0x20;
    }
    let rom_mmc3 =
        build_ines_rom(4, MirroringMode::Horizontal, false, &prg_mmc3, &chr_mmc3).unwrap();
    let mut cart4 = Cartridge::from_ines_bytes(&rom_mmc3).unwrap();
    // Select R6 = 3 at $8000 (PRG mode 0)
    cart4.cpu_write(0x8000, 0x06);
    cart4.cpu_write(0x8001, 0x03);
    assert_eq!(cart4.cpu_read(0x8000), 0xB3);
    assert_eq!(cart4.cpu_read(0xE000), 0xB7); // fixed last 8 KiB bank
                                              // Enable PRG mode 1 ($8000 bit 6): $C000 becomes R6, $8000 becomes second-last (6)
    cart4.cpu_write(0x8000, 0x46);
    cart4.cpu_write(0x8001, 0x04);
    assert_eq!(cart4.cpu_read(0x8000), 0xB6);
    assert_eq!(cart4.cpu_read(0xC000), 0xB4);
    // Wire Cartridge directly into Ppu2C02 rendering and observe real A12 scanline IRQ!
    let mut ppu = Box::new(Ppu2C02::new_ppu(cart4.mirroring()));
    ppu.ppu_mmio_write(0x2000, 0x08, &mut cart4); // BG at $0000, Sprites at $1000 (A12 rises at dot 260!)
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut cart4); // enable BG + Sprites
    cart4.cpu_write(0xC000, 3); // latch = 3 scanlines
    cart4.cpu_write(0xC001, 0); // reload
    cart4.cpu_write(0xE001, 1); // enable IRQ
    ppu.ppu_step_dots(12 * 341, &mut cart4).unwrap();
    assert!(cart4.filtered_a12_edges() >= 4);
    assert!(cart4.irq_pending());
    cart4.cpu_write(0xE000, 0); // acknowledge/disable IRQ
    assert!(!cart4.irq_pending());
}

#[test]
fn nes_console_bus_size_and_6502_nmi_irq_oam_dma_integration() {
    // Verify compact stack footprint (<= 8 KiB)
    assert!(std::mem::size_of::<NesConsoleBus>() <= 8192);
    assert_eq!(validate_apu_step_budget(MAX_APU_STEP_CYCLES), Ok(true));
    assert_eq!(validate_sample_rate(44_100), Ok(true));
    assert_eq!(validate_ines_header_counts(2, 1, 4), Ok(true));
    assert_eq!(step_frame_counter_mode(4, true), Ok(0));

    // Build an MMC3 iNES ROM with an NMI handler at $8100 and IRQ handler at $8200.
    // Main loop at $8000 enables PPU VBlank NMI ($2000=$80), triggers OAM DMA ($4014=$02),
    // enables MMC3 IRQ after 2 A12 edges, and halts in IRQ handler after NMI ran!
    let mut prg = vec![0xEAu8; 32 * 1024]; // 4 x 8 KiB banks, mapped at $8000..$FFFF
                                           // Reset vector $FFFC/$FFFD -> $8000
    prg[0x7FFC] = 0x00;
    prg[0x7FFD] = 0x80;
    // NMI vector $FFFA/$FFFB -> $8100
    prg[0x7FFA] = 0x00;
    prg[0x7FFB] = 0x81;
    // IRQ vector $FFFE/$FFFF -> $8200
    prg[0x7FFE] = 0x00;
    prg[0x7FFF] = 0x82;

    // Main program at $8000 (offset 0x0000):
    //   LDA #$5A; STA $0200       (put sprite byte in RAM page 2)
    //   LDA #$02; STA $4014       (OAM DMA from page $0200)
    //   LDA #$80; STA $2000       (enable PPU NMI)
    //   CLI                       (allow 6502 IRQs)
    //   LDA #$01; STA $C000       (MMC3 IRQ latch = 1)
    //   STA $C001                 (MMC3 IRQ reload)
    //   STA $E001                 (MMC3 IRQ enable)
    //   loop: JMP $801B
    let main_code: [u8; 30] = [
        0xA9, 0x5A, 0x8D, 0x00, 0x02, // LDA #$5A; STA $0200
        0xA9, 0x02, 0x8D, 0x14, 0x40, // LDA #$02; STA $4014
        0xA9, 0x80, 0x8D, 0x00, 0x20, // LDA #$80; STA $2000
        0x58, // CLI
        0xA9, 0x01, 0x8D, 0x00, 0xC0, // LDA #$01; STA $C000
        0x8D, 0x01, 0xC0, // STA $C001
        0x8D, 0x01, 0xE0, // STA $E001
        0x4C, 0x1B, 0x80, // JMP $801B
    ];
    prg[0x0000..main_code.len()].copy_from_slice(&main_code);

    // NMI handler at $8100 (offset 0x0100): LDX #$77; RTI
    prg[0x0100..0x0103].copy_from_slice(&[0xA2, 0x77, 0x40]);

    // IRQ handler at $8200 (offset 0x0200): STA $E000 (ack MMC3 IRQ); LDY #$99; BRK
    prg[0x0200..0x0206].copy_from_slice(&[0x8D, 0x00, 0xE0, 0xA0, 0x99, BRK_OPCODE]);

    let chr = vec![0u8; 16 * 1024];
    let rom = build_ines_rom(4, MirroringMode::Horizontal, false, &prg, &chr).unwrap();
    let cart = Cartridge::from_ines_bytes(&rom).unwrap();
    let mut console = NesConsoleBus::new(cart, 44_100).unwrap();

    // Verify 2 KiB CPU RAM mirroring ($0042 == $0842 == $1042 == $1842)
    console.bus_cpu_write(0x0042, 0xC3);
    assert_eq!(console.bus_cpu_read(0x0842), 0xC3);
    assert_eq!(console.bus_cpu_read(0x1842), 0xC3);

    // Execute main setup instructions (11 instructions through STA $E001),
    // trigger A12 IRQ, and verify IRQ handler runs and halts.
    console.bus_run_instructions(11).unwrap();
    assert_eq!(console.ppu.ppu_read_oam(0), 0x5A);
    console.cartridge.on_a12_rising_edge(100);
    console.cartridge.on_a12_rising_edge(200);
    assert!(console.bus_irq_pending());
    let ran = console.bus_run_instructions(10).unwrap();
    assert!(ran < 10);
    assert!(console.cpu.halted);
    assert_eq!(console.cpu.y, 0x99);
}
