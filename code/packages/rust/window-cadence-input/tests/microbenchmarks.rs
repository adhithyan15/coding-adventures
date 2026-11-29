//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `window-cadence-input`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `CadenceScheduler::scheduler_step` (steady 240 Hz & spiral clamp)
//! - zero heap allocation in `DeadzoneConfig::deadzone_apply_stick` & `InputNormalizer::normalizer_process_batch`
//! - zero heap allocation in `encode_stream_into` and `decode_stream_into` into caller buffers
//! - sabotage detection: an intentional 1-byte allocation is caught and rejected.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use coding_adventures_test_bootstrap::bench::{
    AllocCounter, BenchmarkConfig, BenchmarkHarness, BenchmarkResult, Budget, BudgetVerdict,
};
use coding_adventures_test_bootstrap::counting_alloc;
use coding_adventures_test_bootstrap::manifest::{self, Json};
use coding_adventures_test_bootstrap::run::{self, Ctx, Outcome, Suite};
use coding_adventures_test_bootstrap::Verdict;
use window_cadence_input::{
    decode_stream_into, encode_stream_into, CadenceConfig, CadenceScheduler, DeadzoneConfig,
    ElementState, GamepadAxisInput, InputNormalizer, InputStreamFrame, InputStreamHeader,
    InputStreamRecorder, ModifiersState, RawInputSample, RefreshRate, STREAM_FRAME_BYTES,
    STREAM_HEADER_BYTES, STREAM_TRAILER_BYTES,
};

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

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_scheduler_step_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut sched = CadenceScheduler::scheduler_new(RefreshRate::Hz240).expect("scheduler");
    let interval = RefreshRate::Hz240.refresh_interval_ns().expect("interval");
    let mut now = 1_000_000_000_u64;
    let _ = sched.scheduler_step(now).expect("anchor");

    bench_zero_alloc("scheduler_step_240hz_zero_alloc", || {
        now = now.wrapping_add(interval);
        if now < 1_000_000_000 {
            sched.scheduler_reset().expect("reset");
            now = 1_000_000_000;
        }
        let out = sched
            .scheduler_step(black_box(now))
            .expect("scheduler_step should succeed");
        black_box(out);
    })
}

fn check_input_normalize_zero_alloc(_ctx: &Ctx) -> Verdict {
    let dz = DeadzoneConfig::deadzone_default();
    let mut norm = InputNormalizer::normalizer_new(0, dz).expect("normalizer");
    norm.normalizer_bind_scancode(0x11, 0).expect("bind");
    let mut tick = 1_u64;
    let mut event_ns = 1_000_u64;

    bench_zero_alloc("input_normalizer_batch_zero_alloc", || {
        tick = tick.wrapping_add(1);
        event_ns = event_ns.wrapping_add(500_000);
        let samples = [
            RawInputSample::sample_keyboard(
                event_ns,
                0,
                0x11,
                if tick.is_multiple_of(2) {
                    ElementState::Pressed
                } else {
                    ElementState::Released
                },
                ModifiersState::default(),
            ),
            RawInputSample::sample_pointer(event_ns + 100_000, 0, 320.0, 240.0, 12.5, -4.25, 0b01),
            RawInputSample::sample_gamepad(
                event_ns + 200_000,
                0,
                0,
                true,
                0b1010,
                GamepadAxisInput::F64 {
                    left_x: 0.45,
                    left_y: -0.72,
                    right_x: 0.1,
                    right_y: 0.0,
                    left_trigger: 0.5,
                    right_trigger: 0.85,
                },
            ),
        ];
        event_ns += 200_000;
        let frame = norm
            .normalizer_process_batch(black_box(tick), black_box(&samples))
            .expect("normalizer_process_batch should succeed");
        black_box(frame);
    })
}

fn check_stream_codec_zero_alloc(_ctx: &Ctx) -> Verdict {
    let cfg = CadenceConfig::cadence_config_from_refresh(RefreshRate::Hz120).expect("cfg");
    let dz = DeadzoneConfig::deadzone_default();
    let header = InputStreamHeader::stream_header_new(&cfg, dz, 0).expect("header");
    let mut rec = InputStreamRecorder::stream_recorder_with_capacity(header, 16).expect("rec");
    let mut norm = InputNormalizer::normalizer_new(0, dz).expect("norm");

    for t in 1..=8_u64 {
        let gf = norm
            .normalizer_process_batch(
                t,
                &[RawInputSample::sample_gamepad(
                    t * 8_333_333,
                    0,
                    0,
                    true,
                    t as u32,
                    GamepadAxisInput::I16 {
                        left_x: 10_000,
                        left_y: -10_000,
                        right_x: 0,
                        right_y: 0,
                        left_trigger: 20_000,
                        right_trigger: 0,
                    },
                )],
            )
            .expect("norm");
        rec.stream_recorder_push(
            InputStreamFrame::stream_frame_new(gf, 1, true, false).expect("frame"),
        )
        .expect("push");
    }

    let mut rec_dec = InputStreamRecorder::stream_recorder_with_capacity(header, 16).expect("dec");
    let mut blob = vec![0_u8; STREAM_HEADER_BYTES + 16 * STREAM_FRAME_BYTES + STREAM_TRAILER_BYTES];

    bench_zero_alloc("stream_encode_decode_zero_alloc", || {
        let written = encode_stream_into(black_box(&rec), black_box(&mut blob))
            .expect("encode_stream_into should succeed");
        let count = decode_stream_into(black_box(&blob[..written]), black_box(&mut rec_dec))
            .expect("decode_stream_into should succeed");
        black_box(count);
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
        ("module", Json::str("window_cadence_input")),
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
        "bench/cadence/scheduler_step_240hz_zero_alloc",
        check_scheduler_step_zero_alloc,
    );
    suite.add(
        "bench/input/normalizer_process_batch_zero_alloc",
        check_input_normalize_zero_alloc,
    );
    suite.add(
        "bench/stream/encode_decode_into_zero_alloc",
        check_stream_codec_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
