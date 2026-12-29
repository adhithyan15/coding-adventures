//! The crate against the K1 API fixture, and the builder's limits: every
//! module within the upload cap, every module valid to the board's own
//! validator, and random inputs that never panic.

mod support;

use board_vm_drivers::driver::TxResult;
use board_vm_drivers::emit::{self, Action, UploadCap, CALL_BOUND_MS, I2C_TRANSFER_BOUND_MS};
use board_vm_drivers::error::{classify_board_code, AnswerTo, Effect, ErrorKind};
use board_vm_drivers::session::MAX_LINK_TIMEOUT_MS;
use board_vm_drivers::transaction::{BusStep, Bytes, ResultSpec, MAX_STEPS};
use board_vm_drivers::{
    Bme280, BusTransaction, DeviceError, Driver, Lsm6dsox, Lsm6dsoxOptions, Request, Step,
};
use board_vm_ir::{parse_module, validate, CapabilitySet};
use serde_json::Value as Json;
use std::collections::BTreeSet;
use support::{cap, Rng, SEED};

fn api() -> Json {
    serde_json::from_str(include_str!(
        "../../../../fixtures/board-vm/devices/api.json"
    ))
    .unwrap()
}

#[test]
fn kinds_and_effects_match_the_api_fixture() {
    let api = api();
    let kinds: Vec<&str> = api["errors"]["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| {
            let name = k.as_str().or_else(|| k["name"].as_str()).unwrap();
            name
        })
        .collect();
    let ours: Vec<&str> = ErrorKind::ALL.iter().map(|k| k.name()).collect();
    assert_eq!(sorted(kinds), sorted(ours));
    for kind in ErrorKind::ALL {
        let entry = api["errors"]["kinds"]
            .as_array()
            .unwrap()
            .iter()
            .find(|k| k["name"] == kind.name() || k["kind"] == kind.name());
        if let Some(effect) = entry.and_then(|e| e["effect"].as_str()) {
            assert_eq!(effect, kind.effect().name(), "{}", kind.name());
        }
        assert!(!kind.message().is_empty());
    }
}

fn sorted(mut v: Vec<&str>) -> Vec<&str> {
    v.sort_unstable();
    v
}

