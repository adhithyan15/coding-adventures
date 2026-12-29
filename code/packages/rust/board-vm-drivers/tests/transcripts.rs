//! BVM26 section 8: conformance transcripts, their negative controls, and the
//! fault matrix.
//!
//! `code/fixtures/board-vm/devices/d1_transcripts.json` records, for each
//! case, every module the library sends and what the board answers, then what
//! the user sees. Every language package must send the same bytes and get the
//! same integers.
//!
//! Regenerate it, after a deliberate change, with this one command from the
//! Rust workspace (the test prints the file; it writes nothing itself):
//!
//! ```text
//! cargo test -q -p board-vm-drivers --test transcripts -- --ignored --nocapture \
//!   | sed -n '/^{$/,/^}$/p' > ../../fixtures/board-vm/devices/d1_transcripts.json
//! ```
//!
//! The known answers in it are not taken on trust from this crate: the test
//! `bme280.rs` checks the arithmetic against the reference oracle and the data
//! sheet's floating-point formulas, and `lsm6dsox.rs` against its
//! sensitivity table.

mod support;

use board_vm_drivers::driver::Driver;
use board_vm_drivers::error::ErrorKind;
use board_vm_drivers::session::{BoardLink, LinkFailure, RunReply, RunStatus, Value};
use board_vm_drivers::transaction::Bytes;
use board_vm_drivers::{
    Bme280, DeviceError, Lsm6dsox, Lsm6dsoxOptions, Reading, ResourcePlan, Sensor, Session,
};
use board_vm_fake_peripherals::Timebase;
use board_vm_fake_peripherals::{
    Bme280 as FakeBme280, BusConfig, Environment, FakeBus, FaultKind, FaultPlan, FaultRule,
    Lsm6dsox as FakeImu, Motion, Part, Selector, Signal,
};
use serde_json::{json, Value as Json};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use support::*;

/// Compiled in, so that the tests read no file while they run.
const FIXTURE: &str = include_str!("../../../../fixtures/board-vm/devices/d1_transcripts.json");

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

// ---------------------------------------------------------------- the cases

struct Case {
    name: &'static str,
    part: &'static str,
    address: u8,
    /// `[accel_range_g, gyro_range_dps, rate_hz]`, for the LSM6DSOX.
    options: Option<[i64; 3]>,
    faults: fn() -> FaultPlan,
    reads: usize,
    /// How long the host waits before each read, in ms.
    gap_ms: u64,
}

fn none() -> FaultPlan {
    FaultPlan::new()
}

fn cases() -> Vec<Case> {
    let bme = |name, faults, reads| Case {
        name,
        part: "bme280",
        address: 0x76,
        options: None,
        faults,
        reads,
        gap_ms: 50,
    };
    let imu = |name, options, faults, reads| Case {
        name,
        part: "lsm6dsox",
        address: 0x6A,
        options: Some(options),
        faults,
        reads,
        gap_ms: 50,
    };
    vec![
        bme("bme280 open and two reads", none, 2),
        imu("lsm6dsox 2g 250dps 104Hz", [2, 250, 104], none, 2),
        imu("lsm6dsox 16g 125dps 26Hz", [16, 125, 26], none, 1),
        imu("lsm6dsox 4g 2000dps 208Hz", [4, 2000, 208], none, 1),
        imu("lsm6dsox 8g 1000dps 52Hz", [8, 1000, 52], none, 1),
        Case {
            gap_ms: 0,
            ..imu("lsm6dsox read faster than the rate", [2, 250, 26], none, 2)
        },
        bme(
            "bme280 nack on the second read",
            || {
                FaultPlan::new().with(FaultRule::once(
                    Selector::Register(0xF7),
                    1,
                    FaultKind::AddressNack,
                ))
            },
            3,
        ),
        bme(
            "bme280 wrong chip",
            || {
                FaultPlan::new().with(FaultRule::forever(
                    Selector::Register(0xD0),
                    0,
                    FaultKind::WrongChipId(0x58),
                ))
            },
            0,
        ),
        bme(
            "bme280 blank calibration",
            || {
                FaultPlan::new().with(FaultRule::forever(
                    Selector::Register(0x88),
                    0,
                    FaultKind::BlankCalibration(0x00),
                ))
            },
            0,
        ),
        bme(
            "bme280 never ready",
            || FaultPlan::new().with(FaultRule::forever(Selector::Any, 0, FaultKind::NeverReady)),
            1,
        ),
        imu(
            "lsm6dsox configuration lost",
            [2, 250, 104],
            || {
                FaultPlan::new().with(FaultRule::once(
                    Selector::Register(0x10),
                    0,
                    FaultKind::PowerCycle,
                ))
            },
            1,
        ),
    ]
}

