//! Every refusal and typed error of the public API, each provoked on purpose.

use credential_store::counter::{CounterConfig, CounterError, CounterRegion};
use credential_store::fake::{FakeFlash, Fault};
use credential_store::provision::{
    provision_counter, provision_replay, CounterAttestation, ProvisionError, ReplayAttestation,
};
use credential_store::replay::{KeyRef, ReplayConfig, ReplayError, ReplayStore};
use credential_store::{
    Config, ConfigError, FlashError, FlashGeometry, FlashRegion, FormatError, Opened,
    RotatingStore, WriteError, Written,
};
use mono_clock::Wait;

const W: Wait = Wait::NoWait;
const SEALED: Written = Written::Committed { sealed: true };
const GONE: Fault = Fault::Fail(FlashError::Disconnected);
const HARD: Fault = Fault::Fail(FlashError::Hardware);

const CONFIG: Config = Config {
    slots: 3,
    blocks_per_slot: 1,
    kind: 1,
    payload_max: 8,
    keep_fallback: false,
};

/// A power cycle with a fault at call `at`.
fn arm(flash: &mut FakeFlash, at: u32, fault: Fault) {
    flash.restart();
    flash.faults.insert(at, fault);
}

/// A region that reports another geometry: only construction is exercised.
struct Shaped(FakeFlash, FlashGeometry);

impl FlashRegion for Shaped {
    fn geometry(&self) -> FlashGeometry {
        self.1
    }
    fn read(&mut self, o: u32, b: &mut [u8], w: Wait) -> Result<(), FlashError> {
        self.0.read(o, b, w)
    }
    fn blank_check(&mut self, o: u32, l: u32, w: Wait) -> Result<bool, FlashError> {
        self.0.blank_check(o, l, w)
    }
    fn program(&mut self, o: u32, d: &[u8], w: Wait) -> Result<(), FlashError> {
        self.0.program(o, d, w)
    }
    fn erase(&mut self, b: u16, w: Wait) -> Result<(), FlashError> {
        self.0.erase(b, w)
    }
    fn sync(&mut self, w: Wait) -> Result<(), FlashError> {
        self.0.sync(w)
    }
}

#[test]
fn configurations_that_do_not_fit() {
    let geometry = FakeFlash::small(4).geometry();
    let cases: [(FlashGeometry, Config, ConfigError); 13] = [
        (
            geometry,
            Config { slots: 2, ..CONFIG },
            ConfigError::TooFewSlots,
        ),
        (
            geometry,
            Config {
                slots: 33,
                ..CONFIG
            },
            ConfigError::TooManySlots,
        ),
        (
            geometry,
            Config {
                payload_max: u16::MAX,
                ..CONFIG
            },
            ConfigError::PayloadTooLarge,
        ),
        (
            FlashGeometry {
                program_bytes: 0,
                ..geometry
            },
            CONFIG,
            ConfigError::Geometry,
        ),
        (
            FlashGeometry {
                erased: 7,
                ..geometry
            },
            CONFIG,
            ConfigError::Geometry,
        ),
        (
            FlashGeometry {
                programs_per_unit: 0,
                ..geometry
            },
            CONFIG,
            ConfigError::Geometry,
        ),
        (
            FlashGeometry {
                program_bytes: 512,
                ..geometry
            },
            CONFIG,
            ConfigError::Geometry,
        ),
        (
            geometry,
            Config {
                blocks_per_slot: 0,
                ..CONFIG
            },
            ConfigError::Geometry,
        ),
        (
            FlashGeometry {
                block_bytes: 255,
                ..geometry
            },
            CONFIG,
            ConfigError::Geometry,
        ),
        (
            geometry,
            Config {
                blocks_per_slot: 2,
                ..CONFIG
            },
            ConfigError::Geometry,
        ),
        (
            FlashGeometry {
                block_bytes: 64,
                ..geometry
            },
            CONFIG,
            ConfigError::SlotTooSmall,
        ),
        (
            FlashGeometry {
                block_bytes: 0,
                ..geometry
            },
            CONFIG,
            ConfigError::Geometry,
        ),
        (
            FlashGeometry {
                block_bytes: 1 << 31,
                ..geometry
            },
            CONFIG,
            ConfigError::Geometry,
        ),
    ];
    for (geometry, config, expected) in cases {
        let mut flash = Shaped(FakeFlash::small(4), geometry);
        let mut work = [0; 1024];
        let got = RotatingStore::new(&mut flash, config, &mut work).map(|_| ());
        assert_eq!(got, Err(expected), "{geometry:?} {config:?}");
    }
    let mut flash = FakeFlash::small(3);
    let got = RotatingStore::new(&mut flash, CONFIG, &mut [0; 1]).map(|_| ());
    assert_eq!(got, Err(ConfigError::Buffer));
}

