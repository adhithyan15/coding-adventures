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

/// Entered by releasing reset, with nothing loaded: the eight goldens on the beam's reset
/// position `(0, 0, f = 0)`, 1,700 clocks (the whole first line, all of line 1 and 100
/// pixels of line 2). The start-up exception of spec 4.6 (the first 32 pixels of line 0 are not the
/// shader's) is executed here and nowhere else; flops and pins are compared as everywhere, the
/// closed form only from pixel 32 of line 0 (the clean-pixel rule excludes exactly the first
/// two groups).
pub fn reset_entry() -> Result<Batch, LockstepError> {
    let v: Vec<Scenario> = Golden::ALL
        .into_iter()
        .map(|g| {
            let mut s = Scenario::new(
                format!("{} from reset", g.name()),
                g.image(),
                Beam::default(),
            );
            s.golden = Some(g);
            s.from_reset = true;
            s
        })
        .collect();
    Batch::new(v, 1700, 0x4E5E7)
}

/// The instruction tour: each of the 256 bytes executed in slot 4 of a 16-byte shader with no
/// `END` of its own (slots 0-3 load `r0..r3` with 9, 5, 12, 3; slots 5-15 are `OUT`s, so every
/// one of the 16 slots matters), each from a clean or a dirty start (a seeded coin), four batches of 64
/// on a line run. No golden: the closed form knows nothing of `MOV`, `SUB`, `SHL`, `RDS LANE`
/// or the reserved no-op range; these runs have the model, the interpreter and the netlist
/// compared flop by flop and pin by pin, and the mirror's `ir` fetched from the unrotated
/// image while the netlist's ROM is the rotated one.
pub fn opcode_tour() -> Result<Vec<Batch>, LockstepError> {
    let mut rng = Rng::new(0x7_0412);
    let v: Vec<Scenario> = (0..=255u8)
        .map(|b| {
            let mut bytes = vec![0x89, 0x95, 0xAC, 0xB3, b];
            bytes.extend((0..11).map(|i| 0xE0 + (i % 4) as u8));
            let mut s = Scenario::new(
                format!("tour {b:#04X}"),
                ShaderImage::new(&bytes).unwrap_or_default(),
                line_start(9, 7),
            );
            s.dirty = rng.flag().then(|| rng.next_u64());
            s
        })
        .collect();
    chunk(v, LINE_RUN, 0x7_0412)
}

/// The whole stimulus of the mutation sweep, in the order it is run: three 1,700-clock mixed
/// batches, the six acceptance batches, the past-`END` batch, the reset entry and the four
/// batches of the instruction tour (15 batches of up to 64 scenarios).
pub fn sweep_batches() -> Result<Vec<Batch>, LockstepError> {
    let mut batches = Vec::new();
    for seed in 1..=3 {
        batches.push(mixed(seed, 1700)?);
    }
    batches.extend(acceptance()?);
    batches.extend(past_end(3)?);
    batches.push(reset_entry()?);
    batches.extend(opcode_tour()?);
    Ok(batches)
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
            let (a, b) = (rng.below(clocks), rng.below(clocks));
            // Sorted, so the window is empty only when the two draws are equal.
            s.hold = Hold::Window {
                from: a.min(b),
                to: a.max(b),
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
    fn the_tour_runs_every_byte_once_in_a_shader_without_end_in_its_own_slots() {
        let batches = opcode_tour().unwrap();
        assert_eq!(batches.len(), 4);
        let all: Vec<&Scenario> = batches.iter().flat_map(|b| &b.scenarios).collect();
        assert_eq!(all.len(), 256);
        for (b, s) in all.iter().enumerate() {
            assert_eq!(s.image.slot(4), b as u8);
            assert_eq!(s.image.len(), 16);
            if b != 0xFF {
                assert!(!s.image.slots().contains(&0xFF), "{}", s.name);
            }
        }
        let dirty = all.iter().filter(|s| s.dirty.is_some()).count();
        assert!((64..=192).contains(&dirty), "{dirty} dirty of 256");
    }

    #[test]
    fn the_reset_entry_is_the_eight_goldens_released_from_reset() {
        let b = reset_entry().unwrap();
        assert!(b.from_reset());
        assert_eq!(b.scenarios.len(), 8);
        assert!(b.clocks >= 840);
        assert!(b.scenarios.iter().all(|s| s.golden.is_some()));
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
        assert!(a.scenarios.iter().any(|s| s.dirty.is_none()));
        assert!(a.scenarios.iter().any(|s| s.dirty.is_some()));
        let windows: Vec<(u64, u64)> = a
            .scenarios
            .iter()
            .filter_map(|s| match s.hold {
                Hold::Window { from, to } => Some((from, to)),
                _ => None,
            })
            .collect();
        assert!(windows.len() >= 4);
        assert!(windows.iter().all(|&(f, t)| f <= t));
        assert!(windows.iter().filter(|&&(f, t)| f < t).count() >= 4);
    }
}
