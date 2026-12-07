//! Round trips, a byte-mutation fuzzer and a structured generator.
//!
//! * `write(read(b)) == b` for **every** accepted byte string `b`;
//! * `read(write(x)) == x` for every valid value `x`;
//! * the reader never panics, whatever the bytes;
//! * the writer and the reader agree on what is valid (differential test).
//!
//! The PRNG is a tiny xorshift (no `rand` crate). Seeds are fixed, so a
//! failure is reproducible: the panic message prints the seed and the input.
//! Iteration counts come from `HNLF_FUZZ_ITERS` (default modest).

mod common;
use common::*;
use hnl_flat::*;
use std::panic::{catch_unwind, AssertUnwindSafe};

fn assert_round_trip_if_accepted(bytes: &[u8], note: &str) -> bool {
    let r = catch_unwind(AssertUnwindSafe(|| read(bytes, &Limits::default())));
    let r = match r {
        Ok(r) => r,
        Err(_) => panic!(
            "read panicked ({note}) on {:?}",
            String::from_utf8_lossy(bytes)
        ),
    };
    match r {
        Ok(net) => {
            let out = write(&net)
                .unwrap_or_else(|e| panic!("write refused an accepted file: {e} ({note})"));
            assert_eq!(out, bytes, "write(read(b)) != b ({note})");
            assert_eq!(read(&out, &Limits::default()).unwrap(), net);
            assert_eq!(identity(&out), identity(bytes));
            true
        }
        Err(e) => {
            assert!(e.line >= 1 && e.offset <= bytes.len(), "{e} ({note})");
            false
        }
    }
}

// ------------------------------------------------- structured values ---

#[test]
fn read_of_write_is_identity_on_random_valid_values() {
    let iters = fuzz_iters(4000);
    let mut rng = Rng::new(0xC0FFEE);
    let (mut flops, mut cells, mut syms) = (0usize, 0usize, 0usize);
    for i in 0..iters {
        let x = random_valid(&mut rng);
        let b =
            write(&x).unwrap_or_else(|e| panic!("iteration {i}: write refused a valid value: {e}"));
        let y = read(&b, &Limits::default()).unwrap_or_else(|e| panic!("iteration {i}: {e}"));
        assert_eq!(x, y, "iteration {i}");
        assert_eq!(write(&y).unwrap(), b);
        assert_eq!(read(&b, &Limits::CEILING).unwrap(), x);
        // The reference model accepts every valid value and never panics.
        let mut m = Machine::new(&x).unwrap();
        for _ in 0..4 {
            let u: Vec<bool> = (0..x.input_bits()).map(|_| rng.chance(1, 2)).collect();
            m.step(&u).unwrap();
        }
        flops += x.flops.len();
        cells += x.cells.len();
        syms += x.symbols.len();
    }
    // The generator really exercises the interesting parts.
    assert!(flops > iters as usize && cells > iters as usize && syms > iters as usize);
}

#[test]
fn generator_covers_every_cell_and_flop_kind() {
    let mut rng = Rng::new(99);
    let mut cell_kinds = std::collections::HashSet::new();
    let mut flop_kinds = std::collections::HashSet::new();
    for _ in 0..3000 {
        let x = random_valid(&mut rng);
        cell_kinds.extend(x.cells.iter().map(|c| c.kind));
        flop_kinds.extend(x.flops.iter().map(|f| f.kind));
    }
    assert_eq!(cell_kinds.len(), CellKind::ALL.len());
    assert_eq!(flop_kinds.len(), FlopKind::ALL.len());
}

// --------------------------------------------------- byte-mutation fuzz --

fn mutate(rng: &mut Rng, seed: &[u8], other: &[u8]) -> Vec<u8> {
    let mut b = seed.to_vec();
    for _ in 0..1 + rng.below(3) {
        if b.is_empty() {
            b.push(b'\n');
        }
        let i = rng.below(b.len() as u64) as usize;
        match rng.below(10) {
            0 => b[i] = rng.below(256) as u8,
            1 => b[i] ^= 1 << rng.below(8),
            2 => {
                b.remove(i);
            }
            3 => b.insert(i, rng.below(256) as u8),
            4 => b.truncate(i),
            5 => {
                // replace a digit by another digit: stays lexically valid,
                // so the *semantic* checks get exercised
                if let Some(p) = b.iter().skip(i).position(u8::is_ascii_digit) {
                    b[i + p] = b'0' + rng.below(10) as u8;
                }
            }
            6 => {
                // duplicate a line
                let start = b[..i]
                    .iter()
                    .rposition(|&c| c == b'\n')
                    .map_or(0, |p| p + 1);
                let end = b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(b.len(), |p| i + p + 1);
                let line = b[start..end].to_vec();
                b.splice(start..start, line);
            }
            7 => {
                // splice a random chunk of another seed in
                let j = rng.below(other.len().max(1) as u64) as usize;
                let k = (j + rng.below(24) as usize).min(other.len());
                b.splice(i..i, other[j..k].iter().copied());
            }
            8 => {
                // swap two adjacent bytes
                if i + 1 < b.len() {
                    b.swap(i, i + 1);
                }
            }
            _ => {
                // insert a structural byte
                let c = b" \n09-\r\t"[rng.below(7) as usize];
                b.insert(i, c);
            }
        }
    }
    b
}

