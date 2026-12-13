//! # The emitter: fixed templates, fixed order (spec sections 2 and 4)
//!
//! `write_verilog_with` does six things, in this order, each before the work
//! it protects (spec section 6):
//!
//! 1. check the options (`limits`, `max_bytes`, `module_name`);
//! 2. validate the netlist under the limits;
//! 3. check that every name can be an escaped identifier;
//! 4. with `strict_async`, check that every `R`/`S` is hazard-free;
//! 5. compute the HNLF identity for the header;
//! 6. print the sections.
//!
//! ## How the text is built
//!
//! There is one growing `String` and one rule for every identifier: it is
//! printed as `\` + the spelling, then a single space. The exception is the
//! last port of the port list, which is followed by the newline that ends the
//! line (so the file has no trailing whitespace). Because every identifier
//! carries its own terminator, a template such as
//!
//! ```text
//!   assign \y = ~(\a & \b );
//! ```
//!
//! is produced by printing tokens in order: the identifier `\y ` brings its
//! space, the operator is printed after making sure a space is there, and the
//! `)` follows the identifier `\b ` directly. A literal (`1'b0`) brings no
//! space, so `sep` adds one where an operator needs it.
//!
//! ## The output budget
//!
//! The size is checked after every piece of text, so the writer never holds
//! more than `max_bytes` plus one name. There is no recursion: the sections
//! are plain loops over the validated lists.

use hnl_flat::{identity, write, CellKind, FlatNetlist, Flop, FlopKind};

use crate::error::VerilogError;
use crate::names::{check_all_escapable, is_hnlf_name, Ident, Resolver};
use crate::options::{WriteOptions, MAX_BYTES_CEILING};

/// Write `net` as Verilog with the default options (`Limits::default()`, a
/// 64 MiB budget, the HNLF top name as the module name).
///
/// ```
/// use hnl_flat::FlatNetlist;
/// let text = hnl_verilog::write_verilog(&FlatNetlist {
///     top: "empty".into(),
///     ..FlatNetlist::default()
/// })
/// .unwrap();
/// assert!(text.starts_with("// hnl-verilog 1\n// source hnlf-sha256:"));
/// assert!(text.ends_with("module \\empty ;\nendmodule\n"));
/// ```
pub fn write_verilog(net: &FlatNetlist) -> Result<String, VerilogError> {
    write_verilog_with(net, &WriteOptions::default())
}

/// Write `net` as Verilog under `opts`. See the crate documentation and
/// spec section 6 for the order of checks and the bounds.
pub fn write_verilog_with(net: &FlatNetlist, opts: &WriteOptions) -> Result<String, VerilogError> {
    // 1. The options.
    opts.limits.validate().map_err(VerilogError::BadLimits)?;
    if opts.max_bytes > MAX_BYTES_CEILING {
        return Err(VerilogError::MaxBytesAboveCeiling {
            max_bytes: opts.max_bytes,
        });
    }
    let module: &str = match &opts.module_name {
        Some(name) if is_hnlf_name(name, opts.limits.max_name_len) => name,
        Some(name) => return Err(VerilogError::bad_module_name(name)),
        None => &net.top,
    };

    // 2. The netlist: every invariant the HNLF reader checks.
    net.validate_with(&opts.limits)
        .map_err(VerilogError::Invalid)?;

    // 3. The names, against the Verilog side of the question.
    check_all_escapable(net, module)?;

    // 3b. Opt-in: the asynchronous pins must be hazard-free (spec 2.2).
    if opts.strict_async {
        crate::strict::check(net)?;
    }

    // 4. The identity of the exact design being written.
    let hnlf = write(net).map_err(VerilogError::Invalid)?;
    let identity = identity(&hnlf);
    drop(hnlf);

    // 5. The text.
    let mut e = Emitter {
        out: String::new(),
        max: opts.max_bytes,
        names: Resolver::new(net),
    };
    e.file(net, module, &identity)?;
    Ok(e.out)
}

