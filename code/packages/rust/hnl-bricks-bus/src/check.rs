//! The two structural checks of `cbus4` (ING05 4.3: "the protocol monitor (a checker usable in
//! simulation and as a proof property)").
//!
//! The monitor netlist watches *values*.  Two of the card's rules are about *shape*, which no
//! amount of watching a passing run can see:
//!
//! * **A slave answers combinationally and drives nothing but its answer.**
//!   [`check_cbus4_slave`] refuses a slave that drives a master signal (its `rdata` would then
//!   depend on a strobe it drives: a loop through the bus), and refuses `rdata` that does not
//!   depend, without a register in between, on `exec`, `opa` and a command line (a registered
//!   answer), or on `src_strobe` when it depends on `cm_ram` (a slave that decodes `opa` during
//!   `SRC`).  It also refuses `rdata` whose cone reaches `wdata`, whether through gates or through
//!   a flip-flop's asynchronous reset or set: a read answers with what the slave stored, not with
//!   what the master is saying in the same clock.
//! * **Nothing the master says depends on the answer.** [`check_cbus4_master`] refuses a `cbus4`
//!   output or `rom_addr` whose combinational cone reaches `rdata` (ING04 section 5.2, the
//!   master-side rule that the question may not feed on the answer).
//!
//! A **combinational cone** is everything that can change an output within one clock: walk back
//! from the output through cells, stopping at inputs and constants.  A flip-flop output is not a
//! simple stop.  Its *stored* value (what `D` delivered at an earlier clock edge) adds nothing to
//! the cone, but its **asynchronous reset `R` and set `S` pins act at once** (HNLF section 1.5:
//! `q_eff = R ? 0 : S ? 1 : Q`), so the walk carries on through `R` and `S`.  `D` and `CLK` are
//! not followed.
//!
//! ## The clock rule
//!
//! Not following `D` and `CLK` is sound only if "a clock edge" means an edge of the **bus
//! clock**.  So both checks refuse any flop whose `CLK` pin is not the 1-bit input `clk` itself:
//! not another input, not a gated or derived clock, and no flop at all when there is no such
//! input.  Otherwise `DFF(d=1, clk=wdata)` would look registered while `Q` changes on an edge of
//! `wdata`, in the middle of a bus clock.  The reference simulator cannot show this (it steps
//! every flop together, whatever its `CLK` pin reads), so the shape check has to.
//!
//! The same goes for `clk` used as **data**.  `rdata = AND(.., clk)` has no flop at all, yet its
//! answer changes partway through a bus clock.  So `clk` may not be in the combinational cone of
//! a slave's `rdata`, nor of any checked master output (the eight of [`check_cbus4_master`]).
//! HNLF already refuses a netlist that reads its flops' clock as data (such a netlist is reported
//! here as not valid), but it knows a wire is a clock only if some flop uses it; without flops
//! these checks are what stops it.  A flop's `CLK` pin is not in any cone, so clocking a flop
//! with `clk` is not a use of it as data.
//!
//! ```text
//!    exec ──┐
//!    opa  ──┼──[ AND/OR ]── rdata
//!    Q ─────┘                         cone of rdata = cone(exec, opa) + cone(Q)
//!
//!                 ┌───────┐
//!     D ─────────►│D     Q├──► Q      cone(Q) = cone(R) + cone(S)
//!     CLK ───────►│>      │           (D arrives a clock later: not in the cone)
//!     R, S ──────►│R S    │           (R and S change Q in the same clock)
//!                 └───────┘
//! ```
//!
//! Without the `R`/`S` rule, `rdata = AND(.., Q)` with `Q = DFF_R(d=1, clk, rst=wdata)` would
//! look registered while its read answer changes the moment `wdata` does.
//!
//! These are **structural** checks: a netlist can have the right cone and still be wrong.  The
//! values are the monitor's and the replay's job.

use hnl_flat::{escape_token, FlatNetlist, Limits};

/// The signals only the master drives (ING04 section 5.2), plus the clock and reset.
pub const CBUS4_MASTER_SIGNALS: [&str; 9] = [
    "clk",
    "rst",
    "exec",
    "src_strobe",
    "src",
    "cm_rom",
    "cm_ram",
    "opa",
    "wdata",
];

/// The master outputs that may not depend on `rdata` within one clock (ING04 section 5.2,
/// the master-side rule).
const MASTER_OUTPUTS: [&str; 8] = [
    "exec",
    "src_strobe",
    "src",
    "cm_rom",
    "cm_ram",
    "opa",
    "wdata",
    "rom_addr",
];

/// The most ids (constants, input bits, flop outputs and cell outputs) the check will look at.
/// The `hnl-flat` ceilings keep a real netlist below this (`T < 2^23`).
const MAX_CHECK_IDS: u64 = 1 << 23;

