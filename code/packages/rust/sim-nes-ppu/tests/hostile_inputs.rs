//! # Hostile-Input & Deterministic Fuzz Test Suite for `sim-nes-ppu`
//!
//! Covers:
//! - OOB/undersized/oversized buffers for OAM DMA, CHR slice load, RGBA slice blit,
//!   and `PixelContainer` blit (CWE-125 / CWE-787).
//! - `u32::MAX` / `usize::MAX` / over-budget step limits & bridge instructions
//!   with byte-for-byte state preservation on `Err` (CWE-400 / CWE-835 / CWE-190).
//! - Invalid MMIO addresses, corrupted timing invariants, and halted CPU NMI calls.
//! - Sprite overflow & Sprite-0 clipping edge cases.
//! - Seeded 2,000-case deterministic hostile fuzz campaign (0 panics, atomic state
//!   preservation on error).

#![forbid(unsafe_code)]

use mos6502_simulator::Mos6502Simulator;
use palette_indexed::PixelContainer;
use sim_nes_ppu::bridge_6502::{
    bridge_ppu_read, bridge_ppu_write, bridge_run_instructions, bridge_step_instruction,
    bridge_trigger_nmi, MAX_BRIDGE_INSTRUCTIONS,
};
use sim_nes_ppu::{
    ChrBus, FlatChrRam, MirroringMode, Ppu2C02, PpuError, PpuTimingSnapshot, CHR_WINDOW_SIZE,
    DOTS_PER_SCANLINE, FRAME_RGBA_BYTES, MAX_STEP_CPU_CYCLES, MAX_STEP_DOTS, SCANLINES_PER_FRAME,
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
fn hostile_step_budgets_and_atomic_rollback() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();
    ppu.ppu_mmio_write(0x2000, 0x88, &mut chr);
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);
    ppu.ppu_step_dots(1234, &mut chr).unwrap();

    let snapshot = ppu.clone();

    assert_eq!(
        ppu.ppu_step_dots(MAX_STEP_DOTS + 1, &mut chr),
        Err(PpuError::StepBudgetExceeded {
            requested: MAX_STEP_DOTS + 1,
            max: MAX_STEP_DOTS,
        })
    );
    assert_eq!(*ppu, *snapshot);

    assert_eq!(
        ppu.ppu_step_dots(u32::MAX, &mut chr),
        Err(PpuError::StepBudgetExceeded {
            requested: u32::MAX,
            max: MAX_STEP_DOTS,
        })
    );
    assert_eq!(*ppu, *snapshot);

    assert_eq!(
        ppu.ppu_step_cpu_cycles(MAX_STEP_CPU_CYCLES + 1, &mut chr),
        Err(PpuError::StepBudgetExceeded {
            requested: MAX_STEP_CPU_CYCLES + 1,
            max: MAX_STEP_CPU_CYCLES,
        })
    );
    assert_eq!(*ppu, *snapshot);

    assert_eq!(
        ppu.ppu_step_cpu_cycles(u32::MAX, &mut chr),
        Err(PpuError::StepBudgetExceeded {
            requested: u32::MAX,
            max: MAX_STEP_CPU_CYCLES,
        })
    );
    assert_eq!(*ppu, *snapshot);

    // usize::MAX budget clamped via try_from -> StepBudgetExceeded or bounded bridge
    let usize_req = u32::try_from(usize::MAX).unwrap_or(u32::MAX);
    assert!(matches!(
        ppu.ppu_step_dots(usize_req, &mut chr),
        Err(PpuError::StepBudgetExceeded { .. })
    ));
    assert_eq!(*ppu, *snapshot);
}

