//! Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `game-rollback-net`.
//!
//! Proves `0` bytes heap allocation on all hot-path rollback, input prediction,
//! simulation advance/resimulation, and `GRB1` wire codec loops via `CountingAllocator`,
//! and verifies sabotage detection rejects intentional heap allocation.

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
use game_rollback_net::{
    decode_sync_checksum, encode_sync_checksum, verify_peer_checksum, InputFrame, RollbackConfig,
    RollbackError, RollbackSession, RollbackSim, SyncChecksum, AXIS_COUNT, MAX_ROLLBACK_WINDOW,
    SYNC_PACKET_WIRE_BYTES,
};

const FID_BENCH_FAIL: &str = "property-counterexample";

coding_adventures_test_bootstrap::install_counting_allocator!();

#[derive(Clone, Copy)]
struct BenchSim {
    tick: u64,
    x: i64,
}

impl RollbackSim for BenchSim {
    fn save_state(&self, out: &mut [u8]) -> Result<usize, RollbackError> {
        out[0..8].copy_from_slice(&self.tick.to_le_bytes());
        out[8..16].copy_from_slice(&self.x.to_le_bytes());
        Ok(16)
    }

    fn load_state(&mut self, bytes: &[u8]) -> Result<(), RollbackError> {
        self.tick = u64::from_le_bytes(bytes[0..8].try_into().unwrap());
        self.x = i64::from_le_bytes(bytes[8..16].try_into().unwrap());
        Ok(())
    }

    fn step_tick(&mut self, tick: u64, inputs: &[InputFrame]) -> Result<(), RollbackError> {
        self.tick = tick + 1;
        for inp in inputs {
            self.x = self.x.wrapping_add(i64::from(inp.axes[0]));
        }
        Ok(())
    }
}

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
        seed: 0x4742_4C30_5200_0001,
    }
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_input_hot_ops_zero_alloc(_ctx: &Ctx) -> Verdict {
    let cfg = RollbackConfig::new(2, MAX_ROLLBACK_WINDOW, 0, 128, MAX_ROLLBACK_WINDOW).unwrap();
    let mut session = RollbackSession::new(cfg).unwrap();
    let mut sim = BenchSim { tick: 0, x: 0 };
    let local_inp = InputFrame::new(0x3, [15; AXIS_COUNT]).unwrap();
    let remote_inp = InputFrame::new(0x5, [-7; AXIS_COUNT]).unwrap();

    let harness = BenchmarkHarness::new(fast_bench_config(10));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();

    let res = harness.run_with_counter("submit_receive_predict_plan", &budget, &alloc, || {
        let t = session.submit_local_input(0, black_box(local_inp)).unwrap();
        let _ = session
            .receive_remote_input(1, t, black_box(remote_inp))
            .unwrap();
        let pred = session.predict_input(1, t + 1).unwrap();
        let plan = session.plan_resimulation();
        let step = session.step_with_sim(&mut sim).unwrap();
        black_box((pred, plan, step));
    });

    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "submit_local_input / receive_remote_input / predict / step exceeded zero allocation budget",
        );
    }
    Verdict::Pass
}

fn check_rollback_resim_zero_alloc(_ctx: &Ctx) -> Verdict {
    let cfg = RollbackConfig::new(2, MAX_ROLLBACK_WINDOW, 0, 128, MAX_ROLLBACK_WINDOW).unwrap();
    let mut session = RollbackSession::new(cfg).unwrap();
    let mut sim = BenchSim { tick: 0, x: 0 };
    for _ in 0..20_u64 {
        let _ = session
            .submit_local_input(0, InputFrame::neutral())
            .unwrap();
        session.step_with_sim(&mut sim).unwrap();
    }

    let harness = BenchmarkHarness::new(fast_bench_config(10));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();

    let mut toggle = 1_u64;
    let res = harness.run_with_counter("bounded_16_frame_rollback_resim", &budget, &alloc, || {
        toggle = toggle.wrapping_add(1);
        let dirty = session.current_tick() - (MAX_ROLLBACK_WINDOW as u64);
        let frame = InputFrame::new(toggle, [11; AXIS_COUNT]).unwrap();
        let _ = session.receive_remote_input(1, dirty, frame).unwrap();
        let _ = session
            .submit_local_input(0, InputFrame::neutral())
            .unwrap();
        let out = session.step_with_sim(&mut sim).unwrap();
        black_box(out);
    });

    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "16-frame bounded rollback resimulation exceeded zero allocation budget",
        );
    }
    Verdict::Pass
}

fn check_manual_advance_frame_zero_alloc(_ctx: &Ctx) -> Verdict {
    let cfg = RollbackConfig::new(2, 8, 0, 128, 8).unwrap();
    let mut session = RollbackSession::new(cfg).unwrap();
    let state = [0x2A_u8; 32];
    session.seed_initial_state(&state).unwrap();
    let mut inputs = [InputFrame::neutral(); 2];

    let harness = BenchmarkHarness::new(fast_bench_config(10));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();

    let res = harness.run_with_counter("manual_resolve_and_advance_frame", &budget, &alloc, || {
        let tick = session.current_tick();
        session.resolve_inputs_for_tick(tick, &mut inputs).unwrap();
        let next = session.advance_frame(black_box(&state)).unwrap();
        black_box(next);
    });

    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "advance_frame exceeded zero allocation budget",
        );
    }
    Verdict::Pass
}

fn check_grb1_codec_zero_alloc(_ctx: &Ctx) -> Verdict {
    let digest = [0x5C_u8; 32];
    let pkt = SyncChecksum::new(42, 0b0011, digest).unwrap();
    let mut wire = [0_u8; SYNC_PACKET_WIRE_BYTES];

    let harness = BenchmarkHarness::new(fast_bench_config(10));
    let budget = Budget {
        max_alloc_bytes: Some(0),
        ..Default::default()
    };
    let alloc = AllocCounter::new();

    let res = harness.run_with_counter("grb1_encode_decode_verify", &budget, &alloc, || {
        let n = encode_sync_checksum(black_box(&pkt), black_box(&mut wire)).unwrap();
        let dec = decode_sync_checksum(black_box(&wire[..n])).unwrap();
        let ver = verify_peer_checksum(black_box(&digest), black_box(&wire[..n])).unwrap();
        black_box((dec, ver));
    });

    if !zero_alloc_ok(&res) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            "GRB1 sync checksum encode/decode/verify exceeded zero allocation budget",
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
        ("module", Json::str("game_rollback_net")),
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
        "bench/session/input_hot_ops_zero_alloc",
        check_input_hot_ops_zero_alloc,
    );
    suite.add(
        "bench/session/rollback_resim_zero_alloc",
        check_rollback_resim_zero_alloc,
    );
    suite.add(
        "bench/session/manual_advance_frame_zero_alloc",
        check_manual_advance_frame_zero_alloc,
    );
    suite.add(
        "bench/codec/grb1_encode_decode_verify_zero_alloc",
        check_grb1_codec_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
