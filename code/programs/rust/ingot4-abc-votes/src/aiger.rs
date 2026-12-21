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
//! The reader exists so that every file is **decoded again and compared, gate by gate, with the AIG
//! it came from** before it is trusted (`export_checked`): the exporter is new code, and an ABC verdict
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

/// How an obligation's AIG is laid out as AIGER variables: shared by [`export`] (which writes the
/// layout) and [`verify`] (which re-derives it to compare against the decoded file).
struct Layout {
    /// The graph with the output gate added (the output is one more gate, so the exporter and
    /// ABC see one function: the conjunction of everything the CNF asserts).
    g: Aig,
    /// The output edge in `g`.
    out: Edge,
    /// AIGER variable of each node of `g` (0 for nodes outside the cone).
    var: Vec<u32>,
    /// The cone's AND nodes in ascending node order: gate `k` of the file is node `gates_of[k]`.
    gates_of: Vec<usize>,
}

impl Layout {
    fn new(aig: &Aig, roots: &[Edge]) -> Layout {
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
        Layout {
            g,
            out,
            var,
            gates_of,
        }
    }

    fn lit(&self, e: Edge) -> u32 {
        2 * self.var[e.node()] + u32::from(e.is_complemented())
    }

    /// The circuit the layout describes, with each gate's operands in file order (larger first).
    fn circuit(&self) -> Aiger {
        let gates = self
            .gates_of
            .iter()
            .map(|&n| {
                let Node::And(a, b) = self.g.node(n) else {
                    unreachable!("gates_of holds AND nodes")
                };
                let (x, y) = (self.lit(a), self.lit(b));
                (x.max(y), x.min(y))
            })
            .collect();
        Aiger {
            inputs: self.g.num_inputs(),
            gates,
            output: self.lit(self.out),
        }
    }
}

/// The AIGER bytes of the single-output circuit `AND(roots)` over `aig`.
pub fn export(aig: &Aig, roots: &[Edge]) -> Vec<u8> {
    Layout::new(aig, roots).circuit().encode()
}

impl Aiger {
    /// The file bytes: header, output literal, delta-coded gates.
    pub fn encode(&self) -> Vec<u8> {
        let mut bytes = format!(
            "aig {} {} 0 1 {}\n{}\n",
            self.inputs + self.gates.len(),
            self.inputs,
            self.gates.len(),
            self.output
        )
        .into_bytes();
        for (k, &(r0, r1)) in self.gates.iter().enumerate() {
            let lhs = 2 * (self.inputs + 1 + k) as u32;
            put_varint(&mut bytes, lhs - r0);
            put_varint(&mut bytes, r0 - r1);
        }
        bytes
    }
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
    // Plain decimal digits only (`str::parse` would accept a leading `+`).
    let num = |s: &str| {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("bad number {s:?}"));
        }
        s.parse::<usize>().map_err(|_| format!("bad number {s:?}"))
    };
    let (m, i, l, o, a) = (num(f[1])?, num(f[2])?, num(f[3])?, num(f[4])?, num(f[5])?);
    if l != 0 || o != 1 || i.checked_add(a) != Some(m) {
        return Err("only combinational, one-output circuits with M = I + A are read".into());
    }
    // Every gate takes at least two bytes, and every literal must fit 32 bits: refuse a header
    // that promises more than the file can hold before allocating anything for it.
    if a > bytes.len() / 2 || m > (u32::MAX / 2) as usize {
        return Err("the header declares more gates than the file can hold".into());
    }
    let mut at = nl + 1;
    let nl2 = bytes[at..]
        .iter()
        .position(|&b| b == b'\n')
        .ok_or("no output line")?;
    let out_text = std::str::from_utf8(&bytes[at..at + nl2]).map_err(|_| "output is not text")?;
    if out_text.is_empty() || !out_text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("bad output literal {out_text:?}"));
    }
    let output = out_text
        .parse::<u32>()
        .map_err(|_| format!("bad output literal {out_text:?}"))?;
    at += nl2 + 1;
    let mut gates = Vec::with_capacity(a);
    for k in 0..a {
        let lhs = 2 * (i + 1 + k) as u32; // fits: m is bounded above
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
    /// Every variable's value on 64 input vectors at once (lane `k` of `inputs[j]` is input
    /// `j`): index 0 is the constant false, then the inputs, then each gate in file order.
    pub fn values(&self, inputs: &[u64]) -> Vec<u64> {
        let mut value = vec![0u64; 1 + self.inputs + self.gates.len()];
        value[1..=self.inputs].copy_from_slice(&inputs[..self.inputs]);
        for (k, &(r0, r1)) in self.gates.iter().enumerate() {
            let v = read_lit(&value, r0) & read_lit(&value, r1);
            value[1 + self.inputs + k] = v;
        }
        value
    }

    /// The output on 64 input vectors at once: lane `k` of `inputs[j]` is input `j`.
    pub fn simulate(&self, inputs: &[u64]) -> u64 {
        read_lit(&self.values(inputs), self.output)
    }
}

