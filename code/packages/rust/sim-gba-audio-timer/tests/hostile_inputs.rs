//! Hostile-input security regression and seeded 2,000-case fuzz suite for `sim-gba-audio-timer`.
//!
//! Covers:
//! - `CWE-843`: Strict 16-bit (`addr & 1 != 0`) and 32-bit (`addr & 3 != 0`) MMIO, Wave RAM,
//!   DirectSound `FIFO_A`/`FIFO_B`, Timer `0..=3`, and `bridge_arm7` alignment rejection (`GbaError::UnalignedAccess`)
//! - `CWE-400` / `CWE-835`: `step_cycles` zero and `> MAX_STEP_CYCLES` rejection with atomic
//!   state preservation, sample rate validation (`8_000..=192_000` Hz), FIFO 32-byte overflow/underflow
//! - `CWE-20` / `CWE-125` / `CWE-190`: OOB MMIO addresses (`BusFault`), odd-length stereo PCM buffers,
//!   Warrant domain boundaries
//! - Seeded 2,000-case hostile fuzz campaign (`SplitMix64`) asserting zero panics and atomic error invariants.

#![forbid(unsafe_code)]

use arm7tdmi_simulator::{Arm7TdmiSimulator, InstructionSet};
use sim_gba_audio_timer::{
    validate_audio_mmio_alignment, validate_audio_sample_rate, validate_audio_step_cycles,
    validate_fifo_refill_needed, validate_soundbias_level, validate_timer_prescaler,
    Arm7AudioError, DirectSoundFifo, GbaApu, GbaAudioError, GbaAudioTimerSystem, GbaError,
    GbaTimers, PcmRingBuffer, CYCLES_PER_SCANLINE, FIFO_CAPACITY_BYTES, MAX_SAMPLE_RATE_HZ,
    MAX_STEP_CYCLES, MIN_SAMPLE_RATE_HZ, REG_FIFO_A, REG_FIFO_B, REG_SOUNDBIAS, REG_SOUNDCNT_H,
    REG_SOUNDCNT_X, REG_TM0CNT_L, REG_TM3CNT_H, REG_WAVE_RAM_BASE, SOUNDBIAS_MAX,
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

#[test]
fn cwe843_strict_alignment_across_audio_fifo_timer_and_bridge() {
    let mut apu = GbaApu::default_32khz();
    let mut timers = GbaTimers::new();
    let mut sys = GbaAudioTimerSystem::default_32khz();
    let mut cpu = Arm7TdmiSimulator::new();

    for addr in [
        0x0400_0061_u32,
        0x0400_0081,
        0x0400_0089,
        REG_WAVE_RAM_BASE + 1,
        REG_FIFO_A + 1,
        REG_FIFO_B + 3,
    ] {
        assert_eq!(
            apu.read_u16(addr),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
        assert_eq!(
            apu.write_u16(addr, 0xABCD),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
        assert_eq!(
            sys.bridge_read_u16(&cpu, addr),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
        assert_eq!(
            sys.bridge_write_u16(&mut cpu, addr, 0xABCD),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
    }

    for addr in [
        REG_FIFO_A + 2,
        REG_FIFO_B + 2,
        REG_SOUNDBIAS + 2,
        REG_WAVE_RAM_BASE + 2,
    ] {
        assert_eq!(
            apu.read_u32(addr),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 4
            })
        );
        assert_eq!(
            apu.write_u32(addr, 0xDEAD_BEEF),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 4
            })
        );
        assert_eq!(
            sys.bridge_write_u32(&mut cpu, addr, 0xDEAD_BEEF),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 4
            })
        );
    }

    for addr in [REG_TM0CNT_L + 1, REG_TM3CNT_H + 1] {
        assert_eq!(
            timers.read_u16(addr),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
        assert_eq!(
            timers.write_u16(addr, 0x00C0),
            Err(GbaError::UnalignedAccess {
                address: addr,
                width: 2
            })
        );
    }
    assert_eq!(
        timers.write_u32(REG_TM0CNT_L + 2, 0x0080_0000),
        Err(GbaError::UnalignedAccess {
            address: REG_TM0CNT_L + 2,
            width: 4
        })
    );
}