fn driver_of(part: &str, options: Option<[i64; 3]>) -> Box<dyn Driver> {
    match options {
        Some([a, g, r]) => {
            assert_eq!(part, "lsm6dsox");
            Box::new(Lsm6dsox::new(Lsm6dsoxOptions::new(a, g, r).unwrap()))
        }
        None => Box::new(Bme280::new()),
    }
}

/// `Sensor` is generic over the driver; let it hold a boxed one.
struct Boxed(Box<dyn Driver>);

impl Driver for Boxed {
    fn part(&self) -> &'static str {
        self.0.part()
    }
    fn requirements(&self) -> board_vm_drivers::driver::Requirements {
        self.0.requirements()
    }
    fn begin(&mut self, request: board_vm_drivers::Request) -> board_vm_drivers::Step {
        self.0.begin(request)
    }
    fn resume(&mut self, result: board_vm_drivers::driver::TxResult<'_>) -> board_vm_drivers::Step {
        self.0.resume(result)
    }
}

// ------------------------------------------------------- recording a case

fn failure_json(failure: LinkFailure) -> Json {
    match failure {
        LinkFailure::Transport => json!({ "transport": true }),
        LinkFailure::Board { code, offset } => json!({ "board_code": code, "offset": offset }),
    }
}

/// Passes through to the fake board and writes down what crossed.
struct Recorder {
    inner: Link,
    loaded: Vec<u8>,
    log: Rc<RefCell<Vec<Json>>>,
}

impl Recorder {
    fn note(&self, reply: Json) {
        self.log
            .borrow_mut()
            .push(json!({ "module": hex(&self.loaded), "reply": reply }));
    }
}

impl BoardLink for Recorder {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        self.loaded = module.to_vec();
        self.inner.upload(module)
    }
    fn run(
        &mut self,
        budget: u32,
        mode: board_vm_drivers::RunMode,
    ) -> Result<RunReply, LinkFailure> {
        let outcome = self.inner.run(budget, mode);
        self.note(match outcome {
            Ok(RunReply { value, .. }) => match value {
                Value::Unit => json!({ "unit": true }),
                Value::U8(byte) => json!({ "u8": byte }),
                Value::Bytes(bytes) => json!({ "bytes": hex(bytes.as_slice()) }),
                // No I2C module returns a level.
                Value::Bool(_) | Value::U16(_) | Value::Other => json!({ "other": true }),
            },
            Err(failure) => failure_json(failure),
        });
        outcome
    }
    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        self.log.borrow_mut().push(json!({ "reset_vm": true }));
        self.inner.reset_vm()
    }
    fn timeout_ms(&self) -> u32 {
        self.inner.timeout_ms()
    }
    fn set_timeout_ms(&mut self, ms: u32) -> Result<(), LinkFailure> {
        self.inner.set_timeout_ms(ms)
    }
}

fn reading_json(reading: &Reading) -> Json {
    let channels: serde_json::Map<String, Json> = reading
        .channels()
        .iter()
        .map(|c| (c.name.to_owned(), json!([c.value, c.unit, c.scale])))
        .collect();
    json!({ "reading": { "channels": channels, "raw": hex(reading.raw()) } })
}

fn error_json(error: &DeviceError) -> Json {
    let mut out = serde_json::Map::new();
    let mut put = |key: &str, value: Option<Json>| {
        if let Some(value) = value {
            out.insert(key.to_owned(), value);
        }
    };
    put("kind", Some(json!(error.kind.name())));
    put("effect", Some(json!(error.effect().name())));
    put("part", error.part.map(|v| json!(v)));
    put("bus", error.bus.map(|v| json!(v)));
    put("address", error.address.map(|v| json!(v)));
    put("operation", error.operation.map(|v| json!(v)));
    put("step", error.step.as_ref().map(|v| json!(v)));
    put("board_code", error.board_code.map(|v| json!(v)));
    put("offset", error.offset.map(|v| json!(v)));
    put("raw", error.raw.as_ref().map(|v| json!(hex(v))));
    json!({ "error": out })
}

fn bench(
    address: u8,
    part: Part<'static>,
    faults: FaultPlan,
) -> (Bus, &'static board_vm_fake_peripherals::VirtualClock) {
    let clock = leak_clock();
    let mut bus = FakeBus::new(clock, BusConfig::default());
    bus.attach(1, address, part, faults).expect("attach");
    (Rc::new(RefCell::new(bus)), clock)
}

