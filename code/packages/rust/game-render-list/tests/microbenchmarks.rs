//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `game-render-list`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `RenderList::begin_frame` + `submit` + `finalize` (in-place sort + SHA-256)
//! - zero heap allocation in `encode`
//! - zero heap allocation in `decode`
//! - zero heap allocation across a full submit -> finalize -> encode -> decode loop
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
use game_render_list::{decode, encode, DrawCommand, IntRect, RenderList};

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

fn populate_sample_frame(list: &mut RenderList, frame_id: u64) {
    list.begin_frame(frame_id, 640, 360).expect("begin_frame");
    list.submit_clear(-10, 0, 0x1018_20FF).expect("clear");
    list.push_clip(0, 0, IntRect::new(0, 0, 640, 360))
        .expect("push_clip");
    for i in 0..16i32 {
        list.submit(
            1,
            100 - i,
            DrawCommand::Sprite {
                sheet_id: 1,
                frame_index: i as u16,
                dst_x: i * 24,
                dst_y: 80 + i * 3,
                width: 16,
                height: 16,
                flip_flags: 0,
                palette_bank: 0,
                tint_rgba: 0xFFFF_FFFF,
            },
        )
        .expect("sprite");
        list.submit(
            0,
            i * 4,
            DrawCommand::TileSpan {
                tileset_id: 2,
                tile_index: (i as u16) + 1,
                dst_x: i * 16,
                dst_y: 200,
                width: 16,
                height: 16,
                flip_flags: 1,
                palette_bank: 1,
            },
        )
        .expect("tile");
    }
    list.fill_rect(2, 10, IntRect::new(8, 8, 120, 20), 0x2244_66FF)
        .expect("fill_rect");
    list.line(2, 20, 0, 0, 639, 359, 0xFFFF_00FF).expect("line");
    list.pop_clip(3, 999).expect("pop_clip");
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_submit_and_finalize_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut list = RenderList::new(128, 8).expect("list");
    let mut frame_id = 0u64;

    bench_zero_alloc("submit_and_finalize_zero_alloc", || {
        frame_id = frame_id.wrapping_add(1);
        populate_sample_frame(&mut list, black_box(frame_id));
        let frame = list.finalize().expect("finalize");
        black_box(frame.digest());
    })
}

fn check_encode_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut list = RenderList::new(128, 8).expect("list");
    populate_sample_frame(&mut list, 42);
    let frame = list.finalize().expect("finalize");
    let mut wire = vec![0u8; frame.wire_len()];

    bench_zero_alloc("encode_zero_alloc", || {
        let n = encode(black_box(&frame), black_box(&mut wire)).expect("encode");
        black_box(n);
    })
}

fn check_decode_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut src = RenderList::new(128, 8).expect("src");
    populate_sample_frame(&mut src, 42);
    let frame = src.finalize().expect("finalize");
    let mut wire = vec![0u8; frame.wire_len()];
    let n = encode(&frame, &mut wire).expect("encode");

    let mut dst = RenderList::new(128, 8).expect("dst");
    bench_zero_alloc("decode_zero_alloc", || {
        let decoded = decode(black_box(&wire[..n]), black_box(&mut dst)).expect("decode");
        black_box(decoded.digest());
    })
}

fn check_full_round_trip_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut src = RenderList::new(128, 8).expect("src");
    let mut dst = RenderList::new(128, 8).expect("dst");
    let mut wire = vec![0u8; 4096];
    let mut frame_id = 0u64;

    bench_zero_alloc("full_round_trip_zero_alloc", || {
        frame_id = frame_id.wrapping_add(1);
        populate_sample_frame(&mut src, black_box(frame_id));
        let frame = src.finalize().expect("finalize");
        let n = encode(&frame, black_box(&mut wire)).expect("encode");
        let decoded = decode(black_box(&wire[..n]), &mut dst).expect("decode");
        black_box(decoded.digest());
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
        ("module", Json::str("game_render_list")),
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
        "bench/render_list/submit_and_finalize_zero_alloc",
        check_submit_and_finalize_zero_alloc,
    );
    suite.add("bench/codec/encode_zero_alloc", check_encode_zero_alloc);
    suite.add("bench/codec/decode_zero_alloc", check_decode_zero_alloc);
    suite.add(
        "bench/round_trip/full_zero_alloc",
        check_full_round_trip_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
