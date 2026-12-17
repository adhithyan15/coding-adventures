//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `game-anim-tick`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `AnimPlayer::step` (steady Loop, PingPong, rational 3/2 speed)
//! - zero heap allocation in `AnimPlayer::play` and `AnimPlayer::current_frame`
//! - zero heap allocation in `AnimStateMachine::trigger` and `step_with_auto_transition`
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
use game_anim_tick::{
    AnimBank, AnimBox, AnimEvent, AnimFrame, AnimPlayer, AnimStateMachine, AnimStateSpec, LoopMode,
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

fn build_fixture() -> (AnimBank, AnimStateMachine) {
    let mut bank = AnimBank::new();
    let idle = bank
        .add_clip(
            LoopMode::Loop,
            &[
                AnimFrame::new(0, 2, 0, 0, false, false, 10, AnimBox::new(-4, -8, 8, 16))
                    .expect("frame"),
                AnimFrame::new(1, 2, 0, 0, false, false, 11, AnimBox::new(-4, -8, 8, 16))
                    .expect("frame"),
            ],
        )
        .expect("idle");
    let ping = bank
        .add_clip(
            LoopMode::PingPong,
            &[
                AnimFrame::new(2, 1, 1, 0, false, false, 20, AnimBox::new(-4, -8, 8, 16))
                    .expect("frame"),
                AnimFrame::new(3, 1, 2, 0, false, false, 21, AnimBox::new(-4, -8, 8, 16))
                    .expect("frame"),
                AnimFrame::new(4, 1, 3, 0, false, false, 22, AnimBox::new(-4, -8, 8, 16))
                    .expect("frame"),
            ],
        )
        .expect("ping");
    let attack = bank
        .add_clip(
            LoopMode::OnceHold,
            &[
                AnimFrame::new(5, 1, 4, 0, false, false, 30, AnimBox::new(4, -6, 12, 8))
                    .expect("frame"),
                AnimFrame::new(6, 1, 6, 0, false, false, 31, AnimBox::new(6, -6, 14, 8))
                    .expect("frame"),
            ],
        )
        .expect("attack");

    let mut sm = AnimStateMachine::new(
        &bank,
        &[
            AnimStateSpec::new(idle, None),
            AnimStateSpec::new(ping, None),
            AnimStateSpec::new(attack, Some(0)),
        ],
        0,
    )
    .expect("sm");
    sm.add_transition(&bank, 0, 1, 2, attack, true).expect("t1");
    sm.add_transition(&bank, 0, 2, 1, ping, false).expect("t2");
    sm.add_transition(&bank, 1, 0, 0, idle, false).expect("t3");
    (bank, sm)
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_player_step_zero_alloc(_ctx: &Ctx) -> Verdict {
    let (bank, _) = build_fixture();
    let mut player = AnimPlayer::new_with_speed(&bank, 1, 3, 2).expect("player");
    let mut events = [AnimEvent {
        clip_id: 0,
        frame_index: 0,
        event_tag: 0,
        tick_offset: 0,
    }; 16];

    bench_zero_alloc("player_step_zero_alloc", || {
        let s = player
            .step(black_box(&bank), black_box(2), black_box(&mut events))
            .expect("step");
        black_box(s);
    })
}

fn check_player_play_and_current_frame_zero_alloc(_ctx: &Ctx) -> Verdict {
    let (bank, _) = build_fixture();
    let mut player = AnimPlayer::new(&bank, 0).expect("player");
    let mut toggle = false;

    bench_zero_alloc("player_play_current_frame_zero_alloc", || {
        toggle = !toggle;
        let clip_id = if toggle { 1 } else { 0 };
        let ev = player
            .play(black_box(&bank), black_box(clip_id), true)
            .expect("play");
        let frame = player.current_frame(black_box(&bank)).expect("frame");
        black_box((ev, frame));
    })
}

fn check_state_machine_zero_alloc(_ctx: &Ctx) -> Verdict {
    let (bank, mut sm) = build_fixture();
    let mut player = sm.sync_player(&bank).expect("player");
    let mut events = [AnimEvent {
        clip_id: 0,
        frame_index: 0,
        event_tag: 0,
        tick_offset: 0,
    }; 16];

    bench_zero_alloc("state_machine_step_with_auto_transition_zero_alloc", || {
        let out = sm
            .trigger(black_box(&mut player), black_box(&bank), 1)
            .expect("trigger");
        let sum = sm
            .step_with_auto_transition(
                black_box(&mut player),
                black_box(&bank),
                black_box(3),
                black_box(&mut events),
            )
            .expect("step_with_auto_transition");
        black_box((out, sum));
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
        ("module", Json::str("game_anim_tick")),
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
    suite.add("bench/player/step_zero_alloc", check_player_step_zero_alloc);
    suite.add(
        "bench/player/play_and_current_frame_zero_alloc",
        check_player_play_and_current_frame_zero_alloc,
    );
    suite.add(
        "bench/state_machine/step_with_auto_transition_zero_alloc",
        check_state_machine_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
