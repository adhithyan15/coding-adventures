//! # The hierarchical Verilog writer
//!
//! `hnl-verilog` writes a **flat** netlist as one Verilog module.  The vote needs the other
//! side too: the **hierarchical** HNL source as Verilog, with one Verilog module per HNL module and
//! a module instantiation wherever the source instantiates a module.  Yosys then does the
//! flattening (`flatten`), and its result is compared with the flat file the repository's own
//! converter produced.  So the flattening is voted on by a tool that shares no code with it.
//!
//! This writer is deliberately small and plain.  It reads `gate_netlist_format::Netlist` directly
//! (it never sees a flat netlist, so it cannot inherit a flattening error) and uses the templates
//! of the cell table of HNLF section 1.1 and the flip-flop templates of `hnl-verilog` spec 2.2:
//!
//! ```text
//!   AND3   assign y = a & b & c;          MUX2   assign y = s ? b : a;
//!   NAND2  assign y = ~(a & b);           XNOR3  assign y = ~(a ^ b ^ c);
//!   DFF_R  always @(posedge clk or posedge r) if (r) q <= 0; else q <= d;
//! ```
//!
//! ## Names, and what the vote pairs by
//!
//! Every identifier is a Verilog escaped identifier (`\name `).  Each flip-flop's state is a
//! `reg` called `<instance>__q` inside its module and is assigned to the flip-flop's `Q` net; a
//! module instance is called `<instance>__u` (in HNL instances and nets have separate name spaces,
//! in Verilog they do not).  After Yosys flattens, that register is `<path>.<instance>__q` with
//! every path component suffixed `__u`; the vote renames it to the name
//! the flat Verilog gives the same flip-flop (`<flat net name>#<bit>`, from the HNLF symbol), so
//! `equiv_make` can pair the two states.  A wrong pairing can only make the comparison fail, never
//! succeed, so the map needs no trust.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;

use gate_netlist_format::{Direction, Instance, Module, Netlist};
use hnl_flat::{CellKind, FlopKind};

/// What a type name is.
enum Prim {
    Cell(CellKind),
    Flop(FlopKind),
    Const(bool),
}

fn prim(t: &str) -> Option<Prim> {
    if let Some(k) = CellKind::from_name(t.as_bytes()) {
        return Some(Prim::Cell(k));
    }
    if let Some(k) = FlopKind::from_name(t.as_bytes()) {
        return Some(Prim::Flop(k));
    }
    match t {
        "CONST_0" => Some(Prim::Const(false)),
        "CONST_1" => Some(Prim::Const(true)),
        _ => None,
    }
}

/// The pins and the operator of a combinational cell: `Y = <expression over the pins>`.
fn expr(kind: CellKind, p: &[String]) -> String {
    let join = |op: &str| p.join(op);
    match kind {
        CellKind::Buf => p[0].clone(),
        CellKind::Not => format!("~{}", p[0]),
        CellKind::And2 | CellKind::And3 | CellKind::And4 => join(" & "),
        CellKind::Or2 | CellKind::Or3 | CellKind::Or4 => join(" | "),
        CellKind::Nand2 | CellKind::Nand3 | CellKind::Nand4 => format!("~({})", join(" & ")),
        CellKind::Nor2 | CellKind::Nor3 | CellKind::Nor4 => format!("~({})", join(" | ")),
        CellKind::Xor2 | CellKind::Xor3 => join(" ^ "),
        CellKind::Xnor2 | CellKind::Xnor3 => format!("~({})", join(" ^ ")),
        // Y = S ? B : A, with the pins in file order A B S.
        CellKind::Mux2 => format!("{} ? {} : {}", p[2], p[1], p[0]),
    }
}

/// The input pins of a cell kind in file order.
fn pins(kind: CellKind) -> &'static [&'static str] {
    match kind {
        CellKind::Buf | CellKind::Not => &["A"],
        CellKind::And2
        | CellKind::Or2
        | CellKind::Nand2
        | CellKind::Nor2
        | CellKind::Xor2
        | CellKind::Xnor2 => &["A", "B"],
        CellKind::And3
        | CellKind::Or3
        | CellKind::Nand3
        | CellKind::Nor3
        | CellKind::Xor3
        | CellKind::Xnor3 => &["A", "B", "C"],
        CellKind::And4 | CellKind::Or4 | CellKind::Nand4 | CellKind::Nor4 => &["A", "B", "C", "D"],
        CellKind::Mux2 => &["A", "B", "S"],
    }
}

/// A name as an escaped identifier, or why it cannot be one.
fn id(name: &str) -> Result<String, String> {
    if name.is_empty() || name.bytes().any(|b| !(0x21..=0x7e).contains(&b)) {
        return Err(format!(
            "`{}` cannot be a Verilog escaped identifier",
            name.escape_debug()
        ));
    }
    Ok(format!("\\{name} "))
}

