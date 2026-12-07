//! Shared helpers for the integration tests: the spec's worked example, a
//! tiny xorshift PRNG (no `rand` crate), a structured generator of valid
//! values, a *raw* (unvalidated) serializer for differential tests, and a
//! runner that executes a closure on a 64 KiB stack.
#![allow(dead_code)]

use hnl_flat::{
    read, Cell, CellKind, ErrorKind, FlatNetlist, Flop, FlopKind, HnlfError, InputPort, Limits,
    OutputPort, Symbol,
};

/// The 2-bit counter of spec section 2.2, byte for byte.
pub const COUNTER: &[u8] = b"hnlf 1 counter2 3 3 1 2 2 3 2\n\
i clk 1\n\
i rst 1\n\
i en 1\n\
o q 2 5 6\n\
f DFF_R 7 2 3\n\
f DFF_R 9 2 3\n\
c XOR2 5 4\n\
c AND2 5 4\n\
c XOR2 6 8\n\
n 5 q 0\n\
n 6 q 1\n\
end\n";

pub const COUNTER_IDENTITY: &str =
    "hnlf-sha256:cc0815d784c7656802857eb9ef928049070259a9eef19cbdb3a57e8d036c7fff";

pub fn rd(bytes: &[u8]) -> Result<FlatNetlist, HnlfError> {
    read(bytes, &Limits::default())
}

/// Read and require success.
pub fn ok(bytes: &[u8]) -> FlatNetlist {
    match rd(bytes) {
        Ok(n) => n,
        Err(e) => panic!(
            "expected Ok, got {e} for {:?}",
            String::from_utf8_lossy(bytes)
        ),
    }
}

/// Read and require failure; returns the error.
pub fn err(bytes: &[u8]) -> HnlfError {
    match rd(bytes) {
        Ok(_) => panic!("expected Err for {:?}", String::from_utf8_lossy(bytes)),
        Err(e) => e,
    }
}

/// `COUNTER` with the first occurrence of `from` replaced by `to`.
pub fn counter_with(from: &str, to: &str) -> Vec<u8> {
    let s = std::str::from_utf8(COUNTER).unwrap();
    assert!(s.contains(from), "pattern {from:?} not in COUNTER");
    s.replacen(from, to, 1).into_bytes()
}

/// Assert `bytes` is rejected with `kind` at `line`.
pub fn expect(bytes: &[u8], kind: ErrorKind, line: usize) -> HnlfError {
    let e = err(bytes);
    assert_eq!(
        (e.kind, e.line),
        (kind, line),
        "got {e} for {:?}",
        String::from_utf8_lossy(bytes)
    );
    e
}

/// Run `f` on a thread whose stack is only 64 KiB. A recursive algorithm
/// over inputs of this size would overflow it and abort the test process.
pub fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(64 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

// ---------------------------------------------------------------- PRNG --

/// xorshift64*: tiny, deterministic, good enough for fuzzing.
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform-ish in `0..n` (n > 0).
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.below(den) < num
    }
}