fn fake_part(part: &str) -> Part<'static> {
    if part == "bme280" {
        Part::Bme280(FakeBme280::new(Environment::default()))
    } else {
        Part::Lsm6dsox(FakeImu::new(Motion {
            accel_mg: [
                Signal::constant(-250),
                Signal::constant(100),
                Signal::constant(1000),
            ],
            gyro_mdps: [
                Signal::constant(10_000),
                Signal::constant(-20_000),
                Signal::constant(500),
            ],
            temperature_centi_c: Signal::constant(3125),
        }))
    }
}

/// Open (and then read) through `link`, collecting what the user sees.
fn operate<L: BoardLink>(
    link: L,
    clock: &'static board_vm_fake_peripherals::VirtualClock,
    case_part: &str,
    address: u8,
    options: Option<[i64; 3]>,
    reads: usize,
    gap_ms: u64,
) -> Vec<Json> {
    let mut session = Session::new(
        link,
        SharedClock(clock),
        ResourcePlan::new(profile(), features()),
        cap(),
    );
    let handle = session.plan_mut().i2c_device(1, address).unwrap();
    let mut sensor = Sensor::new(Boxed(driver_of(case_part, options)), handle);
    let mut seen = Vec::new();
    match sensor.open(&mut session) {
        Ok(()) => seen.push(json!({ "opened": true })),
        Err(error) => seen.push(error_json(&error)),
    }
    for _ in 0..reads {
        clock.elapse_us(gap_ms * 1000);
        seen.push(match sensor.read(&mut session) {
            Ok(reading) => reading_json(&reading),
            Err(error) => error_json(&error),
        });
    }
    seen
}

fn record(case: &Case) -> Json {
    let (bus, clock) = bench(case.address, fake_part(case.part), (case.faults)());
    let log = Rc::new(RefCell::new(Vec::new()));
    let link = Recorder {
        inner: Link::new(bus, clock),
        loaded: Vec::new(),
        log: log.clone(),
    };
    let user = operate(
        link,
        clock,
        case.part,
        case.address,
        case.options,
        case.reads,
        case.gap_ms,
    );
    let exchanges = log.borrow().clone();
    json!({
        "name": case.name,
        "part": case.part,
        "bus": 1,
        "address": case.address,
        "options": case.options.map(|[a, g, r]| json!({
            "accel_range_g": a, "gyro_range_dps": g, "rate_hz": r
        })),
        "reads": case.reads,
        "gap_ms": case.gap_ms,
        "exchanges": exchanges,
        "user": user,
    })
}

fn record_all() -> Json {
    json!({
        "spec": "BVM26",
        "generated_by": "rust/board-vm-drivers tests/transcripts.rs",
        "cases": cases().iter().map(record).collect::<Vec<_>>(),
    })
}

fn fixture() -> Json {
    serde_json::from_str(FIXTURE).expect("json")
}

#[test]
#[ignore = "prints the fixture; run it after a deliberate change"]
fn regenerate() {
    println!("\n{}", serde_json::to_string_pretty(&record_all()).unwrap());
}

#[test]
fn the_library_still_produces_the_recorded_transcripts() {
    let (recorded, now) = (fixture(), record_all());
    let cases = now["cases"].as_array().unwrap();
    assert_eq!(recorded["cases"].as_array().unwrap().len(), cases.len());
    for (old, new) in recorded["cases"].as_array().unwrap().iter().zip(cases) {
        assert_eq!(old, new, "{}", new["name"]);
    }
}

// ------------------------------------------------- the negative controls

/// Plays a recorded case back: the module sent must be the recorded one, and
/// the board's recorded answer is returned.
struct Replay {
    exchanges: VecDeque<Json>,
    loaded: Vec<u8>,
}

