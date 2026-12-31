//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `spatial2d-bvh`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `SpatialIndex2D::query_aabb`
//! - zero heap allocation in `SpatialIndex2D::pair_overlaps`
//! - zero heap allocation in `SpatialIndex2D::raycast_closest`
//! - zero heap allocation in `SpatialIndex2D::encode_snapshot` / `spatial_digest`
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
use spatial2d_bvh::{
    Aabb2I, BodyEntry, Ray2I, SpatialIndex2D, MAX_OVERLAP_PAIRS, MAX_QUERY_HITS, MAX_SNAPSHOT_BYTES,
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

fn build_sample_index() -> SpatialIndex2D {
    let mut idx = SpatialIndex2D::new();
    for i in 0..64i32 {
        let x = (i % 8) * 32;
        let y = (i / 8) * 32;
        let aabb = Aabb2I::new(x, y, x + 24, y + 24).expect("aabb");
        idx.insert_or_update(BodyEntry::new((i + 1) as u32, 1, 1, aabb).expect("body"))
            .expect("insert");
    }
    idx
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "CountingAllocator is not active as #[global_allocator]",
        );
    }
    Verdict::Pass
}

fn check_query_aabb_zero_alloc(_ctx: &Ctx) -> Verdict {
    let idx = build_sample_index();
    let query = Aabb2I::new(20, 20, 90, 90).expect("aabb");
    let mut hits = [0u32; MAX_QUERY_HITS];
    bench_zero_alloc("query_aabb", || {
        let n = idx
            .query_aabb(black_box(query), black_box(1), &mut hits)
            .expect("query");
        black_box(n);
    })
}

fn check_pair_overlaps_zero_alloc(_ctx: &Ctx) -> Verdict {
    let idx = build_sample_index();
    let mut pairs = [(0u32, 0u32); MAX_OVERLAP_PAIRS];
    bench_zero_alloc("pair_overlaps", || {
        let n = idx.pair_overlaps(&mut pairs).expect("pairs");
        black_box(n);
    })
}

fn check_raycast_closest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let idx = build_sample_index();
    let ray = Ray2I::new(-10, 12, 3, 2).expect("ray");
    bench_zero_alloc("raycast_closest", || {
        let hit = idx
            .raycast_closest(black_box(ray), black_box(1))
            .expect("raycast");
        black_box(hit);
    })
}

fn check_snapshot_and_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let idx = build_sample_index();
    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    bench_zero_alloc("snapshot_and_digest", || {
        let n = idx.encode_snapshot(&mut buf).expect("encode");
        let digest = idx.spatial_digest();
        black_box((n, digest));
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
        ("module", Json::str("spatial2d_bvh")),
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
        "bench/spatial2d/query_aabb_zero_alloc",
        check_query_aabb_zero_alloc,
    );
    suite.add(
        "bench/spatial2d/pair_overlaps_zero_alloc",
        check_pair_overlaps_zero_alloc,
    );
    suite.add(
        "bench/spatial2d/raycast_closest_zero_alloc",
        check_raycast_closest_zero_alloc,
    );
    suite.add(
        "bench/spatial2d/snapshot_and_digest_zero_alloc",
        check_snapshot_and_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