/// The number of ids of a netlist with these counts, or an error if the check would have to
/// allocate more than the `hnl-flat` ceilings allow.
///
/// A [`FlatNetlist`] is a plain value anyone can fill in: an input port that *claims* a width of
/// `u32::MAX` costs a few bytes to build.  So the sizes are refused **before** anything is
/// allocated in proportion to them, with checked arithmetic so no sum can wrap.
fn checked_size(input_bits: Option<u64>, flops: usize, cells: usize) -> Result<usize, String> {
    let too_large = || "netlist too large for the structural check".to_string();
    let ib = input_bits.ok_or_else(too_large)?;
    let ids = ib
        .checked_add(2) // ids 0 and 1 are the constants
        .and_then(|n| n.checked_add(flops as u64))
        .and_then(|n| n.checked_add(cells as u64))
        .ok_or_else(too_large)?;
    if ib > Limits::CEILING.max_bits || ids > MAX_CHECK_IDS {
        return Err(too_large());
    }
    usize::try_from(ids).map_err(|_| too_large())
}

/// Refuse a netlist with more input ports than a mask has bits.
///
/// A cone is a `u64` with one bit per input port, so port 64 has no bit.  Both checks call this
/// **first**, before any port is looked up with [`input_bit`].
fn port_limit(net: &FlatNetlist) -> Result<(), String> {
    if net.inputs.len() > 64 {
        return Err("more than 64 input ports".to_string());
    }
    Ok(())
}

/// Refuse a flop that is not clocked by the bus clock: the 1-bit input named `clk` (see the
/// module documentation, "The clock rule").
///
/// Ids are handed out as in [`cones`]: 0 and 1 are the constants, then every input port takes
/// `width` ids in order.  This runs before the netlist is validated, so that the answer names the
/// offending wire; hence it only adds (saturating) and never indexes or allocates by a width.
fn bus_clocked(net: &FlatNetlist) -> Result<(), String> {
    let mut at = 2u64;
    let mut clk = None;
    for p in &net.inputs {
        if p.name == "clk" && p.width == 1 {
            clk = Some(at);
        }
        at = at.saturating_add(u64::from(p.width));
    }
    match net
        .flops
        .iter()
        .enumerate()
        .find(|(_, f)| Some(u64::from(f.clk)) != clk)
    {
        Some((k, f)) => Err(format!(
            "flop {k} is clocked by {}, not the bus clk",
            wire_name(net, f.clk)
        )),
        None => Ok(()),
    }
}

/// What drives id `id`, for an error message.  Names are escaped and cut short, because the
/// netlist has not been validated; for the same reason `id` may name nothing at all.
fn wire_name(net: &FlatNetlist, id: u32) -> String {
    let id = u64::from(id);
    if id < 2 {
        return format!("the constant {id}");
    }
    let mut at = 2u64;
    for p in &net.inputs {
        let next = at.saturating_add(u64::from(p.width));
        if id < next {
            return format!("`{}[{}]`", quoted(&p.name), id - at);
        }
        at = next;
    }
    // Past the input bits: flop outputs, then cell outputs, then nothing.
    let k = id - at;
    let flops = net.flops.len() as u64;
    if k < flops {
        format!("the output of flop {k}")
    } else if k - flops < net.cells.len() as u64 {
        format!("the output of cell {}", k - flops)
    } else {
        format!("an id out of range ({id})")
    }
}

/// A port name made safe to put between backticks: [`escape_token`] (printable ASCII, cut
/// short), then the backtick itself as `\x60` so a name cannot close the quotation.  A literal
/// backslash is already doubled, so `\x60` cannot be confused with those four characters.
fn quoted(name: &str) -> String {
    escape_token(name.as_bytes()).replace('`', "\\x60")
}

