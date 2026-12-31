//! # Microbenchmark Suite and Zero-Allocation Verification (`VER07`) for `inventory-loot2d`
//!
//! Validates on the real heap via `coding_adventures_test_bootstrap`'s
//! `CountingAllocator`:
//! - zero heap allocation in `add_item` / `remove_item` / `split_or_move_slot`
//! - zero heap allocation in `equip` / `unequip` / `total_stat_bonuses`
//! - zero heap allocation in `LootTable::roll_loot`
//! - zero heap allocation in `encode_inventory` / `decode_inventory` / `inventory_digest`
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
use inventory_loot2d::{
    decode_inventory, encode_inventory, EquipSlot, Inventory, ItemDef, LootEntry, LootTable,
    MAX_SNAPSHOT_BYTES,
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

fn sample_inventory() -> Inventory {
    let mut inv = Inventory::new();
    inv.register_item(ItemDef {
        id: 1,
        max_stack: 20,
        equip_slot: None,
        atk_bonus: 0,
        def_bonus: 0,
        spd_bonus: 0,
    })
    .expect("reg 1");
    inv.register_item(ItemDef {
        id: 2,
        max_stack: 1,
        equip_slot: Some(EquipSlot::Weapon),
        atk_bonus: 15,
        def_bonus: 1,
        spd_bonus: 2,
    })
    .expect("reg 2");
    inv.add_item(1, 5).expect("add 1");
    inv.add_item(2, 1).expect("add 2");
    inv
}

fn check_counting_allocator_is_live(_ctx: &Ctx) -> Verdict {
    if !counting_alloc::is_installed() {
        return Verdict::fail(FID_BENCH_FAIL, "counting allocator is not installed");
    }
    Verdict::Pass
}

fn check_add_remove_split_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut inv = sample_inventory();
    bench_zero_alloc("add_remove_split_zero_alloc", || {
        inv.add_item(black_box(1), black_box(5)).expect("add");
        inv.split_or_move_slot(black_box(0), black_box(4), black_box(2))
            .expect("split");
        inv.split_or_move_slot(black_box(4), black_box(0), black_box(2))
            .expect("merge back");
        inv.remove_item(black_box(1), black_box(5)).expect("remove");
        black_box(inv.live_slot_count());
    })
}

fn check_equip_unequip_stats_zero_alloc(_ctx: &Ctx) -> Verdict {
    let mut inv = sample_inventory();
    bench_zero_alloc("equip_unequip_stats_zero_alloc", || {
        inv.equip(black_box(1)).expect("equip");
        let bonuses = inv.total_stat_bonuses().expect("stats");
        black_box(bonuses);
        inv.unequip(black_box(EquipSlot::Weapon)).expect("unequip");
    })
}

fn check_roll_loot_zero_alloc(_ctx: &Ctx) -> Verdict {
    let table = LootTable::from_entries(&[
        LootEntry {
            item_id: 1,
            weight: 70,
            min_qty: 1,
            max_qty: 5,
        },
        LootEntry {
            item_id: 2,
            weight: 30,
            min_qty: 1,
            max_qty: 1,
        },
    ])
    .expect("table");
    let mut idx = 0_u64;
    bench_zero_alloc("roll_loot_zero_alloc", || {
        idx = idx.wrapping_add(1);
        let drop = table
            .roll_loot(black_box(0xCAFE_BABE), black_box(idx))
            .expect("roll");
        black_box(drop);
    })
}

fn check_snapshot_and_digest_zero_alloc(_ctx: &Ctx) -> Verdict {
    let inv = sample_inventory();
    let mut buf = [0_u8; MAX_SNAPSHOT_BYTES];
    let mut dst = Inventory::new();
    bench_zero_alloc("snapshot_and_digest_zero_alloc", || {
        let len = encode_inventory(black_box(&inv), &mut buf).expect("encode");
        decode_inventory(black_box(&buf[..len]), &mut dst).expect("decode");
        let digest = dst.inventory_digest();
        black_box(digest);
    })
}

fn check_sabotage_detection(_ctx: &Ctx) -> Verdict {
    let harness = BenchmarkHarness::new(fast_bench_config(5));
    let budget = zero_budget();
    let alloc = AllocCounter::new();
    let res = harness.run_with_counter("sabotage_alloc_1_byte", &budget, &alloc, || {
        black_box(Vec::<u8>::with_capacity(1))
    });
    if !matches!(
        res.budget_verdict,
        BudgetVerdict::Failed {
            observed: 1,
            limit: 0,
            ..
        }
    ) {
        return Verdict::fail(
            FID_BENCH_FAIL,
            format!(
                "sabotage allocation was not rejected: {:?}",
                res.budget_verdict
            ),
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
        ("module", Json::str("inventory_loot2d")),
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
        "bench/inventory/add_remove_split_zero_alloc",
        check_add_remove_split_zero_alloc,
    );
    suite.add(
        "bench/equip/equip_unequip_stats_zero_alloc",
        check_equip_unequip_stats_zero_alloc,
    );
    suite.add(
        "bench/loot/roll_loot_zero_alloc",
        check_roll_loot_zero_alloc,
    );
    suite.add(
        "bench/snapshot/snapshot_and_digest_zero_alloc",
        check_snapshot_and_digest_zero_alloc,
    );
    suite.add(
        "bench/sabotage/allocation_detected",
        check_sabotage_detection,
    );

    std::process::exit(run::main_recorded(&suite, write_bench_manifest));
}
