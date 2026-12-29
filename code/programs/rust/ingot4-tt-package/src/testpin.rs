//! # The `TEST` pin programs (`uio_in[7]` -> the core's `test`)
//!
//! The golden corpus never raises `TEST`: the two 4004 oracles tie it low, so
//! no golden program can tell a wired `test` pin from a stuck one.  This module
//! adds one small directed program that `JCN` with condition bit 0 (`TEST`)
//! sends to two different places, and runs it twice:
//!
//! | name | `uio_in` | `TEST` | meaning |
//! |---|---|---|---|
//! | `T1a` | `80` | 1 | only bit 7 set |
//! | `T1b` | `7F` | 0 | every bit *but* bit 7 set: proves only bit 7 matters |
//!
//! ```text
//!   0: 11 06      JCN 1, 6      condition bit 0 = TEST; target 6
//!   2: D1         LDM 1         not taken: R2 <- 1 (through XCH), ACC <- 5
//!   3: B2         XCH R2
//!   4: D5         LDM 5
//!   5: 01         HLT
//!   6: D2         LDM 2         taken:     R2 <- 2, ACC <- 6
//!   7: B2         XCH R2
//!   8: D6         LDM 6
//!   9: 01         HLT
//! ```
//!
//! ## Where the expectation comes from
//!
//! Not from the golden corpus (it has none for `TEST`).  It comes from the
//! **`ingot4-isa` model** (`IsaOracle`, which models the `TEST` pin), and every
//! run is cross-checked here against the **Ingot-4 netlist on the `hnl-flat`
//! simulator** (`TopCpu`); `gen` fails if the two disagree, or if the two
//! variants end in the same state.  The `.exp` files say so.  The 4004 oracles
//! are not involved.

use cpu_lockstep::Oracle;
use ingot4_isa::IsaOracle;
use ingot4_netlist::{RunEnd, TopCpu};

use crate::corpus::Program;

/// The program image.
pub const IMAGE: [u8; 10] = [0x11, 0x06, 0xD1, 0xB2, 0xD5, 0x01, 0xD2, 0xB2, 0xD6, 0x01];

/// Where the expectation comes from, for the `.exp` comment and the docs.
pub const SOURCE: &str = "ingot4-isa model (IsaOracle with the TEST pin driven), cross-checked on the Ingot-4 netlist in the hnl-flat simulator (TopCpu); the 4004 oracles tie TEST low and are not involved";

/// Run [`IMAGE`] with `TEST = test` on the model, and cross-check the netlist.
fn run(name: &str, test: bool, uio_in: u8) -> Result<Program, String> {
    let mut m = IsaOracle::new(8).map_err(|e| format!("{e}"))?;
    m.reset();
    m.load(&IMAGE).map_err(|e| format!("{e}"))?;
    m.set_test(test);
    let mut steps = 0u64;
    while !m.state().map_err(|e| format!("{e}"))?.halted {
        if steps >= 64 {
            return Err(format!("{name}: the model did not halt"));
        }
        m.step().map_err(|e| format!("{e}"))?;
        steps += 1;
    }
    let s = m.state().map_err(|e| format!("{e}"))?;

    let mut cpu = TopCpu::build(8).map_err(|e| format!("{e:?}"))?;
    cpu.reset().map_err(|e| format!("{e:?}"))?;
    cpu.set_test(test).map_err(|e| format!("{e:?}"))?;
    let end = cpu.run(&IMAGE, 64).map_err(|e| format!("{e:?}"))?.end;
    let n = cpu.state();
    if end != RunEnd::Halted
        || n.acc != s.acc
        || n.carry != s.carry
        || n.regs != s.regs
        || n.pc != s.pc
    {
        return Err(format!(
            "{name}: the model and the netlist simulator disagree"
        ));
    }
    Ok(Program {
        name: name.to_string(),
        image: IMAGE.to_vec(),
        steps,
        regs: s.regs,
        acc: s.acc,
        carry: u8::from(s.carry),
        pc: (s.pc & 0xFF) as u8,
        uio_in,
        source: SOURCE.to_string(),
    })
}

/// `T1a` (`TEST` = 1, `uio_in` = `80`) and `T1b` (`TEST` = 0, `uio_in` = `7F`).
pub fn programs() -> Result<Vec<Program>, String> {
    let a = run("T1a", true, 0x80)?;
    let b = run("T1b", false, 0x7F)?;
    if a.regs == b.regs && a.acc == b.acc && a.pc == b.pc {
        return Err("T1a and T1b end in the same state: the program does not test TEST".into());
    }
    Ok(vec![a, b])
}