impl BoardLink for Replay {
    fn upload(&mut self, module: &[u8]) -> Result<(), LinkFailure> {
        self.loaded = module.to_vec();
        Ok(())
    }
    fn run(&mut self, _: u32, _: board_vm_drivers::RunMode) -> Result<RunReply, LinkFailure> {
        let next = self.exchanges.pop_front().ok_or(LinkFailure::Transport)?;
        let reply = &next["reply"];
        // A transcript that does not match what is sent is a broken one.
        if next["module"].as_str().map(unhex).as_deref() != Some(&self.loaded[..]) {
            return Err(LinkFailure::Transport);
        }
        if let Some(code) = reply["board_code"].as_u64() {
            return Err(LinkFailure::Board {
                code: code as u16,
                offset: reply["offset"].as_u64().map(|o| o as u32),
            });
        }
        let value = if let Some(text) = reply["bytes"].as_str() {
            Value::Bytes(Bytes::new(&unhex(text)).unwrap())
        } else if let Some(byte) = reply["u8"].as_u64() {
            Value::U8(byte as u8)
        } else {
            Value::Unit
        };
        Ok(RunReply {
            status: RunStatus::Halted,
            value,
        })
    }
    fn reset_vm(&mut self) -> Result<(), LinkFailure> {
        let next = self.exchanges.pop_front().ok_or(LinkFailure::Transport)?;
        (next["reset_vm"] == true)
            .then_some(())
            .ok_or(LinkFailure::Transport)
    }
    fn timeout_ms(&self) -> u32 {
        5_000
    }
    fn set_timeout_ms(&mut self, _: u32) -> Result<(), LinkFailure> {
        Ok(())
    }
}

/// Whether the library, given this transcript, shows the user what it records.
fn replays(case: &Json) -> bool {
    let link = Replay {
        exchanges: case["exchanges"]
            .as_array()
            .unwrap()
            .iter()
            .cloned()
            .collect(),
        loaded: Vec::new(),
    };
    let options = case["options"]
        .as_object()
        .map(|o| ["accel_range_g", "gyro_range_dps", "rate_hz"].map(|k| o[k].as_i64().unwrap()));
    let seen = operate(
        link,
        leak_clock(),
        case["part"].as_str().unwrap(),
        case["address"].as_u64().unwrap() as u8,
        options,
        case["reads"].as_u64().unwrap() as usize,
        case["gap_ms"].as_u64().unwrap(),
    );
    Json::Array(seen) == case["user"]
}