pub fn fuzz_iters(default: u64) -> u64 {
    std::env::var("HNLF_FUZZ_ITERS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

// ------------------------------------------------- structured generator --

/// Generate a *valid* value. Every invariant of spec section 3 holds by
/// construction, so `write` must accept it and `read(write(x)) == x`.
pub fn random_valid(rng: &mut Rng) -> FlatNetlist {
    let n_in = rng.below(4) as usize;
    let widths: Vec<u32> = (0..n_in).map(|_| 1 + rng.below(4) as u32).collect();
    let ib: u32 = widths.iter().sum();
    // A design with flops needs at least one input bit to be the clock.
    let n_flops = if ib == 0 { 0 } else { rng.below(5) as usize };
    let n_cells = rng.below(12) as usize;
    let q0 = 2 + ib;
    let c0 = q0 + n_flops as u32;
    let t = c0 + n_cells as u32;
    let clock: Option<u32> = if n_flops > 0 {
        Some(2 + rng.below(u64::from(ib)) as u32)
    } else {
        None
    };
    let pick_data = |rng: &mut Rng, below: u32| -> u32 {
        // any id < below except the clock (below > 0 and some non-clock id
        // always exists because ids 0 and 1 are never the clock).
        loop {
            let id = rng.below(u64::from(below)) as u32;
            if Some(id) != clock {
                return id;
            }
        }
    };

    let mut cells = Vec::new();
    let mut indep: Vec<bool> = Vec::new();
    let is_indep = |id: u32, indep: &Vec<bool>| -> bool {
        if id < q0 {
            Some(id) != clock
        } else if id < c0 {
            false
        } else {
            indep[(id - c0) as usize]
        }
    };
    for j in 0..n_cells {
        let own = c0 + j as u32;
        let kind = CellKind::ALL[rng.below(CellKind::ALL.len() as u64) as usize];
        let ins: Vec<u32> = (0..kind.arity()).map(|_| pick_data(rng, own)).collect();
        let ind = ins.iter().all(|&i| is_indep(i, &indep));
        indep.push(ind);
        cells.push(Cell { kind, ins });
    }
    // ids usable on R/S: state-independent ones.
    let indep_ids: Vec<u32> = (0..t).filter(|&i| is_indep(i, &indep)).collect();
    let mut flops = Vec::new();
    for _ in 0..n_flops {
        let kind = FlopKind::ALL[rng.below(4) as usize];
        let pick_rs = |rng: &mut Rng| indep_ids[rng.below(indep_ids.len() as u64) as usize];
        flops.push(Flop {
            kind,
            d: pick_data(rng, t),
            clk: clock.unwrap(),
            r: kind.has_r().then(|| pick_rs(rng)),
            s: kind.has_s().then(|| pick_rs(rng)),
        });
    }

    let inputs: Vec<InputPort> = widths
        .iter()
        .enumerate()
        .map(|(i, &w)| InputPort {
            name: format!("in{i}"),
            width: w,
        })
        .collect();
    let n_out = rng.below(3) as usize;
    let outputs: Vec<OutputPort> = (0..n_out)
        .map(|j| OutputPort {
            name: if rng.chance(1, 4) {
                format!("o.{j}$")
            } else {
                format!("out{j}")
            },
            bits: (0..1 + rng.below(4)).map(|_| pick_data(rng, t)).collect(),
        })
        .collect();

    let mut symbols = Vec::new();
    let mut used = std::collections::BTreeSet::new();
    for id in q0..t {
        if rng.chance(1, 2) {
            // Names may collide with port names (separate namespaces).
            let name = format!(
                "{}{}",
                ["in0", "out0", "s", "_x"][rng.below(4) as usize],
                rng.below(2)
            );
            let bit = rng.below(3) as u32;
            if used.insert((name.clone(), bit)) {
                symbols.push(Symbol { id, name, bit });
            }
        }
    }
    FlatNetlist {
        top: format!("top{}", rng.below(100)),
        inputs,
        outputs,
        flops,
        cells,
        symbols,
    }
}

// ----------------------------------------------------- raw serializer --

/// Serialise any value *without* validation, with the header derived from
/// the lists. Differential tests use it to make files from invalid values
/// and compare the reader's verdict with the writer's.
pub fn raw_bytes(n: &FlatNetlist) -> Vec<u8> {
    let mut s = String::new();
    s.push_str(&format!(
        "hnlf 1 {} {} {} {} {} {} {} {}\n",
        n.top,
        n.inputs.len(),
        n.input_bits(),
        n.outputs.len(),
        n.output_bits(),
        n.flops.len(),
        n.cells.len(),
        n.symbols.len()
    ));
    for p in &n.inputs {
        s.push_str(&format!("i {} {}\n", p.name, p.width));
    }
    for p in &n.outputs {
        s.push_str(&format!("o {} {}", p.name, p.bits.len()));
        for b in &p.bits {
            s.push_str(&format!(" {b}"));
        }
        s.push('\n');
    }
    for f in &n.flops {
        s.push_str(&format!("f {} {} {}", f.kind.name(), f.d, f.clk));
        for x in [f.r, f.s].into_iter().flatten() {
            s.push_str(&format!(" {x}"));
        }
        s.push('\n');
    }
    for c in &n.cells {
        s.push_str(&format!("c {}", c.kind.name()));
        for i in &c.ins {
            s.push_str(&format!(" {i}"));
        }
        s.push('\n');
    }
    for y in &n.symbols {
        s.push_str(&format!("n {} {} {}\n", y.id, y.name, y.bit));
    }
    s.push_str("end\n");
    s.into_bytes()
}