fn read_lit(value: &[u64], l: u32) -> u64 {
    let v = value[(l >> 1) as usize];
    if l & 1 == 1 {
        !v
    } else {
        v
    }
}

/// [`export`], then [`verify`] the bytes. Returns the bytes and the number of gates written.
pub fn export_checked(aig: &Aig, roots: &[Edge]) -> Result<(Vec<u8>, usize), String> {
    let bytes = export(aig, roots);
    let gates = verify(aig, roots, &bytes)?;
    Ok((bytes, gates))
}

/// Decode `bytes` and require, **gate by gate**, that the file is the circuit it was written
/// from. Returns the number of gates in the file.
///
/// Two checks, because a miter's output is 0 on every input by design: comparing only the output
/// would compare 0 with 0 and let an export slip inside the circuit through.
///
/// 1. *Structure, exact.* The decoded file equals the circuit the layout of `aig` and `roots`
///    prescribes: the same input count, the same output literal, and for every gate the
///    operand pair `(lit(a), lit(b))` of the node it was written from (this is what catches a
///    wrong delta, a swapped operand order or a lost inversion in the byte writer).
/// 2. *Meaning, sampled.* Every decoded gate's value equals the value of the AIG node it was
///    written from, on 64 x 6 input vectors (all-zero, all-one and four pseudo-random words):
///    a wrong variable numbering shows here even where the structure comparison and the output
///    are blind to it. The inputs of a real obligation number in the dozens, so this is a
///    sample, not an exhaustive check; the ABC vote is the other half of the guard.
pub fn verify(aig: &Aig, roots: &[Edge], bytes: &[u8]) -> Result<usize, String> {
    let back = parse(bytes)?;
    if back.inputs != aig.num_inputs() {
        return Err("the decoded file declares another number of inputs".into());
    }
    let layout = Layout::new(aig, roots);
    let want = layout.circuit();
    if back.gates.len() != want.gates.len() {
        return Err("the decoded file has another number of gates".into());
    }
    if let Some(k) = (0..want.gates.len()).find(|&k| back.gates[k] != want.gates[k]) {
        return Err(format!(
            "gate {k} (node {}) is not written as its AIG node says",
            layout.gates_of[k]
        ));
    }
    if back.output != want.output {
        return Err("the decoded output literal is not the AIG's".into());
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
        let node_values = layout.g.simulate(&words);
        let file_values = back.values(&words);
        for (k, &n) in layout.gates_of.iter().enumerate() {
            if file_values[1 + back.inputs + k] != node_values[n] {
                return Err(format!(
                    "gate {k} (node {n}) computes another function than its AIG node"
                ));
            }
        }
        let root_and = edge_value(&node_values, layout.out);
        if back.simulate(&words) != root_and {
            return Err("the exported circuit computes another function".into());
        }
    }
    Ok(back.gates.len())
}
