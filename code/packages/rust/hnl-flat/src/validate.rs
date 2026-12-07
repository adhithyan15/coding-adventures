//! # Validating a hand-built value (spec section 4)
//!
//! The writer takes a [`FlatNetlist`] built by arbitrary code. That code may
//! be buggy or hostile: it can hold a cell that reads the future, two clocks,
//! a name with a newline in it, a port of width 70,000. Writing such a value
//! would produce a file that **no conforming reader accepts**, or worse, a
//! file whose identity names a design that is not a valid HNLF design.
//!
//! So [`FlatNetlist::validate`] re-checks **every** invariant the reader
//! checks, at the hard ceilings, with the same rules in the same order:
//!
//! ```text
//!   names and counts  ->  port widths  ->  flops  ->  clock is not data
//!   ->  cells  ->  reset/set independence  ->  symbols  ->  uniqueness
//! ```
//!
//! The two implementations are deliberately separate (the reader checks while
//! it parses; this checks a finished value), and the test-suite compares them
//! on thousands of mutated values: whatever this accepts, the reader must
//! accept after `write`, and the other way round.
//!
//! Errors have no input bytes to point at. They carry the **line the element
//! would occupy** in the written file, offset 0, and (where useful) the
//! offending name or id as the echo.

use crate::error::{ErrorKind, HnlfError};
use crate::model::{check_name, is_state_independent, FlatNetlist, Layout, Limits};
use crate::sort::first_duplicate;

impl FlatNetlist {
    /// Check the value against the hard ceilings (the format itself).
    /// `Ok(())` means [`crate::write`] will succeed unless the output would
    /// exceed `max_bytes`.
    pub fn validate(&self) -> Result<(), HnlfError> {
        self.validate_with(&Limits::CEILING)
    }

