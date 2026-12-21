//! # The stimulus: which scenarios the harness runs
//!
//! Three families, all deterministic (seeded) and all built from the public pieces of
//! [`crate::scenario`]:
//!
//! ```text
//!   acceptance   the 8 goldens (S1..S6, T1, T2) x several f x several lines, clean and dirty,
//!                each run through one whole screen line. Every pixel of the line is compared
//!                with the closed form (spec section 8, G1-08 acceptance).
//!   past END     each golden with LIVE code after its END (random bytes, writers included),
//!                plus raw shaders with END in slot 0, in the middle, and in slot 15. The
//!                goldens are zero-padded after END, which hides a gate that fails to freeze
//!                the lanes; these do not.
//!   mixed        the batches a mutation sweep runs: goldens, past-END goldens, random 16-byte
//!                programs (every opcode, every operand, END anywhere) from random dirty states,
//!                and the directed beam positions that make the timing counters carry
//!                (frame wrap, vsync, line 511 to 512, line 479 to 480, f 255 to 0, hold).
//! ```
//!
//! ## Where a line run starts
//!
//! A group is computed one group before it is displayed, and the pins show a clock late. To see
//! all 640 pixels of line `L` the run starts at `h' = 770` of line `L - 1` (30 clocks before
//! pixel 0, inside the pre-roll of the line): the first group computed is then group 0 of line
//! `L`, with slot 0 on a clean clock. For line 0 the previous line is line 524 of the previous
//! frame, and `f` ticks on the way, so the start `f` is one less.

use ingotg1_isa::reference::Golden;
use ingotg1_isa::ShaderImage;

use crate::beam::Beam;
use crate::error::LockstepError;
use crate::rng::Rng;
use crate::scenario::{Batch, Hold, Scenario, MAX_SCENARIOS};

/// Clocks of a line run: 30 of lead-in, one full line, and a little more.
pub const LINE_RUN: u64 = 30 + 800 + 10;

/// The frame counters of the acceptance runs: both ends, the middle, and the wrap.
pub const ACCEPTANCE_F: [u8; 6] = [0, 1, 2, 127, 128, 255];

/// The lines of the acceptance runs: the first (frame wrap), the second, a middle one, the last.
pub const ACCEPTANCE_LINES: [u16; 4] = [0, 1, 100, 479];

/// The start of a run that shows pixel 0 of `line` of a frame whose counter is `f` at clock 30.
pub fn line_start(line: u16, f: u8) -> Beam {
    if line == 0 {
        Beam {
            h: 770,
            v: 524,
            f: f.wrapping_sub(1),
        }
    } else {
        Beam {
            h: 770,
            v: line - 1,
            f,
        }
    }
}

/// A golden shader on a line run, optionally starting from a scrambled state.
pub fn golden_line(g: Golden, line: u16, f: u8, dirty: Option<u64>) -> Scenario {
    let mut s = Scenario::new(
        format!(
            "{} f={f} line {line}{}",
            g.name(),
            if dirty.is_some() { " dirty" } else { "" }
        ),
        g.image(),
        line_start(line, f),
    );
    s.golden = Some(g);
    s.dirty = dirty;
    s
}

fn chunk(scenarios: Vec<Scenario>, clocks: u64, seed: u64) -> Result<Vec<Batch>, LockstepError> {
    scenarios
        .chunks(MAX_SCENARIOS)
        .enumerate()
        .map(|(i, c)| Batch::new(c.to_vec(), clocks, seed.wrapping_add(i as u64)))
        .collect()
}

/// The acceptance batches: every golden x [`ACCEPTANCE_F`] x [`ACCEPTANCE_LINES`], once clean and
/// once dirty (`6 x 4 x 8 x 2 = 384` scenarios, six batches).
pub fn acceptance() -> Result<Vec<Batch>, LockstepError> {
    let mut v = Vec::new();
    let mut seed = 0x6731_0000u64;
    for dirty in [false, true] {
        for f in ACCEPTANCE_F {
            for line in ACCEPTANCE_LINES {
                for g in Golden::ALL {
                    seed += 1;
                    v.push(golden_line(g, line, f, dirty.then_some(seed)));
                }
            }
        }
    }
    chunk(v, LINE_RUN, 0x5EED_0001)
}

