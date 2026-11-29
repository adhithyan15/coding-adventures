//! Hostile-input, CWE-843 alignment, atomic rollback, and 2,000-case fuzz suite
//! for `gba-hardware-bridge`.

#![forbid(unsafe_code)]

use gba_hardware_bridge::bridge_arm7::{
    arm7_bus_read16, arm7_bus_read32, arm7_bus_write16, arm7_bus_write32, arm7_mirror_keyinput,
    arm7_step_bounded, arm7_sync_staging_to_bridge,
};
use gba_hardware_bridge::{
    new_bridge, validate_bg_index, validate_blend_coeff, validate_gba_steps, validate_mmio_offset,
    validate_oam_slot, Arm7TdmiSimulator, GbaBridgeError, PixelContainer, SpriteQuad,
    TileBatchCell, GBA_HEIGHT, GBA_WIDTH, MAX_BRIDGE_STEPS, MMIO_BASE, MMIO_SIZE, OAM_BASE,
    OAM_SIZE, PRAM_BASE, PRAM_SIZE, REG_BG0CNT, REG_BG1CNT, REG_DISPCNT, VRAM_BASE, VRAM_SIZE,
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
fn cwe843_unaligned_16_and_32_bit_accesses_rejected() {
    let mut bridge = new_bridge();
    let mut cpu = Arm7TdmiSimulator::new();

    // Unaligned 16-bit accesses (addr & 1 != 0) across MMIO, PRAM, VRAM, OAM, unified bus.
    for addr in [
        MMIO_BASE + 1,
        MMIO_BASE + 0x131,
        PRAM_BASE + 1,
        PRAM_BASE + 3,
        VRAM_BASE + 1,
        VRAM_BASE + 0x1_7FFF,
        OAM_BASE + 1,
        OAM_BASE + 0x3FF,
    ] {
        assert_eq!(
            bridge.bus_read16(addr),
            Err(GbaBridgeError::UnalignedAccess { addr, width: 2 })
        );
        assert_eq!(
            bridge.bus_write16(addr, 0xABCD),
            Err(GbaBridgeError::UnalignedAccess { addr, width: 2 })
        );
        assert_eq!(
            arm7_bus_read16(&cpu, &bridge, addr),
            Err(GbaBridgeError::UnalignedAccess { addr, width: 2 })
        );
        assert_eq!(
            arm7_bus_write16(&mut cpu, &mut bridge, addr, 0xABCD),
            Err(GbaBridgeError::UnalignedAccess { addr, width: 2 })
        );
    }

    assert!(matches!(
        bridge.mmio_read16(MMIO_BASE + 3),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        bridge.mmio_write16(MMIO_BASE + 5, 0x1234),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        bridge.pram_write16(PRAM_BASE + 7, 0x1234),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        bridge.vram_write16(VRAM_BASE + 9, 0x1234),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        bridge.oam_write16(OAM_BASE + 11, 0x1234),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));

    // Unaligned 32-bit accesses (addr & 3 != 0), including 2-byte-aligned addresses.
    for offset in [1u32, 2, 3] {
        let mmio = MMIO_BASE + offset;
        let pram = PRAM_BASE + offset;
        let vram = VRAM_BASE + offset;
        let oam = OAM_BASE + offset;
        assert_eq!(
            bridge.mmio_read32(mmio),
            Err(GbaBridgeError::UnalignedAccess {
                addr: mmio,
                width: 4
            })
        );
        assert_eq!(
            bridge.mmio_write32(mmio, 0xDEAD_BEEF),
            Err(GbaBridgeError::UnalignedAccess {
                addr: mmio,
                width: 4
            })
        );
        assert_eq!(
            bridge.bus_read32(pram),
            Err(GbaBridgeError::UnalignedAccess {
                addr: pram,
                width: 4
            })
        );
        assert_eq!(
            bridge.bus_write32(pram, 0xDEAD_BEEF),
            Err(GbaBridgeError::UnalignedAccess {
                addr: pram,
                width: 4
            })
        );
        assert_eq!(
            bridge.vram_read32(vram),
            Err(GbaBridgeError::UnalignedAccess {
                addr: vram,
                width: 4
            })
        );
        assert_eq!(
            bridge.vram_write32(vram, 0xDEAD_BEEF),
            Err(GbaBridgeError::UnalignedAccess {
                addr: vram,
                width: 4
            })
        );
        assert_eq!(
            bridge.oam_read32(oam),
            Err(GbaBridgeError::UnalignedAccess {
                addr: oam,
                width: 4
            })
        );
        assert_eq!(
            bridge.oam_write32(oam, 0xDEAD_BEEF),
            Err(GbaBridgeError::UnalignedAccess {
                addr: oam,
                width: 4
            })
        );
        assert_eq!(
            arm7_bus_read32(&cpu, &bridge, vram),
            Err(GbaBridgeError::UnalignedAccess {
                addr: vram,
                width: 4
            })
        );
        assert_eq!(
            arm7_bus_write32(&mut cpu, &mut bridge, vram, 0xDEAD_BEEF),
            Err(GbaBridgeError::UnalignedAccess {
                addr: vram,
                width: 4
            })
        );
    }

    assert!(matches!(
        arm7_mirror_keyinput(&mut cpu, &bridge, 0x0001),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        arm7_sync_staging_to_bridge(&cpu, &mut bridge, 0x0001, VRAM_BASE, 4),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        arm7_sync_staging_to_bridge(&cpu, &mut bridge, 0x0002, VRAM_BASE + 1, 4),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        bridge.write_vram_slice(1, &[0, 0]),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
    assert!(matches!(
        bridge.write_pram_slice(0, &[0, 1, 2]),
        Err(GbaBridgeError::UnalignedAccess { width: 2, .. })
    ));
}

#[test]
fn oob_addresses_buffers_step_caps_and_atomic_rollback() {
    let mut bridge = new_bridge();
    let mut cpu = Arm7TdmiSimulator::new();

    // Seed identifiable state before hostile calls.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x0100).is_ok());
    assert!(bridge.pram_write16(PRAM_BASE, 0x1234).is_ok());
    assert!(bridge.vram_write32(VRAM_BASE, 0xCAFE_BABE).is_ok());
    assert!(bridge.oam_write16(OAM_BASE, 0x0042).is_ok());

    let pram_before = bridge.pram_bytes().to_vec();
    let vram_before = bridge.vram_bytes().to_vec();
    let oam_before = bridge.oam_bytes().to_vec();

    // OOB addresses across every region and boundary.
    assert!(matches!(
        bridge.mmio_write16(MMIO_BASE + MMIO_SIZE as u32, 0xFFFF),
        Err(GbaBridgeError::InvalidMmioAddress { .. })
    ));
    assert!(matches!(
        bridge.mmio_write32(MMIO_BASE + MMIO_SIZE as u32, 0xFFFF_FFFF),
        Err(GbaBridgeError::InvalidMmioAddress { .. })
    ));
    assert!(matches!(
        bridge.mmio_write32(MMIO_BASE + MMIO_SIZE as u32 - 2, 0xFFFF_FFFF),
        Err(GbaBridgeError::UnalignedAccess { width: 4, .. })
    ));
    assert!(matches!(
        bridge.pram_write16(PRAM_BASE + PRAM_SIZE as u32, 0xFFFF),
        Err(GbaBridgeError::InvalidPramAddress { .. })
    ));
    assert!(matches!(
        bridge.vram_write32(VRAM_BASE + VRAM_SIZE as u32, 0xFFFF_FFFF),
        Err(GbaBridgeError::InvalidVramAddress { .. })
    ));
    assert!(matches!(
        bridge.vram_write32(VRAM_BASE + VRAM_SIZE as u32 - 2, 0xFFFF_FFFF),
        Err(GbaBridgeError::UnalignedAccess { width: 4, .. })
    ));
    assert!(matches!(
        bridge.oam_write16(OAM_BASE + OAM_SIZE as u32, 0xFFFF),
        Err(GbaBridgeError::InvalidOamAddress { .. })
    ));
    assert!(matches!(
        bridge.bus_read32(u32::MAX - 3),
        Err(GbaBridgeError::InvalidBusAddress { .. })
    ));
    assert!(matches!(
        bridge.write_pram_slice(PRAM_SIZE, &[1, 2]),
        Err(GbaBridgeError::InvalidPramAddress { .. })
    ));
    assert!(matches!(
        bridge.write_vram_slice(VRAM_SIZE - 2, &[1, 2, 3, 4]),
        Err(GbaBridgeError::InvalidVramAddress { .. })
    ));
    assert!(matches!(
        bridge.write_oam_slice(OAM_SIZE - 2, &[1, 2, 3, 4]),
        Err(GbaBridgeError::InvalidOamAddress { .. })
    ));

    // Atomic rollback: staging copy that crosses VRAM end leaves VRAM untouched.
    assert!(cpu.write_memory(0x1000, &[0xAA, 0xBB, 0xCC, 0xDD]).is_ok());
    assert!(arm7_sync_staging_to_bridge(
        &cpu,
        &mut bridge,
        0x1000,
        VRAM_BASE + VRAM_SIZE as u32 - 2,
        4
    )
    .is_err());

    assert_eq!(bridge.pram_bytes(), pram_before.as_slice());
    assert_eq!(bridge.vram_bytes(), vram_before.as_slice());
    assert_eq!(bridge.oam_bytes(), oam_before.as_slice());

    // Step cap rejections (0 and u32::MAX) preserve CPU state atomically.
    let cpu_before = cpu.state().clone();
    assert_eq!(
        arm7_step_bounded(&mut cpu, &bridge, 0),
        Err(GbaBridgeError::StepLimitExceeded {
            requested: 0,
            limit: MAX_BRIDGE_STEPS,
        })
    );
    assert_eq!(
        arm7_step_bounded(&mut cpu, &bridge, u32::MAX),
        Err(GbaBridgeError::StepLimitExceeded {
            requested: u32::MAX,
            limit: MAX_BRIDGE_STEPS,
        })
    );
    assert_eq!(cpu.state(), &cpu_before);

    // Invalid framebuffer dimensions / byte lengths leave destination untouched.
    let mut bad_fb = PixelContainer::new(64, 64);
    bad_fb.data.fill(0x5A);
    assert!(matches!(
        bridge.render_frame_into(&mut bad_fb),
        Err(GbaBridgeError::InvalidFrameBuffer { .. })
    ));
    assert!(bad_fb.data.iter().all(|&b| b == 0x5A));

    let mut bad_len_fb = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    bad_len_fb.data.pop();
    assert!(matches!(
        bridge.render_frame_into(&mut bad_len_fb),
        Err(GbaBridgeError::InvalidFrameBuffer { .. })
    ));

    // Small slice buffers in lower_frame_cells_into.
    assert!(bridge.sync_to_pipeline().is_ok());
    let mut empty_tiles = [];
    let mut empty_sprites = [];
    let _ = bridge.lower_frame_cells_into(&mut empty_tiles, &mut empty_sprites);
}

#[test]
fn atomic_pipeline_errors_leave_destination_and_slices_untouched() {
    let mut bridge = new_bridge();
    // Configure Mode 0, BG0 + BG1 + OBJ enabled.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_DISPCNT, 0x1300).is_ok());
    // BG0: 4bpp, screen_base=8 (0x4000); BG1: 4bpp, screen_base=9 (0x4800).
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG0CNT, 0x0800).is_ok());
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG1CNT, 0x0900).is_ok());
    assert!(bridge.vram_write16(VRAM_BASE + 0x4000, 50).is_ok());
    assert!(bridge.vram_write16(VRAM_BASE + 0x4800, 1).is_ok());
    bridge.hide_all_oam_slots();
    assert!(bridge.oam_write16(OAM_BASE, 8).is_ok());
    assert!(bridge.sync_to_pipeline().is_ok());

    // Flip BG0 to 8bpp without re-syncing (bg_tile_counts_8bpp[0] == 1, cell tile_id == 51).
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG0CNT, 0x0880).is_ok());
    let mut dst = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    dst.data.fill(0x5A);
    assert_eq!(
        bridge.render_frame_into(&mut dst),
        Err(GbaBridgeError::PipelineError)
    );
    assert!(
        dst.data.iter().all(|&b| b == 0x5A),
        "render_frame_into must leave dst untouched on PipelineError"
    );

    // Restore valid 4bpp BG0 and test lower_frame_cells_into atomicity on BufferTooSmall.
    assert!(bridge.mmio_write16(MMIO_BASE + REG_BG0CNT, 0x0800).is_ok());
    let sentinel_tile = TileBatchCell::new(0xBEEF, 0xCAFE, 999);
    let mut one_tile = [sentinel_tile];
    let mut one_sprite = [SpriteQuad::new(777, 1.0, 2.0, 8.0, 8.0)];
    // BG0 + BG1 require 2 tiles total, so one_tile fails before writing BG0.
    assert_eq!(
        bridge.lower_frame_cells_into(&mut one_tile, &mut one_sprite),
        Err(GbaBridgeError::BufferTooSmall {
            required: 2,
            actual: 1,
        })
    );
    assert_eq!(one_tile[0], sentinel_tile);

    // Two tiles fit, but empty sprite buffer fails before writing out_tiles.
    let mut two_tiles = [sentinel_tile; 2];
    let mut no_sprites = [];
    assert_eq!(
        bridge.lower_frame_cells_into(&mut two_tiles, &mut no_sprites),
        Err(GbaBridgeError::BufferTooSmall {
            required: 1,
            actual: 0,
        })
    );
    assert_eq!(two_tiles, [sentinel_tile; 2]);

    // Large usize slice offset does not truncate to PRAM_BASE (0x0500_0000).
    if usize::BITS >= 64 {
        let huge_off = 1usize << 32;
        assert_eq!(
            bridge.write_pram_slice(huge_off, &[0, 0]),
            Err(GbaBridgeError::InvalidPramAddress { addr: u32::MAX })
        );
    }
}