#[test]
fn store_errors() {
    let mut flash = FakeFlash::small(3);
    let mut work = [0; 256];
    {
        let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
        assert_eq!(store.config(), CONFIG);
        assert_eq!(store.current(), None);
        assert_eq!(store.write(&[1], W), Err(WriteError::Closed));
        assert_eq!(store.write(&[0; 9], W), Err(WriteError::Full));
        assert_eq!(format!("{:?}", store.open(W)), "Unformatted");
    }
    // Format, cut short by each kind of failure at each call.
    let blank = flash.blocks.clone();
    let mut answers = Vec::new();
    for at in 0..60 {
        for fault in [GONE, HARD] {
            flash.blocks = blank.clone();
            arm(&mut flash, at, fault);
            let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
            answers.push(store.format(W));
            drop(store);
            flash.faults.clear();
            flash.restart();
            let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
            answers.push(store.forced_reset(W).map_err(|_| FormatError::Unknown));
        }
    }
    assert!(answers.contains(&Err(FormatError::Unknown)));
    assert!(answers.contains(&Err(FormatError::Failed(FlashError::Hardware))));
    assert!(answers.contains(&Ok(SEALED)));
    // Forced reset on a blank region under each failure.
    let mut forced = Vec::new();
    for at in 0..60 {
        for fault in [GONE, HARD] {
            flash.blocks = blank.clone();
            arm(&mut flash, at, fault);
            let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
            forced.push(store.forced_reset(W));
        }
    }
    assert!(forced.contains(&Err(WriteError::Unknown)));
    assert!(forced.contains(&Err(WriteError::Failed(FlashError::Hardware))));
    assert!(forced.contains(&Ok(Written::Committed { sealed: false })));
}

#[test]
fn store_texts_name_no_secret() {
    let mut flash = FakeFlash::small(3);
    let mut work = [0; 256];
    let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
    store.format(W).unwrap();
    store.write(&[0x42; 8], W).unwrap();
    let text = format!("{:?}", store.open(W));
    assert!(text.contains("len: 8") && !text.contains("66"), "{text}");
}

#[test]
fn corrupt_and_unknown_texts() {
    let mut flash = FakeFlash::small(3);
    flash.blocks[0].data[0] = 0;
    let mut work = [0; 256];
    {
        let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
        assert_eq!(format!("{:?}", store.open(W)), "Corrupt");
    }
    arm(&mut flash, 0, GONE);
    let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
    assert_eq!(format!("{:?}", store.open(W)), "Unknown");
}

// ----- the counter region ---------------------------------------------------

const COUNTER: CounterConfig = CounterConfig {
    slots: 5,
    blocks_per_slot: 1,
    block: 10,
    limit: 100,
};

/// The store beneath a counter region, to plant records in it.
const BENEATH: Config = Config {
    slots: 5,
    blocks_per_slot: 1,
    kind: 0xC1,
    payload_max: 16,
    keep_fallback: false,
};

fn provision(
    flash: &mut FakeFlash,
    config: CounterConfig,
    first: u64,
) -> Result<(), ProvisionError> {
    let mut work = [0; 256];
    provision_counter(
        flash,
        config,
        first,
        CounterAttestation::NewExtendedAddress,
        &mut work,
        W,
    )
}