/// For every bit id of `net`, which input ports (by index) its combinational cone reaches, as a
/// bit mask.
///
/// ## The flop rule
///
/// A flop's output mask is the union of the masks of its `R` and `S` pins (nothing, for a plain
/// `DFF`).  Its `D` pin contributes nothing: the stored value changes only at a clock edge.
///
/// ## Why two passes reach the fixed point
///
/// The flop masks and the cell masks define each other (a cell reads flops; a flop's `R` reads
/// cells), so in general one would repeat until nothing changes.  A *valid* HNLF netlist cuts
/// that short: `R` and `S` are **state-independent** (spec 1.4), so their cones contain no flop.
/// Pass 1 with all flop masks empty therefore gets every `R` and `S` mask exactly right; pass 2,
/// with the flop masks filled in from them, gets everything else.  A third pass would change
/// nothing.  (This is the same two-pass argument as the reference model, `hnl_flat::Machine`.)
///
/// Because that argument, and the one pass per cell in id order, rest on validity, an invalid
/// netlist is refused rather than analysed.
fn cones(net: &FlatNetlist) -> Result<Vec<u64>, String> {
    port_limit(net)?;
    // Sizes first: nothing below may allocate for a netlist that only claims to be huge.
    let input_bits = net
        .inputs
        .iter()
        .try_fold(0u64, |sum, p| sum.checked_add(u64::from(p.width)));
    let total = checked_size(input_bits, net.flops.len(), net.cells.len())?;
    net.validate()
        .map_err(|e| format!("not a valid netlist: {e}"))?;

    let mut set = vec![0u64; total];
    let mut at = 2usize; // ids 0 and 1 are the constants
    for (k, p) in net.inputs.iter().enumerate() {
        for _ in 0..p.width {
            *set.get_mut(at).ok_or("input id out of range")? = 1 << k;
            at += 1;
        }
    }
    let q0 = at; // flop outputs follow the input bits
    let first = q0 + net.flops.len(); // and cell outputs follow those
    cell_cones(net, &mut set, first)?;
    for (k, f) in net.flops.iter().enumerate() {
        let mut m = 0;
        for i in [f.r, f.s].into_iter().flatten() {
            m |= set
                .get(i as usize)
                .copied()
                .ok_or("flop pin out of range")?;
        }
        *set.get_mut(q0 + k).ok_or("flop id out of range")? = m;
    }
    cell_cones(net, &mut set, first)?;
    Ok(set)
}

/// One forward pass over the cells (they are in topological order, HNLF): each cell's mask is the
/// union of its inputs' masks.  Cell `k` drives id `first + k`.
fn cell_cones(net: &FlatNetlist, set: &mut [u64], first: usize) -> Result<(), String> {
    for (k, c) in net.cells.iter().enumerate() {
        let mut m = 0;
        for &i in &c.ins {
            m |= set
                .get(i as usize)
                .copied()
                .ok_or("cell input out of range")?;
        }
        *set.get_mut(first + k).ok_or("cell id out of range")? = m;
    }
    Ok(())
}

/// The index of the input port `name`, as a mask bit.  A port past index 63 has none; the
/// checks refuse such a netlist first ([`port_limit`]), and the shift is checked all the same.
fn input_bit(net: &FlatNetlist, name: &str) -> Option<u64> {
    net.inputs
        .iter()
        .position(|p| p.name == name)
        .and_then(|k| u32::try_from(k).ok())
        .and_then(|k| 1u64.checked_shl(k))
}

/// Check the shape of a `cbus4` slave netlist: see the module documentation.  A slave has the
/// master signals it needs as inputs, an output `rdata`, and any number of pin outputs of its own.
/// Every flip-flop in it is clocked by the input `clk`, and `rdata` does not depend on `clk` as
/// data.
pub fn check_cbus4_slave(net: &FlatNetlist) -> Result<(), String> {
    port_limit(net)?;
    if let Some(p) = net
        .outputs
        .iter()
        .find(|p| CBUS4_MASTER_SIGNALS.contains(&p.name.as_str()))
    {
        return Err(format!(
            "the slave drives `{}`, a master signal: its answer could depend on a strobe it drives",
            p.name
        ));
    }
    let rdata = net
        .outputs
        .iter()
        .find(|p| p.name == "rdata")
        .ok_or("a slave has an output `rdata`")?;
    let need = |name: &str| input_bit(net, name).ok_or_else(|| format!("no input `{name}`"));
    let (exec, opa, strobe) = (need("exec")?, need("opa")?, need("src_strobe")?);
    let cm_rom = input_bit(net, "cm_rom").unwrap_or(0);
    let cm_ram = input_bit(net, "cm_ram").unwrap_or(0);
    if cm_rom | cm_ram == 0 {
        return Err("no command line input".to_string());
    }
    // A slave need not take `wdata` at all (a read-only one); then nothing can reach it.
    let wdata = input_bit(net, "wdata").unwrap_or(0);
    // A slave with no flop need not take `clk` either.
    let clk = input_bit(net, "clk").unwrap_or(0);
    bus_clocked(net)?;
    let set = cones(net)?;
    for (k, &id) in rdata.bits.iter().enumerate() {
        if id < 2 {
            continue; // a constant answers nothing
        }
        let m = *set.get(id as usize).ok_or("rdata id out of range")?;
        if m & clk != 0 {
            return Err(format!("rdata[{k}] depends on the bus clk as data"));
        }
        if m & wdata != 0 {
            return Err(format!(
                "rdata[{k}] depends on wdata in the same clock (through gates, or through a flip-flop's asynchronous reset or set): a read must answer with stored state, not the master's data"
            ));
        }
        if m & exec == 0 || m & opa == 0 || m & (cm_rom | cm_ram) == 0 {
            return Err(format!(
                "rdata[{k}] does not answer combinationally: it must depend on exec, opa and a command line in the same clock"
            ));
        }
        if m & cm_ram != 0 && m & strobe == 0 {
            return Err(format!(
                "rdata[{k}] reads cm_ram and opa but not src_strobe: opa would be decoded during SRC"
            ));
        }
    }
    Ok(())
}