#[test]
fn fifo_overflow_underflow_and_atomic_errors() {
    let mut fifo = DirectSoundFifo::new();

    // Empty underflow rejected cleanly.
    assert_eq!(fifo.try_pop_i8(), Err(GbaAudioError::FifoUnderflow));
    assert_eq!(fifo.underruns, 1);

    // Fill 32 bytes (8 x 32-bit words).
    for i in 0..8_u32 {
        assert!(fifo.try_push_u32(0x0102_0304 + i).is_ok());
    }
    assert_eq!(fifo.depth(), FIFO_CAPACITY_BYTES);
    assert!(fifo.is_full());

    // Pushing 1 more byte or word fails atomically with FifoOverflow.
    let snap = fifo;
    assert_eq!(
        fifo.try_push_i8(42),
        Err(GbaAudioError::FifoOverflow {
            depth: FIFO_CAPACITY_BYTES
        })
    );
    assert_eq!(fifo.depth(), snap.depth());
    assert_eq!(fifo.overruns, 1);

    // Partial word overflow rejected atomically (pop 2 bytes -> 30 bytes used, only 2 free < 4).
    assert!(fifo.try_pop_i8().is_ok());
    assert!(fifo.try_pop_i8().is_ok());
    assert_eq!(fifo.depth(), 30);
    assert_eq!(
        fifo.try_push_u32(0x1122_3344),
        Err(GbaAudioError::FifoOverflow { depth: 30 })
    );
    assert_eq!(fifo.depth(), 30);

    // Hardware MMIO write saturates safely at 32 bytes without panicking.
    fifo.push_word_mmio(0x5566_7788);
    assert_eq!(fifo.depth(), FIFO_CAPACITY_BYTES);
    assert!(fifo.overruns >= 3);

    // Timer pop on empty FIFO holds 0, increments underruns, and signals DMA refill needed.
    fifo.clear_queue();
    let (s, needs_dma) = fifo.pop_on_timer_overflow();
    assert_eq!(s, 0);
    assert!(needs_dma);
    assert!(fifo.underruns >= 2);
}

#[test]
fn invalid_rates_step_cycles_odd_buffers_and_atomic_rollback() {
    for bad_rate in [0_u32, 1, 7_999, 192_001, u32::MAX] {
        assert_eq!(
            GbaApu::new(bad_rate),
            Err(GbaAudioError::InvalidSampleRate { rate: bad_rate })
        );
        let mut apu = GbaApu::default_32khz();
        let snap = apu.clone();
        assert_eq!(
            apu.set_sample_rate_hz(bad_rate),
            Err(GbaAudioError::InvalidSampleRate { rate: bad_rate })
        );
        assert_eq!(apu, snap);
        assert_eq!(
            GbaApu::export_stereo_pcm_audio(&[0, 0], bad_rate),
            Err(GbaAudioError::InvalidSampleRate { rate: bad_rate })
        );
    }

    let mut timers = GbaTimers::new();
    let mut apu = GbaApu::default_32khz();
    let mut out = [0_i16; 64];
    let t_snap = timers.clone();
    let a_snap = apu.clone();
    for bad_cycles in [0_u32, MAX_STEP_CYCLES + 1, u32::MAX] {
        assert_eq!(
            timers.step_cycles(bad_cycles),
            Err(GbaError::InvalidStepCycles { cycles: bad_cycles })
        );
        assert_eq!(timers, t_snap);
        assert_eq!(
            apu.step_and_decimate_into(&mut timers, bad_cycles, &mut out),
            Err(GbaAudioError::InvalidStepCycles { cycles: bad_cycles })
        );
        assert_eq!(apu, a_snap);
        assert_eq!(timers, t_snap);
    }

    // Odd-length stereo buffer fails atomically.
    let mut odd_buf = [0_i16; 3];
    assert_eq!(
        apu.step_and_decimate_into(&mut timers, 512, &mut odd_buf),
        Err(GbaAudioError::InvalidOutputBuffer { element_count: 3 })
    );
    assert_eq!(apu, a_snap);
    assert_eq!(timers, t_snap);

    // Bridge CPU step validates cycles & buffer upfront without advancing CPU PC.
    let mut sys = GbaAudioTimerSystem::default_32khz();
    let mut cpu = Arm7TdmiSimulator::new();
    cpu.load(&[0x00, 0x00, 0xA0, 0xE1], 0x0100, InstructionSet::Arm)
        .unwrap();
    let pc_before = cpu.state().registers.pc;
    assert_eq!(
        sys.bridge_step_cpu_and_devices(&mut cpu, 0, &mut out),
        Err(Arm7AudioError::Audio(GbaAudioError::InvalidStepCycles {
            cycles: 0
        }))
    );
    assert_eq!(cpu.state().registers.pc, pc_before);
    assert_eq!(
        sys.bridge_step_cpu_and_devices(&mut cpu, CYCLES_PER_SCANLINE, &mut odd_buf),
        Err(Arm7AudioError::Audio(GbaAudioError::InvalidOutputBuffer {
            element_count: 3
        }))
    );
    assert_eq!(cpu.state().registers.pc, pc_before);

    // Out-of-range MMIO BusFaults & Warrant bounds.
    assert!(apu.read_u16(0x0400_005E).is_err());
    assert!(timers.read_u16(0x0400_0110).is_err());
    assert!(validate_audio_step_cycles(0).is_err());
    assert!(validate_audio_step_cycles(MAX_STEP_CYCLES + 1).is_err());
    assert!(validate_audio_sample_rate(MIN_SAMPLE_RATE_HZ - 1).is_err());
    assert!(validate_audio_sample_rate(MAX_SAMPLE_RATE_HZ + 1).is_err());
    assert!(validate_audio_mmio_alignment(REG_FIFO_A + 1, 2).is_err());
    assert!(validate_timer_prescaler(4, 0).is_err());
    assert!(validate_timer_prescaler(0, 4).is_err());
    assert!(validate_soundbias_level(SOUNDBIAS_MAX + 1).is_err());
    assert!(validate_fifo_refill_needed(FIFO_CAPACITY_BYTES + 1).is_err());
}