    /// Check the value against `limits` (which must not exceed the
    /// ceilings). The reader's default policy is `Limits::default()`.
    pub fn validate_with(&self, limits: &Limits) -> Result<(), HnlfError> {
        limits.validate()?;
        let bad = |kind: ErrorKind, line: usize, tok: &[u8]| HnlfError::at(kind, line, 0, tok);

        // ---- header-level facts: top name, counts ----------------------
        if let Err(kind) = check_name(self.top.as_bytes(), limits.max_name_len) {
            return Err(bad(kind, 1, self.top.as_bytes()));
        }
        let (pi, po) = (self.inputs.len() as u64, self.outputs.len() as u64);
        let (ib, ob) = (self.input_bits(), self.output_bits());
        let (f, c, n) = (
            self.flops.len() as u64,
            self.cells.len() as u64,
            self.symbols.len() as u64,
        );
        let counts: [(&str, u64, u64); 7] = [
            ("inputs", pi, limits.max_ports),
            ("outputs", po, limits.max_ports),
            ("input_bits", ib, limits.max_bits),
            ("output_bits", ob, limits.max_bits),
            ("flops", f, limits.max_flops),
            ("cells", c, limits.max_cells),
            ("symbols", n, limits.max_symbols),
        ];
        for (what, value, limit) in counts {
            if value > limit {
                return Err(bad(ErrorKind::CountAboveLimit, 1, what.as_bytes()));
            }
        }
        // From here every count is within the ceilings, so T < 2^23 and the
        // narrowings below are exact.
        let lay = Layout { pi, po, ib, f, c };
        let (q0, c0, t) = (lay.q0(), lay.c0(), lay.t());
        let (q0_32, c0_32) = (q0 as u32, c0 as u32);

        // ---- ports ------------------------------------------------------
        for (i, p) in self.inputs.iter().enumerate() {
            let line = lay.line_input(i as u64);
            if let Err(kind) = check_name(p.name.as_bytes(), limits.max_name_len) {
                return Err(bad(kind, line, p.name.as_bytes()));
            }
            if p.width == 0 {
                return Err(bad(ErrorKind::WidthZero, line, b"0"));
            }
            if u64::from(p.width) > limits.max_port_width {
                return Err(bad(ErrorKind::WidthTooLarge, line, p.name.as_bytes()));
            }
        }
        for (j, p) in self.outputs.iter().enumerate() {
            let line = lay.line_output(j as u64);
            if let Err(kind) = check_name(p.name.as_bytes(), limits.max_name_len) {
                return Err(bad(kind, line, p.name.as_bytes()));
            }
            if p.bits.is_empty() {
                return Err(bad(ErrorKind::WidthZero, line, b"0"));
            }
            if p.bits.len() as u64 > limits.max_port_width {
                return Err(bad(ErrorKind::WidthTooLarge, line, p.name.as_bytes()));
            }
            if let Some(id) = p.bits.iter().find(|&&id| u64::from(id) >= t) {
                return Err(bad(
                    ErrorKind::IdOutOfRange,
                    line,
                    id.to_string().as_bytes(),
                ));
            }
        }

        // ---- flops ------------------------------------------------------
        let clock = self.clock_id();
        for (k, fl) in self.flops.iter().enumerate() {
            let line = lay.line_flop(k as u64);
            if fl.r.is_some() != fl.kind.has_r() || fl.s.is_some() != fl.kind.has_s() {
                return Err(bad(ErrorKind::ValueArity, line, fl.kind.name().as_bytes()));
            }
            for id in [Some(fl.d), fl.r, fl.s].into_iter().flatten() {
                if u64::from(id) >= t {
                    return Err(bad(
                        ErrorKind::IdOutOfRange,
                        line,
                        id.to_string().as_bytes(),
                    ));
                }
            }
            if u64::from(fl.clk) < 2 || u64::from(fl.clk) >= q0 {
                return Err(bad(
                    ErrorKind::ClockNotInput,
                    line,
                    fl.clk.to_string().as_bytes(),
                ));
            }
            if Some(fl.clk) != clock {
                return Err(bad(
                    ErrorKind::ClockMismatch,
                    line,
                    fl.clk.to_string().as_bytes(),
                ));
            }
        }
        if let Some(clk) = clock {
            for (j, p) in self.outputs.iter().enumerate() {
                if p.bits.contains(&clk) {
                    return Err(bad(
                        ErrorKind::ClockUsedAsData,
                        lay.line_output(j as u64),
                        clk.to_string().as_bytes(),
                    ));
                }
            }
            for (k, fl) in self.flops.iter().enumerate() {
                if [Some(fl.d), fl.r, fl.s].contains(&Some(clk)) {
                    return Err(bad(
                        ErrorKind::ClockUsedAsData,
                        lay.line_flop(k as u64),
                        clk.to_string().as_bytes(),
                    ));
                }
            }
        }

        // ---- cells ------------------------------------------------------
        let mut cell_indep: Vec<bool> = Vec::with_capacity(self.cells.len());
        for (j, cell) in self.cells.iter().enumerate() {
            let line = lay.line_cell(j as u64);
            if cell.ins.len() != cell.kind.arity() {
                return Err(bad(ErrorKind::ValueArity, line, cell.kind.name().as_bytes()));
            }
            let own = c0 + j as u64;
            let mut indep = true;
            for &id in &cell.ins {
                if u64::from(id) >= own {
                    return Err(bad(
                        ErrorKind::ForwardRead,
                        line,
                        id.to_string().as_bytes(),
                    ));
                }
                if Some(id) == clock {
                    return Err(bad(
                        ErrorKind::ClockUsedAsData,
                        line,
                        id.to_string().as_bytes(),
                    ));
                }
                indep &= is_state_independent(id, q0_32, c0_32, clock, &cell_indep);
            }
            cell_indep.push(indep);
        }
        for (k, fl) in self.flops.iter().enumerate() {
            for id in [fl.r, fl.s].into_iter().flatten() {
                if !is_state_independent(id, q0_32, c0_32, clock, &cell_indep) {
                    return Err(bad(
                        ErrorKind::ResetNotStateIndependent,
                        lay.line_flop(k as u64),
                        id.to_string().as_bytes(),
                    ));
                }
            }
        }

        // ---- symbols ----------------------------------------------------
        let mut prev: Option<u32> = None;
        for (s, sym) in self.symbols.iter().enumerate() {
            let line = lay.line_symbol(s as u64);
            if u64::from(sym.id) < q0 || u64::from(sym.id) >= t {
                return Err(bad(
                    ErrorKind::SymbolIdRange,
                    line,
                    sym.id.to_string().as_bytes(),
                ));
            }
            if prev.is_some_and(|p| sym.id <= p) {
                return Err(bad(
                    ErrorKind::SymbolOrder,
                    line,
                    sym.id.to_string().as_bytes(),
                ));
            }
            prev = Some(sym.id);
            if let Err(kind) = check_name(sym.name.as_bytes(), limits.max_name_len) {
                return Err(bad(kind, line, sym.name.as_bytes()));
            }
            if u64::from(sym.bit) >= limits.max_port_width {
                return Err(bad(
                    ErrorKind::BitOutOfRange,
                    line,
                    sym.bit.to_string().as_bytes(),
                ));
            }
        }

        // ---- uniqueness, by sorting ------------------------------------
        let np = self.inputs.len();
        let port_name = |x: u32| -> &str {
            let x = x as usize;
            if x < np {
                &self.inputs[x].name
            } else {
                &self.outputs[x - np].name
            }
        };
        if let Some(x) = first_duplicate(np + self.outputs.len(), |a, b| {
            port_name(a).cmp(port_name(b))
        }) {
            return Err(bad(
                ErrorKind::DuplicatePortName,
                2 + x,
                port_name(x as u32).as_bytes(),
            ));
        }
        if let Some(x) = first_duplicate(self.symbols.len(), |a, b| {
            let (sa, sb) = (&self.symbols[a as usize], &self.symbols[b as usize]);
            (&sa.name, sa.bit).cmp(&(&sb.name, sb.bit))
        }) {
            return Err(bad(
                ErrorKind::DuplicateSymbol,
                lay.line_symbol(x as u64),
                self.symbols[x].name.as_bytes(),
            ));
        }
        Ok(())
    }
}
