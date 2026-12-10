//! # The reader (spec section 3)
//!
//! `read` is the only untrusted-input surface of the crate. It is organised
//! so that **every check happens before the work it protects**:
//!
//! ```text
//!  1. input length            <= max_bytes            (before touching a byte)
//!  2. header                  one short line, counts checked against limits
//!  3. size consistency        the counts must fit in the bytes we were given
//!  4. allocate                only now, sized by validated counts
//!  5. one forward pass        i, o, f, c, n lines, each token checked as read
//!  6. `end` is last           nothing may follow it
//!  7. uniqueness              port names, then symbol (name, bit), by sorting
//! ```
//!
//! ## The attack each step stops
//!
//! * **Step 1** stops a multi-gigabyte input from being scanned at all.
//! * **Step 2** reads at most 341 bytes before it has decided anything, so a
//!   file with no newline for 1 GB costs 341 byte comparisons.
//! * **Step 3** stops *header lies*. A 100-byte file whose header declares a
//!   million cells would make a naive reader allocate a million cell slots
//!   and only then discover the file is short. Every line has a minimum byte
//!   length (table in spec 3), so the declared counts imply a minimum file
//!   size. If the file is smaller, it is rejected before step 4. After step
//!   3 every count is bounded by the *actual* input length, so allocation
//!   is proportional to the bytes the caller already holds.
//! * **Step 5** is single pass: no recursion, no backtracking, no second
//!   look at any line. Each token is range-checked as it is read, so no
//!   out-of-range id is ever stored, and no array index in later checks can
//!   go out of bounds.
//! * **Step 7** uses a sort rather than a hash table (see `sort.rs`).
//!
//! ## Diagnostics that need a byte offset
//!
//! Three checks run *after* a section is complete (the clock check after the
//! flops, the reset/set check after the cells, and duplicate names at the
//! end). Remembering a byte offset per line for them would cost memory
//! proportional to the file. Instead they report the *line number*, which
//! they can compute from the counts, and the byte offset is recovered by one
//! extra scan of the input, **only on the error path**
//! ([`offset_of_line`]). The success path never does it.

use crate::error::{ErrorKind, HnlfError};
use crate::lex::{Cursor, Int, Line};
use crate::model::{
    is_state_independent, Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort, Layout, Limits,
    OutputPort, Symbol, MAX_HEADER_LEN,
};
use crate::sort::first_duplicate;

/// Byte offset of the start of 1-based line `line`. Error path only.
fn offset_of_line(bytes: &[u8], line: usize) -> usize {
    let mut off = 0usize;
    let mut seen = 1usize;
    for (i, &b) in bytes.iter().enumerate() {
        if seen >= line {
            break;
        }
        if b == b'\n' {
            seen += 1;
            off = i + 1;
        }
    }
    off
}

/// A deferred-check error: the line is known from the counts, the offset is
/// recovered by scanning.
fn deferred(kind: ErrorKind, bytes: &[u8], line: usize, id: u64) -> HnlfError {
    let num = id.to_string();
    HnlfError::at(kind, line, offset_of_line(bytes, line), num.as_bytes())
}

/// Check the first token of a body line is `tag`. A different *known* tag
/// means the line counts disagree with the header (`CountMismatch`); an
/// unknown tag is `UnknownLine`.
fn expect_tag(line: &mut Line<'_>, tag: &[u8]) -> Result<(), HnlfError> {
    let t = line.word()?;
    if t.bytes == tag {
        Ok(())
    } else if matches!(t.bytes, b"i" | b"o" | b"f" | b"c" | b"n" | b"end") {
        Err(line.err(ErrorKind::CountMismatch, &t))
    } else {
        Err(line.err(ErrorKind::UnknownLine, &t))
    }
}