#[test]
fn seeded_2000_case_hostile_fuzz_campaign() {
    let mut rng = SplitMix64(0x2026_1129_6A09_E667);
    let mut sys = GbaAudioTimerSystem::default_32khz();
    let mut cpu = Arm7TdmiSimulator::new();
    let mut stereo = [0_i16; 256];

    for case in 0..2_000_usize {
        match case % 5 {
            0 => {
                // Random MMIO reads & writes across Audio, Timers, DMA, PPU, and random 32-bit addresses.
                let addr = match rng.next_u32() % 5 {
                    0 => 0x0400_0060_u32.wrapping_add(rng.next_u32() % 0x58),
                    1 => 0x0400_0100_u32.wrapping_add(rng.next_u32() % 0x18),
                    2 => 0x0400_0200_u32.wrapping_add(rng.next_u32() % 0x10),
                    3 => rng.next_u32() % 70_000,
                    _ => rng.next_u32(),
                };
                let res16 = sys.bridge_write_u16(&mut cpu, addr, rng.next_u16());
                if (addr & 1) != 0 {
                    assert_eq!(
                        res16,
                        Err(GbaError::UnalignedAccess {
                            address: addr,
                            width: 2
                        })
                    );
                }
                let res32 = sys.bridge_read_u32(&cpu, addr);
                if (addr & 3) != 0 {
                    assert_eq!(
                        res32,
                        Err(GbaError::UnalignedAccess {
                            address: addr,
                            width: 4
                        })
                    );
                }
            }
            1 => {
                // Random step_cycles (valid + hostile) against bridge_step_devices_and_audio.
                let cycles = match rng.next_u32() % 4 {
                    0 => 0,
                    1 => MAX_STEP_CYCLES.saturating_add(1 + (rng.next_u32() % 500_000)),
                    2 => u32::MAX,
                    _ => 1 + (rng.next_u32() % 8_000),
                };
                let res = sys.bridge_step_devices_and_audio(&mut cpu, cycles, &mut stereo);
                if cycles == 0 || cycles > MAX_STEP_CYCLES {
                    assert_eq!(res, Err(GbaAudioError::InvalidStepCycles { cycles }));
                } else {
                    assert!(matches!(
                        res,
                        Ok(_)
                            | Err(GbaAudioError::UnalignedAccess { .. })
                            | Err(GbaAudioError::BusFault { .. })
                    ));
                }
            }
            2 => {
                // Fuzz DirectSound FIFO A/B, SOUNDCNT_H, SOUNDBIAS clamping.
                let _ = sys.apu.write_u16(REG_SOUNDCNT_X, rng.next_u16());
                let _ = sys.apu.write_u16(REG_SOUNDCNT_H, rng.next_u16());
                let _ = sys.apu.write_u16(REG_SOUNDBIAS, rng.next_u16());
                assert!(sys.apu.soundbias_level() <= SOUNDBIAS_MAX);
                let _ = sys.apu.write_u32(REG_FIFO_A, rng.next_u32());
                let _ = sys.apu.write_u32(REG_FIFO_B, rng.next_u32());
                assert!(sys.apu.fifo_a.depth() <= FIFO_CAPACITY_BYTES);
                assert!(sys.apu.fifo_b.depth() <= FIFO_CAPACITY_BYTES);
            }
            3 => {
                // Fuzz Timer 0..3 registers & cascade stepping.
                let t_addr = REG_TM0CNT_L + ((rng.next_u32() % 4) * 4);
                let _ = sys.timers.write_u32(t_addr, rng.next_u32());
                let c = 1 + (rng.next_u32() % 4_096);
                assert!(sys.timers.step_cycles(c).is_ok());
            }
            _ => {
                // Fuzz Warrant contract validators and sample rate boundaries.
                let _ = validate_audio_step_cycles(rng.next_u32());
                let _ = validate_audio_sample_rate(rng.next_u32() % 250_000);
                let _ =
                    validate_audio_mmio_alignment(rng.next_u32(), (rng.next_u32() as usize) % 6);
                let _ = validate_timer_prescaler(
                    (rng.next_u32() as usize) % 6,
                    (rng.next_u32() % 6) as u8,
                );
                let _ = validate_soundbias_level(rng.next_u16() & 0x07FF);
                let _ = validate_fifo_refill_needed((rng.next_u32() as usize) % 48);
            }
        }
    }
}

