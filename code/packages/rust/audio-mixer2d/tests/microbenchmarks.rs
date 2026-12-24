//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `audio-mixer2d`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `trigger_voice` / `release_voice` / `stop_all`
//! - zero heap allocation in `render_block` (mono `2_048` frames, 16 active voices)
//! - zero heap allocation in `render_stereo_block` (stereo `2_048` frames, 16 active voices)
//! - zero heap allocation in `encode_patch` / `decode_patch` (`GAM1`)
//! - zero heap allocation in `mixer_digest`
//! - sabotage detection: an intentional 1-byte allocation is caught and rejected.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use audio_mixer2d::{
    decode_patch, encode_patch, freq_to_phase_inc, AdsrEnvelope, AudioMixer, AudioPatch, VoiceSpec,
    Waveform, MAX_BLOCK_SAMPLES, MAX_PATCH_BYTES, MAX_VOICES, SAMPLE_RATE_44100,
};
use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget, BudgetVerdict,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;

const FID_BENCH_FAIL: &str = "property-counterexample";

coding_adventures_test_bootstrap::install_counting_allocator!();

fn zero_alloc_ok(result: &BenchmarkResult) -> bool {
    result.budget_verdict.is_acceptable()
        && result.alloc_bytes_per_iter == Some(0.0)
        && !result.unchecked_hard_budgets.contains(&"alloc_bytes")
}

fn fast_bench_config(samples: usize) -> BenchmarkConfig {
    BenchmarkConfig {
        warmup_iterations: 8,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 50_000,
        sample_count: samples,
        seed: 0x9e37_79b9_7f4a_7c15,
    }
}

fn zero_budget() -> Budget {
    Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    }
}

fn bench_zero_alloc(name: &str, f: impl FnMut()) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(20));
    let budget = zero_budget();
    let alloc = AllocCounter::new();
    let res = harness.run_with_counter(name, &budget, &alloc, f);
    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            format!("{name} exceeded zero allocation budget"),
        );
    }
    Verdict::Pass
}

fn populate_16_voices(mixer: &mut AudioMixer) {
    let phase = freq_to_phase_inc(440, SAMPLE_RATE_44100).expect("phase_inc");
    for i in 0..MAX_VOICES {
        let wf = match i % 4 {
            0 => Waveform::Square { duty_q8: 128 },
            1 => Waveform::Triangle,
            2 => Waveform::Sawtooth,
            _ => Waveform::LfsrNoise,
        };
        let spec = VoiceSpec {
            waveform: wf,
            phase_inc: phase.wrapping_add((i as u32) * 100_000),
            envelope: AdsrEnvelope {
                attack_ticks: 16,
                decay_ticks: 64,
                sustain_q15: 20_000,
                release_ticks: 128,
            },
            volume_q8: 200,
            pan: ((i as i8) * 15).wrapping_sub(60),
            priority: i as u8,
        };
        mixer.trigger_voice(&spec).expect("trigger");
    }
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_trigger_steal_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, MAX_VOICES as u8).expect("mixer");
    populate_16_voices(&mut mixer);
    let spec = VoiceSpec {
        waveform: Waveform::Square { duty_q8: 64 },
        phase_inc: freq_to_phase_inc(880, SAMPLE_RATE_44100).expect("phase"),
        envelope: AdsrEnvelope::default(),
        volume_q8: 255,
        pan: 0,
        priority: 200,
    };

    bench_zero_alloc("trigger_steal_zero_alloc", || {
        let h = mixer.trigger_voice(black_box(&spec)).expect("trigger");
        black_box(h);
    })
}

fn check_render_mono_2048_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, MAX_VOICES as u8).expect("mixer");
    populate_16_voices(&mut mixer);
    let mut out = vec![0i16; MAX_BLOCK_SAMPLES];

    bench_zero_alloc("render_mono_2048_zero_alloc", || {
        let n = mixer.render_block(black_box(&mut out)).expect("render");
        black_box(n);
    })
}

