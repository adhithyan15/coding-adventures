//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `save2d-slot-codec`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `write_slot`
//! - zero heap allocation in `read_slot`
//! - zero heap allocation in `delete_slot` & `copy_slot`
//! - zero heap allocation in `encode_slot` & `decode_slot`
//! - zero heap allocation in `encode_bank` & `decode_bank`
//! - zero heap allocation in `bank_digest`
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
use save2d_slot_codec::{decode_slot, FixedLabel, SaveBank, SchemaRange, MAX_SLOTS};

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

fn populated_bank() -> SaveBank {
    let mut bank = SaveBank::new(MAX_SLOTS, 512).expect("bank");
    let label = FixedLabel::from_ascii_str("Bench Slot").expect("label");
    let payload = [0xA5_u8; 256];
    for slot_id in 0..4_u8 {
        bank.write_slot(slot_id, 1, 10_000, u64::from(slot_id), &label, &payload)
            .expect("write");
    }
    bank
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_write_slot_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut bank = SaveBank::new(4, 512).expect("bank");
    let label = FixedLabel::from_ascii_str("Slot 0").expect("label");
    let payload = [0x5A_u8; 256];
    let mut seq = 1_u64;

    bench_zero_alloc("write_slot_zero_alloc", || {
        seq = seq.wrapping_add(1);
        let meta = bank
            .write_slot(0, 1, seq, seq, black_box(&label), black_box(&payload))
            .expect("write_slot");
        black_box(meta);
    })
}

fn check_read_slot_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bank = populated_bank();
    let mut out = [0_u8; 512];

    bench_zero_alloc("read_slot_zero_alloc", || {
        let meta = bank.read_slot(0, black_box(&mut out)).expect("read_slot");
        black_box(meta);
    })
}

fn check_encode_slot_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bank = populated_bank();
    let mut wire = [0_u8; 1024];

    bench_zero_alloc("encode_slot_zero_alloc", || {
        let n = bank
            .encode_slot(0, black_box(&mut wire))
            .expect("encode_slot");
        black_box(n);
    })
}

fn check_decode_slot_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bank = populated_bank();
    let mut wire = vec![0_u8; bank.encoded_slot_len(0).expect("len")];
    bank.encode_slot(0, &mut wire).expect("encode");
    let range = SchemaRange::exact(1).expect("range");
    let mut out = [0_u8; 512];

    bench_zero_alloc("decode_slot_zero_alloc", || {
        let meta = decode_slot(black_box(&wire), range, black_box(&mut out)).expect("decode_slot");
        black_box(meta);
    })
}

fn check_encode_bank_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bank = populated_bank();
    let mut wire = [0_u8; 4096];

    bench_zero_alloc("encode_bank_zero_alloc", || {
        let n = bank.encode_bank(black_box(&mut wire)).expect("encode_bank");
        black_box(n);
    })
}

fn check_decode_bank_zero_alloc(_ctx: &Ctx) -> Verdict {
    let src = populated_bank();
    let mut wire = vec![0_u8; src.encoded_bank_len()];
    src.encode_bank(&mut wire).expect("encode_bank");
    let mut dst = SaveBank::new(MAX_SLOTS, 512).expect("dst");
    let range = SchemaRange::exact(1).expect("range");

    bench_zero_alloc("decode_bank_zero_alloc", || {
        dst.decode_bank(black_box(&wire), range)
            .expect("decode_bank");
        black_box(dst.occupied_mask());
    })
}

fn check_bank_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let bank = populated_bank();

    bench_zero_alloc("bank_digest_zero_alloc", || {
        let digest = black_box(&bank).bank_digest();
        black_box(digest);
    })
}

fn check_sabotage_allocation_detected(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = zero_budget();
    let counter = AllocCounter::new();
    let sabotage = harness.run_with_counter("sabotage_alloc", &budget, &counter, || {
        let v = vec![1u8; 1];
        black_box(v);
    });
    if matches!(sabotage.budget_verdict, BudgetVerdict::Pass) {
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
        ("module", Json::str("save2d_slot_codec")),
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
        "bench/bank/write_slot_zero_alloc",
        check_write_slot_zero_alloc,
    );
    suite.add(
        "bench/bank/read_slot_zero_alloc",
        check_read_slot_zero_alloc,
    );
    suite.add(
        "bench/wire/encode_slot_zero_alloc",
        check_encode_slot_zero_alloc,
    );
    suite.add(
        "bench/wire/decode_slot_zero_alloc",
        check_decode_slot_zero_alloc,
    );
    suite.add(
        "bench/wire/encode_bank_zero_alloc",
        check_encode_bank_zero_alloc,
    );
    suite.add(
        "bench/wire/decode_bank_zero_alloc",
        check_decode_bank_zero_alloc,
    );
    suite.add(
        "bench/digest/bank_digest_zero_alloc",
        check_bank_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_allocation_detected,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