/// The text so far, the budget, and the id-to-name tables.
struct Emitter<'a> {
    out: String,
    max: u64,
    names: Resolver<'a>,
}

type R = Result<(), VerilogError>;

impl<'a> Emitter<'a> {
    // ------------------------------------------------------------ primitives

    /// Append `s`, then check the budget.
    fn put(&mut self, s: &str) -> R {
        self.out.push_str(s);
        self.check()
    }

    fn check(&self) -> R {
        if self.out.len() as u64 > self.max {
            Err(VerilogError::OutputTooLarge { limit: self.max })
        } else {
            Ok(())
        }
    }

    /// Append the decimal spelling of `v`: no sign, no leading zeros.
    fn num(&mut self, v: u32) -> R {
        let mut digits = [0u8; 10];
        let mut i = digits.len();
        let mut v = v;
        loop {
            i -= 1;
            digits[i] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        // The slice is ASCII digits, so it is valid UTF-8; `from_utf8` cannot
        // fail, and the fallback is never taken.
        self.put(std::str::from_utf8(&digits[i..]).unwrap_or("0"))
    }

    /// Print the escaped identifier `\spelling`, with **no** terminator.
    fn ident_raw(&mut self, id: Ident<'_>) -> R {
        self.put("\\")?;
        match id {
            Ident::Plain(p) => self.put(p),
            Ident::InputBit(p, k) => {
                self.put(p)?;
                self.put("@")?;
                self.num(k)
            }
            Ident::Symbol(p, n) => {
                self.put(p)?;
                self.put("#")?;
                self.num(n)
            }
            Ident::Generated(n) => {
                self.put("#")?;
                self.num(n)
            }
            Ident::Strobe(n) => {
                self.put("#")?;
                self.num(n)?;
                self.put("s")
            }
        }
    }

    /// Print `\spelling` followed by the single terminating space.
    fn ident(&mut self, id: Ident<'_>) -> R {
        self.ident_raw(id)?;
        self.put(" ")
    }

    /// Make sure the text ends in a space (an identifier already left one; a
    /// literal or a `)` did not), then print `op` and a space.
    fn sep(&mut self, op: &str) -> R {
        if !self.out.ends_with(' ') {
            self.put(" ")?;
        }
        self.put(op)?;
        self.put(" ")
    }

    // ------------------------------------------------------------ references

    /// A reference to id `id` in a **data** position (spec 3.3): a literal
    /// for ids 0 and 1, otherwise an identifier.
    fn data_ref(&mut self, id: u32) -> R {
        match self.names.ident(id) {
            Some(i) => self.ident(i),
            None if id == 0 => self.put("1'b0"),
            None => self.put("1'b1"),
        }
    }

    /// A reference to id `id` in an **asynchronous pin** position (spec 2.3):
    /// ids 0 and 1 are the named tie-off wires `#0` and `#1`, because a
    /// literal cannot follow `posedge`.
    fn async_ref(&mut self, id: u32) -> R {
        if id < 2 {
            self.ident(Ident::Generated(id))
        } else {
            self.data_ref(id)
        }
    }

    /// The name of the flop or cell with id `id` (always `>= Q0`).
    fn state_ident(&self, id: u32) -> Ident<'a> {
        self.names.ident(id).unwrap_or(Ident::Generated(id))
    }

    // -------------------------------------------------------------- the file

    fn file(&mut self, net: &FlatNetlist, module: &str, identity: &str) -> R {
        self.put("// hnl-verilog 1\n// source ")?;
        self.put(identity)?;
        self.put("\n")?;
        self.module_line(net, module)?;
        self.input_bits(net)?;
        self.tied_off(net)?;
        self.flop_state(net)?;
        self.cell_wires(net)?;
        self.cells(net)?;
        self.strobes(net)?;
        self.flops(net)?;
        self.outputs(net)?;
        self.put("endmodule\n")
    }