#[test]
fn pub_field_mutation_and_high_rate_ring_buffer_regressions() {
    // 1. CWE-125: Mutating pub sample_index / playing_bank on DmgWaveChannel must never OOB panic.
    let mut apu = GbaApu::default_32khz();
    apu.dmg.ch3.enabled = true;
    apu.dmg.ch3.dac_enabled = true;
    apu.dmg.ch3.volume_code = 1;
    apu.dmg.ch3.sample_index = 255;
    apu.dmg.ch3.playing_bank = 255;
    apu.dmg.ch3.wave_ram.fill(0xA5);
    let _ = apu.dmg.ch3.sample_signed();

    // 2. CWE-369: Mutating pub sample_rate_hz = 0 must not div-by-zero panic in step_single_event,
    //    and bridge_step_cpu_and_devices must reject invalid sample_rate_hz before stepping CPU.
    let mut timers = GbaTimers::new();
    let mut stereo = [0_i16; 64];
    apu.sample_rate_hz = 0;
    let ev = apu.step_single_event(&mut timers, 512, &mut stereo, 0);
    assert!(ev.cycles_consumed >= 1);

    let mut sys = GbaAudioTimerSystem::default_32khz();
    let mut cpu = Arm7TdmiSimulator::new();
    cpu.load(&[0x00, 0x00, 0xA0, 0xE1], 0x0100, InstructionSet::Arm)
        .unwrap();
    let pc_before = cpu.state().registers.pc;
    sys.apu.sample_rate_hz = 0;
    assert_eq!(
        sys.bridge_step_cpu_and_devices(&mut cpu, CYCLES_PER_SCANLINE, &mut stereo),
        Err(Arm7AudioError::Audio(GbaAudioError::InvalidSampleRate {
            rate: 0
        }))
    );
    assert_eq!(cpu.state().registers.pc, pc_before);

    // 3. CWE-190: Mutating pub sweep_shift >= 16 on DmgPulseChannel must not shift-overflow panic.
    let mut sweep_apu = GbaApu::default_32khz();
    let mut sweep_timers = GbaTimers::new();
    sweep_apu.master_enabled = true;
    sweep_apu.dmg.ch1.enabled = true;
    sweep_apu.dmg.ch1.dac_enabled = true;
    sweep_apu.dmg.ch1.sweep_enabled = true;
    sweep_apu.dmg.ch1.sweep_period = 1;
    sweep_apu.dmg.ch1.sweep_shift = 16;
    sweep_apu.dmg.ch1.sweep_shadow = 1024;
    let mut out = [0_i16; 1024];
    assert!(sweep_apu
        .step_and_decimate_into(&mut sweep_timers, 131_072, &mut out)
        .is_ok());

    // 4. High sample rate (192_000 Hz) in push_stereo_to_ring_buffers must not drop frames.
    let mut hi_apu = GbaApu::new(MAX_SAMPLE_RATE_HZ).unwrap();
    let mut hi_timers = GbaTimers::new();
    let mut left_ring = PcmRingBuffer::<512>::empty();
    let mut right_ring = PcmRingBuffer::<512>::empty();
    let sum = hi_apu
        .push_stereo_to_ring_buffers(&mut hi_timers, 16_384, &mut left_ring, &mut right_ring)
        .unwrap();
    assert_eq!(sum.stereo_frames_written, 187);
    assert_eq!(left_ring.len(), 187);
    assert_eq!(right_ring.len(), 187);
}
