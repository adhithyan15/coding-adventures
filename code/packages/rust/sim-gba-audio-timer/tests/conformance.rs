//! Hardware conformance and integration test suite for `sim-gba-audio-timer` (`GAME29b`).

#![forbid(unsafe_code)]

use std::mem::size_of;

use arm7tdmi_simulator::{Arm7TdmiSimulator, InstructionSet, Mode, CPSR_I, CPSR_T};
use sim_gba_audio_timer::{
    validate_audio_mmio_alignment, validate_audio_sample_rate, validate_audio_step_cycles,
    validate_fifo_refill_needed, validate_soundbias_level, validate_timer_prescaler,
    DirectSoundFifo, DmaController, DmgSoundUnit, GbaApu, GbaAudioError, GbaAudioTimerSystem,
    GbaError, GbaMemoryBus, GbaTimers, PcmRingBuffer, PureCapabilities, RealtimeMixerState,
    CYCLES_PER_FRAME, CYCLES_PER_SCANLINE, DEFAULT_SAMPLE_RATE_HZ, DEFAULT_SOUNDBIAS,
    FIFO_CAPACITY_BYTES, IRQ_DMA1, IRQ_DMA2, IRQ_TIMER0, IRQ_TIMER1, IRQ_TIMER2, IRQ_TIMER3,
    MAX_SAMPLE_RATE_HZ, MAX_STEP_CYCLES, MIN_SAMPLE_RATE_HZ, REG_FIFO_A, REG_FIFO_B, REG_IE,
    REG_IF, REG_IME, REG_SOUND1CNT_H, REG_SOUND1CNT_L, REG_SOUND1CNT_X, REG_SOUND2CNT_H,
    REG_SOUND2CNT_L, REG_SOUND3CNT_H, REG_SOUND3CNT_L, REG_SOUND3CNT_X, REG_SOUND4CNT_H,
    REG_SOUND4CNT_L, REG_SOUNDBIAS, REG_SOUNDCNT_H, REG_SOUNDCNT_L, REG_SOUNDCNT_X, REG_TM0CNT_H,
    REG_TM0CNT_L, REG_TM1CNT_L, REG_TM2CNT_L, REG_TM3CNT_L, REG_WAVE_RAM_BASE, SOUNDBIAS_MAX,
};

struct FlatRamBus {
    ram: Vec<u8>,
}

impl FlatRamBus {
    fn new() -> Self {
        Self {
            ram: vec![0_u8; 64 * 1024],
        }
    }
}

impl GbaMemoryBus for FlatRamBus {
    fn read_u16(&mut self, addr: u32) -> Result<u16, GbaError> {
        let idx = addr as usize;
        if idx + 1 >= self.ram.len() {
            return Err(GbaError::BusFault { address: addr });
        }
        Ok(u16::from_le_bytes([self.ram[idx], self.ram[idx + 1]]))
    }

    fn write_u16(&mut self, addr: u32, value: u16) -> Result<(), GbaError> {
        let idx = addr as usize;
        if idx + 1 >= self.ram.len() {
            return Err(GbaError::BusFault { address: addr });
        }
        let b = value.to_le_bytes();
        self.ram[idx] = b[0];
        self.ram[idx + 1] = b[1];
        Ok(())
    }

    fn read_u32(&mut self, addr: u32) -> Result<u32, GbaError> {
        let idx = addr as usize;
        if idx + 3 >= self.ram.len() {
            return Err(GbaError::BusFault { address: addr });
        }
        Ok(u32::from_le_bytes([
            self.ram[idx],
            self.ram[idx + 1],
            self.ram[idx + 2],
            self.ram[idx + 3],
        ]))
    }

    fn write_u32(&mut self, addr: u32, value: u32) -> Result<(), GbaError> {
        let idx = addr as usize;
        if idx + 3 >= self.ram.len() {
            return Err(GbaError::BusFault { address: addr });
        }
        self.ram[idx..idx + 4].copy_from_slice(&value.to_le_bytes());
        Ok(())
    }
}