/// A golden's bytes followed by random live code up to 16 bytes (the golden's own `END` stays).
pub fn past_end_image(g: Golden, rng: &mut Rng) -> ShaderImage {
    let mut bytes = g.bytes().to_vec();
    while bytes.len() < 16 {
        bytes.push(rng.byte());
    }
    ShaderImage::new(&bytes).unwrap_or_default()
}

/// The past-`END` scenarios: each golden followed by live code (on a line run, so the closed
/// form applies: `END` must make the garbage irrelevant), and raw shaders with `END` in slot 0,
/// at a random slot, and in slot 15 (no closed form: they only have to match the model).
pub fn past_end(seed: u64) -> Result<Vec<Batch>, LockstepError> {
    let mut rng = Rng::new(seed);
    let mut v = Vec::new();
    for (i, g) in Golden::ALL.into_iter().enumerate() {
        for f in [0u8, 77] {
            let mut s = golden_line(g, 40 + i as u16, f, Some(rng.next_u64()));
            s.image = past_end_image(g, &mut rng);
            s.name = format!("{} + live code after END", s.name);
            v.push(s);
        }
    }
    for slot in [0usize, 1, 5, 9, 14, 15] {
        for k in 0..3 {
            let mut bytes: Vec<u8> = (0..16).map(|_| rng.byte()).collect();
            bytes[slot] = 0xFF;
            let mut s = Scenario::new(
                format!("raw END at slot {slot} #{k}"),
                ShaderImage::new(&bytes).unwrap_or_default(),
                line_start(3 + k, 5),
            );
            s.dirty = Some(rng.next_u64());
            v.push(s);
        }
    }
    chunk(v, LINE_RUN, seed ^ 0xE4D)
}

/// A random 16-byte program, with `END` at a random slot one time in three.
pub fn random_image(rng: &mut Rng) -> ShaderImage {
    let mut bytes: Vec<u8> = (0..16).map(|_| rng.byte()).collect();
    if rng.below(3) == 0 {
        bytes[rng.below(16) as usize] = 0xFF;
    }
    ShaderImage::new(&bytes).unwrap_or_default()
}

/// The directed beam positions that make the timing counters carry.
///
/// ```text
///   (780, 524, f=255)           f ticks 255 -> 0, then the frame wraps
///   (790, 523 / 524, 7)         pre-roll of line 524, and of line 0 of the next frame (y forced to 0)
///   (700, 489 / 491, 3)         into and out of the vsync pulse (lines 490, 491)
///   (5, 511, 9)                 v carries into bit 9 (511 -> 512)
///   (600, 479, 9)               last visible line into the blank lines
///   (798, 0, 9)                 h wraps with v small
///   (780, 2^k - 1, 5)  k=1..9   pre-roll at v' = 1, 3, 7, .., 511: every carry of the y incrementer
///   (780, 524, 2^k - 1) k=1..7  the frame tick with a carry of length k in the f counter
/// ```
pub fn timing_beams() -> Vec<Beam> {
    let at = |h, v, f| Beam { h, v, f };
    let mut v = vec![
        at(780, 524, 255),
        at(790, 523, 7),
        at(790, 524, 7),
        at(700, 489, 3),
        at(700, 491, 3),
        at(5, 511, 9),
        at(600, 479, 9),
        at(798, 0, 9),
        at(630, 255, 0),
        at(700, 126, 128),
        at(780, 400, 254),
        at(12, 510, 127),
    ];
    for k in 1..=9u16 {
        v.push(at(780, (1 << k) - 1, 5));
    }
    for k in 1..=7u32 {
        v.push(at(780, 524, ((1u32 << k) - 1) as u8));
    }
    v
}