/// Read and validate an HNLF file. See the module documentation for the
/// order of checks and the attack each stops.
///
/// ```
/// use hnl_flat::{read, write, Limits};
/// let bytes = b"hnlf 1 t 1 1 1 1 0 1 0\ni a 1\no y 1 3\nc NOT 2\nend\n";
/// let net = read(bytes, &Limits::default()).unwrap();
/// assert_eq!(write(&net).unwrap(), bytes);
/// ```
pub fn read(bytes: &[u8], limits: &Limits) -> Result<FlatNetlist, HnlfError> {
    limits.validate()?;

    // ---- 1. input length ------------------------------------------------
    if bytes.len() as u64 > limits.max_bytes {
        return Err(HnlfError::bare(ErrorKind::InputTooLarge, 1, 0));
    }

    // ---- 2. header ------------------------------------------------------
    // Look for the first newline in at most 341 bytes: that is the longest
    // possible header, so a longer "header line" is a lie.
    let window = &bytes[..bytes.len().min(MAX_HEADER_LEN)];
    let nl = match window.iter().position(|&b| b == b'\n') {
        Some(n) => n,
        None => {
            let kind = if bytes.len() > MAX_HEADER_LEN {
                ErrorKind::HeaderTooLong
            } else {
                ErrorKind::MissingNewline
            };
            return Err(HnlfError::at(kind, 1, 0, window));
        }
    };
    let header_len = nl + 1;
    let mut h = Line::new(&bytes[..nl], 0, 1);

    let magic = h.word()?;
    if magic.bytes != b"hnlf" {
        return Err(h.err(ErrorKind::BadMagic, &magic));
    }
    let version = h.word()?;
    if version.bytes != b"1" {
        return Err(h.err(ErrorKind::BadVersion, &version));
    }
    let top_tok = h.name(limits.max_name_len)?;
    let pi = h.int()?;
    let ib = h.int()?;
    let po = h.int()?;
    let ob = h.int()?;
    let f = h.int()?;
    let c = h.int()?;
    let n = h.int()?;
    h.finish()?;

    // Every count against its limit.
    let bounded: [(&Int, u64); 7] = [
        (&pi, limits.max_ports),
        (&po, limits.max_ports),
        (&ib, limits.max_bits),
        (&ob, limits.max_bits),
        (&f, limits.max_flops),
        (&c, limits.max_cells),
        (&n, limits.max_symbols),
    ];
    for (count, limit) in bounded {
        if count.v > limit {
            return Err(h.err(ErrorKind::CountAboveLimit, &count.tok));
        }
    }
    // The counts must agree with each other. Every width is at least 1, so
    // PI <= IB; every width is at most max_port_width, so IB <= PI * w. At
    // most one symbol per flop or cell id, so N <= F + C. All operands are
    // below 2^34 (10 digits) and the products below 2^51: no overflow.
    let w = limits.max_port_width;
    let relations: [(&Int, bool); 5] = [
        (&pi, pi.v <= ib.v),
        (&po, po.v <= ob.v),
        (&ib, ib.v <= pi.v * w),
        (&ob, ob.v <= po.v * w),
        (&n, n.v <= f.v + c.v),
    ];
    for (count, ok) in relations {
        if !ok {
            return Err(h.err(ErrorKind::HeaderInconsistent, &count.tok));
        }
    }

    // ---- 3. size consistency -------------------------------------------
    // header + minimum bytes of every line the header promises.
    let need =
        header_len as u64 + 6 * pi.v + 6 * po.v + 2 * ob.v + 10 * f.v + 8 * c.v + 8 * n.v + 4;
    if need > bytes.len() as u64 {
        return Err(HnlfError::bare(ErrorKind::SizeInconsistent, 1, 0));
    }

    // ---- 4. allocate ----------------------------------------------------
    // The counts are now bounded by the input length (and the limits).
    let lay = Layout {
        pi: pi.v,
        po: po.v,
        ib: ib.v,
        f: f.v,
        c: c.v,
    };
    let (q0, c0, t) = (lay.q0(), lay.c0(), lay.t());
    // At the ceilings T < 2^23, and `Limits::validate` guarantees we are at
    // or below them, so these narrowings are exact.
    let (q0_32, c0_32) = (q0 as u32, c0 as u32);
    let mut net = FlatNetlist {
        top: String::from_utf8_lossy(top_tok.bytes).into_owned(),
        inputs: Vec::with_capacity(pi.v as usize),
        outputs: Vec::with_capacity(po.v as usize),
        flops: Vec::with_capacity(f.v as usize),
        cells: Vec::with_capacity(c.v as usize),
        symbols: Vec::with_capacity(n.v as usize),
    };
    let mut cell_indep: Vec<bool> = Vec::with_capacity(c.v as usize);

    // ---- 5. one forward pass -------------------------------------------
    let mut cur = Cursor::new(bytes, header_len, 1);

    // `i` lines. The running width sum may never pass IB.
    let mut sum = 0u64;
    let mut last = (1usize, 0usize); // (line, offset) of the last port line
    for _ in 0..pi.v {
        let mut l = cur.next_line()?;
        last = (l.no, l.off);
        expect_tag(&mut l, b"i")?;
        let name = l.name(limits.max_name_len)?;
        let width = l.int()?;
        check_width(&l, &width, limits)?;
        sum += width.v;
        if sum > ib.v {
            return Err(l.err(ErrorKind::WidthSumMismatch, &width.tok));
        }
        l.finish()?;
        net.inputs.push(InputPort {
            // Names are validated ASCII, so this never replaces a byte.
            name: String::from_utf8_lossy(name.bytes).into_owned(),
            width: width.v as u32,
        });
    }
    if sum != ib.v {
        // Only reachable with PI > 0 (IB <= PI * w forces IB = 0 otherwise).
        return Err(HnlfError::bare(ErrorKind::WidthSumMismatch, last.0, last.1));
    }

    // `o` lines. The width is checked against OB *before* its ids are read,
    // so a hostile width cannot make us read (or allocate for) more ids than
    // the header promised.
    let mut sum = 0u64;
    for _ in 0..po.v {
        let mut l = cur.next_line()?;
        last = (l.no, l.off);
        expect_tag(&mut l, b"o")?;
        let name = l.name(limits.max_name_len)?;
        let width = l.int()?;
        check_width(&l, &width, limits)?;
        sum += width.v;
        if sum > ob.v {
            return Err(l.err(ErrorKind::WidthSumMismatch, &width.tok));
        }
        let mut bits = Vec::with_capacity(width.v as usize);
        for _ in 0..width.v {
            let id = l.int()?;
            if id.v >= t {
                return Err(l.err(ErrorKind::IdOutOfRange, &id.tok));
            }
            bits.push(id.v as u32);
        }
        l.finish()?;
        net.outputs.push(OutputPort {
            name: String::from_utf8_lossy(name.bytes).into_owned(),
            bits,
        });
    }
    if sum != ob.v {
        return Err(HnlfError::bare(ErrorKind::WidthSumMismatch, last.0, last.1));
    }

    // `f` lines. The first flop fixes the clock id; every other flop must use
    // the same one.
    let mut clock: Option<u32> = None;
    for _ in 0..f.v {
        let mut l = cur.next_line()?;
        expect_tag(&mut l, b"f")?;
        let kind_tok = l.word()?;
        let kind = match FlopKind::from_name(kind_tok.bytes) {
            Some(k) => k,
            None => return Err(l.err(ErrorKind::BadKind, &kind_tok)),
        };
        let d = l.int()?;
        if d.v >= t {
            return Err(l.err(ErrorKind::IdOutOfRange, &d.tok));
        }
        let clk = l.int()?;
        if clk.v < 2 || clk.v >= q0 {
            return Err(l.err(ErrorKind::ClockNotInput, &clk.tok));
        }
        match clock {
            None => clock = Some(clk.v as u32),
            Some(c) if u64::from(c) != clk.v => {
                return Err(l.err(ErrorKind::ClockMismatch, &clk.tok));
            }
            Some(_) => {}
        }
        let mut pin = |present: bool| -> Result<Option<u32>, HnlfError> {
            if !present {
                return Ok(None);
            }
            let id = l.int()?;
            if id.v >= t {
                return Err(l.err(ErrorKind::IdOutOfRange, &id.tok));
            }
            Ok(Some(id.v as u32))
        };
        let r = pin(kind.has_r())?;
        let s = pin(kind.has_s())?;
        l.finish()?;
        net.flops.push(Flop {
            kind,
            d: d.v as u32,
            clk: clk.v as u32,
            r,
            s,
        });
    }

    // After the last `f` line: the clock id is not data. It may not be an
    // output and may not be any flop's D, R or S. (Cells are checked as they
    // are read.) `O(OB + F)`.
    if let Some(clk) = clock {
        for (j, port) in net.outputs.iter().enumerate() {
            if port.bits.contains(&clk) {
                return Err(deferred(
                    ErrorKind::ClockUsedAsData,
                    bytes,
                    lay.line_output(j as u64),
                    u64::from(clk),
                ));
            }
        }
        for (k, fl) in net.flops.iter().enumerate() {
            let pins = [Some(fl.d), fl.r, fl.s];
            if pins.contains(&Some(clk)) {
                return Err(deferred(
                    ErrorKind::ClockUsedAsData,
                    bytes,
                    lay.line_flop(k as u64),
                    u64::from(clk),
                ));
            }
        }
    }

    // `c` lines. A cell reads only smaller ids (so no loop can exist), never
    // the clock, and its state-independence bit is the AND of its inputs'.
    for j in 0..c.v {
        let mut l = cur.next_line()?;
        expect_tag(&mut l, b"c")?;
        let kind_tok = l.word()?;
        let kind = match CellKind::from_name(kind_tok.bytes) {
            Some(k) => k,
            None => return Err(l.err(ErrorKind::BadKind, &kind_tok)),
        };
        let own = c0 + j;
        let mut ins = Vec::with_capacity(kind.arity());
        let mut indep = true;
        for _ in 0..kind.arity() {
            let id = l.int()?;
            if id.v >= own {
                return Err(l.err(ErrorKind::ForwardRead, &id.tok));
            }
            if clock.is_some_and(|c| u64::from(c) == id.v) {
                return Err(l.err(ErrorKind::ClockUsedAsData, &id.tok));
            }
            let id32 = id.v as u32;
            indep &= is_state_independent(id32, q0_32, c0_32, clock, &cell_indep);
            ins.push(id32);
        }
        l.finish()?;
        cell_indep.push(indep);
        net.cells.push(Cell { kind, ins });
    }

    // After the last `c` line: every R and S must be state-independent.
    // `O(F)`.
    for (k, fl) in net.flops.iter().enumerate() {
        for id in [fl.r, fl.s].into_iter().flatten() {
            if !is_state_independent(id, q0_32, c0_32, clock, &cell_indep) {
                return Err(deferred(
                    ErrorKind::ResetNotStateIndependent,
                    bytes,
                    lay.line_flop(k as u64),
                    u64::from(id),
                ));
            }
        }
    }

    // `n` lines. Ids are in the flop/cell range and strictly increasing, so
    // an id has at most one symbol.
    let mut prev: Option<u64> = None;
    for _ in 0..n.v {
        let mut l = cur.next_line()?;
        expect_tag(&mut l, b"n")?;
        let id = l.int()?;
        if id.v < q0 || id.v >= t {
            return Err(l.err(ErrorKind::SymbolIdRange, &id.tok));
        }
        if prev.is_some_and(|p| id.v <= p) {
            return Err(l.err(ErrorKind::SymbolOrder, &id.tok));
        }
        prev = Some(id.v);
        let name = l.name(limits.max_name_len)?;
        let bit = l.int()?;
        if bit.v >= limits.max_port_width {
            return Err(l.err(ErrorKind::BitOutOfRange, &bit.tok));
        }
        l.finish()?;
        net.symbols.push(Symbol {
            id: id.v as u32,
            name: String::from_utf8_lossy(name.bytes).into_owned(),
            bit: bit.v as u32,
        });
    }

    // ---- 6. `end` is the last line --------------------------------------
    let mut l = cur.next_line()?;
    expect_tag(&mut l, b"end")?;
    l.finish()?;
    if cur.pos() < cur.len() {
        return Err(HnlfError::at(
            ErrorKind::TrailingData,
            cur.lineno() + 1,
            cur.pos(),
            &bytes[cur.pos()..],
        ));
    }

    // ---- 7. uniqueness, by sorting --------------------------------------
    // Port names: inputs then outputs share one index space, so the line of
    // index `x` is `2 + x`.
    let np = net.inputs.len();
    let port_name = |x: u32| -> &str {
        let x = x as usize;
        if x < np {
            &net.inputs[x].name
        } else {
            &net.outputs[x - np].name
        }
    };
    if let Some(x) = first_duplicate(np + net.outputs.len(), |a, b| {
        port_name(a).cmp(port_name(b))
    }) {
        let line = 2 + x;
        return Err(HnlfError::at(
            ErrorKind::DuplicatePortName,
            line,
            offset_of_line(bytes, line),
            port_name(x as u32).as_bytes(),
        ));
    }
    if let Some(x) = first_duplicate(net.symbols.len(), |a, b| {
        let (sa, sb) = (&net.symbols[a as usize], &net.symbols[b as usize]);
        (&sa.name, sa.bit).cmp(&(&sb.name, sb.bit))
    }) {
        let line = lay.line_symbol(x as u64);
        return Err(HnlfError::at(
            ErrorKind::DuplicateSymbol,
            line,
            offset_of_line(bytes, line),
            net.symbols[x].name.as_bytes(),
        ));
    }

    Ok(net)
}

/// A port width is at least 1 and at most `max_port_width`.
fn check_width(l: &Line<'_>, width: &Int<'_>, limits: &Limits) -> Result<(), HnlfError> {
    if width.v == 0 {
        Err(l.err(ErrorKind::WidthZero, &width.tok))
    } else if width.v > limits.max_port_width {
        Err(l.err(ErrorKind::WidthTooLarge, &width.tok))
    } else {
        Ok(())
    }
}
