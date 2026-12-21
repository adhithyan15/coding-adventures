//! # Binary AIGER, written and read back (a small, strict subset)
//!
//! ABC reads the **binary** AIGER format (`.aig`); its generic reader does not accept the ASCII
//! `.aag` spelling. The subset used here is a combinational circuit with one output:
//!
//! ```text
//!   aig M I 0 1 A\n          M = I + A, no latches, one output, A AND gates
//!   <output literal>\n       ASCII decimal
//!   <A gates, binary>        gate i has left-hand side lhs = 2 * (I + 1 + i), and is stored as
//!                            two variable-length integers  (lhs - rhs0) , (rhs0 - rhs1)
//!                            with  lhs > rhs0 >= rhs1
//! ```
//!
//! A *literal* is `2 * variable + inverted`; variable 0 is the constant false (so literal 0 is
//! false and literal 1 is true), variables `1..=I` are the inputs and `I+1..=M` the gates. A
//! variable-length integer is 7 bits per byte, low bits first, the top bit of a byte set when
//! more bytes follow.
//!
//! ## What is exported, and in what order
//!
//! The circuit is the AIG of an obligation with a single output, the AND of the edges the CNF
//! asserts (`Env`, `Inv`, `Bad`). Every input of the AIG is declared, in order, whether or not
//! the cone reaches it (so the interface does not depend on how much of the design the
//! obligation reads). Only the gates in the cone of the output are written, in ascending node
//! order, which is topological. The file has no symbol table and no comment, so its bytes are a
//! function of the circuit alone and the receipt can hash them.
//!
//! The reader exists so that every file is **decoded again and simulated against the AIG it came
//! from** before it is trusted (`export_checked`): the exporter is new code, and an ABC verdict
//! about a file that does not mean the AIG would be a vote about nothing.

use bit_blaster::aig::{edge_value, Aig, Edge, Node};

/// A decoded combinational AIGER circuit with one output.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aiger {
    /// Number of inputs `I` (variables `1..=I`).
    pub inputs: usize,
    /// Gate `i` is `lhs = 2 * (I + 1 + i)`, `lhs = rhs0 AND rhs1`, with `rhs0 >= rhs1`.
    pub gates: Vec<(u32, u32)>,
    /// The output literal.
    pub output: u32,
}

/// Append `x` as a variable-length integer.
fn put_varint(out: &mut Vec<u8>, mut x: u32) {
    while x >= 0x80 {
        out.push((x & 0x7f) as u8 | 0x80);
        x >>= 7;
    }
    out.push(x as u8);
}

/// Read a variable-length integer at `*at`.
fn get_varint(bytes: &[u8], at: &mut usize) -> Result<u32, String> {
    let mut x: u64 = 0;
    let mut shift = 0;
    loop {
        let b = *bytes.get(*at).ok_or("a gate is cut off")?;
        *at += 1;
        x |= u64::from(b & 0x7f) << shift;
        if x > u64::from(u32::MAX) {
            return Err("a gate delta does not fit 32 bits".into());
        }
        if b & 0x80 == 0 {
            return Ok(x as u32);
        }
        shift += 7;
        if shift > 28 {
            return Err("a variable-length integer is too long".into());
        }
    }
}

/// The AIGER bytes of the single-output circuit `AND(roots)` over `aig`.
pub fn export(aig: &Aig, roots: &[Edge]) -> Vec<u8> {
    // The output is one more gate in a copy of the graph, so the exporter and ABC see one
    // function: the conjunction of everything the CNF asserts.
    let mut g = aig.clone();
    let out = roots.iter().fold(Edge::TRUE, |acc, &r| g.and(acc, r));

    // The cone of `out`, by an explicit stack.
    let mut in_cone = vec![false; g.num_nodes()];
    let mut stack = vec![out.node()];
    while let Some(n) = stack.pop() {
        if std::mem::replace(&mut in_cone[n], true) {
            continue;
        }
        if let Node::And(a, b) = g.node(n) {
            stack.push(a.node());
            stack.push(b.node());
        }
    }

    // Variable numbers: inputs 1..=I by input index, then the cone's gates by node index.
    let n_in = g.num_inputs();
    let mut var = vec![0u32; g.num_nodes()];
    for k in 0..n_in {
        let node = g.input_edge(k).expect("input index in range").node();
        var[node] = 1 + k as u32;
    }
    let mut next = n_in as u32 + 1;
    let mut gates_of: Vec<usize> = Vec::new();
    for n in 0..g.num_nodes() {
        if in_cone[n] && matches!(g.node(n), Node::And(..)) {
            var[n] = next;
            next += 1;
            gates_of.push(n);
        }
    }
    let lit = |e: Edge| -> u32 { 2 * var[e.node()] + u32::from(e.is_complemented()) };

    let mut bytes = format!(
        "aig {} {} 0 1 {}\n{}\n",
        n_in + gates_of.len(),
        n_in,
        gates_of.len(),
        lit(out)
    )
    .into_bytes();
    for &n in &gates_of {
        let Node::And(a, b) = g.node(n) else {
            unreachable!("gates_of holds AND nodes")
        };
        let (r0, r1) = {
            let (x, y) = (lit(a), lit(b));
            (x.max(y), x.min(y))
        };
        let lhs = 2 * var[n];
        put_varint(&mut bytes, lhs - r0);
        put_varint(&mut bytes, r0 - r1);
    }
    bytes
}

