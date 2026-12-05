//! # Hostile-Input & Deterministic Fuzz Test Suite for `sim-nes-apu-mappers`
//!
//! Covers:
//! - Invalid sample rates (`0`, `7999`, `192001`, `u32::MAX`), over-budget CPU
//!   cycle steps (`MAX_APU_STEP_CYCLES + 1`, `u32::MAX`, `usize::MAX`), and
//!   undersized PCM output slices with byte-for-byte state preservation on `Err`.
//! - Non-finite audio sample rejection (`NaN`, `±Inf`) in `quantize_f32_to_i16`
//!   and finite clamping in `mix_2a03_nonlinear`.
//! - Hostile iNES headers: truncated headers, invalid magic, zero PRG banks,
//!   oversized PRG (`> 512 KiB`) / CHR (`> 256 KiB`) / PRG-RAM (`> 32 KiB`),
//!   arithmetic overflow fields, truncated ROM payloads, and unsupported mappers.
//! - MMC1 reset-flood & shift-register abuse (never OOB).
//! - MMC3 A12 rapid-edge storm (filter enforcement + bounded IRQ behavior).
//! - DMC `$FFFF -> $8000` wrap with hostile lengths and empty slice readers.
//! - Seeded 2,000-case deterministic hostile fuzz campaign (0 panics, atomic
//!   state preservation on `Err`).

#![forbid(unsafe_code)]

use sim_nes_apu_mappers::{
    build_ines_rom, mix_2a03_nonlinear, parse_ines_header, parse_ines_rom, quantize_f32_to_i16,
    Apu2A03, Cartridge, NesApuMapperError, NesConsoleBus, NullDmcReader, SliceDmcReader,
    INES_MAGIC, MAX_APU_STEP_CYCLES, MAX_CONSOLE_INSTRUCTIONS, MAX_SAMPLE_RATE_HZ,
    MIN_SAMPLE_RATE_HZ,
};
use sim_nes_ppu::{ChrBus, MirroringMode};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    fn next_u16(&mut self) -> u16 {
        (self.next_u64() >> 48) as u16
    }

    fn next_u8(&mut self) -> u8 {
        (self.next_u64() >> 56) as u8
    }
}

#[test]
fn hostile_sample_rates_budgets_and_atomic_buffers() {
    for bad_rate in [
        0u32,
        1,
        MIN_SAMPLE_RATE_HZ - 1,
        MAX_SAMPLE_RATE_HZ + 1,
        u32::MAX,
    ] {
        assert_eq!(
            Apu2A03::new_apu(bad_rate),
            Err(NesApuMapperError::InvalidSampleRate {
                rate_hz: bad_rate,
                min_hz: MIN_SAMPLE_RATE_HZ,
                max_hz: MAX_SAMPLE_RATE_HZ,
            })
        );
    }

    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    let mut reader = NullDmcReader;
    apu.apu_mmio_write(0x4015, 0x0F);
    apu.apu_mmio_write(0x4000, 0xBF);
    apu.apu_mmio_write(0x4002, 0x40);
    apu.apu_mmio_write(0x4003, 0x08);
    apu.apu_step_cycles(512, &mut reader).unwrap();

    let snapshot = apu.clone();
    assert_eq!(
        apu.set_sample_rate_hz(0),
        Err(NesApuMapperError::InvalidSampleRate {
            rate_hz: 0,
            min_hz: MIN_SAMPLE_RATE_HZ,
            max_hz: MAX_SAMPLE_RATE_HZ,
        })
    );
    assert_eq!(apu, snapshot);

    for bad_budget in [
        MAX_APU_STEP_CYCLES + 1,
        u32::MAX,
        u32::try_from(usize::MAX).unwrap_or(u32::MAX),
    ] {
        assert_eq!(
            apu.apu_step_cycles(bad_budget, &mut reader),
            Err(NesApuMapperError::StepBudgetExceeded {
                requested: bad_budget,
                max: MAX_APU_STEP_CYCLES,
            })
        );
        assert_eq!(apu, snapshot);
    }

    // Undersized output buffers preserve both APU state and buffer bytes atomically.
    let mut small_i16 = [0x1234i16; 3];
    assert!(matches!(
        apu.apu_render_i16(20_000, &mut reader, &mut small_i16),
        Err(NesApuMapperError::BufferTooSmall { .. })
    ));
    assert_eq!(apu, snapshot);
    assert!(small_i16.iter().all(|&x| x == 0x1234));

    let mut small_f32 = [9.5f32; 3];
    assert!(matches!(
        apu.apu_render_f32(20_000, &mut reader, &mut small_f32),
        Err(NesApuMapperError::BufferTooSmall { .. })
    ));
    assert_eq!(apu, snapshot);
    assert!(small_f32.iter().all(|&x| x == 9.5));

    // Checked MMIO bounds ($4000..=$4017)
    for bad_addr in [0x0000u16, 0x3FFF, 0x4018, 0xFFFF] {
        assert_eq!(
            apu.apu_mmio_read_checked(bad_addr),
            Err(NesApuMapperError::InvalidRegisterAddress { addr: bad_addr })
        );
        assert_eq!(
            apu.apu_mmio_write_checked(bad_addr, 0xFF),
            Err(NesApuMapperError::InvalidRegisterAddress { addr: bad_addr })
        );
    }
    assert_eq!(apu, snapshot);
}