#[test]
fn hostile_fuzz_2000_cases() {
    let mut rng = SplitMix64(0x2026_0026_CAFE_F00D);
    let mut bridge = new_bridge();
    let mut frame = PixelContainer::new(GBA_WIDTH, GBA_HEIGHT);
    let mut tile_buf = [TileBatchCell::new(0, 0, 0); 256];
    let mut sprite_buf = [SpriteQuad::new(0, 0.0, 0.0, 0.0, 0.0); 128];

    let regions = [
        MMIO_BASE,
        PRAM_BASE,
        VRAM_BASE,
        OAM_BASE,
        0x0800_0000,
        0xFFFF_FFF0,
    ];

    for case_idx in 0..2000u32 {
        let base = regions[(rng.next_u8() as usize) % regions.len()];
        let raw_off = rng.next_u32() & 0x0003_FFFF;
        let addr = base.wrapping_add(raw_off);

        match rng.next_u8() % 8 {
            0 => {
                let _ = bridge.bus_read16(addr);
            }
            1 => {
                let _ = bridge.bus_write16(addr, rng.next_u16());
            }
            2 => {
                let _ = bridge.bus_read32(addr);
            }
            3 => {
                let _ = bridge.bus_write32(addr, rng.next_u32());
            }
            4 => {
                let _ = bridge.set_key_state(rng.next_u16());
            }
            5 => {
                let _ = validate_gba_steps(rng.next_u32());
                let _ = validate_bg_index(rng.next_u8());
                let _ = validate_oam_slot(rng.next_u8() as usize);
                let _ = validate_blend_coeff(rng.next_u8());
                let _ = validate_mmio_offset(rng.next_u32());
            }
            6 => {
                let payload = [rng.next_u8(), rng.next_u8(), rng.next_u8()];
                let slice_off = (rng.next_u16() as usize) & 0x3FF;
                let _ =
                    bridge.write_pram_slice(slice_off, &payload[..(rng.next_u8() as usize % 4)]);
                let _ = bridge.write_oam_slice(slice_off, &payload[..(rng.next_u8() as usize % 4)]);
            }
            _ => {
                if case_idx % 20 == 0 {
                    assert!(bridge.sync_to_pipeline().is_ok());
                    assert!(bridge.render_frame_into(&mut frame).is_ok());
                    let _ = bridge.lower_frame_cells_into(&mut tile_buf, &mut sprite_buf);
                    let _ = bridge.lower_to_paint_scene("#000000");
                }
                if case_idx % 200 == 199 {
                    bridge.hard_reset();
                }
            }
        }
    }
}