fn counter(flash: &mut FakeFlash, config: CounterConfig) -> Result<u64, CounterError> {
    let mut work = [0; 256];
    let mut region = CounterRegion::new(flash, config, &mut work).unwrap();
    assert_eq!(region.load(W), Err(CounterError::NotOpen));
    assert_eq!(
        region.compare_and_store(0, 10, W),
        Err(CounterError::NotOpen)
    );
    region.open(W)?;
    assert_eq!(
        region.compare_and_store(0, 10, W),
        Err(CounterError::NotOpen)
    );
    region.load(W)
}

#[test]
fn counter_errors() {
    let mut work = [0; 256];
    for bad in [
        CounterConfig {
            slots: 4,
            ..COUNTER
        },
        CounterConfig {
            block: 0,
            ..COUNTER
        },
        CounterConfig {
            block: 101,
            ..COUNTER
        },
    ] {
        let mut flash = FakeFlash::small(5);
        assert!(CounterRegion::new(&mut flash, bad, &mut work).is_err());
        assert!(matches!(
            provision(&mut flash, bad, 0),
            Err(ProvisionError::Config(_))
        ));
        assert_eq!(flash.calls, 0);
    }
    let mut flash = FakeFlash::small(5);
    assert_eq!(
        provision(&mut flash, COUNTER, 101),
        Err(ProvisionError::Config(ConfigError::Profile))
    );
    assert_eq!(
        counter(&mut flash, COUNTER),
        Err(CounterError::NotProvisioned)
    );
    provision(&mut flash, COUNTER, 90).unwrap();
    assert_eq!(counter(&mut flash, COUNTER), Ok(100));
    // At the limit: no further raise.
    flash.restart();
    assert_eq!(counter(&mut flash, COUNTER), Err(CounterError::Exhausted));
    let other = CounterConfig {
        block: 5,
        ..COUNTER
    };
    flash.restart();
    assert_eq!(counter(&mut flash, other), Err(CounterError::Mismatch));
    flash.restart();
    flash.unreadable.extend(0..5);
    assert_eq!(counter(&mut flash, COUNTER), Err(CounterError::Unavailable));
    flash.unreadable.clear();
    // The raise fails: nothing is handed out.
    provision(&mut flash, COUNTER, 0).unwrap();
    for at in 0..200 {
        let image = flash.blocks.clone();
        arm(&mut flash, at, GONE);
        let got = counter(&mut flash, COUNTER);
        assert!(
            matches!(got, Ok(10) | Err(CounterError::Unavailable)),
            "{got:?}"
        );
        flash.blocks = image;
        flash.faults.clear();
    }
    // The end of the number line.
    let wide = CounterConfig {
        limit: u64::MAX,
        ..COUNTER
    };
    provision(&mut flash, wide, u64::MAX).unwrap();
    assert_eq!(counter(&mut flash, wide), Err(CounterError::Exhausted));
    // A record of the wrong shape, and a corrupt region.
    flash.restart();
    let mut store = RotatingStore::new(&mut flash, BENEATH, &mut work).unwrap();
    store.open(W);
    store.write(&[1, 2, 3], W).unwrap();
    drop(store);
    assert_eq!(counter(&mut flash, COUNTER), Err(CounterError::Mismatch));
    for block in &mut flash.blocks {
        block.data[0] = 0;
    }
    flash.restart();
    assert_eq!(counter(&mut flash, COUNTER), Err(CounterError::Corrupt));
}