#[test]
fn hostile_non_finite_samples_and_mixer_clamping() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        assert_eq!(
            quantize_f32_to_i16(bad),
            Err(NesApuMapperError::NonFiniteAudioSample)
        );
    }
    let clamped = mix_2a03_nonlinear(u8::MAX, u8::MAX, u8::MAX, u8::MAX, u8::MAX);
    assert!(clamped.is_finite() && clamped > 0.0 && clamped <= 1.0);
}

#[test]
fn hostile_ines_headers_and_truncated_roms() {
    // Empty & short slices
    assert!(matches!(
        parse_ines_header(&[]),
        Err(NesApuMapperError::TruncatedRom { .. })
    ));
    assert!(matches!(
        parse_ines_header(b"NES"),
        Err(NesApuMapperError::TruncatedRom { .. })
    ));

    // Invalid magic
    let bad_magic = [b'B', b'A', b'D', 0x1A, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(
        parse_ines_rom(&bad_magic),
        Err(NesApuMapperError::InvalidInesMagic)
    );

    // Zero PRG banks
    let zero_prg = [
        INES_MAGIC[0],
        INES_MAGIC[1],
        INES_MAGIC[2],
        INES_MAGIC[3],
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    assert_eq!(
        parse_ines_rom(&zero_prg),
        Err(NesApuMapperError::ZeroPrgRom)
    );

    // Oversized PRG-ROM (> 512 KiB: 33 * 16 KiB)
    let huge_prg = [b'N', b'E', b'S', 0x1A, 33, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert!(matches!(
        parse_ines_rom(&huge_prg),
        Err(NesApuMapperError::PrgRomTooLarge { .. })
    ));

    // Oversized CHR-ROM (> 256 KiB: 33 * 8 KiB)
    let huge_chr = [b'N', b'E', b'S', 0x1A, 2, 33, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    assert!(matches!(
        parse_ines_rom(&huge_chr),
        Err(NesApuMapperError::ChrRomTooLarge { .. })
    ));

    // Oversized PRG-RAM (> 32 KiB: 5 * 8 KiB)
    let huge_ram = [b'N', b'E', b'S', 0x1A, 1, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0];
    assert!(matches!(
        parse_ines_rom(&huge_ram),
        Err(NesApuMapperError::PrgRamTooLarge { .. })
    ));

    // Unsupported mapper (e.g. mapper 2 -> flags6 = 0x20)
    let bad_mapper = [
        b'N', b'E', b'S', 0x1A, 1, 0, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    assert_eq!(
        parse_ines_rom(&bad_mapper),
        Err(NesApuMapperError::UnsupportedMapper { mapper_id: 2 })
    );

    // Truncated ROM payload (trainer + PRG declared, only header present)
    let trunc_rom = [
        b'N', b'E', b'S', 0x1A, 2, 1, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    assert!(matches!(
        parse_ines_rom(&trunc_rom),
        Err(NesApuMapperError::TruncatedRom { .. })
    ));
}

#[test]
fn hostile_mmc1_reset_flood_mmc3_a12_storm_and_dmc_empty_reader() {
    // MMC1 reset flood and extreme register combinations never index OOB.
    let prg = vec![0xAAu8; 32 * 1024];
    let chr = vec![0x55u8; 8 * 1024];
    let rom1 = build_ines_rom(1, MirroringMode::Horizontal, false, &prg, &chr).unwrap();
    let mut cart1 = Cartridge::from_ines_bytes(&rom1).unwrap();
    for i in 0..500u16 {
        cart1.cpu_write(0x8000 | (i.wrapping_mul(0x2000) & 0x6000), 0x80 | (i as u8));
        cart1.cpu_write(0xE000, (i & 1) as u8);
        let _ = cart1.cpu_read(0x8000 | (i & 0x7FFF));
        let _ = cart1.chr_read(i & 0x1FFF);
    }

    // MMC3 A12 rapid-edge storm: edges closer than 9 PPU dots are filtered!
    let rom4 = build_ines_rom(4, MirroringMode::Vertical, false, &prg, &chr).unwrap();
    let mut cart4 = Cartridge::from_ines_bytes(&rom4).unwrap();
    cart4.cpu_write(0xC000, 10);
    cart4.cpu_write(0xC001, 0);
    cart4.cpu_write(0xE001, 1);
    for dot in 100..200u64 {
        // 1-dot spacing < 9-dot filter -> only first dot counts!
        cart4.on_a12_rising_edge(dot);
    }
    assert_eq!(cart4.filtered_a12_edges(), 1);
    assert!(!cart4.irq_pending());

    // Empty SliceDmcReader safely returns 0 without panic on DMC wrap.
    let mut empty_reader = SliceDmcReader::new(&[], 0x8000);
    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    apu.apu_mmio_write(0x4010, 0x0F);
    apu.apu_mmio_write(0x4012, 0xFF);
    apu.apu_mmio_write(0x4013, 0x10);
    apu.apu_mmio_write(0x4015, 0x10);
    apu.apu_step_cycles(10_000, &mut empty_reader).unwrap();

    // Console bus instruction cap guard
    let cart = Cartridge::from_ines_bytes(&rom4).unwrap();
    let mut bus = NesConsoleBus::new(cart, 44_100).unwrap();
    assert_eq!(
        bus.bus_run_instructions(MAX_CONSOLE_INSTRUCTIONS + 1),
        Err(NesApuMapperError::StepBudgetExceeded {
            requested: MAX_CONSOLE_INSTRUCTIONS + 1,
            max: MAX_CONSOLE_INSTRUCTIONS,
        })
    );
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0xDEAD_BEEF_2026_1129);
    let mut apu = Apu2A03::new_apu(44_100).unwrap();
    let mut dmc_mem = vec![0xA5u8; 4096];
    let prg = vec![0xEAu8; 64 * 1024];
    let chr = vec![0x3Cu8; 32 * 1024];
    let rom = build_ines_rom(4, MirroringMode::Horizontal, false, &prg, &chr).unwrap();
    let mut cart = Cartridge::from_ines_bytes(&rom).unwrap();
    let mut console = NesConsoleBus::new(cart.clone(), 44_100).unwrap();
    let mut i16_out = [0i16; 2048];
    let mut small_i16 = [0i16; 1];

    for case_idx in 0..2000usize {
        match rng.next_u8() % 8 {
            0 => {
                // Random APU MMIO write across $4000..=$4017
                let addr = 0x4000 + (rng.next_u16() % 0x18);
                let val = rng.next_u8();
                apu.apu_mmio_write(addr, val);
                let _ = apu.apu_mmio_read(addr);
            }
            1 => {
                // Over-budget or valid APU step, verifying atomic rollback on Err
                let cycles = if case_idx % 6 == 0 {
                    MAX_APU_STEP_CYCLES + 1 + (rng.next_u32() & 0xFFFF)
                } else {
                    rng.next_u32() % 500
                };
                let mut reader = SliceDmcReader::new(&dmc_mem, 0x8000);
                if cycles > MAX_APU_STEP_CYCLES {
                    let before = apu.clone();
                    assert!(matches!(
                        apu.apu_step_cycles(cycles, &mut reader),
                        Err(NesApuMapperError::StepBudgetExceeded { .. })
                    ));
                    assert_eq!(apu, before);
                } else {
                    apu.apu_step_cycles(cycles, &mut reader).unwrap();
                }
            }
            2 => {
                // Random sample rate update or hostile rate rejection
                let rate = if case_idx % 5 == 0 {
                    if (rng.next_u8() & 1) == 0 {
                        rng.next_u32() % MIN_SAMPLE_RATE_HZ
                    } else {
                        MAX_SAMPLE_RATE_HZ + 1 + (rng.next_u32() & 0xFFFF)
                    }
                } else {
                    MIN_SAMPLE_RATE_HZ
                        + (rng.next_u32() % (MAX_SAMPLE_RATE_HZ - MIN_SAMPLE_RATE_HZ + 1))
                };
                if (MIN_SAMPLE_RATE_HZ..=MAX_SAMPLE_RATE_HZ).contains(&rate) {
                    apu.set_sample_rate_hz(rate).unwrap();
                } else {
                    let before = apu.clone();
                    assert!(apu.set_sample_rate_hz(rate).is_err());
                    assert_eq!(apu, before);
                }
            }
            3 => {
                // Render audio or check atomic BufferTooSmall rollback
                let mut reader = SliceDmcReader::new(&dmc_mem, 0x8000);
                if case_idx % 4 == 0 {
                    let before = apu.clone();
                    assert!(apu
                        .apu_render_i16(2_000, &mut reader, &mut small_i16)
                        .is_err());
                    assert_eq!(apu, before);
                } else {
                    let _ = apu.apu_render_i16(200, &mut reader, &mut i16_out);
                }
            }
            4 => {
                // Hostile mutated iNES bytes (0 panics)
                let len = (rng.next_u16() % 64) as usize;
                let mut raw = vec![0u8; len];
                for b in &mut raw {
                    *b = rng.next_u8();
                }
                if len >= 4 && (case_idx & 1) == 0 {
                    raw[0..4].copy_from_slice(&INES_MAGIC);
                }
                let _ = parse_ines_rom(&raw);
            }
            5 => {
                // Random MMC3 CPU/CHR reads/writes & A12 edges
                let addr = 0x6000u16.wrapping_add(rng.next_u16() & 0x9FFF);
                cart.cpu_write(addr, rng.next_u8());
                let _ = cart.cpu_read(addr);
                let _ = cart.chr_read(rng.next_u16());
                cart.on_a12_rising_edge(case_idx as u64 * 12);
            }
            6 => {
                // Random console bus MMIO & bounded step
                let addr = rng.next_u16();
                if !(0x4014 == addr || (0x2000..=0x3FFF).contains(&addr)) {
                    console.bus_cpu_write(addr, rng.next_u8());
                }
                let _ = console.bus_cpu_read(addr);
                console.bus_step_cpu_cycles(50).unwrap();
            }
            _ => {
                // Non-linear mixer with arbitrary u8 inputs is always finite in [0, 1]
                let m = mix_2a03_nonlinear(
                    rng.next_u8(),
                    rng.next_u8(),
                    rng.next_u8(),
                    rng.next_u8(),
                    rng.next_u8(),
                );
                assert!(m.is_finite() && (0.0..=1.0).contains(&m));
                dmc_mem[case_idx % 4096] = rng.next_u8();
            }
        }
    }
}