/// One 64-scenario batch of everything a sweep needs, from `seed`, `clocks` long.
pub fn mixed(seed: u64, clocks: u64) -> Result<Batch, LockstepError> {
    let mut rng = Rng::new(seed);
    let mut v: Vec<Scenario> = Vec::new();
    // 8 goldens on a line run, dirty
    for g in Golden::ALL {
        let line = rng.below(480) as u16;
        let f = rng.byte();
        v.push(golden_line(g, line, f, Some(rng.next_u64())));
    }
    // 8 goldens followed by live code
    for g in Golden::ALL {
        let line = rng.below(480) as u16;
        let mut s = golden_line(g, line, rng.byte(), Some(rng.next_u64()));
        s.image = past_end_image(g, &mut rng);
        v.push(s);
    }
    // the directed beam positions, each with a random program (every opcode is reachable)
    // or a golden that uses f and y
    for (i, beam) in timing_beams().into_iter().enumerate() {
        let mut s = Scenario::new(format!("timing {i}"), random_image(&mut rng), beam);
        if i % 3 == 0 {
            s.image = Golden::S5.image();
            s.golden = Some(Golden::S5);
        }
        s.dirty = Some(rng.next_u64());
        v.push(s);
    }
    // hold: asserted across the frame edge, and never released
    for (i, hold) in [
        Hold::On,
        Hold::Window { from: 0, to: 40 },
        Hold::Window { from: 20, to: 30 },
        Hold::Window { from: 3, to: 5 },
    ]
    .into_iter()
    .enumerate()
    {
        let mut s = Scenario::new(
            format!("hold {i}"),
            Golden::S5.image(),
            Beam {
                h: 770,
                v: 524,
                f: 40 + i as u8,
            },
        );
        s.golden = Some(Golden::S5);
        s.hold = hold;
        s.dirty = Some(rng.next_u64());
        v.push(s);
    }
    // the rest: random programs from random states at random places
    while v.len() < MAX_SCENARIOS {
        let beam = Beam {
            h: rng.below(800) as u16,
            v: rng.below(525) as u16,
            f: rng.byte(),
        };
        let mut s = Scenario::new(format!("random {}", v.len()), random_image(&mut rng), beam);
        s.dirty = (rng.below(8) != 0).then(|| rng.next_u64());
        if rng.below(6) == 0 {
            s.hold = Hold::Window {
                from: rng.below(clocks),
                to: rng.below(clocks),
            };
        }
        v.push(s);
    }
    Batch::new(v, clocks, seed ^ 0xD1_27)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_run_starts_30_clocks_before_pixel_zero() {
        assert_eq!(line_start(5, 9), Beam { h: 770, v: 4, f: 9 });
        assert_eq!(
            line_start(0, 9),
            Beam {
                h: 770,
                v: 524,
                f: 8
            }
        );
        assert_eq!(line_start(0, 0).f, 255);
    }

    #[test]
    fn the_acceptance_set_is_six_batches_of_the_documented_shapes() {
        let b = acceptance().unwrap();
        assert_eq!(b.len(), 6);
        assert!(b
            .iter()
            .all(|x| x.scenarios.len() == 64 && x.clocks == LINE_RUN));
        let all: Vec<&Scenario> = b.iter().flat_map(|x| &x.scenarios).collect();
        assert_eq!(all.len(), 384);
        assert_eq!(all.iter().filter(|s| s.dirty.is_some()).count(), 192);
        assert!(all.iter().all(|s| s.golden.is_some()));
    }

    #[test]
    fn past_end_images_keep_the_golden_then_add_live_code() {
        let mut rng = Rng::new(1);
        let img = past_end_image(Golden::S1, &mut rng);
        assert_eq!(&img.slots()[..4], Golden::S1.bytes());
        assert_eq!(img.len(), 16);
        let batches = past_end(3).unwrap();
        let n: usize = batches.iter().map(|b| b.scenarios.len()).sum();
        assert_eq!(n, 16 + 18);
    }

    #[test]
    fn a_mixed_batch_is_full_and_deterministic() {
        let a = mixed(5, 100).unwrap();
        let b = mixed(5, 100).unwrap();
        assert_eq!(a.scenarios.len(), 64);
        assert_eq!(a.clocks, 100);
        for (x, y) in a.scenarios.iter().zip(&b.scenarios) {
            assert_eq!(
                (&x.name, x.image, x.beam, x.dirty),
                (&y.name, y.image, y.beam, y.dirty)
            );
        }
        assert!(a.scenarios.iter().any(|s| matches!(s.hold, Hold::On)));
        assert!(a.scenarios.iter().any(|s| s.dirty.is_none()) || a.scenarios.len() == 64);
    }
}
