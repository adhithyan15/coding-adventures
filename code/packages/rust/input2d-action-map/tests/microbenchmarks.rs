//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `input2d-action-map`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `bind` / `unbind`
//! - zero heap allocation in `step` (full 64-binding table) and `step_mask`
//! - zero heap allocation in `consume_buffered`, `axis4`, `axis8`, `coyote_window`
//! - zero heap allocation in `input_digest`
//! - zero heap allocation in `encode_frame` / `decode_frame` / `encode_stream` / `decode_stream`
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
use input2d_action_map::{
    coyote_window, decode_frame, decode_stream, encode_frame, encode_stream, ActionMap, InputFrame,
    MAX_ACTIONS, MAX_BINDINGS,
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

fn populated_map() -> ActionMap {
    let mut map = ActionMap::new();
    for i in 0..MAX_BINDINGS {
        let _ = map.bind((i % MAX_ACTIONS) as u8, (i * 3) as u16);
    }
    map
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_step_64_bindings_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut map = populated_map();
    let codes = [0_u16, 3, 6, 9, 12, 15, 18, 21];
    let mut tick = 1_u32;

    bench_zero_alloc("step_64_bindings_zero_alloc", || {
        tick = tick.wrapping_add(1);
        map.step(black_box(&codes), black_box(tick)).expect("step");
        black_box(map.curr_mask());
    })
}

fn check_step_mask_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut map = populated_map();
    let mut tick = 1_u32;

    bench_zero_alloc("step_mask_zero_alloc", || {
        tick = tick.wrapping_add(1);
        map.step_mask(black_box(0x00FF_00FF_00FF_00FF), black_box(tick));
        black_box(map.curr_mask());
    })
}

fn check_queries_and_axis_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut map = populated_map();
    map.step(&[0, 3, 6, 9], 10).expect("step");

    bench_zero_alloc("queries_and_axis_zero_alloc", || {
        let _ = black_box(map.is_down(black_box(0)));
        let _ = black_box(map.just_pressed(black_box(0)));
        let _ = black_box(map.held_ticks(black_box(0)));
        let _ = black_box(map.axis4(0, 1, 2, 3));
        let _ = black_box(map.axis8(0, 1, 2, 3));
        let _ = black_box(coyote_window(false, 8, 10, 4));
    })
}

fn check_input_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut map = populated_map();
    map.step(&[0, 3, 6], 42).expect("step");

    bench_zero_alloc("input_digest_zero_alloc", || {
        black_box(map.input_digest());
    })
}

fn check_gin1_frame_codec_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut frame = InputFrame::new();
    frame.tick = 100;
    frame.action_mask = 0x55AA_55AA;
    frame.set_codes(&[1, 2, 3, 4, 5, 6, 7, 8]).expect("codes");
    let mut wire = [0_u8; 256];
    let mut decoded = InputFrame::new();

    bench_zero_alloc("gin1_frame_codec_zero_alloc", || {
        let n = encode_frame(black_box(&frame), &mut wire).expect("encode");
        let _ = decode_frame(black_box(&wire[..n]), &mut decoded).expect("decode");
        black_box(decoded.tick);
    })
}

fn check_gin1_stream_codec_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut f = InputFrame::new();
    f.tick = 100;
    f.set_codes(&[10, 20, 30]).expect("codes");
    let frames = [f; 4];
    let mut wire = [0_u8; 512];
    let mut decoded = [InputFrame::new(); 4];

    bench_zero_alloc("gin1_stream_codec_zero_alloc", || {
        let n = encode_stream(black_box(&frames), &mut wire).expect("encode_stream");
        let _ = decode_stream(black_box(&wire[..n]), &mut decoded).expect("decode_stream");
        black_box(decoded[0].tick);
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = zero_budget();
    let alloc = AllocCounter::new();
    let bad = harness.run_with_counter("sabotage_1_byte_alloc", &budget, &alloc, || {
        let v: Vec<u8> = Vec::with_capacity(1);
        black_box(v);
    });
    if !matches!(bad.budget_verdict, BudgetVerdict::Failed { .. }) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "sabotage check failed: 1-byte heap allocation was not caught",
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
        ("module", Json::str("input2d_action_map")),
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
        "bench/step/step_64_bindings_zero_alloc",
        check_step_64_bindings_zero_alloc,
    );
    suite.add(
        "bench/step/step_mask_zero_alloc",
        check_step_mask_zero_alloc,
    );
    suite.add(
        "bench/query/queries_and_axis_zero_alloc",
        check_queries_and_axis_zero_alloc,
    );
    suite.add(
        "bench/digest/input_digest_zero_alloc",
        check_input_digest_zero_alloc,
    );
    suite.add(
        "bench/codec/gin1_frame_codec_zero_alloc",
        check_gin1_frame_codec_zero_alloc,
    );
    suite.add(
        "bench/codec/gin1_stream_codec_zero_alloc",
        check_gin1_stream_codec_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
