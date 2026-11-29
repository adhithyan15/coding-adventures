//! Hostile-input security regression and seeded 2,000-case fuzz suite for `sim-gba-ppu-dma`.
//!
//! Covers:
//! - `CWE-843`: Strict 16-bit (`addr & 1 != 0`) and 32-bit (`addr & 3 != 0`) MMIO, PRAM, VRAM,
//!   OAM, DMA `SAD`/`DAD`, and `bridge_arm7` alignment rejection (`GbaError::UnalignedAccess`)
//! - `CWE-400` / `CWE-835`: `step_cycles` zero and `> MAX_STEP_CYCLES` rejection with atomic
//!   state preservation, DMA word-count cap enforcement (`0x4000` / `0x10000`), and prohibited
//!   DMA control rejection (`SrcCtrl=3`, `DMA0 Special`)
//! - `CWE-20` / `CWE-125` / `CWE-787`: OOB addresses, mismatched `PixelContainer` sizes,
//!   invalid video modes (`6`, `7`), invalid OAM/affine/palette slots
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`) asserting zero panics and atomic
//!   error semantics.

#![forbid(unsafe_code)]

use arm7tdmi_simulator::{Arm7TdmiSimulator, InstructionSet};
use sim_gba_ppu_dma::registers::*;
use sim_gba_ppu_dma::{
    validate_dma_word_count, validate_framebuffer_bytes, validate_mmio_alignment,
    validate_scanline_dot, validate_step_cycles, validate_video_mode, Arm7ErrorOrGba,
    DmaController, DmaStartTiming, GbaError, GbaHardware, GbaMemoryBus, GbaPpu, PixelContainer,
    CYCLES_PER_SCANLINE, DMA_MAX_WORDS_012, DMA_MAX_WORDS_3, FRAME_RGBA_BYTES, MAX_STEP_CYCLES,
    OAM_BASE, PRAM_BASE, TOTAL_SCANLINES, VRAM_BASE,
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
}

struct StubBus;

impl GbaMemoryBus for StubBus {
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError> {
        Err(GbaError::BusFault { address: addr })
    }
    fn write_u16(&mut self, addr: u32, _value: u16) -> Result<(), GbaError> {
        Err(GbaError::BusFault { address: addr })
    }
    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError> {
        Err(GbaError::BusFault { address: addr })
    }
    fn write_u32(&mut self, addr: u32, _value: u32) -> Result<(), GbaError> {
        Err(GbaError::BusFault { address: addr })
    }
}

#[test]
fn cwe843_strict_alignment_across_mmio_memory_dma_and_bridge() {
    let mut ppu = GbaPpu::new_ppu();
    let mut dma = DmaController::new();
    let mut hw = GbaHardware::new();
    let mut cpu = Arm7TdmiSimulator::new();

    // Unaligned MMIO 16-bit and 32-bit.
    for addr in [0x0400_0001_u32, 0x0400_0003, 0x0400_0005, 0x0400_0051] {
        assert_eq!(
            ppu.read_mmio_u16(addr),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
        assert_eq!(
            ppu.write_mmio_u16(addr, 0xFFFF),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
        assert_eq!(
            hw.bridge_read_u16(&cpu, addr),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
        assert_eq!(
            hw.bridge_write_u16(&mut cpu, addr, 0xFFFF),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
    }

    for addr in [0x0400_0002_u32, 0x0400_0006, 0x0400_00B2, 0x0400_00B6] {
        assert_eq!(
            validate_mmio_alignment(addr, 4),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 4
            })
        );
        assert_eq!(
            hw.bridge_read_u32(&cpu, addr),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 4
            })
        );
        assert_eq!(
            hw.bridge_write_u32(&mut cpu, addr, 0xDEAD_BEEF),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 4
            })
        );
    }

    // Unaligned PRAM / VRAM / OAM.
    assert_eq!(
        ppu.write_pram_u16(1, 0x1234),
        Err(GbaError::UnalignedAccess {
            address: PRAM_BASE + 1,
            width: 2
        })
    );
    assert_eq!(
        ppu.write_vram_u32(2, 0x1234_5678),
        Err(GbaError::UnalignedAccess {
            address: VRAM_BASE + 2,
            width: 4
        })
    );
    assert_eq!(
        ppu.read_oam_u16(3),
        Err(GbaError::UnalignedAccess {
            address: OAM_BASE + 3,
            width: 2
        })
    );

    // Unaligned DMA SAD/DAD caught before bus access.
    dma.write_u32(0x0400_00B0, 0x0000_0002).unwrap(); // 2-byte aligned only
    dma.write_u32(0x0400_00B4, PRAM_BASE).unwrap();
    dma.write_u16(0x0400_00B8, 4).unwrap();
    dma.write_u16(0x0400_00BA, (1 << 15) | (1 << 10)).unwrap(); // 32-bit Immediate
    let mut stub = StubBus;
    assert_eq!(
        dma.run_pending_immediate(&mut stub),
        Err(GbaError::UnalignedAccess {
            address: 2,
            width: 4
        })
    );
}

#[test]
fn atomic_rollback_on_step_and_dma_errors() {
    let mut ppu = GbaPpu::new_ppu();
    ppu.write_mmio_u16(REG_DISPCNT, 0x0400).unwrap();
    ppu.step_cycles(500).unwrap();
    let snap = ppu.clone();

    for bad_cycles in [0_u32, MAX_STEP_CYCLES + 1, u32::MAX] {
        assert_eq!(
            ppu.step_cycles(bad_cycles),
            Err(GbaError::InvalidStepCycles { cycles: bad_cycles })
        );
        assert_eq!(ppu, snap);
    }

    // DMA prohibited controls: SrcCtrl=3 and DMA0 Special timing.
    let mut dma = DmaController::new();
    let dma_snap = dma.clone();
    assert_eq!(
        dma.write_u16(0x0400_00BA, (1 << 15) | (3 << 7)),
        Err(GbaError::InvalidDmaControl {
            channel: 0,
            control: (1 << 15) | (3 << 7),
        })
    );
    assert_eq!(dma, dma_snap);

    assert_eq!(
        dma.write_u16(0x0400_00BA, (1 << 15) | (3 << 12)),
        Err(GbaError::InvalidDmaControl {
            channel: 0,
            control: (1 << 15) | (3 << 12),
        })
    );
    assert_eq!(dma, dma_snap);

    // 32-bit write to CNT_L + CNT_H rolls back CNT_L if CNT_H is invalid.
    assert!(dma
        .write_u32(0x0400_00B8, (((1 << 15) | (3 << 7)) << 16) | 0x0042)
        .is_err());
    assert_eq!(dma.channels[0].cnt_l, 0);

    // Trigger sound FIFO DMA rejects channels 0 and 3.
    let mut stub = StubBus;
    assert_eq!(
        dma.trigger_sound_fifo_dma(0, &mut stub),
        Err(GbaError::InvalidDmaChannel { channel: 0 })
    );
    assert_eq!(
        dma.trigger_sound_fifo_dma(3, &mut stub),
        Err(GbaError::InvalidDmaChannel { channel: 3 })
    );
}

#[test]
fn oob_buffers_containers_and_warrant_domain_rejections() {
    let mut ppu = GbaPpu::new_ppu();

    let mut small = PixelContainer::new(239, 160);
    assert!(matches!(
        ppu.blit_to_pixel_container(&mut small),
        Err(GbaError::InvalidFramebufferSize { .. })
    ));

    let mut tiny_slice = [0_u8; 64];
    assert!(matches!(
        ppu.blit_rgba_into(&mut tiny_slice),
        Err(GbaError::InvalidFramebufferSize { .. })
    ));

    assert_eq!(
        ppu.read_oam_affine(32),
        Err(GbaError::InvalidAffineSlot { slot: 32 })
    );
    assert_eq!(
        ppu.export_bg_palette(Some(16)),
        Err(GbaError::InvalidPaletteIndex { index: 16 })
    );
    assert!(ppu.read_pram_u8(1024).is_err());
    assert!(ppu.read_vram_u8(96 * 1024).is_err());
    assert!(ppu.read_oam_u16(1024).is_err());

    // Warrant op boundaries
    assert!(validate_step_cycles(0).is_err());
    assert!(validate_step_cycles(MAX_STEP_CYCLES + 1).is_err());
    assert!(validate_video_mode(6).is_err());
    assert!(validate_video_mode(255).is_err());
    assert!(validate_scanline_dot(TOTAL_SCANLINES, 0).is_err());
    assert!(validate_scanline_dot(0, CYCLES_PER_SCANLINE as u16).is_err());
    assert!(validate_dma_word_count(4, 1).is_err());
    assert!(validate_dma_word_count(0, DMA_MAX_WORDS_012 + 1).is_err());
    assert!(validate_dma_word_count(3, DMA_MAX_WORDS_3 + 1).is_err());
    assert!(validate_framebuffer_bytes(FRAME_RGBA_BYTES + 4).is_err());

    // Dispcnt mode 6/7 never panics during step_cycles; renders backdrop safely.
    ppu.write_mmio_u16(REG_DISPCNT, 7).unwrap();
    assert!(ppu.step_cycles(CYCLES_PER_SCANLINE).is_ok());
}

#[test]
fn overflow_offsets_and_bridge_atomicity_regressions() {
    let mut ppu = GbaPpu::new_ppu();

    // High offsets that previously overflowed BASE + offset as u32 in debug builds.
    for huge in [
        0xFC00_0000_usize,
        0xFA00_0000_usize,
        0xFFFF_FFFE_usize,
        usize::MAX,
    ] {
        assert!(matches!(
            ppu.read_pram_u8(huge),
            Err(GbaError::BusFault { .. })
        ));
        assert!(matches!(
            ppu.write_pram_u8(huge, 0xAA),
            Err(GbaError::BusFault { .. })
        ));
        assert!(matches!(
            ppu.read_vram_u8(huge),
            Err(GbaError::BusFault { .. })
        ));
        assert!(matches!(
            ppu.write_vram_u8(huge, 0xBB),
            Err(GbaError::BusFault { .. })
        ));
        assert!(ppu.read_pram_u16(huge).is_err());
        assert!(ppu.write_pram_u16(huge, 0x1234).is_err());
        assert!(ppu.read_vram_u16(huge).is_err());
        assert!(ppu.write_vram_u16(huge, 0x1234).is_err());
        assert!(ppu.read_oam_u16(huge).is_err());
        assert!(ppu.write_oam_u16(huge, 0x1234).is_err());
        assert!(ppu.read_pram_u32(huge).is_err());
        assert!(ppu.write_pram_u32(huge, 0x1234_5678).is_err());
        assert!(ppu.read_vram_u32(huge).is_err());
        assert!(ppu.write_vram_u32(huge, 0x1234_5678).is_err());
        assert!(ppu.read_oam_u32(huge).is_err());
        assert!(ppu.write_oam_u32(huge, 0x1234_5678).is_err());
    }
    assert_eq!(
        ppu.read_pram_u16(1023),
        Err(GbaError::UnalignedAccess {
            address: PRAM_BASE + 1023,
            width: 2
        })
    );

    // bridge_step_cpu_and_devices rejects invalid cycles upfront without mutating CPU PC.
    let mut hw = GbaHardware::new();
    let mut cpu = Arm7TdmiSimulator::new();
    cpu.load(&[0x00, 0x00, 0xA0, 0xE1], 0x0100, InstructionSet::Arm)
        .unwrap();
    let pc_before = cpu.state().registers.pc;
    let hw_snap = hw.clone();
    assert_eq!(
        hw.bridge_step_cpu_and_devices(&mut cpu, 0),
        Err(Arm7ErrorOrGba::Gba(GbaError::InvalidStepCycles {
            cycles: 0
        }))
    );
    assert_eq!(cpu.state().registers.pc, pc_before);
    assert_eq!(hw, hw_snap);

    // Arming Immediate DMA via bridge_write_u16/u32 with unaligned SAD rolls back channel state.
    hw.bridge_write_u32(&mut cpu, 0x0400_00B0, 0x0101).unwrap();
    hw.bridge_write_u32(&mut cpu, 0x0400_00B4, PRAM_BASE)
        .unwrap();
    hw.bridge_write_u16(&mut cpu, 0x0400_00B8, 2).unwrap();
    assert_eq!(
        hw.bridge_write_u16(&mut cpu, 0x0400_00BA, (1 << 15) | (1 << 10)),
        Err(GbaError::UnalignedAccess {
            address: 0x0101,
            width: 4
        })
    );
    assert!(!hw.dma.channels[0].enabled());

    assert_eq!(
        hw.bridge_write_u32(&mut cpu, 0x0400_00B8, (((1 << 15) | (1 << 10)) << 16) | 2),
        Err(GbaError::UnalignedAccess {
            address: 0x0101,
            width: 4
        })
    );
    assert!(!hw.dma.channels[0].enabled());
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0x6A09_E667_F3BC_C908);
    let mut hw = GbaHardware::new();
    let mut cpu = Arm7TdmiSimulator::new();
    let mut container = PixelContainer::new(240, 160);
    let mut bad_container = PixelContainer::new(160, 128);

    for case in 0..2_000_usize {
        match case % 6 {
            0 => {
                // Random MMIO / memory read & write across full 32-bit address space.
                let base = match rng.next_u32() % 6 {
                    0 => 0x0400_0000_u32.wrapping_add(rng.next_u32() % 0x0300),
                    1 => PRAM_BASE.wrapping_add(rng.next_u32() % 1100),
                    2 => VRAM_BASE.wrapping_add(rng.next_u32() % (98 * 1024)),
                    3 => OAM_BASE.wrapping_add(rng.next_u32() % 1100),
                    4 => rng.next_u32() % 70_000,
                    _ => rng.next_u32(),
                };
                let val16 = rng.next_u16();
                let res16 = hw.bridge_write_u16(&mut cpu, base, val16);
                if (base & 1) != 0 {
                    assert_eq!(
                        res16,
                        Err(GbaError::UnalignedAccess {
                            address: base,
                            width: 2
                        })
                    );
                }
                let res32 = hw.bridge_read_u32(&cpu, base);
                if (base & 3) != 0 {
                    assert_eq!(
                        res32,
                        Err(GbaError::UnalignedAccess {
                            address: base,
                            width: 4
                        })
                    );
                }
            }
            1 => {
                // Random step_cycles (valid + hostile).
                let cycles = match rng.next_u32() % 4 {
                    0 => 0,
                    1 => MAX_STEP_CYCLES.saturating_add(1 + (rng.next_u32() % 500_000)),
                    2 => u32::MAX,
                    _ => 1 + (rng.next_u32() % 10_000),
                };
                let snap = hw.ppu.clone();
                let res = hw.bridge_step_devices(&mut cpu, cycles);
                if cycles == 0 || cycles > MAX_STEP_CYCLES {
                    assert_eq!(res, Err(GbaError::InvalidStepCycles { cycles }));
                    assert_eq!(hw.ppu, snap);
                } else {
                    // Valid cycle counts either succeed or surface a typed bus/alignment
                    // error from a fuzzed VBlank/HBlank DMA descriptor (never panic).
                    assert!(matches!(
                        res,
                        Ok(_)
                            | Err(GbaError::UnalignedAccess { .. })
                            | Err(GbaError::BusFault { .. })
                    ));
                    assert!(snap.clone().step_cycles(cycles).is_ok());
                }
            }
            2 => {
                // Random OAM entries + random video modes 0..=7 + scanline render.
                let slot = (rng.next_u32() as usize) % 128;
                let off = slot * 8;
                let _ = hw.ppu.write_oam_u16(off, rng.next_u16());
                let _ = hw.ppu.write_oam_u16(off + 2, rng.next_u16());
                let _ = hw.ppu.write_oam_u16(off + 4, rng.next_u16());
                let _ = hw.ppu.write_oam_u16(off + 6, rng.next_u16());
                let _ = hw.ppu.write_mmio_u16(REG_DISPCNT, rng.next_u16());
                let _ = hw.ppu.write_mmio_u16(REG_BLDCNT, rng.next_u16());
                let _ = hw.ppu.write_mmio_u16(REG_BLDALPHA, rng.next_u16());
                let _ = hw.ppu.write_mmio_u16(REG_BLDY, rng.next_u16());
                let y = rng.next_u16() % 240;
                hw.ppu.render_scanline(y);
            }
            3 => {
                // Random DMA descriptor programming & timing triggers.
                let ch = (rng.next_u32() as usize) % 4;
                let base = 0x0400_00B0 + (ch as u32) * 12;
                let sad = rng.next_u32() & 0x0000_FFFF;
                let dad = PRAM_BASE + (rng.next_u32() & 0x03FF);
                let _ = hw.dma.write_u32(base, sad);
                let _ = hw.dma.write_u32(base + 4, dad);
                let _ = hw.dma.write_u16(base + 8, rng.next_u16() & 0x001F);
                let _ = hw.dma.write_u16(base + 10, rng.next_u16());
                let timing = DmaStartTiming::from_bits(rng.next_u16());
                let mut stub = StubBus;
                let _ = hw.dma.trigger_timing(timing, &mut stub);
            }
            4 => {
                // Random blit valid vs invalid container.
                assert!(hw.ppu.blit_to_pixel_container(&mut container).is_ok());
                assert!(matches!(
                    hw.ppu.blit_to_pixel_container(&mut bad_container),
                    Err(GbaError::InvalidFramebufferSize { .. })
                ));
            }
            _ => {
                // Warrant validator fuzzing.
                let _ = validate_step_cycles(rng.next_u32());
                let _ = validate_mmio_alignment(rng.next_u32(), (rng.next_u32() as usize) % 6);
                let _ = validate_video_mode(rng.next_u16() as u8);
                let _ = validate_scanline_dot(rng.next_u16(), rng.next_u16());
                let _ = validate_dma_word_count((rng.next_u32() as usize) % 6, rng.next_u32());
                let _ = validate_framebuffer_bytes((rng.next_u32() as usize) % 300_000);
            }
        }
    }
}