    /// `module \top (` ... `);`, or `module \top ;` with no ports at all.
    fn module_line(&mut self, net: &FlatNetlist, module: &str) -> R {
        self.put("module ")?;
        self.ident(Ident::Plain(module))?;
        let total = net.inputs.len() + net.outputs.len();
        if total == 0 {
            return self.put(";\n");
        }
        self.put("(\n")?;
        let mut left = total;
        for p in &net.inputs {
            left -= 1;
            self.port_line("input", &p.name, u64::from(p.width), left == 0)?;
        }
        for p in &net.outputs {
            left -= 1;
            self.port_line("output", &p.name, p.bits.len() as u64, left == 0)?;
        }
        self.put(");\n")
    }

    fn port_line(&mut self, dir: &str, name: &str, width: u64, last: bool) -> R {
        self.put("  ")?;
        self.put(dir)?;
        self.put(" wire ")?;
        if width > 1 {
            self.put("[")?;
            self.num((width - 1) as u32)?;
            self.put(":0] ")?;
        }
        if last {
            self.ident_raw(Ident::Plain(name))?;
            self.put("\n")
        } else {
            self.ident(Ident::Plain(name))?;
            self.put(",\n")
        }
    }

    /// Section 1: one scalar wire per bit of every vector input, and the
    /// unpacking `assign {\p@w-1 , ... , \p@0 } = \p ;`.
    fn input_bits(&mut self, net: &FlatNetlist) -> R {
        if net.inputs.iter().all(|p| p.width < 2) {
            return Ok(());
        }
        self.put("  // input bits\n")?;
        for p in net.inputs.iter().filter(|p| p.width >= 2) {
            for k in 0..p.width {
                self.put("  wire ")?;
                self.ident(Ident::InputBit(&p.name, k))?;
                self.put(";\n")?;
            }
            self.put("  assign {")?;
            for k in (0..p.width).rev() {
                self.ident(Ident::InputBit(&p.name, k))?;
                if k > 0 {
                    self.put(", ")?;
                }
            }
            self.put("} = ")?;
            self.ident(Ident::Plain(&p.name))?;
            self.put(";\n")?;
        }
        Ok(())
    }

    /// Section 2: the named constants `#0` and `#1`, only if some `R` or `S`
    /// pin is tied to that constant (spec 2.3).
    fn tied_off(&mut self, net: &FlatNetlist) -> R {
        let uses = |c: u32| net.flops.iter().any(|f| f.r == Some(c) || f.s == Some(c));
        let (zero, one) = (uses(0), uses(1));
        if !zero && !one {
            return Ok(());
        }
        self.put("  // tied-off asynchronous pins\n")?;
        for (used, id, lit) in [(zero, 0u32, "1'b0"), (one, 1u32, "1'b1")] {
            if used {
                self.put("  wire ")?;
                self.ident(Ident::Generated(id))?;
                self.put(";\n  assign ")?;
                self.ident(Ident::Generated(id))?;
                self.put("= ")?;
                self.put(lit)?;
                self.put(";\n")?;
            }
        }
        Ok(())
    }

    /// Section 3: `reg` per flop, and the strobe wire after each `DFF_RS`.
    fn flop_state(&mut self, net: &FlatNetlist) -> R {
        if net.flops.is_empty() {
            return Ok(());
        }
        self.put("  // flip-flop state\n")?;
        let q0 = net.first_flop_id() as u32;
        for (k, f) in net.flops.iter().enumerate() {
            let q = q0 + k as u32;
            self.put("  reg ")?;
            let name = self.state_ident(q);
            self.ident(name)?;
            self.put(";\n")?;
            if f.kind == FlopKind::DffRs {
                self.put("  wire ")?;
                self.ident(Ident::Strobe(q))?;
                self.put(";\n")?;
            }
        }
        Ok(())
    }

