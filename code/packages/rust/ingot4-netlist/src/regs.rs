//! The 16 × 4-bit register file `R0..R15`.
//!
//! ```text
//!   we0,waddr0,wdata0 ─┐                      ┌─ 64 × (MUX2 + DFF_R)
//!                      ├─► 2 write decoders ─►│   (hold / port 0 / port 1)
//!   we1,waddr1,wdata1 ─┘                      └─► 16:1 mux × 4 ─► rdata  ◄─ raddr
//! ```
//!
//! One read port (the opcode's register field) and **two write ports**:
//!
//! * `XCH Rn` writes `ACC` into `Rn` through port 0;
//! * `FIM Pp, D` writes *two* registers in one clock: `R(2p) <- D[7:4]` through
//!   port 0 and `R(2p+1) <- D[3:0]` through port 1.
//!
//! The *caller* chooses which address and data feed each port (an address mux
//! for "opcode field" vs "pair", a data mux for `ACC` vs the second byte); the
//! block itself is just storage.  If both ports hit the same register in the
//! same clock the **higher-numbered port (1) wins** (documented kit behaviour).
//! Reset is asynchronous and clears all 64 flops: the architecture resets the
//! register file on purpose so simulation and silicon agree (PF46 Q5).

use hnl_bricks_mem::RegFileCfg;
use hnl_builder::{Bus, NetlistBuilder, Sig};

/// The register-file shape: 16 registers, 4 bits, 1 read port, 2 write ports.
pub const REGFILE_CFG: RegFileCfg = RegFileCfg {
    regs: 16,
    width: 4,
    read_ports: 1,
    write_ports: 2,
};

/// One write port: `we`, a 4-bit register address and 4-bit data.
#[derive(Clone, Debug)]
pub struct RegWrite {
    /// Write enable.
    pub we: Sig,
    /// Register number, 4 bits.
    pub addr: Bus,
    /// Data, 4 bits.
    pub data: Bus,
}

/// Inline register file.  Returns the 4-bit read data for `raddr`.  Wrong-width
/// buses are reported through the builder's sticky error.
pub fn regfile(
    b: &mut NetlistBuilder,
    clk: Sig,
    rst: Sig,
    w0: &RegWrite,
    w1: &RegWrite,
    raddr: &Bus,
) -> Bus {
    let writes = [
        hnl_bricks_mem::WritePort {
            we: w0.we,
            addr: w0.addr.clone(),
            data: w0.data.clone(),
        },
        hnl_bricks_mem::WritePort {
            we: w1.we,
            addr: w1.addr.clone(),
            data: w1.data.clone(),
        },
    ];
    hnl_bricks_mem::regfile(
        b,
        REGFILE_CFG,
        clk,
        rst,
        &writes,
        std::slice::from_ref(raddr),
    )
    .into_iter()
    .next()
    .unwrap_or_default()
}

/// Defines the register-file module (`regfile_16x4_r1w2`) and returns its
/// name.  Ports: `clk`, `rst`, `we0`, `waddr0[4]`, `wdata0[4]`, `we1`,
/// `waddr1[4]`, `wdata1[4]`, `raddr0[4]`; output `rdata0[4]`.
pub fn regfile_module(b: &mut NetlistBuilder) -> String {
    hnl_bricks_mem::regfile_module(b, REGFILE_CFG)
}

/// Instance form of [`regfile`].
pub fn regfile_inst(
    b: &mut NetlistBuilder,
    inst: &str,
    clk: Sig,
    rst: Sig,
    w0: &RegWrite,
    w1: &RegWrite,
    raddr: &Bus,
) -> Bus {
    let writes = [
        hnl_bricks_mem::WritePort {
            we: w0.we,
            addr: w0.addr.clone(),
            data: w0.data.clone(),
        },
        hnl_bricks_mem::WritePort {
            we: w1.we,
            addr: w1.addr.clone(),
            data: w1.data.clone(),
        },
    ];
    hnl_bricks_mem::regfile_inst(
        b,
        inst,
        REGFILE_CFG,
        clk,
        rst,
        &writes,
        std::slice::from_ref(raddr),
    )
    .into_iter()
    .next()
    .unwrap_or_default()
}
