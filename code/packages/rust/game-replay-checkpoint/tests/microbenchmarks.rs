//! Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `game-replay-checkpoint`.
//!
//! Proves `0` bytes heap allocation on all hot-path operations via
//! `coding_adventures_test_bootstrap::bench` + `CountingAllocator` and verifies
//! sabotage detection rejects intentional heap allocation.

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
use game_replay_checkpoint::{
    decode_replay_into, encode_replay_into, verify_desync, CheckpointStore, ReplayFrame,
    ReplayHeader, ReplayLog, AXIS_COUNT,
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
        warmup_iterations: 5,
        warmup_max_duration: Duration::from_millis(1),
        min_batch_duration: Duration::from_micros(10),
        max_batch_size: 10_000,
        sample_count: samples,
        seed: 0x4742_4C30_5100_0001,
    }
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_replay_log_hot_ops_zero_alloc(_ctx: &Ctx) -> Verdict {
    let header = ReplayHeader::new(1, 42, 16_666_667, 4, [0x11; 32]).unwrap();
    let mut log = ReplayLog::new(header, 64).unwrap();
    let frame = ReplayFrame::new(1, 0, 0xABCD, [12; AXIS_COUNT], Some([0x22; 32])).unwrap();

    let harness = BenchmarkHarness::new(fast_bench_config(10));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();

    let res = harness.run_with_counter("replay_log_push_get_lookup_clear", &budget, &alloc, || {
        log.clear_reset();
        log.push_frame(black_box(frame)).unwrap();
        let got = log.get_frame(0).unwrap();
        let tick_slice = log.frames_for_tick(1);
        black_box((got, tick_slice));
    });

    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "ReplayLog hot-loop ops exceeded zero allocation budget",
        );
    }
    Verdict::Pass
}

fn check_encode_decode_replay_zero_alloc(_ctx: &Ctx) -> Verdict {
    let header = ReplayHeader::new(7, 99, 16_666_667, 2, [0x33; 32]).unwrap();
    let mut src = ReplayLog::new(header, 16).unwrap();
    for tick in 0..4_u64 {
        src.push_frame(ReplayFrame::new(tick, 0, tick, [5; AXIS_COUNT], None).unwrap())
            .unwrap();
        src.push_frame(
            ReplayFrame::new(tick, 1, tick + 1, [-5; AXIS_COUNT], Some([0x44; 32])).unwrap(),
        )
        .unwrap();
    }
    let mut dest = ReplayLog::new(header, 16).unwrap();
    let mut wire = [0_u8; 2048];

    let harness = BenchmarkHarness::new(fast_bench_config(10));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();

    let enc_res = harness.run_with_counter("encode_replay_into", &budget, &alloc, || {
        let n = encode_replay_into(black_box(&src), black_box(&mut wire)).unwrap();
        black_box(n);
    });
    if !zero_alloc_ok(&enc_res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "encode_replay_into exceeded zero allocation budget",
        );
    }

    let n = encode_replay_into(&src, &mut wire).unwrap();
    let dec_res = harness.run_with_counter("decode_replay_into", &budget, &alloc, || {
        decode_replay_into(black_box(&wire[..n]), black_box(&mut dest)).unwrap();
        black_box(dest.len());
    });
    if !zero_alloc_ok(&dec_res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "decode_replay_into exceeded zero allocation budget",
        );
    }

    Verdict::Pass
}

fn check_checkpoint_ring_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut store = CheckpointStore::new(8, 256).unwrap();
    let payload = [0x7A_u8; 192];
    let mut out_buf = [0_u8; 256];
    let mut tick_counter = 0_u64;

    let harness = BenchmarkHarness::new(fast_bench_config(10));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();

    let res = harness.run_with_counter("checkpoint_save_seek_verify_load", &budget, &alloc, || {
        tick_counter = tick_counter.wrapping_add(1);
        let slot = store
            .save_checkpoint(black_box(tick_counter), black_box(&payload))
            .unwrap();
        let sought = store.latest_at_or_before(black_box(tick_counter)).unwrap();
        let verified = store.verify_checkpoint(black_box(slot)).unwrap();
        let loaded = store
            .load_checkpoint_into(black_box(sought.slot_index), black_box(&mut out_buf))
            .unwrap();
        verify_desync(&verified.payload_sha256, &loaded.payload_sha256).unwrap();
        black_box(loaded);
    });
    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "CheckpointStore hot-loop ops exceeded zero allocation budget",
        );
    }

    let clear_res = harness.run_with_counter("checkpoint_clear_reset", &budget, &alloc, || {
        store.clear_reset();
        black_box(store.len());
    });
    if !zero_alloc_ok(&clear_res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "CheckpointStore::clear_reset exceeded zero allocation budget",
        );
    }

    Verdict::Pass
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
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
        ("module", Json::str("game_replay_checkpoint")),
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
        "bench/replay_log/hot_ops_zero_alloc",
        check_replay_log_hot_ops_zero_alloc,
    );
    suite.add(
        "bench/codec/encode_decode_zero_alloc",
        check_encode_decode_replay_zero_alloc,
    );
    suite.add(
        "bench/checkpoint/ring_ops_zero_alloc",
        check_checkpoint_ring_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