/// Check the master-side rule of ING04 section 5.2 on a master netlist: no `cbus4` output and no `rom_addr` depends
/// combinationally on the input `rdata`, through gates or through a flip-flop's asynchronous
/// reset or set.  Every flip-flop in it is clocked by the input `clk`, and none of those outputs
/// depends on `clk` as data.
pub fn check_cbus4_master(net: &FlatNetlist) -> Result<(), String> {
    port_limit(net)?;
    let rdata = input_bit(net, "rdata").ok_or("a master has an input `rdata`")?;
    let clk = input_bit(net, "clk").unwrap_or(0);
    bus_clocked(net)?;
    let set = cones(net)?;
    for p in &net.outputs {
        if !MASTER_OUTPUTS.contains(&p.name.as_str()) {
            continue;
        }
        for (k, &id) in p.bits.iter().enumerate() {
            let m = *set.get(id as usize).ok_or("output id out of range")?;
            if m & clk != 0 {
                return Err(format!("{}[{k}] depends on the bus clk as data", p.name));
            }
            if m & rdata != 0 {
                return Err(format!(
                    "{}[{k}] depends combinationally on rdata (through gates, or through a flip-flop's asynchronous reset or set): the question feeds on the answer",
                    p.name
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{checked_size, input_bit, wire_name};
    use hnl_flat::{Cell, CellKind, FlatNetlist, Flop, FlopKind, InputPort};

    fn ports(names: &[String]) -> Vec<InputPort> {
        names
            .iter()
            .map(|name| InputPort {
                name: name.clone(),
                width: 1,
            })
            .collect()
    }

    #[test]
    fn a_port_past_index_63_has_no_mask_bit() {
        let names: Vec<String> = (0..66).map(|k| format!("x{k}")).collect();
        let net = FlatNetlist {
            inputs: ports(&names),
            ..FlatNetlist::default()
        };
        assert_eq!(input_bit(&net, "x63"), Some(1 << 63));
        assert_eq!(input_bit(&net, "x64"), None);
        assert_eq!(input_bit(&net, "x65"), None);
    }

    /// Ids here: constants 0 and 1, input 2, flop 3, cell 4; 5 and up name nothing.
    #[test]
    fn a_dangling_id_is_not_called_a_cell() {
        let net = FlatNetlist {
            inputs: ports(&["x".to_string()]),
            flops: vec![Flop {
                kind: FlopKind::Dff,
                d: 1,
                clk: 5,
                r: None,
                s: None,
            }],
            cells: vec![Cell {
                kind: CellKind::And2,
                ins: vec![2, 2],
            }],
            ..FlatNetlist::default()
        };
        assert_eq!(wire_name(&net, 3), "the output of flop 0");
        assert_eq!(wire_name(&net, 4), "the output of cell 0");
        assert_eq!(wire_name(&net, 5), "an id out of range (5)");
        assert_eq!(wire_name(&net, u32::MAX), "an id out of range (4294967295)");
    }

    #[test]
    fn a_name_cannot_close_its_quotation() {
        let net = FlatNetlist {
            inputs: ports(&["a`b\\x60".to_string()]),
            ..FlatNetlist::default()
        };
        assert_eq!(wire_name(&net, 2), r"`a\x60b\\x60[0]`");
    }

    /// The id limit cannot be reached with a netlist small enough to build in a test, so the
    /// arithmetic is tested directly.
    #[test]
    fn the_size_limits_and_their_overflows() {
        assert_eq!(checked_size(Some(1 << 20), 3, 4), Ok((1 << 20) + 9));
        assert_eq!(checked_size(Some(0), 0, (1 << 23) - 2), Ok(1 << 23));
        for bad in [
            checked_size(None, 0, 0),
            checked_size(Some((1 << 20) + 1), 0, 0),
            checked_size(Some(0), 0, (1 << 23) - 1),
            checked_size(Some(0), usize::MAX, usize::MAX),
            checked_size(Some(u64::MAX), 0, 0),
        ] {
            assert_eq!(
                bad,
                Err("netlist too large for the structural check".to_string())
            );
        }
    }
}