    /// Section 4: `wire` per cell.
    fn cell_wires(&mut self, net: &FlatNetlist) -> R {
        if net.cells.is_empty() {
            return Ok(());
        }
        self.put("  // cell wires\n")?;
        let c0 = net.first_cell_id() as u32;
        for j in 0..net.cells.len() {
            self.put("  wire ")?;
            let name = self.state_ident(c0 + j as u32);
            self.ident(name)?;
            self.put(";\n")?;
        }
        Ok(())
    }

    /// Section 5: one `assign` per cell, the templates of spec 2.1.
    fn cells(&mut self, net: &FlatNetlist) -> R {
        if net.cells.is_empty() {
            return Ok(());
        }
        self.put("  // cells\n")?;
        let c0 = net.first_cell_id() as u32;
        for (j, cell) in net.cells.iter().enumerate() {
            self.put("  assign ")?;
            let name = self.state_ident(c0 + j as u32);
            self.ident(name)?;
            self.put("= ")?;
            self.cell_expr(cell.kind, &cell.ins)?;
            self.put(";\n")?;
        }
        Ok(())
    }

    /// The right-hand side of a cell's `assign` (spec 2.1).
    ///
    /// ```text
    ///   AND  a & b          NAND  ~(a & b)        BUF  a      NOT  ~a
    ///   OR   a | b          NOR   ~(a | b)        MUX  s ? b : a   (pins A B S)
    ///   XOR  a ^ b          XNOR  ~(a ^ b)
    /// ```
    fn cell_expr(&mut self, kind: CellKind, ins: &[u32]) -> R {
        use CellKind::*;
        match kind {
            Buf => self.data_ref(ins[0]),
            Not => {
                self.put("~")?;
                self.data_ref(ins[0])
            }
            And2 | And3 | And4 => self.chain("&", ins),
            Or2 | Or3 | Or4 => self.chain("|", ins),
            Xor2 | Xor3 => self.chain("^", ins),
            Nand2 | Nand3 | Nand4 => self.inverted_chain("&", ins),
            Nor2 | Nor3 | Nor4 => self.inverted_chain("|", ins),
            Xnor2 | Xnor3 => self.inverted_chain("^", ins),
            Mux2 => {
                // Pins are `A B S` and `Y = S ? B : A`: the select is the
                // THIRD id (spec 2.1).
                self.data_ref(ins[2])?;
                self.sep("?")?;
                self.data_ref(ins[1])?;
                self.sep(":")?;
                self.data_ref(ins[0])
            }
        }
    }

    /// `a op b op c ...`
    fn chain(&mut self, op: &str, ins: &[u32]) -> R {
        for (i, &id) in ins.iter().enumerate() {
            if i > 0 {
                self.sep(op)?;
            }
            self.data_ref(id)?;
        }
        Ok(())
    }

    /// `~(a op b op c ...)`
    fn inverted_chain(&mut self, op: &str, ins: &[u32]) -> R {
        self.put("~(")?;
        self.chain(op, ins)?;
        self.put(")")
    }

    /// Section 6: the set strobe of each `DFF_RS` flop, `s & ~r` (spec 2.2).
    fn strobes(&mut self, net: &FlatNetlist) -> R {
        let q0 = net.first_flop_id() as u32;
        let mut first = true;
        for (k, f) in net.flops.iter().enumerate() {
            let (Some(r), Some(s)) = (f.r, f.s) else {
                continue;
            };
            if first {
                self.put("  // set strobes\n")?;
                first = false;
            }
            self.put("  assign ")?;
            self.ident(Ident::Strobe(q0 + k as u32))?;
            self.put("= ")?;
            self.async_ref(s)?;
            self.sep("&")?;
            self.put("~")?;
            self.async_ref(r)?;
            self.put(";\n")?;
        }
        Ok(())
    }

