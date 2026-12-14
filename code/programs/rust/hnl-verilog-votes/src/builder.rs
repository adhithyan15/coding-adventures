//! # A tiny netlist builder for the corpus
//!
//! An HNLF netlist is a list of ids (hnl-flat section 1): `0` and `1`, then the
//! input bits, then the flop outputs, then the cell outputs.  The id of a cell
//! is only known once the number of inputs and flops is fixed, so the builder
//! takes both up front:
//!
//! ```text
//!   NetBuilder::new(top, &[("clk",1),("d",4)], 2)    2 input ports, 2 flops
//!       ids:  0  1 | 2=clk 3 4 5 6=d[0..3] | 7,8 = flop Q | 9.. = cells
//!   b.cell(Nand2, &[3, 4])   -> 9          (the id of the new cell)
//!   b.set_flop(0, Dff, d, clk, None, None) fills in flop 0
//!   b.finish()               -> validated FlatNetlist, or an error string
//! ```
//!
//! Everything the builder produces is checked by `FlatNetlist::validate`, the
//! same check the writer runs, so a corpus entry that breaks an HNLF rule is a
//! loud `Err` here and never a malformed file later.

use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, OutputPort, Symbol};

/// The builder; see the module documentation.
pub struct NetBuilder {
    top: String,
    inputs: Vec<InputPort>,
    input_bits: u32,
    flops: Vec<Option<Flop>>,
    cells: Vec<Cell>,
    outputs: Vec<OutputPort>,
    symbols: Vec<Symbol>,
}

impl NetBuilder {
    /// A builder for `top` with the given input ports and exactly `flops`
    /// flip-flops (to be filled in with [`NetBuilder::set_flop`]).
    pub fn new(top: &str, inputs: &[(&str, u32)], flops: usize) -> Self {
        let ports: Vec<InputPort> = inputs
            .iter()
            .map(|(n, w)| InputPort {
                name: (*n).to_string(),
                width: *w,
            })
            .collect();
        let input_bits = ports.iter().map(|p| p.width).sum();
        NetBuilder {
            top: top.to_string(),
            inputs: ports,
            input_bits,
            flops: vec![None; flops],
            cells: Vec::new(),
            outputs: Vec::new(),
            symbols: Vec::new(),
        }
    }

    /// The id of bit `bit` of input port number `port`.
    pub fn input(&self, port: usize, bit: u32) -> u32 {
        let before: u32 = self.inputs[..port].iter().map(|p| p.width).sum();
        2 + before + bit
    }

    /// The output id of flop number `k`.
    pub fn flop(&self, k: usize) -> u32 {
        2 + self.input_bits + k as u32
    }

    /// Append a cell and return its output id.
    pub fn cell(&mut self, kind: CellKind, ins: &[u32]) -> u32 {
        let id = 2 + self.input_bits + self.flops.len() as u32 + self.cells.len() as u32;
        self.cells.push(Cell {
            kind,
            ins: ins.to_vec(),
        });
        id
    }

    /// Define flop number `k`.
    pub fn set_flop(
        &mut self,
        k: usize,
        kind: FlopKind,
        d: u32,
        clk: u32,
        r: Option<u32>,
        s: Option<u32>,
    ) {
        self.flops[k] = Some(Flop { kind, d, clk, r, s });
    }

    /// Add an output port; `bits` are ids, LSB first.
    pub fn output(&mut self, name: &str, bits: &[u32]) {
        self.outputs.push(OutputPort {
            name: name.to_string(),
            bits: bits.to_vec(),
        });
    }

    /// Give the flop or cell with id `id` the symbol `(name, bit)`.
    pub fn symbol(&mut self, id: u32, name: &str, bit: u32) {
        self.symbols.push(Symbol {
            id,
            name: name.to_string(),
            bit,
        });
    }

    /// Finish: every flop must be defined, symbols are sorted by id, and the
    /// value must pass `FlatNetlist::validate`.
    pub fn finish(mut self) -> Result<FlatNetlist, String> {
        let mut flops = Vec::with_capacity(self.flops.len());
        for (k, f) in self.flops.into_iter().enumerate() {
            flops.push(f.ok_or_else(|| format!("flop {k} was never defined"))?);
        }
        self.symbols.sort_by_key(|s| s.id);
        let net = FlatNetlist {
            top: self.top,
            inputs: self.inputs,
            outputs: self.outputs,
            flops,
            cells: self.cells,
            symbols: self.symbols,
        };
        net.validate()
            .map_err(|e| format!("corpus netlist is not a valid HNLF value: {e}"))?;
        Ok(net)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_follow_the_layout() {
        let mut b = NetBuilder::new("t", &[("clk", 1), ("d", 3)], 1);
        assert_eq!(b.input(0, 0), 2);
        assert_eq!(b.input(1, 2), 5);
        assert_eq!(b.flop(0), 6);
        let c = b.cell(CellKind::Not, &[3]);
        assert_eq!(c, 7);
        b.set_flop(0, FlopKind::Dff, c, 2, None, None);
        b.output("q", &[6]);
        b.symbol(7, "n", 0);
        b.symbol(6, "q", 0);
        let net = b.finish().unwrap();
        assert_eq!(net.symbols[0].id, 6, "symbols are sorted by id");
    }

    #[test]
    fn an_undefined_flop_is_an_error() {
        let b = NetBuilder::new("t", &[("clk", 1)], 1);
        assert!(b.finish().unwrap_err().contains("never defined"));
    }

    #[test]
    fn an_invalid_value_is_refused() {
        // A cell that reads itself (a forward read) is not valid HNLF.
        let mut b = NetBuilder::new("t", &[("a", 1)], 0);
        b.cell(CellKind::Not, &[3]);
        b.output("y", &[3]);
        assert!(b.finish().unwrap_err().contains("not a valid HNLF"));
    }
}