#[test]
fn warrant_ops_and_compact_stack_footprint() {
    let _cap = PureCapabilities;
    assert!(size_of::<GbaTimers>() <= 8192);
    assert!(size_of::<DirectSoundFifo>() <= 8192);
    assert!(size_of::<DmgSoundUnit>() <= 8192);
    assert!(size_of::<GbaApu>() <= 8192);
    assert!(size_of::<GbaAudioTimerSystem>() <= 8192);

    assert_eq!(validate_audio_step_cycles(1), Ok(true));
    assert_eq!(validate_audio_step_cycles(CYCLES_PER_FRAME), Ok(true));
    assert_eq!(validate_audio_step_cycles(MAX_STEP_CYCLES), Ok(true));
    assert_eq!(
        validate_audio_step_cycles(0),
        Err(GbaAudioError::InvalidStepCycles { cycles: 0 })
    );

    assert_eq!(validate_audio_sample_rate(MIN_SAMPLE_RATE_HZ), Ok(true));
    assert_eq!(validate_audio_sample_rate(DEFAULT_SAMPLE_RATE_HZ), Ok(true));
    assert_eq!(validate_audio_sample_rate(MAX_SAMPLE_RATE_HZ), Ok(true));
    assert_eq!(
        validate_audio_sample_rate(7_999),
        Err(GbaAudioError::InvalidSampleRate { rate: 7_999 })
    );

    assert_eq!(validate_audio_mmio_alignment(REG_FIFO_A, 4), Ok(true));
    assert_eq!(
        validate_audio_mmio_alignment(REG_FIFO_A + 2, 4),
        Err(GbaAudioError::UnalignedAccess {
            address: REG_FIFO_A + 2,
            width: 4
        })
    );

    assert_eq!(validate_timer_prescaler(0, 0), Ok(1));
    assert_eq!(validate_timer_prescaler(1, 1), Ok(64));
    assert_eq!(validate_timer_prescaler(2, 2), Ok(256));
    assert_eq!(validate_timer_prescaler(3, 3), Ok(1024));
    assert_eq!(
        validate_timer_prescaler(4, 0),
        Err(GbaAudioError::InvalidTimerChannel { channel: 4 })
    );

    assert_eq!(validate_soundbias_level(DEFAULT_SOUNDBIAS), Ok(true));
    assert_eq!(validate_soundbias_level(SOUNDBIAS_MAX), Ok(true));
    assert_eq!(
        validate_soundbias_level(SOUNDBIAS_MAX + 1),
        Err(GbaAudioError::InvalidSoundBias {
            bias: SOUNDBIAS_MAX + 1
        })
    );

    assert_eq!(validate_fifo_refill_needed(16), Ok(true));
    assert_eq!(validate_fifo_refill_needed(17), Ok(false));
    assert_eq!(
        validate_fifo_refill_needed(FIFO_CAPACITY_BYTES + 1),
        Err(GbaAudioError::FifoOverflow {
            depth: FIFO_CAPACITY_BYTES + 1
        })
    );
}

#[test]
fn hardware_timers_prescalers_cascade_and_irq_bits() {
    let mut timers = GbaTimers::new();

    // Timer 0: reload 0xFFFC (4 ticks to overflow), prescaler 64, IRQ enabled -> 256 cycles/overflow.
    timers.write_u32(REG_TM0CNT_L, 0x00C1_FFFC).unwrap();
    // Timer 1: cascade mode (bit 2), reload 0xFFFE (2 overflows of Timer 0 to overflow), IRQ enabled.
    timers.write_u32(REG_TM1CNT_L, 0x00C4_FFFE).unwrap();
    // Timer 2: cascade mode (bit 2), reload 0xFFFF (1 overflow of Timer 1 to overflow), IRQ enabled.
    timers.write_u32(REG_TM2CNT_L, 0x00C4_FFFF).unwrap();
    // Timer 3: prescaler 1024, reload 0xFFFF, IRQ enabled -> 1024 cycles/overflow.
    timers.write_u32(REG_TM3CNT_L, 0x00C3_FFFF).unwrap();

    // Also verify Timer 0 ignores cascade bit 2 if written.
    assert!(!timers.channels[0].cascade(0));
    assert_eq!(timers.read_u16(REG_TM0CNT_L).unwrap(), 0xFFFC);

    // Step 512 cycles: Timer 0 overflows twice -> Timer 1 overflows once -> Timer 2 overflows once.
    let res = timers.step_cycles(512).unwrap();
    assert_eq!(res.overflow_counts[0], 2);
    assert_eq!(res.overflow_counts[1], 1);
    assert_eq!(res.overflow_counts[2], 1);
    assert_eq!(res.overflow_counts[3], 0);
    assert_eq!(res.irq_flags, IRQ_TIMER0 | IRQ_TIMER1 | IRQ_TIMER2);
    assert_eq!(timers.read_u16(REG_TM0CNT_L).unwrap(), 0xFFFC);
    assert_eq!(timers.read_u16(REG_TM1CNT_L).unwrap(), 0xFFFE);
    assert_eq!(timers.read_u16(REG_TM2CNT_L).unwrap(), 0xFFFF);

    // Step another 512 cycles (total 1024): Timer 3 (prescaler 1024) overflows.
    let res2 = timers.step_cycles(512).unwrap();
    assert_eq!(res2.overflow_counts[3], 1);
    assert_ne!(res2.irq_flags & IRQ_TIMER3, 0);

    // Prescaler 256 check after reset.
    timers.reset();
    timers.write_u16(REG_TM0CNT_L, 0xFFFF).unwrap();
    timers.write_u16(REG_TM0CNT_H, (1 << 7) | 2).unwrap();
    let res3 = timers.step_cycles(256).unwrap();
    assert_eq!(res3.overflow_counts[0], 1);
    assert_eq!(res3.irq_flags, 0); // IRQ not enabled
}