fn case_named(name: &str) -> Json {
    fixture()["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .expect("case")
        .clone()
}

#[test]
fn every_recorded_case_replays() {
    for case in fixture()["cases"].as_array().unwrap() {
        assert!(replays(case), "{}", case["name"]);
    }
}

#[test]
fn a_changed_calibration_byte_fails() {
    let mut case = case_named("bme280 open and two reads");
    // The second exchange returns the first calibration block; change dig_T2.
    let block = case["exchanges"][1]["reply"]["bytes"].as_str().unwrap();
    let mut bytes = unhex(block);
    assert_eq!(bytes.len(), 26);
    bytes[3] ^= 0x01;
    case["exchanges"][1]["reply"]["bytes"] = json!(hex(&bytes));
    assert!(!replays(&case));
}

#[test]
fn a_dropped_transaction_fails() {
    for name in ["bme280 open and two reads", "lsm6dsox 2g 250dps 104Hz"] {
        let case = case_named(name);
        for index in 0..case["exchanges"].as_array().unwrap().len() {
            let mut broken = case.clone();
            broken["exchanges"].as_array_mut().unwrap().remove(index);
            assert!(!replays(&broken), "{name}: dropped {index}");
        }
    }
}

#[test]
fn a_reordered_transaction_fails() {
    for name in ["bme280 open and two reads", "lsm6dsox 2g 250dps 104Hz"] {
        let case = case_named(name);
        let exchanges = case["exchanges"].as_array().unwrap();
        for index in 0..exchanges.len() - 1 {
            // Swapping two identical exchanges changes nothing.
            if exchanges[index] == exchanges[index + 1] {
                continue;
            }
            let mut broken = case.clone();
            broken["exchanges"]
                .as_array_mut()
                .unwrap()
                .swap(index, index + 1);
            assert!(!replays(&broken), "{name}: swapped {index}");
        }
    }
}

// ------------------------------------------------------- the fault matrix

/// What api.json lets one operation of one part raise.
fn raises(part: &str, operation: &str) -> Vec<Json> {
    let api: Json = serde_json::from_str(include_str!(
        "../../../../fixtures/board-vm/devices/api.json"
    ))
    .unwrap();
    let list = |v: &Json| v.as_array().unwrap().clone();
    let named = |v: &Json, name: &str| list(v).into_iter().find(|x| x["name"] == name).unwrap();
    let method = named(&named(&api["devices"], part)["methods"], operation);
    let mut allowed = list(&method["raises"]);
    allowed.extend(list(&api["errors"]["exchange_raises"]));
    allowed
}

/// One fault of each kind, at each transaction of an open and a read: the user
/// gets either exactly the healthy answer or a typed error, never a different
/// number.
#[test]
fn a_single_fault_anywhere_never_changes_a_number() {
    let kinds = [
        FaultKind::AddressNack,
        FaultKind::DataNack { after: 0 },
        FaultKind::DataNack { after: 1 },
        FaultKind::ArbitrationLost,
        FaultKind::StuckBus {
            release_after_pulses: None,
        },
        FaultKind::ClockStretch { us_per_byte: 500 },
        FaultKind::PowerCycle,
        FaultKind::BoardReset,
    ];
    for (part, address, options) in [
        ("bme280", 0x76, None),
        ("lsm6dsox", 0x6A, Some([2, 250, 104])),
    ] {
        let run = |faults| {
            let (bus, clock) = bench(address, fake_part(part), faults);
            let link = Link::new(bus.clone(), clock);
            let seen = operate(link, clock, part, address, options, 2, 50);
            (seen, bus)
        };
        let healthy = run(FaultPlan::new()).0;
        let good = |v: &Json| v["reading"]["channels"].clone();
        for kind in kinds {
            let mut struck = 0;
            for from in 0..40 {
                let (seen, bus) =
                    run(FaultPlan::new().with(FaultRule::once(Selector::Any, from, kind)));
                if bus.borrow().took_effect(1, address, 0) == 0 {
                    continue;
                }
                struck += 1;
                for (got, want) in seen.iter().zip(&healthy) {
                    match got.get("error") {
                        Some(error) => {
                            // api.json's list for that operation of that
                            // part, plus what any exchange may raise.
                            let operation = error["operation"].as_str().unwrap();
                            let allowed = raises(part, operation);
                            assert!(
                                allowed.iter().any(|k| *k == error["kind"]),
                                "{part} {kind:?} {from}: {got} not in {allowed:?}"
                            );
                            let name = error["kind"].as_str().unwrap();
                            assert!(
                                ErrorKind::ALL.iter().any(|k| k.name() == name)
                                    && name != "internal",
                                "{part} {kind:?} {from}: {got}"
                            );
                        }
                        None => assert_eq!(good(got), good(want), "{part} {kind:?} {from}: {got}"),
                    }
                }
            }
            assert!(struck > 0, "{part}: {kind:?} never took effect");
        }
    }
}

/// The kinds the executor raises on its own, which no fault of a part causes:
/// each is in api.json for the operation that raised it.
#[test]
fn the_executors_own_errors_are_listed_for_their_operations() {
    let listed = |part: &str, error: &DeviceError| {
        let operation = error.operation.expect("operation");
        assert!(
            raises(part, operation)
                .iter()
                .any(|k| *k == error.kind.name()),
            "{part} {operation}: {error}"
        );
        error.kind
    };
    for (part, address, options) in [
        ("bme280", 0x76, None),
        ("lsm6dsox", 0x6A, Some([2, 250, 104])),
    ] {
        let (bus, clock) = bench(address, fake_part(part), FaultPlan::new());
        let mut session = Session::new(
            Link::new(bus.clone(), clock),
            SharedClock(clock),
            ResourcePlan::new(profile(), features()),
            cap(),
        );
        let handle = session.plan_mut().i2c_device(1, address).unwrap();
        let mut sensor = Sensor::new(Boxed(driver_of(part, options)), handle);
        sensor.open(&mut session).unwrap();
        // The board restarts: `board_reset`, and the session is over.
        bus.borrow_mut().reset_board();
        let error = sensor.read(&mut session).unwrap_err();
        assert_eq!(listed(part, &error), ErrorKind::BoardReset);
        for error in [
            sensor.read(&mut session).unwrap_err(),
            sensor.open(&mut session).unwrap_err(),
        ] {
            assert_eq!(listed(part, &error), ErrorKind::Closed);
        }

        // A clock that goes backwards, at `open` and then at `read`.
        for times in [vec![-1], vec![10, 9]] {
            let (bus, clock) = bench(address, fake_part(part), FaultPlan::new());
            let mut session = Session::new(
                Link::new(bus, clock),
                Times(times.into()),
                ResourcePlan::new(profile(), features()),
                cap(),
            );
            let handle = session.plan_mut().i2c_device(1, address).unwrap();
            let mut sensor = Sensor::new(Boxed(driver_of(part, options)), handle);
            let error = match sensor.open(&mut session) {
                Ok(()) => sensor.read(&mut session).unwrap_err(),
                Err(error) => error,
            };
            assert_eq!(listed(part, &error), ErrorKind::Config);
        }
    }
}

/// Answers with the listed times, one a call.
struct Times(VecDeque<i64>);

impl board_vm_drivers::Clock for Times {
    fn now_ms(&mut self) -> i64 {
        self.0.pop_front().unwrap_or(i64::MAX)
    }
    fn sleep_ms(&mut self, _: u32) {}
}
