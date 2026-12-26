//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `dialogue-quest-vm`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `DialogueRunner::start` + `available_choices` + `choose`
//! - zero heap allocation in `QuestState::state_digest`
//! - zero heap allocation in `encode`
//! - zero heap allocation in `decode`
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
use dialogue_quest_vm::{
    decode, encode, wire_len, Choice, Condition, DialogueGraph, DialogueNode, DialogueRunner,
    Effect, FixedText, QuestState,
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

fn build_sample_graph() -> DialogueGraph {
    let mut g = DialogueGraph::with_capacity(8).expect("graph");
    let n0 = DialogueNode::new(
        FixedText::from_str("Elder").expect("speaker"),
        FixedText::from_str("The gate is sealed.").expect("line"),
    )
    .with_choice(
        Choice::new(FixedText::from_str("Use key").expect("label"), Some(1))
            .with_condition(Condition::FlagSet(0))
            .with_effect(Effect::AddCounter(0, 1))
            .expect("effect"),
    )
    .expect("choice")
    .with_choice(Choice::new(
        FixedText::from_str("Leave").expect("label"),
        None,
    ))
    .expect("choice");
    let n1 = DialogueNode::new(
        FixedText::from_str("Elder").expect("speaker"),
        FixedText::from_str("The gate opens!").expect("line"),
    );
    g.add_node(n0).expect("n0");
    g.add_node(n1).expect("n1");
    g
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_runner_and_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let graph = build_sample_graph();
    let mut quest = QuestState::new();
    quest.set_flag(0, true).expect("flag");
    let mut runner = DialogueRunner::new();

    bench_zero_alloc("runner_and_digest_zero_alloc", || {
        let entry = runner
            .start(black_box(&graph), 0, black_box(&quest))
            .expect("start");
        black_box(entry);
        let avail = runner
            .available_choices(black_box(&graph), black_box(&quest))
            .expect("avail");
        black_box(avail);
        let next = runner
            .choose(0, black_box(&graph), black_box(&mut quest))
            .expect("choose");
        black_box(next);
        black_box(quest.state_digest());
    })
}

fn check_encode_zero_alloc(_ctx: &Ctx) -> Verdict {
    let graph = build_sample_graph();
    let quest = QuestState::new();
    let mut wire = vec![0u8; wire_len(&graph)];

    bench_zero_alloc("encode_zero_alloc", || {
        let n = encode(black_box(&graph), black_box(&quest), black_box(&mut wire)).expect("encode");
        black_box(n);
    })
}

fn check_decode_zero_alloc(_ctx: &Ctx) -> Verdict {
    let src_graph = build_sample_graph();
    let src_quest = QuestState::new();
    let mut wire = vec![0u8; wire_len(&src_graph)];
    let n = encode(&src_graph, &src_quest, &mut wire).expect("encode");

    let mut dst_graph = DialogueGraph::with_capacity(8).expect("dst_graph");
    let mut dst_quest = QuestState::new();
    bench_zero_alloc("decode_zero_alloc", || {
        decode(
            black_box(&wire[..n]),
            black_box(&mut dst_graph),
            black_box(&mut dst_quest),
        )
        .expect("decode");
        black_box(dst_quest.state_digest());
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
        ("module", Json::str("dialogue_quest_vm")),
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
        "bench/vm/runner_and_digest_zero_alloc",
        check_runner_and_digest_zero_alloc,
    );
    suite.add("bench/codec/encode_zero_alloc", check_encode_zero_alloc);
    suite.add("bench/codec/decode_zero_alloc", check_decode_zero_alloc);
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
