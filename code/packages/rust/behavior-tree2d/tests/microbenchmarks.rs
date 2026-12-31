//! # Microbenchmark Suite and Zero-Allocation Verification (VER07) for `behavior-tree2d`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `BehaviorTree::validate`
//! - zero heap allocation in `tick` (Condition, Action, Sequence, Selector, Repeat, Cooldown)
//! - zero heap allocation in `encode_tree`, `decode_tree`, and `tree_digest`
//! - sabotage detection: an intentional allocation is caught and rejected.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Duration;

use behavior_tree2d::{
    decode_tree, encode_tree, tick, tree_digest, BehaviorTree, Blackboard, CompareOp, NodeStatus,
    MAX_SNAPSHOT_BYTES,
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
        warmup_iterations: 5,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 10_000,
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
    let harness = BenchmarkHarness::new(fast_bench_config(15));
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

fn sample_tree() -> BehaviorTree {
    let mut tree = BehaviorTree::new();
    let c1 = tree.add_condition(0, CompareOp::Gt, 10).unwrap();
    let a1 = tree.add_action(1).unwrap();
    let cd = tree.add_cooldown(a1, 5).unwrap();
    let seq = tree.add_sequence(&[c1, cd]).unwrap();
    let a2 = tree.add_action(2).unwrap();
    let rep = tree.add_repeat(a2, 2).unwrap();
    let root = tree.add_selector(&[seq, rep]).unwrap();
    tree.set_root(root).unwrap();
    tree.validate().unwrap();
    tree
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_validate_zero_alloc(_ctx: &Ctx) -> Verdict {
    let base = sample_tree();
    bench_zero_alloc("validate_tree", || {
        let mut t = base;
        t.validate().unwrap();
        black_box(t.is_validated());
    })
}

fn check_tick_zero_alloc(_ctx: &Ctx) -> Verdict {
    let base = sample_tree();
    let mut bb = Blackboard::new();
    bb.set(0, 25).unwrap();
    let mut sim_tick = 0u32;
    let mut handler = |_id: u32, _bb: &mut Blackboard, _t: u32| NodeStatus::Success;
    bench_zero_alloc("tick_tree", || {
        let mut t = base;
        let status = tick(&mut t, &mut bb, &mut handler, sim_tick).unwrap();
        sim_tick = sim_tick.wrapping_add(1);
        black_box(status);
    })
}

fn check_gbt1_codec_zero_alloc(_ctx: &Ctx) -> Verdict {
    let tree = sample_tree();
    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    let mut dst = BehaviorTree::new();
    bench_zero_alloc("gbt1_codec", || {
        let len = encode_tree(&tree, &mut buf).unwrap();
        decode_tree(&buf[..len], &mut dst).unwrap();
        let dig = tree_digest(&dst);
        black_box(dig);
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
        ("module", Json::str("behavior-tree2d")),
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
    suite.add("bench/alloc/validate_tree_zero", check_validate_zero_alloc);
    suite.add("bench/alloc/tick_tree_zero", check_tick_zero_alloc);
    suite.add("bench/alloc/gbt1_codec_zero", check_gbt1_codec_zero_alloc);
    suite.add(
        "bench/alloc/sabotage_allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