/// Widths of the declared ports and nets of a module; the first declaration of a name wins.
fn widths(m: &Module) -> HashMap<&str, u32> {
    let mut w = HashMap::new();
    for (n, width) in m
        .ports
        .iter()
        .map(|p| (p.name.as_str(), p.width))
        .chain(m.nets.iter().map(|n| (n.name.as_str(), n.width)))
    {
        w.entry(n).or_insert(width);
    }
    w
}

/// `\net [bit]`, or `\net ` for a one-bit net (a scalar cannot be indexed).
fn bit(w: &HashMap<&str, u32>, net: &str, b: u32) -> Result<String, String> {
    match w.get(net) {
        Some(1) => id(net),
        Some(&n) if b < n => Ok(format!("{}[{b}]", id(net)?)),
        Some(n) => Err(format!("bit {b} is outside `{net}` ({n} bits)")),
        None => Err(format!("net `{net}` is not declared")),
    }
}

/// The reference to a whole connection: one bit, or a concatenation, most significant first.
fn conn(w: &HashMap<&str, u32>, net: &str, bits: &[u32]) -> Result<String, String> {
    let parts: Result<Vec<String>, String> = bits.iter().rev().map(|&b| bit(w, net, b)).collect();
    let parts = parts?;
    Ok(if parts.len() == 1 {
        parts[0].clone()
    } else {
        format!("{{{}}}", parts.join(", "))
    })
}

fn range(width: u32) -> String {
    if width > 1 {
        format!("[{}:0] ", width - 1)
    } else {
        String::new()
    }
}

fn module_text(nl: &Netlist, m: &Module, out: &mut String) -> Result<(), String> {
    let w = widths(m);
    let mut declared: BTreeSet<&str> = BTreeSet::new();
    let _ = writeln!(out, "module {}(", id(&m.name)?);
    for (i, p) in m.ports.iter().enumerate() {
        let dir = match p.direction {
            Direction::Input => "input",
            Direction::Output => "output",
            Direction::Inout => return Err(format!("inout port `{}` has no form", p.name)),
        };
        let comma = if i + 1 == m.ports.len() { "" } else { "," };
        let _ = writeln!(
            out,
            "  {dir} wire {}{}{comma}",
            range(p.width),
            id(&p.name)?
        );
        declared.insert(p.name.as_str());
    }
    out.push_str(");\n");
    for n in &m.nets {
        if declared.insert(n.name.as_str()) {
            let _ = writeln!(out, "  wire {}{};", range(n.width), id(&n.name)?);
        }
    }
    for inst in &m.instances {
        instance_text(nl, inst, &w, &declared, out)?;
    }
    out.push_str("endmodule\n");
    Ok(())
}

fn pin_ref(w: &HashMap<&str, u32>, inst: &Instance, pin: &str) -> Result<String, String> {
    let s = inst
        .connections
        .get(pin)
        .ok_or_else(|| format!("pin {pin} of `{}` is not connected", inst.name))?;
    if s.bits.len() != 1 {
        return Err(format!("pin {pin} of `{}` is not one bit", inst.name));
    }
    bit(w, &s.net, s.bits[0])
}

/// The bit of a one-bit connection; an empty slice is an error, not a panic.
fn one_bit(net: &str, bits: &[u32]) -> Result<u32, String> {
    bits.first()
        .copied()
        .ok_or_else(|| format!("a connection to `{net}` names no bit"))
}