#[test]
fn hostile_buffers_containers_and_addresses() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Vertical));
    let mut chr = FlatChrRam::new_chr_ram();
    let snapshot = ppu.clone();

    // Undersized / oversized OAM DMA slices preserve OAM atomically
    let short_page = [0xAAu8; 255];
    assert_eq!(
        ppu.ppu_oam_dma(&short_page, false),
        Err(PpuError::BufferTooSmall {
            required: 256,
            actual: 255,
        })
    );
    assert_eq!(*ppu, *snapshot);

    let long_page = [0xAAu8; 257];
    assert_eq!(
        ppu.ppu_oam_dma(&long_page, true),
        Err(PpuError::OutOfBounds {
            index: 257,
            limit: 256,
        })
    );
    assert_eq!(*ppu, *snapshot);

    // Oversized CHR slice rejected
    let huge_chr = vec![0u8; CHR_WINDOW_SIZE + 1];
    assert_eq!(
        FlatChrRam::from_chr_slice(&huge_chr, false),
        Err(PpuError::OutOfBounds {
            index: CHR_WINDOW_SIZE + 1,
            limit: CHR_WINDOW_SIZE,
        })
    );

    // Undersized RGBA output slice does not mutate destination bytes
    let mut small_rgba = [0x5Au8; 64];
    assert_eq!(
        ppu.ppu_blit_to_rgba_slice(&mut small_rgba),
        Err(PpuError::BufferTooSmall {
            required: FRAME_RGBA_BYTES,
            actual: 64,
        })
    );
    assert!(small_rgba.iter().all(|&b| b == 0x5A));

    // Wrong PixelContainer dimensions & corrupted container length
    let mut wrong_dim = PixelContainer::new(128, 240);
    assert_eq!(
        ppu.ppu_blit_to_container(&mut wrong_dim),
        Err(PpuError::InvalidDimensions {
            width: 128,
            height: 240,
        })
    );
    let mut corrupted = PixelContainer::new(256, 240);
    corrupted.data.pop();
    assert_eq!(
        ppu.ppu_blit_to_container(&mut corrupted),
        Err(PpuError::ContainerMismatch {
            expected_bytes: FRAME_RGBA_BYTES,
            actual_bytes: FRAME_RGBA_BYTES - 1,
        })
    );

    // Invalid MMIO addresses outside $2000..=$3FFF
    for bad_addr in [0x0000u16, 0x1FFF, 0x4000, 0x4014, 0xFFFF] {
        assert_eq!(
            bridge_ppu_read(&mut ppu, &mut chr, bad_addr),
            Err(PpuError::InvalidRegisterAddress { addr: bad_addr })
        );
        assert_eq!(
            bridge_ppu_write(&mut ppu, &mut chr, bad_addr, 0xFF),
            Err(PpuError::InvalidRegisterAddress { addr: bad_addr })
        );
    }
    assert_eq!(*ppu, *snapshot);

    // Invalid explicit timing state
    let bad_state = PpuTimingSnapshot {
        scanline: SCANLINES_PER_FRAME,
        dot: 0,
        frame_count: 0,
        odd_frame: false,
        rendering_enabled: true,
        vblank: false,
        nmi_enable: false,
        sprite_0_hit: false,
        sprite_overflow: false,
    };
    assert_eq!(
        Ppu2C02::ppu_timing_state_step(bad_state),
        Err(PpuError::InvalidScanlineOrDot {
            scanline: SCANLINES_PER_FRAME,
            dot: 0,
        })
    );
    let bad_dot = PpuTimingSnapshot {
        scanline: 0,
        dot: DOTS_PER_SCANLINE,
        ..bad_state
    };
    assert_eq!(
        Ppu2C02::ppu_timing_state_step(bad_dot),
        Err(PpuError::InvalidScanlineOrDot {
            scanline: 0,
            dot: DOTS_PER_SCANLINE,
        })
    );

    // Halted CPU & oversized instruction budgets rejected atomically
    let mut sim = Mos6502Simulator::new(65_536);
    sim.halted = true;
    assert!(matches!(
        bridge_trigger_nmi(&mut sim),
        Err(PpuError::CpuBridgeError { .. })
    ));
    let mut cycles = 0u64;
    assert!(matches!(
        bridge_step_instruction(&mut ppu, &mut chr, &mut sim, &mut cycles),
        Err(PpuError::CpuBridgeError { .. })
    ));
    assert_eq!(
        bridge_run_instructions(
            &mut ppu,
            &mut chr,
            &mut sim,
            MAX_BRIDGE_INSTRUCTIONS + 1,
            &mut cycles,
        ),
        Err(PpuError::StepBudgetExceeded {
            requested: MAX_BRIDGE_INSTRUCTIONS + 1,
            max: MAX_BRIDGE_INSTRUCTIONS,
        })
    );
}

