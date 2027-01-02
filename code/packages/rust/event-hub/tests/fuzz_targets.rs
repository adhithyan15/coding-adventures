//! E4: byte-decoded operation sequences against a `Vec` model.
//!
//! The release run does the full 200,000 cases; the debug run a tenth.

use std::panic::{catch_unwind, AssertUnwindSafe};

use coding_adventures_test_bootstrap::counting_alloc::measure;
use coding_adventures_test_bootstrap::fuzz::{fuzz_target, FuzzOptions, FuzzOutcome};
use event_hub::{Delivery, Hub, HubLimits, HubTag, Overflow, SubId, SubscriptionOptions};

coding_adventures_test_bootstrap::install_counting_allocator!();

const SCALE: usize = if cfg!(debug_assertions) { 10 } else { 1 };
const MAX_BYTES_PER_CASE: u64 = 64 * 1024;

/// What the model holds for one subscription: the waiting events and the two
/// places a gap can be.
struct Model {
    id: SubId,
    live: bool,
    capacity: usize,
    overflow: Overflow,
    waiting: Vec<u64>,
    missed: u64,
}

impl Model {
    fn publish(&mut self, seq: u64) {
        let full = self.waiting.len() == self.capacity;
        match self.overflow {
            Overflow::DropOldest => {
                if full {
                    self.waiting.remove(0);
                    self.missed += 1;
                }
                self.waiting.push(seq);
            }
            Overflow::DropNewest if full || self.missed > 0 => self.missed += 1,
            Overflow::DropNewest => self.waiting.push(seq),
        }
    }

    fn poll(&mut self) -> Option<Delivery<u64>> {
        if !self.live {
            return None;
        }
        let gap_first = self.overflow == Overflow::DropOldest || self.waiting.is_empty();
        if self.missed > 0 && gap_first {
            let missed = std::mem::take(&mut self.missed);
            return Some(Delivery::Lagged { missed });
        }
        if self.waiting.is_empty() {
            return None;
        }
        let seq = self.waiting.remove(0);
        Some(Delivery::Event { seq, event: seq })
    }
}

fn operations(input: &[u8], edge: &mut dyn FnMut(usize)) {
    let mut hub: Hub<u64> = Hub::new(
        HubTag(1),
        HubLimits {
            max_subscribers: 4,
            max_capacity: 8,
        },
    );
    let mut models: Vec<Model> = Vec::new();
    for &byte in input {
        let (action, arg) = (byte >> 5, usize::from(byte & 31));
        match action {
            0 => {
                let capacity = arg % 10;
                let overflow = if arg < 16 {
                    Overflow::DropOldest
                } else {
                    Overflow::DropNewest
                };
                let got = hub.subscribe(SubscriptionOptions {
                    capacity: capacity as u16,
                    overflow,
                });
                let live = models.iter().filter(|m| m.live).count();
                assert_eq!(got.is_ok(), (1..=8).contains(&capacity) && live < 4);
                edge(usize::from(got.is_ok()));
                if let Ok(id) = got {
                    models.push(Model {
                        id,
                        live: true,
                        capacity,
                        overflow,
                        waiting: Vec::new(),
                        missed: 0,
                    });
                }
            }
            1 => {
                if let Some(m) = models.get_mut(arg) {
                    hub.unsubscribe(m.id).unwrap();
                    m.live = false;
                    edge(2);
                }
            }
            2..=4 => {
                for _ in 0..=arg % 4 {
                    let seq = hub.last_seq() + 1;
                    assert_eq!(hub.publish(seq), seq);
                    models
                        .iter_mut()
                        .filter(|m| m.live)
                        .for_each(|m| m.publish(seq));
                }
            }
            _ => {
                if let Some(m) = models.get_mut(arg % 8) {
                    let got = hub.poll(m.id).unwrap();
                    assert_eq!(got, m.poll());
                    edge(match got {
                        Some(Delivery::Event { .. }) => 3,
                        Some(Delivery::Lagged { .. }) => 4,
                        None => 5,
                    });
                }
            }
        }
    }
}

#[test]
fn operation_sequences_match_the_model() {
    let seeds = [
        vec![1, 65, 65, 65, 160, 160, 160],
        vec![18, 2, 67, 67, 161, 32, 0, 160, 161, 162],
    ];
    let options = FuzzOptions {
        max_iterations: 200_000 / SCALE,
        seed: 0xE0E0_00E1,
        max_input_len: 64,
        base_energy: 10,
    };
    let report = fuzz_target(&seeds, &options, |input, coverage| {
        let (outcome, stats) = measure(|| {
            catch_unwind(AssertUnwindSafe(|| {
                operations(input, &mut |e| coverage.record_edge(e))
            }))
        });
        match outcome {
            Err(_) => FuzzOutcome::Crash {
                kind: "panic".into(),
                frames: vec!["operations".into()],
            },
            Ok(()) if stats.is_none_or(|s| s.bytes_allocated > MAX_BYTES_PER_CASE) => {
                FuzzOutcome::Oom
            }
            Ok(()) => FuzzOutcome::Pass,
        }
    });
    assert_eq!(report.iterations, 200_000 / SCALE);
    assert!(
        report.is_clean(),
        "crashes={} timeouts={} ooms={}",
        report.crashes.len(),
        report.timeouts,
        report.ooms
    );
}
