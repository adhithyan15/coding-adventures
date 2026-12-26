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
//!   `SRC`).  It also refuses `rdata` whose cone reaches `wdata`: a read answers with what the
//!   slave stored, not with what the master is saying in the same clock.
//! * **Nothing the master says depends on the answer.** [`check_cbus4_master`] refuses a `cbus4`
//!   output or `rom_addr` whose combinational cone reaches `rdata` (ING04 section 5.2, the
//!   master-side rule that the question may not feed on the answer).
//!
//! A **combinational cone** is everything that can change an output within one clock: walk back
//! from the output through cells, stopping at inputs, constants and flip-flop outputs.
//!
//! ```text
//!    exec ──┐
//!    opa  ──┼──[ AND/OR ]── rdata        cone of rdata = {exec, opa, cm_ram, src_strobe}
//!    Q ─────┘        (Q is a stored value: the walk stops there)
//! ```
//!
//! These are **structural** checks: a netlist can have the right cone and still be wrong.  The
//! values are the monitor's and the replay's job.

use hnl_flat::FlatNetlist;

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

/// For every bit id of `net`, which input ports (by index) its combinational cone reaches, as a
/// bit mask.  Cells are in topological order (HNLF), so one forward pass is enough.
fn cones(net: &FlatNetlist) -> Result<Vec<u64>, String> {
    if net.inputs.len() > 64 {
        return Err("more than 64 input ports".to_string());
    }
    let total = net
        .first_cell_id()
        .checked_add(net.cells.len() as u64)
        .ok_or("too many ids")?;
    let total = usize::try_from(total).map_err(|_| "too many ids".to_string())?;
    let mut set = vec![0u64; total];
    let mut at = 2usize; // ids 0 and 1 are the constants
    for (k, p) in net.inputs.iter().enumerate() {
        for _ in 0..p.width {
            *set.get_mut(at).ok_or("input id out of range")? = 1 << k;
            at += 1;
        }
    }
    let first = usize::try_from(net.first_cell_id()).map_err(|_| "id out of range".to_string())?;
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
    Ok(set)
}

/// The index of the input port `name`, as a mask bit.
fn input_bit(net: &FlatNetlist, name: &str) -> Option<u64> {
    net.inputs
        .iter()
        .position(|p| p.name == name)
        .map(|k| 1u64 << k)
}

/// Check the shape of a `cbus4` slave netlist: see the module documentation.  A slave has the
/// master signals it needs as inputs, an output `rdata`, and any number of pin outputs of its own.
pub fn check_cbus4_slave(net: &FlatNetlist) -> Result<(), String> {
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
    let set = cones(net)?;
    for (k, &id) in rdata.bits.iter().enumerate() {
        if id < 2 {
            continue; // a constant answers nothing
        }
        let m = *set.get(id as usize).ok_or("rdata id out of range")?;
        if m & wdata != 0 {
            return Err(format!(
                "rdata[{k}] depends on wdata in the same clock: a read must answer with stored state, not the master's data"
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
/// combinationally on the input `rdata`.
pub fn check_cbus4_master(net: &FlatNetlist) -> Result<(), String> {
    let rdata = input_bit(net, "rdata").ok_or("a master has an input `rdata`")?;
    let set = cones(net)?;
    for p in &net.outputs {
        if !MASTER_OUTPUTS.contains(&p.name.as_str()) {
            continue;
        }
        for (k, &id) in p.bits.iter().enumerate() {
            if set
                .get(id as usize)
                .copied()
                .ok_or("output id out of range")?
                & rdata
                != 0
            {
                return Err(format!(
                    "{}[{k}] depends combinationally on rdata: the question feeds on the answer",
                    p.name
                ));
            }
        }
    }
    Ok(())
}