#[test]
fn byte_mutation_fuzz_never_panics_and_accepted_inputs_round_trip() {
    let iters = fuzz_iters(30_000);
    let mut rng = Rng::new(0xFEED);
    let mut seeds: Vec<Vec<u8>> = vec![COUNTER.to_vec()];
    for _ in 0..60 {
        seeds.push(write(&random_valid(&mut rng)).unwrap());
    }
    let (mut accepted, mut rejected) = (0u64, 0u64);
    for i in 0..iters {
        let s = &seeds[rng.below(seeds.len() as u64) as usize];
        let o = &seeds[rng.below(seeds.len() as u64) as usize];
        let m = mutate(&mut rng, s, o);
        if assert_round_trip_if_accepted(&m, &format!("iteration {i}")) {
            accepted += 1;
        } else {
            rejected += 1;
        }
    }
    // The fuzzer is not vacuous: many mutants stay valid (digit tweaks
    // that remain in range) and many are rejected.
    assert!(rejected > iters / 4, "rejected {rejected}");
    assert!(accepted > iters / 50, "accepted {accepted}");
}

#[test]
fn every_prefix_and_every_single_byte_deletion_of_the_counter_is_handled() {
    for n in 0..COUNTER.len() {
        assert!(!assert_round_trip_if_accepted(&COUNTER[..n], "prefix"));
    }
    for i in 0..COUNTER.len() {
        let mut b = COUNTER.to_vec();
        b.remove(i);
        assert_round_trip_if_accepted(&b, "deletion");
    }
}

#[test]
fn every_single_byte_substitution_of_the_counter_is_handled() {
    let mut accepted = 0;
    for i in 0..COUNTER.len() {
        for v in [
            0u8, b' ', b'\n', b'\r', b'0', b'1', b'7', b'9', b'a', b'Z', b'_', 0x80, 0xff,
        ] {
            let mut b = COUNTER.to_vec();
            b[i] = v;
            accepted += usize::from(assert_round_trip_if_accepted(&b, "substitution"));
        }
    }
    // Substituting a byte by itself is an accepted (identical) file.
    assert!(accepted > 0);
}

#[test]
fn random_garbage_never_panics() {
    let mut rng = Rng::new(5);
    for _ in 0..fuzz_iters(5000) {
        let len = rng.below(600) as usize;
        let b: Vec<u8> = (0..len)
            .map(|_| {
                // biased toward format characters
                b"hnlf 1 \n0123456789iofcnend_ABXOR"[rng.below(32) as usize]
            })
            .collect();
        assert_round_trip_if_accepted(&b, "garbage");
        let raw: Vec<u8> = (0..len).map(|_| rng.below(256) as u8).collect();
        assert_round_trip_if_accepted(&raw, "raw");
    }
}

// --------------------------------------- differential: writer vs reader --