    /// Section 7: one `always` block per flop, the templates of spec 2.2.
    fn flops(&mut self, net: &FlatNetlist) -> R {
        if net.flops.is_empty() {
            return Ok(());
        }
        self.put("  // flip-flops\n")?;
        let q0 = net.first_flop_id() as u32;
        for (k, f) in net.flops.iter().enumerate() {
            self.flop(f, q0 + k as u32)?;
        }
        Ok(())
    }

    /// One flop. `r` and `s` are present exactly for the kinds that have
    /// them (validated), so the `match` on the pair is total in practice;
    /// the unreachable combinations fall back to the plain `DFF` shape.
    fn flop(&mut self, f: &Flop, q: u32) -> R {
        // The sensitivity list: the clock, then each asynchronous control.
        // For DFF_RS the second control is the strobe, not S (spec 2.2).
        let (first, second) = match (f.kind, f.r, f.s) {
            (FlopKind::DffR, Some(r), _) => (Some(Ctl::Pin(r)), None),
            (FlopKind::DffS, _, Some(s)) => (Some(Ctl::Pin(s)), None),
            (FlopKind::DffRs, Some(r), Some(_)) => (Some(Ctl::Pin(r)), Some(Ctl::Strobe(q))),
            _ => (None, None),
        };
        self.put("  always @(posedge ")?;
        self.data_ref(f.clk)?;
        for c in [first, second].into_iter().flatten() {
            self.put("or posedge ")?;
            self.control(c)?;
        }
        self.put(")\n")?;

        // The body. DFF_S forces 1; DFF_R and the first branch of DFF_RS
        // force 0; DFF_RS then tests the strobe and forces 1.
        let force_first = if f.kind == FlopKind::DffS {
            "1'b1"
        } else {
            "1'b0"
        };
        if let Some(c) = first {
            self.put("    if (")?;
            self.control(c)?;
            self.put(")\n")?;
            self.assign_state(q, force_first)?;
            self.put("    else")?;
            if let Some(c2) = second {
                self.put(" if (")?;
                self.control(c2)?;
                self.put(")\n")?;
                self.assign_state(q, "1'b1")?;
                self.put("    else")?;
            }
            self.put("\n")?;
            self.put("      ")?;
        } else {
            self.put("    ")?;
        }
        let name = self.state_ident(q);
        self.ident(name)?;
        self.put("<= ")?;
        self.data_ref(f.d)?;
        self.put(";\n")
    }

    fn control(&mut self, c: Ctl) -> R {
        match c {
            Ctl::Pin(id) => self.async_ref(id),
            Ctl::Strobe(q) => self.ident(Ident::Strobe(q)),
        }
    }

    /// `      \q <= <literal>;` (the forced branches).
    fn assign_state(&mut self, q: u32, literal: &str) -> R {
        self.put("      ")?;
        let name = self.state_ident(q);
        self.ident(name)?;
        self.put("<= ")?;
        self.put(literal)?;
        self.put(";\n")
    }

    /// Section 8: each output port is one `assign` of a list of scalars.
    fn outputs(&mut self, net: &FlatNetlist) -> R {
        if net.outputs.is_empty() {
            return Ok(());
        }
        self.put("  // outputs\n")?;
        for p in &net.outputs {
            self.put("  assign ")?;
            self.ident(Ident::Plain(&p.name))?;
            self.put("= ")?;
            if p.bits.len() == 1 {
                self.data_ref(p.bits[0])?;
            } else {
                // MSB first: the HNLF list is LSB first, so reverse it.
                self.put("{")?;
                for (i, &id) in p.bits.iter().enumerate().rev() {
                    self.data_ref(id)?;
                    if i > 0 {
                        self.put(", ")?;
                    }
                }
                self.put("}")?;
            }
            self.put(";\n")?;
        }
        Ok(())
    }
}

/// An asynchronous control in a sensitivity list or an `if`: an `R` or `S`
/// pin, or the `DFF_RS` set strobe of the flop with Q id `q`.
#[derive(Clone, Copy)]
enum Ctl {
    Pin(u32),
    Strobe(u32),
}