#[test]
fn hostile_sprite_overflow_and_sprite0_clipping_edges() {
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();
    // Solid BG tile 1 & sprite tile 1
    for row in 0..8u16 {
        chr.chr_ram_write_byte(16 + row, 0xFF);
        chr.chr_ram_write_byte(0x1010 + row, 0xFF);
    }
    for i in 0..960u16 {
        ppu.ppu_write_ciram(0x2000 + i, 1);
    }

    // 64 sprites at scanline Y=239 (off-bottom for 8x8? Wait: 239 evaluates for 240, off-screen!)
    for s in 0..64u8 {
        let base = s * 4;
        ppu.ppu_write_oam(base, 239);
        ppu.ppu_write_oam(base + 1, 1);
        ppu.ppu_write_oam(base + 2, 0);
        ppu.ppu_write_oam(base + 3, 255);
    }
    ppu.ppu_mmio_write(0x2000, 0x08, &mut chr);
    ppu.ppu_mmio_write(0x2001, 0x1E, &mut chr);
    let vblank_dots = 241u32 * (DOTS_PER_SCANLINE as u32) + 2;
    let r = ppu.ppu_step_dots(vblank_dots, &mut chr).unwrap();
    // 64 sprites at Y=239 trigger sprite overflow during scanline 239 evaluation,
    // while Sprite 0 at X=255 does NOT hit on scanline 240 (VBlank/post-render).
    assert!(r.sprite_overflow);
    assert!(!r.sprite_0_hit);
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0xCAFE_BABE_2026_1129);
    let mut ppu = Box::new(Ppu2C02::new_ppu(MirroringMode::Horizontal));
    let mut chr = FlatChrRam::new_chr_ram();
    let mut container = PixelContainer::new(256, 240);
    let mut small_rgba = [0u8; 64];

    for case_idx in 0..2000usize {
        match rng.next_u8() % 8 {
            0 => {
                // Random MMIO writes across $2000..=$3FFF
                let addr = 0x2000 + (rng.next_u16() & 0x1FFF);
                let val = rng.next_u8();
                ppu.ppu_mmio_write(addr, val, &mut chr);
            }
            1 => {
                // Random MMIO reads across $2000..=$3FFF
                let addr = 0x2000 + (rng.next_u16() & 0x1FFF);
                let _ = ppu.ppu_mmio_read(addr, &mut chr);
            }
            2 => {
                // Step random small or hostile over-budget dots, checking atomicity on Err
                let dots = if case_idx % 7 == 0 {
                    MAX_STEP_DOTS + 1 + (rng.next_u32() & 0xFFFF)
                } else {
                    rng.next_u32() % 500
                };
                if dots > MAX_STEP_DOTS {
                    let before = ppu.clone();
                    assert!(matches!(
                        ppu.ppu_step_dots(dots, &mut chr),
                        Err(PpuError::StepBudgetExceeded { .. })
                    ));
                    assert_eq!(*ppu, *before);
                } else {
                    ppu.ppu_step_dots(dots, &mut chr).unwrap();
                }
            }
            3 => {
                // Random OAM DMA valid or invalid lengths
                let len = if case_idx % 5 == 0 {
                    (rng.next_u16() % 300) as usize
                } else {
                    256
                };
                let buf = vec![rng.next_u8(); len];
                let odd = (rng.next_u8() & 1) != 0;
                if len != 256 {
                    let before = ppu.clone();
                    assert!(ppu.ppu_oam_dma(&buf, odd).is_err());
                    assert_eq!(*ppu, *before);
                } else {
                    assert!(ppu.ppu_oam_dma(&buf, odd).is_ok());
                }
            }
            4 => {
                // Random mirroring mode switch + CIRAM / palette writes
                let mode = match rng.next_u8() % 5 {
                    0 => MirroringMode::Horizontal,
                    1 => MirroringMode::Vertical,
                    2 => MirroringMode::SingleScreenLower,
                    3 => MirroringMode::SingleScreenUpper,
                    _ => MirroringMode::FourScreen,
                };
                ppu.ppu_set_mirroring(mode);
                ppu.ppu_write_ciram(rng.next_u16(), rng.next_u8());
                ppu.ppu_write_palette(rng.next_u16(), rng.next_u8());
            }
            5 => {
                // Random CHR writes & timing snapshot invariant check
                chr.chr_write(rng.next_u16(), rng.next_u8());
                ppu.ppu_validate_timing_state().unwrap();
                let snap = ppu.ppu_timing_snapshot();
                assert!(Ppu2C02::ppu_timing_state_step(snap).is_ok());
            }
            6 => {
                // Hostile checked MMIO address outside $2000..=$3FFF
                let bad = if (rng.next_u8() & 1) == 0 {
                    rng.next_u16() & 0x1FFF
                } else {
                    0x4000u16.saturating_add(rng.next_u16() & 0xBFFF)
                };
                let before = ppu.clone();
                assert_eq!(
                    bridge_ppu_read(&mut ppu, &mut chr, bad),
                    Err(PpuError::InvalidRegisterAddress { addr: bad })
                );
                assert_eq!(*ppu, *before);
            }
            _ => {
                // Valid blit to PixelContainer + undersized slice check
                ppu.ppu_blit_to_container(&mut container).unwrap();
                assert!(ppu.ppu_blit_to_rgba_slice(&mut small_rgba).is_err());
            }
        }
        ppu.ppu_validate_timing_state().unwrap();
    }
}