#[test]
fn the_board_code_table_matches_the_api_fixture() {
    let api = api();
    let rows = api["errors"]["board_codes"].as_array().unwrap();
    let code_of = |row: &Json| {
        row["code"].as_u64().unwrap_or_else(|| {
            u64::from_str_radix(row["code"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap()
        }) as u16
    };
    let default = api["errors"]["board_code_default"].as_str().unwrap();
    for code in 0..=0x0500u16 {
        for (name, answer) in [
            ("upload", AnswerTo::Upload),
            ("run", AnswerTo::Run),
            ("any", AnswerTo::Any),
        ] {
            let find = |to: &str| {
                rows.iter()
                    .find(|r| code_of(r) == code && r["answer_to"] == to)
                    .map(|r| r["kind"].as_str().unwrap())
            };
            let want = find(name).or_else(|| find("any")).unwrap_or(default);
            assert_eq!(
                classify_board_code(code, answer).name(),
                want,
                "{code:#06x} {name}"
            );
        }
    }
}

#[test]
fn errors_print_their_kind_reason_and_step() {
    let mut error = DeviceError::new(ErrorKind::BoardRefused);
    assert_eq!(
        error.to_string(),
        "board_refused: the board refused the run"
    );
    error.step = Some("reading".into());
    assert_eq!(
        error.to_string(),
        "board_refused: the board refused the run (reading)"
    );
    let error = DeviceError::because(ErrorKind::Config, "no");
    assert_eq!(error.to_string(), "config: no");
    assert_eq!(Effect::NotSent.name(), "not_sent");
    assert_eq!(Effect::Unknown.name(), "unknown");
    let as_error: &dyn std::error::Error = &error;
    assert!(as_error.source().is_none());
}

/// The board's own validator accepts the module, within eight stack slots.
fn assert_loads(bytes: &[u8]) {
    let module = parse_module(bytes).expect("parses");
    assert!(module.max_stack <= 8);
    let mut caps = CapabilitySet::empty().with_i2c();
    caps.time = true;
    validate(&module, caps, 8).expect("validates");
}

/// Every transaction a driver can emit, by answering it successfully.
fn driver_transactions(driver: &mut dyn Driver, replies: &[&[u8]]) -> Vec<BusTransaction> {
    let mut out = Vec::new();
    let mut replies = replies.iter();
    for request in [Request::Open, Request::Read] {
        let mut step = driver.begin(request);
        while let Step::Run(tx) = step {
            out.push(tx);
            let reply = replies.next().expect("a reply for every transaction");
            step = driver.resume(if reply.is_empty() {
                TxResult::None
            } else {
                TxResult::Bytes(reply)
            });
        }
        assert!(!matches!(step, Step::Fail(_)), "{step:?}");
    }
    out
}

#[test]
fn every_driver_module_is_within_the_cap() {
    let block_a = [
        0x70u8, 0x6B, 0x43, 0x67, 0x18, 0xFC, 0x7D, 0x8E, 0x43, 0xD6, 0xD0, 0x0B, 0x27, 0x0B, 0x8C,
        0x00, 0xF9, 0xFF, 0x8C, 0x3C, 0xF8, 0xC6, 0x70, 0x17, 0x00, 0x4B,
    ];
    let block_b = [0x6Au8, 0x01, 0x00, 0x13, 0x28, 0x03, 0x1E];
    let data = [0x65u8, 0x5A, 0xC0, 0x7E, 0xED, 0x00, 0x75, 0x30];
    let mut sizes = Vec::new();
    let bme = driver_transactions(
        &mut Bme280::new(),
        &[&[0x60], &block_a, &block_b, &[], &data],
    );
    sizes.push(("bme280", bme));
    // Status bits set, then data that is neither all ones nor all zeros.
    let imu_data = [3u8; 16];
    for a in [2, 4, 8, 16] {
        for g in [125, 250, 500, 1000, 2000] {
            for r in [26, 52, 104, 208] {
                let options = Lsm6dsoxOptions::new(a, g, r).unwrap();
                let txs =
                    driver_transactions(&mut Lsm6dsox::new(options), &[&[0x6C], &[], &imu_data]);
                sizes.push(("lsm6dsox", txs));
            }
        }
    }
    let mut largest = std::collections::BTreeMap::new();
    for (part, transactions) in &sizes {
        for (index, tx) in transactions.iter().enumerate() {
            // Bus and address at their largest encodings.
            let module = emit::module(tx, 1, 0x77, cap()).expect("fits");
            assert!(module.bytes.len() <= cap().bytes());
            assert!(module.worst_case_ms <= 5_000, "{part} {index}");
            assert!(module.instruction_budget <= 1_000);
            assert_loads(&module.bytes);
            let entry = largest.entry((*part, index)).or_insert(0);
            *entry = module.bytes.len().max(*entry);
        }
    }
    // Exactly the sizes the spec states: growth fails here.
    let report: Vec<String> = largest
        .iter()
        .map(|((part, index), size)| format!("{part}[{index}]={size}"))
        .collect();
    println!("{report:?}");
    // What each driver declares is exactly its largest module, so that the
    // check at `open` refuses no board that would have worked.
    for (part, declared) in [
        ("bme280", Bme280::new().requirements().max_module_bytes),
        (
            "lsm6dsox",
            Lsm6dsox::new(Lsm6dsoxOptions::new(2, 250, 104).unwrap())
                .requirements()
                .max_module_bytes,
        ),
    ] {
        let actual = largest.iter().filter(|((p, _), _)| *p == part);
        assert_eq!(
            actual.map(|(_, &size)| size).max(),
            Some(declared.into()),
            "{part}"
        );
    }
    let pinned = [30, 92, 30, 40, 92, 30, 72, 96];
    let sizes: Vec<usize> = largest.values().copied().collect();
    assert_eq!(sizes, pinned, "{report:?}");
}

#[test]
fn the_cap_is_exact_and_over_it_is_rule_too_large() {
    let tx = BusTransaction::new()
        .write(&[1; 20])
        .unwrap()
        .read(&[1], 1)
        .unwrap();
    let size = emit::module(&tx, 0, 0x20, cap()).unwrap().bytes.len();
    let exact = UploadCap::from_board(size as u32, 256);
    emit::module(&tx, 0, 0x20, exact).expect("exactly the cap");
    let under = UploadCap::from_board(size as u32 - 1, 256);
    let error = emit::module(&tx, 0, 0x20, under).unwrap_err();
    assert_eq!(error.kind, ErrorKind::RuleTooLarge);
}

#[test]
fn builder_values_are_checked() {
    let new = BusTransaction::new;
    let config =
        |r: Result<BusTransaction, DeviceError>| assert_eq!(r.unwrap_err().kind, ErrorKind::Config);
    config(new().write(&[]));
    config(new().write(&[0; 33]));
    config(new().sleep_ms(0));
    config(new().poll(0, 0, 0, 1));
    config(new().poll(0, 0x0F, 0x10, 1));
    config(new().poll(0, 1, 1, 0));
    config(new().poll(0, 1, 1, 101));
    config(new().read(&[0; 33], 1));
    config(new().read(&[], 0));
    config(new().read(&[], 33));
    new().write(&[0; 32]).unwrap().read(&[0; 32], 32).unwrap();
    new()
        .sleep_ms(u16::MAX)
        .unwrap()
        .poll(0, 255, 255, 100)
        .unwrap();
    assert!(Bytes::new(&[0; 33]).is_none());
    let mut full = BusTransaction::default();
    for _ in 0..MAX_STEPS {
        full = full.sleep_ms(1).unwrap();
    }
    assert_eq!(full.sleep_ms(1).unwrap_err().kind, ErrorKind::RuleTooLarge);
}

#[test]
fn worst_case_time_counts_every_transfer_try_and_sleep() {
    let tx = BusTransaction::new()
        .write(&[1])
        .unwrap()
        .sleep_ms(300)
        .unwrap()
        .poll(2, 1, 1, 10)
        .unwrap()
        .read(&[], 4)
        .unwrap();
    let module = emit::module(&tx, 0, 0x20, cap()).unwrap();
    let transfer = I2C_TRANSFER_BOUND_MS;
    let poll = 10 * (2 * transfer + 1);
    assert_eq!(
        module.worst_case_ms,
        CALL_BOUND_MS + transfer + 300 + poll + transfer
    );
    assert!(MAX_LINK_TIMEOUT_MS > module.worst_case_ms);
    assert_eq!(module.action_at(0), Some(Action::OpenBus));
    let actions: Vec<Action> = module.steps.iter().map(|(_, a)| *a).collect();
    assert_eq!(
        actions,
        [
            Action::OpenBus,
            Action::Write(1),
            Action::Sleep,
            Action::Poll(2),
            Action::Read(None)
        ]
    );
}

fn random_transaction(rng: &mut Rng) -> BusTransaction {
    let mut tx = BusTransaction::new();
    for _ in 0..rng.below(12) {
        let bytes: Vec<u8> = (0..1 + rng.below(32)).map(|_| rng.byte()).collect();
        tx = match rng.below(3) {
            0 => tx.write(&bytes),
            1 => tx.sleep_ms(1 + rng.below(65_535) as u16),
            _ => {
                let mask = rng.byte().max(1);
                tx.poll(
                    rng.byte(),
                    mask,
                    rng.byte() & mask,
                    1 + rng.below(100) as u8,
                )
            }
        }
        .unwrap();
    }
    if rng.below(2) == 0 {
        let write: Vec<u8> = (0..rng.below(33)).map(|_| rng.byte()).collect();
        tx = tx.read(&write, 1 + rng.below(32) as u8).unwrap();
    }
    tx
}

#[test]
fn any_transaction_compiles_to_a_loadable_module_or_is_too_large() {
    let mut rng = Rng::new(SEED);
    let (mut built, mut refused) = (0, 0);
    for _ in 0..3_000 {
        let tx = random_transaction(&mut rng);
        let bus = rng.byte();
        match emit::module(&tx, bus, 0x08 + rng.below(112) as u8, cap()) {
            Ok(module) => {
                built += 1;
                assert!(module.bytes.len() <= cap().bytes());
                assert_loads(&module.bytes);
                assert!(module.steps.windows(2).all(|w| w[0].0 < w[1].0));
                let polls = tx
                    .steps()
                    .filter(|s| matches!(s, BusStep::Poll { .. }))
                    .count();
                let reads = module
                    .steps
                    .iter()
                    .filter(|s| matches!(s.1, Action::Poll(_)))
                    .count();
                assert_eq!(polls, reads);
            }
            Err(error) => {
                refused += 1;
                assert_eq!(error.kind, ErrorKind::RuleTooLarge);
            }
        }
    }
    assert!(built > 500 && refused > 100, "{built} {refused}");
}

/// The kinds each operation of each driver produced, over random replies.
///
/// Replies are mostly of the length asked for, so that runs get past `open`
/// and reach the arithmetic.
fn kinds_drivers_produce() -> BTreeSet<(&'static str, &'static str, &'static str)> {
    let mut rng = Rng::new(SEED ^ 1);
    let options = Lsm6dsoxOptions::new(4, 500, 104).unwrap();
    let mut drivers: [Box<dyn Driver>; 2] =
        [Box::new(Bme280::new()), Box::new(Lsm6dsox::new(options))];
    let mut seen = BTreeSet::new();
    for _ in 0..60_000 {
        let driver = &mut drivers[rng.below(2) as usize];
        let request = if rng.below(6) == 0 {
            Request::Open
        } else {
            Request::Read
        };
        let mut step = driver.begin(request);
        let mut transactions = 0;
        while let Step::Run(tx) = step {
            transactions += 1;
            assert!(transactions <= 5);
            let asked = match *tx.result() {
                ResultSpec::Read { n, .. } => usize::from(n),
                ResultSpec::None => 0,
            };
            let n = if rng.below(8) == 0 {
                rng.below(33) as usize
            } else {
                asked
            };
            let fill = rng.below(8);
            let mut bytes: Vec<u8> = (0..n)
                .map(|_| match fill {
                    0 => 0x00,
                    1 => 0xFF,
                    _ => rng.byte(),
                })
                .collect();
            if n == 1 && rng.below(4) != 0 {
                bytes[0] = if driver.part() == "bme280" {
                    0x60
                } else {
                    0x6C
                };
            }
            step = driver.resume(match rng.below(12) {
                0 => TxResult::None,
                1 => TxResult::GaveUp(rng.byte()),
                _ if asked == 0 && rng.below(4) != 0 => TxResult::None,
                _ => TxResult::Bytes(&bytes),
            });
        }
        if let Step::Fail(fault) = step {
            assert!(!fault.detail.is_empty());
            seen.insert((driver.part(), request.name(), fault.kind.name()));
        }
        // A reply nobody asked for is a defect, never a value.
        assert!(matches!(
            driver.resume(TxResult::None),
            Step::Fail(fault) if fault.kind == ErrorKind::Internal
        ));
    }
    seen
}

/// The driver's own kinds are exactly api.json's lists, apart from
/// `board_refused`, which only the executor raises.
fn check_raises(
    api: &Json,
    seen: &BTreeSet<(&'static str, &'static str, &'static str)>,
) -> Result<(), String> {
    for part in ["bme280", "lsm6dsox"] {
        for operation in ["open", "read"] {
            let device = api["devices"]
                .as_array()
                .unwrap()
                .iter()
                .find(|d| d["name"] == part)
                .unwrap();
            let method = device["methods"]
                .as_array()
                .unwrap()
                .iter()
                .find(|m| m["name"] == operation)
                .unwrap();
            let listed: BTreeSet<&str> = method["raises"]
                .as_array()
                .unwrap()
                .iter()
                .map(|k| k.as_str().unwrap())
                // Raised by the executor, never by a driver: a refused run, a
                // bad clock, and `open` on a session that already ended.
                .filter(|k| !matches!(*k, "board_refused" | "config"))
                .filter(|k| !(operation == "open" && *k == "closed"))
                .collect();
            let produced: BTreeSet<&str> = seen
                .iter()
                .filter(|(p, o, _)| *p == part && *o == operation)
                .map(|(_, _, k)| *k)
                .collect();
            if listed != produced {
                return Err(format!(
                    "{part} {operation}: api.json lists {listed:?}, the driver raises {produced:?}"
                ));
            }
        }
    }
    Ok(())
}

/// Whatever a board sends back, a driver asks, finishes or fails: it never
/// panics, and it fails only with the kinds api.json lists for it.
#[test]
fn drivers_survive_any_sequence_of_replies() {
    check_raises(&api(), &kinds_drivers_produce()).unwrap();
}

/// The negative control of the check above: take any one of the drivers' kinds
/// out of api.json and it fails.
#[test]
fn removing_a_kind_from_the_api_fixture_fails_the_check() {
    let seen = kinds_drivers_produce();
    let mut removed = 0;
    for &(part, operation, kind) in &seen {
        let mut broken = api();
        let device = broken["devices"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|d| d["name"] == part)
            .unwrap();
        let method = device["methods"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|m| m["name"] == operation)
            .unwrap();
        method["raises"]
            .as_array_mut()
            .unwrap()
            .retain(|k| *k != kind);
        assert!(
            check_raises(&broken, &seen).is_err(),
            "{part} {operation} {kind}"
        );
        removed += 1;
    }
    assert_eq!(removed, 4 + 4 + 2 + 4);
}
