//! # The independent gold model (spec section 11, item 1)
//!
//! The writer turns an HNLF netlist into Verilog with fixed templates (spec
//! section 2).  A vote that used the same templates would only repeat the
//! writer's reading of the table.  This module builds the **other** side from
//! a different source: the `hnl-aig` cut, an and-inverter graph that
//! implements hnl-flat section 1.5 directly and shares no code with the
//! writer, and writes it as plain Verilog with no cell template at all:
//!
//! ```text
//!   FlatNetlist --hnl_aig::import--> CutAig --this module--> gold Verilog
//!       (and-inverter graph: inputs i, state s, outputs o(s,i), next d(s,i))
//! ```
//!
//! ## Shape of the gold module
//!
//! * The **same ports** as the design (so Yosys can pair them by name).
//! * Every AIG node is one `assign` of two (possibly inverted) operands.
//! * Each flop is a **plain synchronous register** `\gold#s<k>`: no
//!   asynchronous `always` block, no strobe, no priority `if` chain.  The
//!   asynchronous behaviour lives in the *combinational* `q_eff` function the
//!   AIG already computes (`R` clears, `S` sets, reset first).
//! * The effective value `q_eff` of flop `k` is a wire carrying **the name the
//!   writer gives that flop** (`\P#n` or `\#id`, spec 3.3).  After
//!   `async2sync` the writer's flop output is its `q_eff` too, so equal names
//!   are what lets `equiv_make` pair the two.  Only the *name* is borrowed;
//!   nothing about how the value is computed is.
//!
//! ```text
//!   assign \q#0 = <q_eff as AIG nodes>;           // the effective value
//!   always @(posedge \clk ) \gold#s0 <= <next>;   // the register: sync only
//! ```
//!
//! The generated names all contain `#`, which no HNLF name can, so they cannot
//! collide with a (possibly hostile) port name; the writer relies on the same
//! property (spec 3.2).

use bit_blaster::aig::{Edge, Node};
use hnl_aig::{import, CutAig};
use hnl_flat::{identity, write, FlatNetlist};

/// An escaped identifier: backslash, the name, one space.  The gold model
/// escapes every name too (see the writer's spec section 3.1); the vote's own
/// spelling is two lines, not a copy of the writer's code.
pub fn esc(name: &str) -> String {
    format!("\\{name} ")
}

/// The name the writer gives flop number `k` (spec 3.3): `P#n` for a symbol
/// `(P, n)`, else `#id`.
pub fn flop_name(net: &FlatNetlist, k: usize) -> String {
    let id = net.first_flop_id() as u32 + k as u32;
    match net.symbols.iter().find(|s| s.id == id) {
        Some(s) => esc(&format!("{}#{}", s.name, s.bit)),
        None => esc(&format!("#{id}")),
    }
}

/// How an input id is referenced in the gold model: a whole port for width 1,
/// a bit-select otherwise.  (The gold model may use bit-selects; only the
/// writer is restricted to scalar operands.)
pub fn input_ref(net: &FlatNetlist, id: u32) -> String {
    let mut at = 2u32;
    for port in &net.inputs {
        if id < at + port.width {
            return if port.width == 1 {
                esc(&port.name)
            } else {
                format!("{}[{}]", esc(&port.name), id - at)
            };
        }
        at += port.width;
    }
    unreachable_ref(id)
}

/// A reference to an id outside the input range.  Only reachable from a
/// caller bug; spelled so the resulting Verilog fails to elaborate loudly.
fn unreachable_ref(id: u32) -> String {
    format!("\\gold#bad{id} ")
}

/// How one AIG edge is spelled.
fn edge_ref(cut: &CutAig, net: &FlatNetlist, e: Edge) -> String {
    let neg = e.is_complemented();
    let base = match cut.aig.node(e.node()) {
        Node::False => return if neg { "1'b1" } else { "1'b0" }.to_string(),
        Node::Input(k) if k < cut.i.len() => input_ref(net, cut.i_ids[k]),
        Node::Input(k) => format!("\\gold#s{} ", k - cut.i.len()),
        Node::And(..) => format!("\\gold#n{} ", e.node()),
    };
    if neg {
        format!("~{base}")
    } else {
        base
    }
}