fn instance_text(
    nl: &Netlist,
    inst: &Instance,
    w: &HashMap<&str, u32>,
    declared: &BTreeSet<&str>,
    out: &mut String,
) -> Result<(), String> {
    // A module instance shares the Verilog identifier space with the module's nets and ports (in
    // HNL they are separate), so its Verilog name carries a suffix.
    let name = id(&format!("{}__u", inst.name))?;
    match prim(&inst.cell_type) {
        Some(Prim::Const(v)) => {
            if let Some(s) = inst.connections.get("Y") {
                let lhs = bit(w, &s.net, one_bit(&s.net, &s.bits)?)?;
                let _ = writeln!(out, "  assign {lhs}= 1'b{};", u8::from(v));
            }
        }
        Some(Prim::Cell(kind)) => {
            let ins: Result<Vec<String>, String> =
                pins(kind).iter().map(|p| pin_ref(w, inst, p)).collect();
            if let Some(s) = inst.connections.get("Y") {
                let lhs = bit(w, &s.net, one_bit(&s.net, &s.bits)?)?;
                let _ = writeln!(out, "  assign {lhs}= {};", expr(kind, &ins?));
            }
        }
        Some(Prim::Flop(kind)) => {
            let reg = format!("{}__q", inst.name);
            if declared.contains(reg.as_str()) {
                return Err(format!("`{reg}` is also a declared name of the module"));
            }
            let (q, clk, d) = (id(&reg)?, pin_ref(w, inst, "CLK")?, pin_ref(w, inst, "D")?);
            let _ = writeln!(out, "  reg {q};");
            let r = match kind {
                FlopKind::DffR | FlopKind::DffRs => Some(pin_ref(w, inst, "R")?),
                _ => None,
            };
            let s = match kind {
                FlopKind::DffS | FlopKind::DffRs => Some(pin_ref(w, inst, "S")?),
                _ => None,
            };
            match (kind, r, s) {
                (FlopKind::DffR, Some(r), _) => {
                    let _ = writeln!(out, "  always @(posedge {clk}or posedge {r})\n    if ({r})\n      {q}<= 1'b0;\n    else\n      {q}<= {d};");
                }
                (FlopKind::DffS, _, Some(s)) => {
                    let _ = writeln!(out, "  always @(posedge {clk}or posedge {s})\n    if ({s})\n      {q}<= 1'b1;\n    else\n      {q}<= {d};");
                }
                (FlopKind::DffRs, Some(r), Some(s)) => {
                    // Reset beats set: the second control is the strobe s & ~r.
                    let strobe = id(&format!("{}__s", inst.name))?;
                    let _ = writeln!(out, "  wire {strobe};\n  assign {strobe}= {s}& ~{r};");
                    let _ = writeln!(out, "  always @(posedge {clk}or posedge {r}or posedge {strobe})\n    if ({r})\n      {q}<= 1'b0;\n    else if ({strobe})\n      {q}<= 1'b1;\n    else\n      {q}<= {d};");
                }
                _ => {
                    let _ = writeln!(out, "  always @(posedge {clk})\n    {q}<= {d};");
                }
            }
            let sq = inst
                .connections
                .get("Q")
                .ok_or_else(|| format!("flip-flop `{}` has no Q net", inst.name))?;
            let _ = writeln!(
                out,
                "  assign {}= {q};",
                bit(w, &sq.net, one_bit(&sq.net, &sq.bits)?)?
            );
        }
        None => {
            let child = nl
                .modules
                .get(&inst.cell_type)
                .ok_or_else(|| format!("`{}` has unknown type `{}`", inst.name, inst.cell_type))?;
            let _ = write!(out, "  {}{}(", id(&child.name)?, name);
            let mut first = true;
            for p in &child.ports {
                let Some(s) = inst.connections.get(&p.name) else {
                    continue;
                };
                if !first {
                    out.push(',');
                }
                first = false;
                let _ = write!(
                    out,
                    "\n    .{}({})",
                    id(&p.name)?,
                    conn(w, &s.net, &s.bits)?
                );
            }
            out.push_str("\n  );\n");
        }
    }
    Ok(())
}

/// The modules reachable from the top, each once, in name order.
fn reachable(nl: &Netlist) -> Result<Vec<&Module>, String> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut stack = vec![nl.top.as_str()];
    while let Some(n) = stack.pop() {
        if !seen.insert(n) {
            continue;
        }
        let m = nl
            .modules
            .get(n)
            .ok_or_else(|| format!("module `{n}` is not in the netlist"))?;
        for i in &m.instances {
            if prim(&i.cell_type).is_none() {
                stack.push(i.cell_type.as_str());
            }
        }
    }
    Ok(seen.iter().filter_map(|n| nl.modules.get(*n)).collect())
}

/// The hierarchical Verilog of `nl`: one module per reachable HNL module.
///
/// ```
/// use gate_netlist_format::{Direction, Instance, Module, NetSlice, Netlist, Port};
/// let mut m = Module::new("inv");
/// m.ports.push(Port::new("a", Direction::Input, 1));
/// m.ports.push(Port::new("y", Direction::Output, 1));
/// m.instances.push(
///     Instance::new("u0", "NOT")
///         .connect("A", NetSlice::single("a", 0))
///         .connect("Y", NetSlice::single("y", 0)),
/// );
/// let mut nl = Netlist::new("inv");
/// nl.modules.insert("inv".to_string(), m);
/// let v = hnl_flat_votes::hier::write_hier(&nl).unwrap();
/// assert!(v.contains("assign \\y = ~\\a ;"));
/// ```
pub fn write_hier(nl: &Netlist) -> Result<String, String> {
    let mut out = String::from(
        "// hnl-flat-votes 1: the hierarchical source, one Verilog module per HNL module\n",
    );
    for m in reachable(nl)? {
        module_text(nl, m, &mut out)?;
    }
    Ok(out)
}