#[test]
fn directsound_fifo_ab_timer_dma1_dma2_refill_hook() {
    let mut apu = GbaApu::new(32_768).unwrap();
    let mut timers = GbaTimers::new();
    let mut dma = DmaController::new();
    let mut bus = FlatRamBus::new();

    // Master enable.
    apu.write_u16(REG_SOUNDCNT_X, 1 << 7).unwrap();
    // FIFO A: 100% vol (bit 2), Right+Left (bits 8,9), Timer 0 (bit 10 = 0), Reset FIFO A (bit 11).
    // FIFO B: 50% vol (bit 3 = 0), Right only (bit 12), Timer 1 (bit 14), Reset FIFO B (bit 15).
    apu.write_u16(
        REG_SOUNDCNT_H,
        (1 << 2) | (1 << 8) | (1 << 9) | (1 << 11) | (1 << 12) | (1 << 14) | (1 << 15),
    )
    .unwrap();
    assert_eq!(apu.fifo_a.depth(), 0);
    assert_eq!(apu.fifo_b.depth(), 0);

    // Preload 17 bytes into FIFO A (16 + 1) so first Timer 0 overflow drops depth to 16 -> DMA1 refill!
    for w in 0..4_u32 {
        let word = u32::from_le_bytes([40, 40, 40, 40]);
        apu.write_u32(REG_FIFO_A, word).unwrap();
        let _ = w;
    }
    apu.fifo_a.try_push_i8(40).unwrap();
    assert_eq!(apu.fifo_a.depth(), 17);

    // Preload 17 bytes into FIFO B (-60).
    for _ in 0..4 {
        apu.write_u32(REG_FIFO_B, u32::from_le_bytes([(-60_i8) as u8; 4]))
            .unwrap();
    }
    apu.fifo_b.try_push_i8(-60).unwrap();

    // Populate source audio stream in FlatRamBus at 0x0100 (for DMA1 -> FIFO A) and 0x0200 (for DMA2 -> FIFO B).
    for i in 0..8_u32 {
        bus.write_u32(0x0100 + i * 4, u32::from_le_bytes([64; 4]))
            .unwrap();
        bus.write_u32(0x0200 + i * 4, u32::from_le_bytes([(-32_i8) as u8; 4]))
            .unwrap();
    }

    // Arm DMA1 (FIFO A) and DMA2 (FIFO B) in Special Timing + Repeat + 32-bit + IRQ.
    dma.write_u32(0x0400_00BC, 0x0100).unwrap();
    dma.write_u32(0x0400_00C0, REG_FIFO_A).unwrap();
    dma.write_u16(0x0400_00C4, 0).unwrap();
    dma.write_u16(
        0x0400_00C6,
        (1 << 15) | (1 << 14) | (3 << 12) | (1 << 10) | (1 << 9),
    )
    .unwrap();

    dma.write_u32(0x0400_00C8, 0x0200).unwrap();
    dma.write_u32(0x0400_00CC, REG_FIFO_B).unwrap();
    dma.write_u16(0x0400_00D0, 0).unwrap();
    dma.write_u16(
        0x0400_00D2,
        (1 << 15) | (1 << 14) | (3 << 12) | (1 << 10) | (1 << 9),
    )
    .unwrap();

    // Configure Timer 0 & Timer 1: reload = 0xFE00 (512 cycles @ div1 => 32,768 Hz).
    timers.write_u32(REG_TM0CNT_L, 0x0080_FE00).unwrap();
    timers.write_u32(REG_TM1CNT_L, 0x0080_FE00).unwrap();

    let mut out = [0_i16; 128];
    let sum = apu
        .step_with_dma_into(&mut timers, &mut dma, &mut bus, 1_024, &mut out)
        .unwrap();

    // First overflow dropped 17 -> 16, firing DMA1 & DMA2 (+16 bytes -> 32), second overflow -> 31.
    assert_eq!(sum.dma1_refill_requests, 1);
    assert_eq!(sum.dma2_refill_requests, 1);
    assert_eq!(sum.dma_words_transferred, 8); // 4 words DMA1 + 4 words DMA2
    assert_eq!(sum.dma_irq_flags, IRQ_DMA1 | IRQ_DMA2);
    assert_eq!(apu.fifo_a.depth(), 31);
    assert_eq!(apu.fifo_b.depth(), 31);
    assert_eq!(sum.stereo_frames_written, 2);

    // Frame 0 (cycles 0..512) ran before Timer 0/1 first overflowed; Frame 1 (cycles 512..1024)
    // captures the latched samples (+40 on A, -60 on B):
    // Left receives FIFO A (100% = +80 -> 80*64 = 5120);
    // Right receives FIFO A (+80) + FIFO B (50% = -60) = +20 -> 20*64 = 1280.
    assert_eq!(out[2], 5_120);
    assert_eq!(out[3], 1_280);
}