/// The gold Verilog for `net`.  Module name `<top>_gold`.
pub fn gold_verilog(net: &FlatNetlist) -> Result<String, String> {
    let cut = import(net).map_err(|e| format!("hnl-aig import: {e}"))?;
    let hnlf = write(net).map_err(|e| format!("hnlf write: {e}"))?;
    let r = |e: Edge| edge_ref(&cut, net, e);
    let mut v = String::new();
    v.push_str("// gold model: hnl-aig cut, plain synchronous registers, no async blocks\n");
    v.push_str(&format!("// source {}\n", identity(&hnlf)));
    // ---- ports (same names and widths as the design) ----
    let mut ports: Vec<String> = Vec::new();
    for p in &net.inputs {
        ports.push(range_decl("input", p.width as usize, &p.name));
    }
    for p in &net.outputs {
        ports.push(range_decl("output", p.bits.len(), &p.name));
    }
    v.push_str(&format!("module {}(\n", esc(&format!("{}_gold", net.top))));
    for (i, p) in ports.iter().enumerate() {
        let comma = if i + 1 == ports.len() { "" } else { "," };
        v.push_str(&format!("  {p}{comma}\n"));
    }
    v.push_str(");\n");
    // ---- AIG nodes ----
    v.push_str("  // and-inverter graph\n");
    for n in 1..cut.aig.num_nodes() {
        if let Node::And(a, b) = cut.aig.node(n) {
            v.push_str(&format!("  wire \\gold#n{n} ;\n"));
            v.push_str(&format!("  assign \\gold#n{n} = {} & {};\n", r(a), r(b)));
        }
    }
    // ---- registers and the effective values ----
    v.push_str("  // flops: a synchronous register and the effective value q_eff\n");
    let clk = net
        .clock_id()
        .map(|id| input_ref(net, id))
        .unwrap_or_default();
    for (k, f) in cut.flops.iter().enumerate() {
        let name = flop_name(net, k);
        v.push_str(&format!("  reg \\gold#s{k} ;\n"));
        v.push_str(&format!("  wire {name};\n"));
        v.push_str(&format!("  assign {name}= {};\n", r(f.q_eff)));
        v.push_str(&format!(
            "  always @(posedge {clk}) \\gold#s{k} <= {};\n",
            r(f.next)
        ));
    }
    // ---- outputs ----
    v.push_str("  // outputs\n");
    let mut at = 0usize;
    for p in &net.outputs {
        let bits: Vec<String> = (0..p.bits.len()).rev().map(|j| r(cut.o[at + j])).collect();
        at += p.bits.len();
        if p.bits.len() == 1 {
            v.push_str(&format!("  assign {}= {};\n", esc(&p.name), bits[0]));
        } else {
            v.push_str(&format!(
                "  assign {}= {{{}}};\n",
                esc(&p.name),
                bits.join(", ")
            ));
        }
    }
    v.push_str("endmodule\n");
    Ok(v)
}

fn range_decl(dir: &str, width: usize, name: &str) -> String {
    if width == 1 {
        format!("{dir} wire {}", esc(name))
    } else {
        format!("{dir} wire [{}:0] {}", width - 1, esc(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hnl_flat::{read, Limits};

    fn net(text: &str) -> FlatNetlist {
        read(text.as_bytes(), &Limits::default()).unwrap()
    }

    #[test]
    fn a_dff_r_gold_has_no_async_block() {
        let n =
            net("hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni rst 1\ni d 1\no q 1 5\nf DFF_R 4 2 3\nend\n");
        let g = gold_verilog(&n).unwrap();
        assert!(g.contains("module \\t_gold ("), "{g}");
        assert!(g.contains("always @(posedge \\clk ) \\gold#s0 <="), "{g}");
        assert!(!g.contains("or posedge"), "{g}");
        assert!(g.contains("assign \\#5 = "), "{g}");
        assert!(g.contains("assign \\q = "), "{g}");
    }

    #[test]
    fn names_follow_the_spec() {
        let n = net(
            "hnlf 1 t 2 5 1 4 1 1 1\ni clk 1\ni v 4\no y 4 7 7 7 7\nf DFF 3 2\nc NOT 7\nn 7 reg.x 7\nend\n",
        );
        assert_eq!(flop_name(&n, 0), "\\reg.x#7 ");
        assert_eq!(input_ref(&n, 2), "\\clk ");
        assert_eq!(input_ref(&n, 4), "\\v [1]");
        assert!(input_ref(&n, 99).contains("bad"));
        let g = gold_verilog(&n).unwrap();
        assert!(
            g.contains("assign \\y = {\\gold#s0 , \\gold#s0 , \\gold#s0 , \\gold#s0 };"),
            "{g}"
        );
        assert!(g.contains("assign \\reg.x#7 = \\gold#s0 ;"), "{g}");
    }

    #[test]
    fn constants_and_unnamed_flops() {
        // y = flop output, flop D tied to 1 (so the next-state is a constant).
        let n = net("hnlf 1 t 2 2 1 1 1 0 0\ni clk 1\ni a 1\no y 1 4\nf DFF 1 2\nend\n");
        let g = gold_verilog(&n).unwrap();
        assert!(g.contains("<= 1'b1;"), "{g}");
        assert!(g.contains("wire \\#4 ;"), "{g}");
    }
}