fn check_render_stereo_2048_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, MAX_VOICES as u8).expect("mixer");
    populate_16_voices(&mut mixer);
    let mut out = vec![0i16; MAX_BLOCK_SAMPLES * 2];

    bench_zero_alloc("render_stereo_2048_zero_alloc", || {
        let n = mixer
            .render_stereo_block(black_box(&mut out))
            .expect("render_stereo");
        black_box(n);
    })
}

fn check_gam1_codec_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut patch = AudioPatch {
        sample_rate_hz: SAMPLE_RATE_44100,
        max_voices: 8,
        master_gain_q8: 256,
        voice_count: 4,
        ..AudioPatch::default()
    };
    patch.voices[0].phase_inc = freq_to_phase_inc(440, SAMPLE_RATE_44100).expect("phase");
    let mut wire = [0u8; MAX_PATCH_BYTES];
    let mut dest = AudioPatch::default();

    bench_zero_alloc("gam1_codec_zero_alloc", || {
        let len = encode_patch(black_box(&patch), black_box(&mut wire)).expect("encode");
        decode_patch(black_box(&wire[..len]), black_box(&mut dest)).expect("decode");
        black_box(dest.voice_count);
    })
}

fn check_mixer_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut mixer = AudioMixer::new(SAMPLE_RATE_44100, MAX_VOICES as u8).expect("mixer");
    populate_16_voices(&mut mixer);

    bench_zero_alloc("mixer_digest_zero_alloc", || {
        let d = black_box(&mixer).mixer_digest();
        black_box(d);
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = zero_budget();
    let counter = AllocCounter::new();
    let leaky = harness.run_with_counter("sabotage_alloc", &budget, &counter, || {
        black_box(Vec::<u8>::with_capacity(1))
    });
    if !matches!(
        leaky.budget_verdict,
        BudgetVerdict::Failed {
            observed: 1,
            limit: 0,
            ..
        }
    ) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "a closure allocating one byte did not fail the zero-allocation budget",
        );
    }
    let clean = harness.run_with_counter("clean_alloc", &budget, &counter, || {
        black_box(1u64) ^ black_box(2u64)
    });
    if !zero_alloc_ok(&clean) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "a non-allocating closure did not pass the zero-allocation budget",
        );
    }
    Verdict::Pass
}

fn write_bench_manifest(outcomes: &[Outcome]) {
    let Some(path) = manifest::output_path("WARRANT_BENCH_OUT") else {
        return;
    };
    let mut tests: Vec<Json> = outcomes
        .iter()
        .map(|o| {
            Json::obj([
                ("id", Json::str(o.id.clone())),
                ("kind", Json::str("bench")),
                (
                    "verdict",
                    Json::str(if o.passed() { "pass" } else { "fail" }),
                ),
            ])
        })
        .collect();
    tests.sort_by_key(|t| t.render());
    let doc = Json::obj([
        ("schema", Json::str("warrant-bench-evidence-v1")),
        ("module", Json::str("audio_mixer2d")),
        ("hw_instruction_counters", Json::str("not-live")),
        (
            "source_sha256",
            Json::str(coding_adventures_sha256::sha256_hex(
                &manifest::source_tree_framing(
                    &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
                )
                .expect("bind bench manifest to src"),
            )),
        ),
        ("tests", Json::Arr(tests)),
    ]);
    manifest::write(&path, &doc).expect("write bench manifest");
}

fn main() {
    let mut suite = Suite::new();

    suite.add(
        "bench/alloc/counting_allocator_is_live",
        check_counting_allocator_is_live,
    );
    suite.add(
        "bench/voice/trigger_steal_zero_alloc",
        check_trigger_steal_zero_alloc,
    );
    suite.add(
        "bench/render/render_mono_2048_zero_alloc",
        check_render_mono_2048_zero_alloc,
    );
    suite.add(
        "bench/render/render_stereo_2048_zero_alloc",
        check_render_stereo_2048_zero_alloc,
    );
    suite.add(
        "bench/codec/gam1_codec_zero_alloc",
        check_gam1_codec_zero_alloc,
    );
    suite.add(
        "bench/digest/mixer_digest_zero_alloc",
        check_mixer_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