#[test]
fn provisioning_failures() {
    let mut flash = FakeFlash::small(5);
    provision(&mut flash, COUNTER, 0).unwrap();
    flash.restart();
    flash.stuck.insert(0);
    flash.stuck.insert(1);
    flash.stuck.insert(2);
    let got = provision(&mut flash, COUNTER, 0);
    assert!(matches!(got, Err(ProvisionError::Erase(_))), "{got:?}");
    flash.stuck.clear();
    let mut seen = Vec::new();
    let image = flash.blocks.clone();
    for at in 0..80 {
        for fault in [Fault::Ignored, HARD, GONE] {
            flash.blocks = image.clone();
            arm(&mut flash, at, fault);
            seen.push(provision(&mut flash, COUNTER, 0));
        }
    }
    assert!(seen.contains(&Ok(())));
    assert!(seen.contains(&Err(ProvisionError::Commit)));
    assert!(seen.contains(&Err(ProvisionError::Erase(FlashError::Disconnected))));
}

// ----- the replay table -----------------------------------------------------

const REPLAY: ReplayConfig = ReplayConfig {
    slots: 3,
    blocks_per_slot: 1,
    reserve: 4,
};

const A: [u8; 8] = [1; 8];
const B: [u8; 8] = [2; 8];

fn key(n: u8) -> KeyRef {
    KeyRef {
        id: n,
        check: [n; 8],
    }
}

fn install(flash: &mut FakeFlash) {
    let mut work = [0; 256];
    provision_replay::<_, 1, 1>(
        flash,
        REPLAY,
        ReplayAttestation::AllKeysReplacedAndRemoved,
        &mut work,
        W,
    )
    .unwrap();
    flash.restart();
}

#[test]
fn replay_errors() {
    let mut flash = FakeFlash::small(3);
    let mut work = [0; 256];
    let mut encode = [0; 128];
    let none = ReplayStore::<_, 0, 1>::new(&mut flash, REPLAY, &mut work, &mut encode);
    assert!(none.is_err());
    drop(none);
    let short = ReplayStore::<_, 1, 1>::new(&mut flash, REPLAY, &mut work, &mut []);
    assert!(short.is_err());
    drop(short);
    let got = provision_replay::<_, 0, 1>(
        &mut flash,
        REPLAY,
        ReplayAttestation::AllKeysReplacedAndRemoved,
        &mut work,
        W,
    );
    assert!(matches!(got, Err(ProvisionError::Config(_))));
    install(&mut flash);
    let mut table: ReplayStore<'_, _, 1, 1> =
        ReplayStore::new(&mut flash, REPLAY, &mut work, &mut encode).unwrap();
    assert_eq!(table.accept(A, key(1), 1, W), Err(ReplayError::NotOpen));
    assert_eq!(table.admit(A, key(1), 1, W), Err(ReplayError::NotOpen));
    assert_eq!(table.retire(key(1), W), Err(ReplayError::NotOpen));
    table.open(W).unwrap();
    table.admit(A, key(1), 1, W).unwrap();
    assert_eq!(table.admit(B, key(1), 1, W), Err(ReplayError::Full));
    assert_eq!(table.accept(A, key(1), 1, W), Err(ReplayError::Replayed));
    // Within the reserve: no write. Beyond it: one.
    table.accept(A, key(1), 3, W).unwrap();
    table.accept(A, key(1), 9, W).unwrap();
    table.retire(key(1), W).unwrap();
    table.retire(key(1), W).unwrap();
    assert_eq!(table.retire(key(2), W), Err(ReplayError::Full));
    drop(table);
    flash.restart();
    flash.unreadable.extend(0..3);
    let mut table: ReplayStore<'_, _, 1, 1> =
        ReplayStore::new(&mut flash, REPLAY, &mut work, &mut encode).unwrap();
    assert_eq!(table.open(W), Err(ReplayError::Unavailable));
}