#[test]
fn dmg_channels_1_to_4_dual_wave_ram_and_soundcnt_x_power_gating() {
    let mut apu = GbaApu::new(32_768).unwrap();
    let mut timers = GbaTimers::new();

    apu.write_u16(REG_SOUNDCNT_X, 1 << 7).unwrap();
    // Enable all 4 DMG channels L+R, max DMG volume 7/7, 100% DMG mixing ratio (bits 0..1 = 2).
    apu.write_u16(REG_SOUNDCNT_L, 0xFF77).unwrap();
    apu.write_u16(REG_SOUNDCNT_H, 0x0002).unwrap();

    // CH1: Sweep period 1, shift 1, add (negate=0); 50% duty, env vol 12; freq 1024 (1024+512 <= 2047), trigger.
    apu.write_u16(REG_SOUND1CNT_L, (1 << 4) | 1).unwrap();
    apu.write_u16(REG_SOUND1CNT_H, (2 << 6) | (12 << 8))
        .unwrap();
    apu.write_u16(REG_SOUND1CNT_X, (1 << 15) | 1024).unwrap();

    // CH2: 50% duty, env vol 10, freq 1024, trigger.
    apu.write_u16(REG_SOUND2CNT_L, (2 << 6) | (10 << 8))
        .unwrap();
    apu.write_u16(REG_SOUND2CNT_H, (1 << 15) | 1024).unwrap();

    // CH3: Dual-bank Wave RAM. Currently playing bank 0, so CPU writes bank 1 (all 0xFF),
    // then selects bank 1 for playback and enables 64-sample mode (bit 5) + force 75% vol (bit 15).
    for off in (0..16).step_by(2) {
        apu.write_u16(REG_WAVE_RAM_BASE + off, 0xFF_FF).unwrap();
    }
    apu.write_u16(REG_SOUND3CNT_L, (1 << 7) | (1 << 6) | (1 << 5))
        .unwrap();
    apu.write_u16(REG_SOUND3CNT_H, 1 << 15).unwrap();
    apu.write_u16(REG_SOUND3CNT_X, (1 << 15) | 1800).unwrap();

    // Verify CPU now reads bank 0 (zeros) while bank 1 plays!
    assert_eq!(apu.read_u16(REG_WAVE_RAM_BASE).unwrap(), 0x0000);

    // CH4: Noise 7-bit LFSR, env vol 8, divisor 1, shift 1, trigger.
    apu.write_u16(REG_SOUND4CNT_L, 8 << 12).unwrap();
    apu.write_u16(REG_SOUND4CNT_H, (1 << 15) | (1 << 4) | (1 << 3) | 1)
        .unwrap();

    // Verify SOUNDCNT_X shows master + CH1..4 active.
    assert_eq!(apu.read_u16(REG_SOUNDCNT_X).unwrap() & 0x008F, 0x008F);

    let mut stereo = [0_i16; 128];
    let sum = apu
        .step_and_decimate_into(&mut timers, 32_768, &mut stereo)
        .unwrap();
    assert_eq!(sum.stereo_frames_written, 64);
    assert!(stereo.iter().any(|&s| s != 0));

    // Verify sweep increased CH1 frequency after 512 Hz step 2 (at 3*32768 cycles).
    let freq_before = apu.dmg.ch1.frequency;
    let mut scratch = [0_i16; 256];
    apu.step_and_decimate_into(&mut timers, 3 * 32_768, &mut scratch)
        .unwrap();
    assert!(apu.dmg.ch1.frequency > freq_before);

    // Disable SOUNDCNT_X bit 7: zeroes DMG registers, preserves Wave RAM!
    apu.write_u16(REG_SOUNDCNT_X, 0).unwrap();
    assert_eq!(apu.read_u16(REG_SOUNDCNT_X).unwrap(), 0);
    assert_eq!(apu.read_u16(REG_SOUNDCNT_L).unwrap(), 0);
    // Bank select reset to 0, so CPU accesses bank 1 where we wrote 0xFFFF.
    assert_eq!(apu.read_u16(REG_WAVE_RAM_BASE).unwrap(), 0xFFFF);
}