/// Decode what [`export`] writes. Strict: any other shape, any trailing byte, is an error.
pub fn parse(bytes: &[u8]) -> Result<Aiger, String> {
    let nl = bytes
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("no header line")?;
    let header = std::str::from_utf8(&bytes[..nl]).map_err(|_| "header is not text")?;
    let f: Vec<&str> = header.split(' ').collect();
    if f.len() != 6 || f[0] != "aig" {
        return Err(format!("not a binary AIGER header: {header:?}"));
    }
    let num = |s: &str| s.parse::<usize>().map_err(|_| format!("bad number {s:?}"));
    let (m, i, l, o, a) = (num(f[1])?, num(f[2])?, num(f[3])?, num(f[4])?, num(f[5])?);
    if l != 0 || o != 1 || m != i + a {
        return Err("only combinational, one-output circuits with M = I + A are read".into());
    }
    let mut at = nl + 1;
    let nl2 = bytes[at..]
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("no output line")?;
    let out_text = std::str::from_utf8(&bytes[at..at + nl2]).map_err(|_| "output is not text")?;
    let output = out_text
        .parse::<u32>()
        .map_err(|_| format!("bad output literal {out_text:?}"))?;
    at += nl2 + 1;
    let mut gates = Vec::with_capacity(a);
    for k in 0..a {
        let lhs = 2 * (i + 1 + k) as u32;
        let d0 = get_varint(bytes, &mut at)?;
        let d1 = get_varint(bytes, &mut at)?;
        let r0 = lhs.checked_sub(d0).ok_or("a gate reads a later literal")?;
        let r1 = r0
            .checked_sub(d1)
            .ok_or("a gate's operands are out of order")?;
        if d0 == 0 {
            return Err("a gate reads itself".into());
        }
        gates.push((r0, r1));
    }
    if at != bytes.len() {
        return Err("trailing bytes after the last gate".into());
    }
    if output as usize > 2 * m + 1 {
        return Err("the output literal is out of range".into());
    }
    Ok(Aiger {
        inputs: i,
        gates,
        output,
    })
}

impl Aiger {
    /// The output on 64 input vectors at once: lane `k` of `inputs[j]` is input `j`.
    pub fn simulate(&self, inputs: &[u64]) -> u64 {
        let mut value = vec![0u64; 1 + self.inputs + self.gates.len()];
        value[1..=self.inputs].copy_from_slice(&inputs[..self.inputs]);
        let read = |value: &[u64], l: u32| -> u64 {
            let v = value[(l >> 1) as usize];
            if l & 1 == 1 {
                !v
            } else {
                v
            }
        };
        for (k, &(r0, r1)) in self.gates.iter().enumerate() {
            let v = read(&value, r0) & read(&value, r1);
            value[1 + self.inputs + k] = v;
        }
        read(&value, self.output)
    }
}

/// [`export`], then [`verify`] the bytes. Returns the bytes and the number of gates written.
pub fn export_checked(aig: &Aig, roots: &[Edge]) -> Result<(Vec<u8>, usize), String> {
    let bytes = export(aig, roots);
    let gates = verify(aig, roots, &bytes)?;
    Ok((bytes, gates))
}

/// Decode `bytes` and require that the decoded circuit computes the same function as
/// `AND(roots)` over `aig` on 256 pseudo-random input vectors and on the all-zero and all-one
/// vectors. Returns the number of gates in the file.
///
/// Sampled, not exhaustive (the inputs of a real obligation number in the dozens): it is the
/// guard against an exporter slip (a swapped operand order, a lost inversion), which changes the
/// function on about half of all vectors; the ABC vote itself is the other half of the check,
/// since ABC and the in-repository solver must also agree on every verdict.
pub fn verify(aig: &Aig, roots: &[Edge], bytes: &[u8]) -> Result<usize, String> {
    let back = parse(bytes)?;
    if back.inputs != aig.num_inputs() {
        return Err("the decoded file declares another number of inputs".into());
    }
    let mut state = 0x9E37_79B9_7F4A_7C15u64 ^ bytes.len() as u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for round in 0..6 {
        let words: Vec<u64> = (0..aig.num_inputs())
            .map(|_| match round {
                0 => 0,
                1 => !0,
                _ => next(),
            })
            .collect();
        let node_values = aig.simulate(&words);
        let want = roots
            .iter()
            .fold(!0u64, |acc, &r| acc & edge_value(&node_values, r));
        if back.simulate(&words) != want {
            return Err("the exported circuit computes another function".into());
        }
    }
    Ok(back.gates.len())
}