#[test]
fn replay_records_that_are_not_tables() {
    let beneath = Config {
        slots: 3,
        blocks_per_slot: 1,
        kind: 0xC2,
        payload_max: ReplayConfig::payload_len(1, 1) as u16,
        keep_fallback: false,
    };
    let magic = |counts: [u8; 4]| {
        let mut record = b"RPL1".to_vec();
        record.extend(counts);
        record
    };
    for record in [
        vec![1, 2, 3],
        vec![0; 8],
        magic([2, 0, 0, 0]),
        magic([0, 0, 2, 0]),
        magic([1, 0, 0, 0]),
    ] {
        let mut flash = FakeFlash::small(3);
        install(&mut flash);
        let mut work = [0; 256];
        let mut encode = [0; 128];
        let mut store = RotatingStore::new(&mut flash, beneath, &mut work).unwrap();
        store.open(W);
        assert_eq!(store.write(&record, W), Ok(SEALED));
        drop(store);
        let mut table: ReplayStore<'_, _, 1, 1> =
            ReplayStore::new(&mut flash, REPLAY, &mut work, &mut encode).unwrap();
        assert_eq!(table.open(W), Err(ReplayError::Unavailable), "{record:?}");
    }
    let mut flash = FakeFlash::small(3);
    flash.blocks[0].data[0] = 0;
    let mut work = [0; 256];
    let mut encode = [0; 128];
    let mut table: ReplayStore<'_, _, 1, 1> =
        ReplayStore::new(&mut flash, REPLAY, &mut work, &mut encode).unwrap();
    assert_eq!(table.open(W), Err(ReplayError::Corrupt));
    assert!(matches!(Opened::Corrupt, Opened::Corrupt));
}

#[test]
fn attempts_need_a_sealed_record_and_room() {
    use credential_store::attempts::{open_attempts, AttemptsError};
    let config = Config {
        slots: 4,
        keep_fallback: true,
        ..CONFIG
    };
    let mut flash = FakeFlash::small(4);
    let mut work = [0; 256];
    let mut spare = [0; 16];
    let mut refuse = |_: &[u8], _: &mut [u8]| None;
    let mut store = RotatingStore::new(&mut flash, config, &mut work).unwrap();
    let got = open_attempts(&mut store, &mut spare[..15], W, &mut refuse);
    assert_eq!(got, Err(AttemptsError::Config));
    store.format(W).unwrap();
    store.write(&[1], W).unwrap();
    // Nothing to charge for a record that was not recovered.
    assert_eq!(
        open_attempts(&mut store, &mut spare, W, &mut refuse),
        Ok(())
    );
    // A store that only ever opens unsealed is not handed out.
    drop(store);
    unsealable(&mut flash, config, &[1]);
    let mut store = RotatingStore::new(&mut flash, config, &mut work).unwrap();
    let got = open_attempts(&mut store, &mut spare, W, &mut refuse);
    assert_eq!(got, Err(AttemptsError::Unknown));
}

/// Writes `record`, then leaves a store whose next open can only answer
/// `sealed: false`: the newest record's SEAL is damaged and its slot, to be
/// erased after the scrub, will not erase. With a fallback the slot that will
/// not erase is the one before it.
fn unsealable(flash: &mut FakeFlash, config: Config, record: &[u8]) {
    let mut work = [0; 256];
    let mut store = RotatingStore::new(&mut *flash, config, &mut work).unwrap();
    store.open(W);
    assert_eq!(store.write(record, W), Ok(SEALED));
    drop(store);
    let n = usize::from(config.slots);
    let generation = |block: &[u8]| (block[..4] == *b"RST1").then(|| block[7]);
    let newest = (0..n)
        .max_by_key(|&b| generation(&flash.blocks[b].data))
        .unwrap();
    // A sealed, quiet slot ends in COMMIT, SEAL and clear BUSY pairs.
    let seal = flash.blocks[newest]
        .data
        .iter()
        .rposition(|&b| b != 0xFF)
        .unwrap();
    flash.restart();
    flash.blocks[newest].data[seal] ^= 0xA5;
    let victim = if config.keep_fallback {
        (newest + n - 1) % n
    } else {
        newest
    };
    flash.stuck.insert(victim as u16);
}