/// Apply a random semantic mutation to a valid value.
fn break_value(rng: &mut Rng, x: &mut FlatNetlist) {
    let big = [0u32, 1, 2, 3, 5, 9, 10, 11, 40, u32::MAX, 65_536];
    let pick = |rng: &mut Rng| big[rng.below(big.len() as u64) as usize];
    match rng.below(18) {
        0 if !x.cells.is_empty() => {
            let j = rng.below(x.cells.len() as u64) as usize;
            if !x.cells[j].ins.is_empty() {
                let k = rng.below(x.cells[j].ins.len() as u64) as usize;
                x.cells[j].ins[k] = pick(rng);
            }
        }
        1 if !x.cells.is_empty() => {
            let j = rng.below(x.cells.len() as u64) as usize;
            x.cells[j].kind = CellKind::ALL[rng.below(19) as usize];
        }
        2 if !x.cells.is_empty() => {
            let j = rng.below(x.cells.len() as u64) as usize;
            x.cells.remove(j);
        }
        3 if x.cells.len() > 1 => {
            let a = rng.below(x.cells.len() as u64) as usize;
            let b = rng.below(x.cells.len() as u64) as usize;
            x.cells.swap(a, b);
        }
        4 if !x.flops.is_empty() => {
            let k = rng.below(x.flops.len() as u64) as usize;
            x.flops[k].d = pick(rng);
        }
        5 if !x.flops.is_empty() => {
            let k = rng.below(x.flops.len() as u64) as usize;
            x.flops[k].clk = pick(rng);
        }
        6 if !x.flops.is_empty() => {
            let k = rng.below(x.flops.len() as u64) as usize;
            x.flops[k].r = if rng.chance(1, 2) {
                Some(pick(rng))
            } else {
                None
            };
        }
        7 if !x.flops.is_empty() => {
            let k = rng.below(x.flops.len() as u64) as usize;
            x.flops[k].kind = FlopKind::ALL[rng.below(4) as usize];
        }
        8 if !x.outputs.is_empty() => {
            let j = rng.below(x.outputs.len() as u64) as usize;
            if !x.outputs[j].bits.is_empty() {
                let k = rng.below(x.outputs[j].bits.len() as u64) as usize;
                x.outputs[j].bits[k] = pick(rng);
            }
        }
        9 if !x.symbols.is_empty() => {
            let s = rng.below(x.symbols.len() as u64) as usize;
            x.symbols[s].id = pick(rng);
        }
        10 if !x.symbols.is_empty() => {
            let s = rng.below(x.symbols.len() as u64) as usize;
            x.symbols[s].bit = pick(rng);
        }
        11 if x.symbols.len() > 1 => {
            let a = rng.below(x.symbols.len() as u64) as usize;
            let b = rng.below(x.symbols.len() as u64) as usize;
            let (n, bit) = (x.symbols[a].name.clone(), x.symbols[a].bit);
            x.symbols[b].name = n;
            x.symbols[b].bit = bit;
        }
        12 if !x.inputs.is_empty() => {
            let i = rng.below(x.inputs.len() as u64) as usize;
            x.inputs[i].width = pick(rng);
        }
        13 if x.inputs.len() + x.outputs.len() > 1 => {
            // duplicate a port name
            let (a, b) = (rng.below(x.inputs.len() as u64 + 1) as usize, 0usize);
            if a < x.inputs.len() && !x.outputs.is_empty() {
                x.outputs[b].name = x.inputs[a].name.clone();
            } else if x.inputs.len() > 1 {
                x.inputs[1].name = x.inputs[0].name.clone();
            }
        }
        14 => {
            let names = ["", "1x", "a b", "ok", "x.y$z", "_", "a-b", "é"];
            x.top = names[rng.below(names.len() as u64) as usize].to_string();
        }
        15 if !x.symbols.is_empty() => {
            x.symbols.reverse();
        }
        16 if !x.cells.is_empty() => {
            let j = rng.below(x.cells.len() as u64) as usize;
            x.cells[j].ins.push(2);
        }
        17 if !x.flops.is_empty() => {
            x.flops.pop();
        }
        _ => {}
    }
}

#[test]
fn writer_and_reader_agree_on_validity() {
    let iters = fuzz_iters(20_000);
    let mut rng = Rng::new(0xD1FF);
    let (mut both_ok, mut both_err, mut skipped) = (0u64, 0u64, 0u64);
    for i in 0..iters {
        let mut x = random_valid(&mut rng);
        for _ in 0..rng.below(3) {
            break_value(&mut rng, &mut x);
        }
        // Arity mismatches (an R pin on a plain DFF, a 3-input NOT) cannot be
        // spelled in the file at all, so the writer alone refuses them.
        let unspellable = x
            .flops
            .iter()
            .any(|f| f.r.is_some() != f.kind.has_r() || f.s.is_some() != f.kind.has_s())
            || x.cells.iter().any(|c| c.ins.len() != c.kind.arity());
        if unspellable {
            assert!(write(&x).is_err());
            skipped += 1;
            continue;
        }
        let raw = raw_bytes(&x);
        let written = write(&x);
        let read_back = read(&raw, &Limits::CEILING);
        match (written, read_back) {
            (Ok(w), Ok(y)) => {
                assert_eq!(w, raw, "iteration {i}");
                assert_eq!(y, x, "iteration {i}");
                both_ok += 1;
            }
            (Err(_), Err(_)) => both_err += 1,
            (w, r) => panic!(
                "iteration {i}: writer {:?} vs reader {:?} disagree on {:?}",
                w.map(|_| ()),
                r.map(|_| ()),
                String::from_utf8_lossy(&raw)
            ),
        }
    }
    assert!(
        both_ok > iters / 10 && both_err > iters / 10,
        "{both_ok}/{both_err}/{skipped}"
    );
}

#[test]
fn identity_changes_with_any_value_change() {
    // Different values have different files and different identities.
    let mut rng = Rng::new(31);
    let mut seen = std::collections::HashMap::new();
    for _ in 0..500 {
        let x = random_valid(&mut rng);
        let b = write(&x).unwrap();
        let id = identity(&b);
        assert!(id.starts_with("hnlf-sha256:") && id.len() == 12 + 64);
        assert!(id[12..]
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
        if let Some(prev) = seen.insert(id, x.clone()) {
            assert_eq!(prev, x, "two different values share an identity");
        }
    }
}
