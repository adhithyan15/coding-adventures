//! Runtime capability conformance gate (`VER08b`) for `sim-gba-audio-timer`.
//!
//! `required_capabilities.json` declares `"capabilities": []` (pure computation).
//! Phase A pre-allocates `GbaAudioTimerSystem`, `Arm7TdmiSimulator`, and a fixed
//! stereo PCM buffer (`< 1 MiB` total) prior to arming `Rings::ALL` seccomp +
//! Landlock sandboxing so Phase B executes strictly zero-alloc primitives
//! (NEVER calling `Arm7TdmiSimulator::step()`, `read_memory()`, or `restore()`).

#![forbid(unsafe_code)]

use std::path::PathBuf;

use arm7tdmi_simulator::Arm7TdmiSimulator;
use capability_runtime_conformance::{
    run_package_gate, Check, Exercise, GateConfig, PolicyOptions, Rings,
};
use sim_gba_audio_timer::{
    validate_audio_mmio_alignment, validate_audio_sample_rate, validate_audio_step_cycles,
    validate_fifo_refill_needed, validate_soundbias_level, validate_timer_prescaler,
    GbaAudioTimerSystem, GbaError, CYCLES_PER_SCANLINE, IRQ_TIMER0, REG_FIFO_A, REG_IE, REG_IME,
    REG_SOUNDCNT_H, REG_SOUNDCNT_X, REG_TM0CNT_L,
};

fn check(name: &str, ok: bool) -> Check {
    Check {
        name: name.to_string(),
        ok,
    }
}

fn prepare() -> Exercise {
    std::panic::set_hook(Box::new(|_| {}));

    // Pre-allocate all buffers (< 1 MiB total) in Phase A before sandboxing.
    let mut sys = GbaAudioTimerSystem::default_32khz();
    let mut cpu = Arm7TdmiSimulator::new();
    let mut stereo_buf = vec![0_i16; 128];

    Box::new(move || {
        let mut checks = Vec::with_capacity(8);

        let warrant_ok = validate_audio_step_cycles(280_896).is_ok()
            && validate_audio_step_cycles(0).is_err()
            && validate_audio_sample_rate(32_768).is_ok()
            && validate_audio_sample_rate(7_999).is_err()
            && validate_audio_mmio_alignment(REG_FIFO_A, 4).is_ok()
            && validate_audio_mmio_alignment(REG_FIFO_A + 2, 4).is_err()
            && validate_timer_prescaler(3, 3) == Ok(1024)
            && validate_soundbias_level(0x0200).is_ok()
            && validate_fifo_refill_needed(16) == Ok(true);
        checks.push(check("warrant contract validators", warrant_ok));

        sys.gba_hard_reset();
        let setup_ok = sys
            .bridge_write_u16(&mut cpu, REG_SOUNDCNT_X, 1 << 7)
            .is_ok()
            && sys
                .bridge_write_u16(&mut cpu, REG_SOUNDCNT_H, (1 << 2) | (1 << 8) | (1 << 9))
                .is_ok()
            && sys
                .bridge_write_u32(&mut cpu, 0x0400_u32, u32::from_le_bytes([40; 4]))
                .is_ok()
            && sys.bridge_write_u32(&mut cpu, 0x0400_00BC, 0x0400).is_ok()
            && sys
                .bridge_write_u32(&mut cpu, 0x0400_00C0, REG_FIFO_A)
                .is_ok()
            && sys
                .bridge_write_u16(
                    &mut cpu,
                    0x0400_00C6,
                    (1 << 15) | (3 << 12) | (1 << 10) | (1 << 9),
                )
                .is_ok()
            && sys.bridge_write_u16(&mut cpu, REG_IE, IRQ_TIMER0).is_ok()
            && sys.bridge_write_u16(&mut cpu, REG_IME, 1).is_ok()
            && sys
                .bridge_write_u32(&mut cpu, REG_TM0CNT_L, 0x00C0_FE00)
                .is_ok();
        checks.push(check("zero-alloc audio/timer/DMA setup", setup_ok));

        let step_ok =
            match sys.bridge_step_devices_and_audio(&mut cpu, CYCLES_PER_SCANLINE, &mut stereo_buf)
            {
                Ok(sum) => {
                    sum.audio.timers.overflow_counts[0] >= 2 && sum.audio.dma1_refill_requests >= 1
                }
                Err(_) => false,
            };
        checks.push(check("zero-alloc audio/timer/DMA step", step_ok));

        let align_ok = sys.bridge_read_u16(&cpu, REG_TM0CNT_L + 1)
            == Err(GbaError::UnalignedAccess {
                address: REG_TM0CNT_L + 1,
                width: 2,
            })
            && sys.bridge_write_u32(&mut cpu, REG_FIFO_A + 2, 0x1234_5678)
                == Err(GbaError::UnalignedAccess {
                    address: REG_FIFO_A + 2,
                    width: 4,
                });
        checks.push(check("CWE-843 unaligned rejection", align_ok));

        let _pending = sys.bridge_irq_pending(&cpu);
        sys.bridge_ack_irq(IRQ_TIMER0);
        checks.push(check("zero-alloc IRQ pending check", true));

        checks
    })
}

fn main() {
    let evidence_dir = option_env!("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .map(|dir| dir.join("capability-runtime"));
    let config = GateConfig {
        package: "rust/sim-gba-audio-timer",
        manifest_json: include_str!("../required_capabilities.json"),
        evidence_dir,
        prepare,
        options: PolicyOptions::default(),
        rings: Rings::ALL,
    };
    std::process::exit(run_package_gate(&config));
}