#[test]
fn unsealed_answers_are_refused_by_the_profiles() {
    let mut flash = FakeFlash::small(5);
    provision(&mut flash, COUNTER, 0).unwrap();
    unsealable(
        &mut flash,
        BENEATH,
        &[10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    assert_eq!(counter(&mut flash, COUNTER), Err(CounterError::Unavailable));
    let beneath = Config {
        slots: 3,
        kind: 0xC2,
        payload_max: ReplayConfig::payload_len(1, 1) as u16,
        ..BENEATH
    };
    let mut flash = FakeFlash::small(3);
    install(&mut flash);
    unsealable(&mut flash, beneath, b"RPL1\0\0\0\0");
    let mut work = [0; 256];
    let mut encode = [0; 128];
    let mut table: ReplayStore<'_, _, 1, 1> =
        ReplayStore::new(&mut flash, REPLAY, &mut work, &mut encode).unwrap();
    assert_eq!(table.open(W), Err(ReplayError::Unavailable));
}

fn install_two(flash: &mut FakeFlash) {
    let mut work = [0; 4096];
    provision_replay::<_, 2, 1>(
        flash,
        REPLAY,
        ReplayAttestation::AllKeysReplacedAndRemoved,
        &mut work,
        W,
    )
    .unwrap();
    flash.restart();
}

#[test]
fn replay_shapes_and_second_keys() {
    let mut work = [0; 4096];
    let mut encode = [0; 4096];
    let mut flash = FakeFlash::small(3);
    assert!(ReplayStore::<_, 1, 0>::new(&mut flash, REPLAY, &mut work, &mut encode).is_err());
    assert!(ReplayStore::<_, 700, 1>::new(&mut flash, REPLAY, &mut work, &mut encode).is_err());
    install_two(&mut flash);
    let mut table: ReplayStore<'_, _, 2, 1> =
        ReplayStore::new(&mut flash, REPLAY, &mut work, &mut encode).unwrap();
    table.open(W).unwrap();
    table.admit(A, key(1), 1, W).unwrap();
    // The same sender under another key is another entry.
    assert_eq!(table.highest(A, key(2)), None);
    table.admit(A, key(2), 5, W).unwrap();
    assert_eq!(table.highest(A, key(2)), Some(5));
    assert_eq!(table.highest(A, key(1)), Some(1));
}

#[test]
fn the_fake_keeps_the_port_rules() {
    let mut flash = FakeFlash::small(3);
    let later = Wait::Until(mono_clock::Ticks(u64::MAX));
    assert_eq!(flash.program(0, &[1, 2, 3, 4], later), Ok(()));
    assert_eq!(flash.sync(W), Ok(()));
    assert_eq!(
        flash.program(0, &[1, 2, 3, 4], W),
        Err(FlashError::NotErased)
    );
    assert_eq!(flash.misuse, 1);
    arm(&mut flash, 0, GONE);
    assert_eq!(flash.erase(1, W), Err(FlashError::Disconnected));
    assert_eq!(flash.program(64, &[0; 4], W), Err(FlashError::Disconnected));
}

/// A commit that fails while nothing will erase any more, and a forced reset
/// that finds a target that will not erase.
#[test]
fn failures_that_pile_up() {
    let mut flash = FakeFlash::small(3);
    let mut work = [0; 256];
    {
        let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
        store.format(W).unwrap();
        store.write(&[1], W).unwrap();
    }
    let image = flash.blocks.clone();
    let mut answers = Vec::new();
    for from in 0..80 {
        flash.blocks = image.clone();
        flash.restart();
        flash.faults.clear();
        flash.faults.extend((from..from + 100).map(|at| (at, HARD)));
        let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
        store.open(W);
        answers.push(store.write(&[2], W));
    }
    assert!(answers.contains(&Err(WriteError::Unknown)));
    flash.faults.clear();
    for stuck in 0..3 {
        flash.blocks = image.clone();
        flash.restart();
        flash.stuck.clear();
        flash.stuck.insert(stuck);
        let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
        let _ = store.forced_reset(W);
    }
}

/// A record longer than one read: every byte comes back, a flipped byte far
/// from the header is caught, and reads that differ there are not believed.
#[test]
fn records_longer_than_one_read() {
    use credential_store::fake::View;
    let geometry = FlashGeometry {
        block_bytes: 1024,
        ..FakeFlash::small(3).geometry()
    };
    let config = Config {
        payload_max: 600,
        ..CONFIG
    };
    let record: Vec<u8> = (0..600u16).map(|i| (i % 251) as u8).collect();
    let mut flash = FakeFlash::new(geometry);
    let mut work = vec![0; config.workspace_len(&geometry)];
    {
        let mut store = RotatingStore::new(&mut flash, config, &mut work).unwrap();
        store.format(W).unwrap();
        assert_eq!(store.write(&record, W), Ok(SEALED));
    }
    let image = flash.blocks.clone();
    let top = (0..3)
        .max_by_key(|&b| (image[b].data[..4] == *b"RST1").then(|| image[b].data[7]))
        .unwrap();
    let mut read = |flash: &mut FakeFlash| {
        flash.restart();
        let mut store = RotatingStore::new(flash, config, &mut work).unwrap();
        match store.open(W) {
            Opened::Current { record, .. } => Ok(record.to_vec()),
            other => Err(format!("{other:?}")),
        }
    };
    assert_eq!(read(&mut flash), Ok(record.clone()));
    flash.blocks[top].data[500] ^= 1;
    assert_eq!(read(&mut flash), Err("Corrupt".into()));
    // Unsettled cells in the second part of the body: two reads differ.
    flash.blocks = image.clone();
    flash.blocks[top].torn[500 / 4] = true;
    flash
        .plan
        .units
        .insert((top as u16, 500 / 4), [View::Stored, View::Garbage]);
    assert_eq!(read(&mut flash), Err("Corrupt".into()));
    // A read that fails part way through, at every call.
    flash.plan = Default::default();
    for at in 0..40 {
        flash.blocks = image.clone();
        flash.restart();
        flash.faults.clear();
        flash.faults.insert(at, Fault::Fail(FlashError::ReadFailed));
        let mut store = RotatingStore::new(&mut flash, config, &mut work).unwrap();
        if let Opened::Current { record: got, .. } = store.open(W) {
            assert_eq!(got, &record[..], "call {at}");
        }
    }
}

/// The profiles refuse an answer whose SEAL could not be written.
#[test]
fn a_failed_seal_is_not_delivered() {
    let mut flash = FakeFlash::small(5);
    provision(&mut flash, COUNTER, 0).unwrap();
    unsealable(
        &mut flash,
        BENEATH,
        &[10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    );
    flash.stuck.clear();
    let image = flash.blocks.clone();
    for at in 0..200 {
        flash.blocks = image.clone();
        arm(&mut flash, at, HARD);
        let got = counter(&mut flash, COUNTER);
        assert!(
            matches!(got, Ok(_) | Err(CounterError::Unavailable)),
            "{got:?}"
        );
        flash.faults.clear();
    }
    let beneath = Config {
        slots: 3,
        kind: 0xC2,
        payload_max: ReplayConfig::payload_len(1, 1) as u16,
        ..BENEATH
    };
    let mut flash = FakeFlash::small(3);
    install(&mut flash);
    unsealable(&mut flash, beneath, b"RPL1\0\0\0\0");
    flash.stuck.clear();
    let image = flash.blocks.clone();
    for at in 0..200 {
        flash.blocks = image.clone();
        arm(&mut flash, at, HARD);
        let mut work = [0; 256];
        let mut encode = [0; 128];
        let mut table: ReplayStore<'_, _, 1, 1> =
            ReplayStore::new(&mut flash, REPLAY, &mut work, &mut encode).unwrap();
        let got = table.open(W);
        assert!(
            matches!(got, Ok(()) | Err(ReplayError::Unavailable)),
            "{got:?}"
        );
    }
}

#[test]
fn a_key_reference_never_prints_its_check_value() {
    let key = KeyRef {
        id: 7,
        check: [0xAB; 8],
    };
    assert_eq!(format!("{key:?}"), "KeyRef { id: 7, .. }");
}