#[test]
fn soundbias_clamping_decimation_rates_and_audio_crates_integration() {
    // Verify SOUNDBIAS clamping on MMIO write (0..=0x3FF + resolution bits 14..=15).
    let mut apu = GbaApu::new(48_000).unwrap();
    let mut timers = GbaTimers::new();
    apu.write_u16(REG_SOUNDCNT_X, 1 << 7).unwrap();
    apu.write_u16(REG_SOUNDBIAS, 0x0500).unwrap();
    assert_eq!(apu.soundbias_level(), SOUNDBIAS_MAX);
    apu.write_u16(REG_SOUNDBIAS, 0x4200).unwrap();
    assert_eq!(apu.read_u16(REG_SOUNDBIAS).unwrap(), 0x4200);
    assert_eq!(apu.soundbias_level(), 0x0200);

    // Bias = 0 clamps negative DirectSound samples to 0 (half-wave clipping).
    apu.write_u16(REG_SOUNDBIAS, 0x0000).unwrap();
    apu.write_u16(REG_SOUNDCNT_H, (1 << 2) | (1 << 8) | (1 << 9))
        .unwrap();
    apu.fifo_a.latched_sample = -100;
    assert_eq!(apu.mix_instant_stereo(), (0, 0));

    // Restore midpoint bias 0x0200 -> full negative excursion preserved.
    apu.write_u16(REG_SOUNDBIAS, DEFAULT_SOUNDBIAS).unwrap();
    assert_eq!(apu.mix_instant_stereo(), (-200 * 64, -200 * 64));

    // Deterministic decimation across validated rates into PcmRingBuffer & PcmAudio.
    let mut left_ring = PcmRingBuffer::<256>::empty();
    let mut right_ring = PcmRingBuffer::<256>::empty();
    let sum = apu
        .push_stereo_to_ring_buffers(&mut timers, 40_000, &mut left_ring, &mut right_ring)
        .unwrap();
    assert!(sum.stereo_frames_written > 100);
    assert_eq!(left_ring.len(), sum.stereo_frames_written);
    assert_eq!(right_ring.len(), sum.stereo_frames_written);

    let mut mono = vec![0_i16; left_ring.len()];
    let popped = left_ring.pop_slice(&mut mono);
    assert_eq!(popped, mono.len());

    // realtime mixer integration
    let mut mixer = RealtimeMixerState::new(48_000).unwrap();
    mixer.allocate_voice(1, 10, 65_536, false).unwrap();
    let mut mixed_out = vec![0_i16; mono.len()];
    let n = GbaApu::mix_with_realtime_mixer(&mut mixer, &[&mono], &mut mixed_out).unwrap();
    assert_eq!(n, mono.len());

    // pcm-audio stereo export integration
    let mut stereo_buf = vec![0_i16; mono.len() * 2];
    for (i, &s) in mono.iter().enumerate() {
        stereo_buf[i * 2] = s;
        stereo_buf[i * 2 + 1] = s;
    }
    let pcm = GbaApu::export_stereo_pcm_audio(&stereo_buf, 48_000).unwrap();
    assert_eq!(pcm.sample_count(), stereo_buf.len());
    assert_eq!(pcm.format().channel_count(), 2);
}

