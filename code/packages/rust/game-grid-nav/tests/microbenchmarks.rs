//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `game-grid-nav`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `find_path_into` (`Bfs`, `Dijkstra`, `AStar`)
//! - zero heap allocation in `find_path_into` across `u32::MAX` stamp wrap
//! - zero heap allocation in `compute_distance_field_into`
//! - zero heap allocation in `NavGrid::fill_cost` & `NavGrid::set_cost`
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
use game_grid_nav::{
    NavAlgorithm, NavCoord, NavGrid, NavOutcome, NavScratch, Topology, MAX_EXPANSIONS,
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

fn make_weighted_maze() -> NavGrid {
    let mut grid = NavGrid::new(32, 32, 2).unwrap();
    for x in 1..30_u16 {
        grid.set_cost(NavCoord::new(x, 10), 0).unwrap();
        grid.set_cost(NavCoord::new(31 - x, 20), 0).unwrap();
    }
    grid.set_cost(NavCoord::new(15, 10), 5).unwrap();
    grid.set_cost(NavCoord::new(16, 20), 7).unwrap();
    grid
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn bench_find_path(algo: NavAlgorithm, name: &str) -> Verdict {
    let grid = make_weighted_maze();
    let mut scratch = NavScratch::for_grid(32, 32).unwrap();
    let mut out_path = [NavCoord::new(0, 0); 1024];
    let start = NavCoord::new(1, 1);
    let goal = NavCoord::new(30, 30);

    bench_zero_alloc(name, || {
        let out = grid
            .find_path_into(
                black_box(start),
                black_box(goal),
                algo,
                Topology::Octile8NoCornerCut,
                MAX_EXPANSIONS,
                &mut scratch,
                &mut out_path,
            )
            .expect("path query should succeed");
        assert!(matches!(out, NavOutcome::Found { .. }));
        black_box(out);
    })
}

fn check_bfs_zero_alloc(_ctx: &Ctx) -> Verdict {
    bench_find_path(NavAlgorithm::Bfs, "find_path_bfs_32x32_zero_alloc")
}

fn check_dijkstra_zero_alloc(_ctx: &Ctx) -> Verdict {
    bench_find_path(
        NavAlgorithm::Dijkstra,
        "find_path_dijkstra_32x32_zero_alloc",
    )
}

fn check_astar_zero_alloc(_ctx: &Ctx) -> Verdict {
    bench_find_path(NavAlgorithm::AStar, "find_path_astar_32x32_zero_alloc")
}

fn check_u32_wrap_zero_alloc(_ctx: &Ctx) -> Verdict {
    let grid = make_weighted_maze();
    let mut scratch = NavScratch::with_initial_generation(1024, u32::MAX - 2).unwrap();
    let mut out_path = [NavCoord::new(0, 0); 1024];
    let start = NavCoord::new(1, 1);
    let goal = NavCoord::new(30, 30);

    bench_zero_alloc("find_path_u32_wrap_zero_alloc", || {
        let out = grid
            .find_path_into(
                black_box(start),
                black_box(goal),
                NavAlgorithm::AStar,
                Topology::Cardinal4,
                MAX_EXPANSIONS,
                &mut scratch,
                &mut out_path,
            )
            .expect("path query across wrap should succeed");
        black_box(out);
    })
}

fn check_distance_field_zero_alloc(_ctx: &Ctx) -> Verdict {
    let grid = make_weighted_maze();
    let mut scratch = NavScratch::for_grid(32, 32).unwrap();
    let mut dists = [0_u64; 1024];
    let goals = [NavCoord::new(1, 1), NavCoord::new(30, 30)];

    bench_zero_alloc("compute_distance_field_32x32_zero_alloc", || {
        let out = grid
            .compute_distance_field_into(
                black_box(&goals),
                Topology::Octile8NoCornerCut,
                MAX_EXPANSIONS,
                &mut scratch,
                &mut dists,
            )
            .expect("distance field should succeed");
        black_box(out);
    })
}

fn check_grid_mutation_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut grid = NavGrid::new(32, 32, 1).unwrap();
    let mut toggle = 1_u16;

    bench_zero_alloc("grid_fill_and_set_cost_zero_alloc", || {
        toggle = if toggle == 1 { 3 } else { 1 };
        grid.fill_cost(black_box(toggle)).expect("fill_cost");
        grid.set_cost(NavCoord::new(5, 5), 0).expect("set_cost");
        black_box(grid.min_passable_cost());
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
        ("module", Json::str("game_grid_nav")),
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
    suite.add("bench/nav/bfs_32x32_zero_alloc", check_bfs_zero_alloc);
    suite.add(
        "bench/nav/dijkstra_32x32_zero_alloc",
        check_dijkstra_zero_alloc,
    );
    suite.add("bench/nav/astar_32x32_zero_alloc", check_astar_zero_alloc);
    suite.add("bench/nav/u32_wrap_zero_alloc", check_u32_wrap_zero_alloc);
    suite.add(
        "bench/nav/distance_field_32x32_zero_alloc",
        check_distance_field_zero_alloc,
    );
    suite.add(
        "bench/nav/grid_mutation_zero_alloc",
        check_grid_mutation_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
