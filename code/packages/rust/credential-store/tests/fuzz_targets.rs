//! Seeded fuzzing of `open` (and what follows) over arbitrary flash images:
//! whatever the cells hold, nothing panics, nothing is programmed onto cells
//! that were not erased, and what one open returns the next one returns too.

use credential_store::fake::{FakeFlash, Fault, View};
use credential_store::{
    Config, FlashError, FlashGeometry, FlashRegion, Opened, RotatingStore, Written,
};
use mono_clock::Wait;

const W: Wait = Wait::NoWait;
const RUNS: u64 = 12_000;

/// A small deterministic generator (xorshift64*).
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn geometry(erased: u8) -> FlashGeometry {
    FlashGeometry {
        blocks: 4,
        block_bytes: 256,
        program_bytes: 4,
        programs_per_unit: 1,
        erased,
        endurance: 100,
    }
}

const CONFIG: Config = Config {
    slots: 4,
    blocks_per_slot: 1,
    kind: 7,
    payload_max: 40,
    keep_fallback: true,
};

/// A region after some real writes, then damaged: random images alone would
/// almost never get past the checksum.
fn image(rng: &mut Rng) -> FakeFlash {
    let erased = if rng.below(4) == 0 { 0x00 } else { 0xFF };
    let mut flash = FakeFlash::new(geometry(erased));
    let mut work = [0u8; 256];
    // Now and then a region that was never formatted, or whose format was
    // cut short.
    if rng.below(16) != 0 {
        let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
        store.format(W).unwrap();
        for i in 0..rng.below(6) {
            store
                .write(&vec![i as u8; rng.below(41) as usize], W)
                .unwrap();
        }
    }
    if rng.below(8) == 0 {
        for block in &mut flash.blocks {
            for byte in &mut block.data {
                *byte = rng.next() as u8;
            }
        }
    }
    for _ in 0..rng.below(8) {
        let block = &mut flash.blocks[rng.below(4) as usize];
        let at = rng.below(256) as usize;
        match rng.below(4) {
            0 => block.data[at] ^= 1 << rng.below(8),
            1 => block.data[at..(at + 8).min(256)].fill(erased),
            2 => block.torn[at / 4] = true,
            _ => {
                block.ghost = true;
                block.torn.fill(true);
            }
        }
    }
    flash
}

/// Random readings for every unstable unit.
fn plan(flash: &mut FakeFlash, rng: &mut Rng) {
    let view = |rng: &mut Rng| match rng.below(4) {
        0 => View::Erased,
        1 => View::Garbage,
        _ => View::Stored,
    };
    for b in 0..4u16 {
        for u in 0..64u32 {
            let pair = [view(rng), view(rng)];
            flash.plan.units.insert((b, u), pair);
        }
        flash
            .plan
            .blank
            .insert(b, [rng.below(4) == 0, rng.below(4) == 0]);
    }
}

#[test]
fn fuzz_open_over_arbitrary_images() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut outcomes = [0u64; 4];
    for run in 0..RUNS {
        let mut flash = image(&mut rng);
        flash.restart();
        plan(&mut flash, &mut rng);
        if rng.below(3) == 0 {
            let fault = match rng.below(4) {
                0 => Fault::Ignored,
                1 => Fault::Fail(FlashError::ReadFailed),
                2 => Fault::Fail(FlashError::Disconnected),
                _ => Fault::Fail(FlashError::Timeout),
            };
            flash.faults.insert(rng.below(60) as u32, fault);
        }
        let mut work = [0u8; 256];
        let kind = {
            let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
            let seen = match store.open(W) {
                Opened::Current { record, .. } => {
                    assert!(record.len() <= 40);
                    0
                }
                Opened::Unformatted => 1,
                Opened::Corrupt => 2,
                Opened::Unknown => 3,
            };
            match rng.below(4) {
                0 => drop(store.write(b"next", W)),
                1 => drop(store.forced_reset(W)),
                2 => drop(store.format(W)),
                _ => {}
            }
            seen
        };
        outcomes[kind] += 1;
        assert_eq!(flash.misuse, 0, "run {run}: programmed unerased cells");
        // Stable again: whatever the store says must be stable too.
        flash.restart();
        flash.plan = Default::default();
        let mut store = RotatingStore::new(&mut flash, CONFIG, &mut work).unwrap();
        let first = match store.open(W) {
            Opened::Current { record, report } if report.sealed => Some(record.to_vec()),
            _ => None,
        };
        if let Some(first) = first {
            match store.open(W) {
                Opened::Current { record, .. } => assert_eq!(record, first, "run {run}"),
                other => panic!("run {run}: {other:?}"),
            }
            assert_eq!(
                store.write(&first, W),
                Ok(Written::Committed { sealed: true })
            );
        }
    }
    // Every kind of answer was reached: the images are not all one shape.
    assert!(outcomes.iter().all(|&n| n > 50), "{outcomes:?}");
    assert_eq!(outcomes.iter().sum::<u64>(), RUNS);
}

/// Configurations that do not fit are refused before anything is touched.
#[test]
fn hostile_configurations() {
    let mut rng = Rng(1);
    for _ in 0..RUNS {
        let mut flash = FakeFlash::new(geometry(0xFF));
        let config = Config {
            slots: rng.next() as u8,
            blocks_per_slot: rng.below(3) as u16,
            kind: 0,
            payload_max: rng.next() as u16,
            keep_fallback: rng.below(2) == 0,
        };
        let need = config.workspace_len(&flash.geometry());
        let mut work = vec![0u8; need.min(20_000)];
        let _ = RotatingStore::new(&mut flash, config, &mut work).map(|_| ());
        assert_eq!(flash.calls, 0);
    }
}