#[test]
fn arm7_bridge_audio_timer_dma_and_irq_vectoring() {
    let mut sys = GbaAudioTimerSystem::new(32_768).unwrap();
    let mut cpu = Arm7TdmiSimulator::new();

    // Load tiny ARM program at 0x0100: MOV R0, #77 (0xE3A0004D) + B . (0xEAFFFFFE)
    let prog = [0x4D, 0x00, 0xA0, 0xE3, 0xFE, 0xFF, 0xFF, 0xEA];
    cpu.load(&prog, 0x0100, InstructionSet::Arm).unwrap();

    let mut st = cpu.get_state();
    st.cpsr &= !(CPSR_I | CPSR_T);
    cpu.restore(st).unwrap();

    // Write 16-byte DirectSound payload in CPU RAM at 0x0400.
    for i in 0..4_u32 {
        sys.bridge_write_u32(&mut cpu, 0x0400 + i * 4, u32::from_le_bytes([50; 4]))
            .unwrap();
    }

    // Enable Sound Master, FIFO A on Timer 0, 100% vol, L+R.
    sys.bridge_write_u16(&mut cpu, REG_SOUNDCNT_X, 1 << 7)
        .unwrap();
    sys.bridge_write_u16(&mut cpu, REG_SOUNDCNT_H, (1 << 2) | (1 << 8) | (1 << 9))
        .unwrap();

    // Configure DMA1 (Special timing, Repeat, 32-bit) from 0x0400 -> REG_FIFO_A.
    sys.bridge_write_u32(&mut cpu, 0x0400_00BC, 0x0400).unwrap();
    sys.bridge_write_u32(&mut cpu, 0x0400_00C0, REG_FIFO_A)
        .unwrap();
    sys.bridge_write_u16(&mut cpu, 0x0400_00C4, 0).unwrap();
    sys.bridge_write_u16(
        &mut cpu,
        0x0400_00C6,
        (1 << 15) | (3 << 12) | (1 << 10) | (1 << 9),
    )
    .unwrap();

    // Enable Timer 0 IRQ in IE + IME and Timer 0 at 512 cycles (0xFE00, IRQ enabled).
    sys.bridge_write_u16(&mut cpu, REG_IE, IRQ_TIMER0).unwrap();
    sys.bridge_write_u16(&mut cpu, REG_IME, 1).unwrap();
    sys.bridge_write_u32(&mut cpu, REG_TM0CNT_L, 0x00C0_FE00)
        .unwrap();

    let mut stereo = [0_i16; 64];
    let s1 = sys
        .bridge_step_cpu_and_devices(&mut cpu, CYCLES_PER_SCANLINE, &mut stereo)
        .unwrap();
    assert_eq!(cpu.read_register(0).unwrap(), 77);
    assert!(s1.audio.timers.overflow_counts[0] >= 2);
    assert!(s1.audio.dma1_refill_requests >= 1);
    assert!(s1.audio.dma_words_transferred >= 4);
    assert!(s1.irq_pending_for_cpu);
    assert_ne!(sys.irqs.if_reg & IRQ_TIMER0, 0);

    // Vector CPU to 0x0000_0018 in Mode::Irq with CPSR.I set.
    assert!(sys.bridge_vector_irq_if_pending(&mut cpu).unwrap());
    assert_eq!(cpu.state().registers.pc, 0x0000_0018);
    assert_eq!(cpu.state().cpsr & 0x1F, Mode::Irq as u32);
    assert_ne!(cpu.state().cpsr & CPSR_I, 0);

    // Write-1-to-clear IF acknowledges Timer 0 IRQ.
    sys.bridge_write_u16(&mut cpu, REG_IF, IRQ_TIMER0).unwrap();
    assert_eq!(sys.bridge_read_u16(&cpu, REG_IF).unwrap() & IRQ_TIMER0, 0);
}
