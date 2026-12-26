//! # The netlists under check
//!
//! Each block is built by `ingot4-netlist`'s **module** generator (`alu_module`,
//! `decode_module`, `jcn_taken_module`, `pc_module`, `acc_cy_module`, `return_stack_module`,
//! `regfile_module`; the scaled register file is `hnl-builder`'s `regfile_module` at another
//! `RegFileCfg`), that module is made the top of the netlist, and the netlist is converted to the flat form the engine reads (`hnl_flat::from_netlist`). So what
//! is checked is the module the CPU top level instantiates, with its own ports, and the receipt
//! names it (`module ingot4_alu`).

use gate_netlist_format::Netlist;
use hnl_bricks_mem::{regfile_module as regfile_module_cfg, RegFileCfg};
use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use ingot4_netlist::{
    acc_cy_module, alu_module, decode_module, jcn_taken_module, pc_module, regfile_module,
    return_stack_module,
};

/// The ALU, the decoder, the JCN condition, the program counter (W = 8 and 12) and the
/// accumulator + carry, as flat netlists.
#[derive(Clone, Debug)]
pub struct Blocks {
    /// `ingot4_alu`: `op[4] a[4] b[4] cy -> result[4] cy_out`.
    pub alu: FlatNetlist,
    /// `ingot4_decoder`: `op[8] phase -> alu_op[4] b_imm .. next_phase`.
    pub decoder: FlatNetlist,
    /// `ingot4_jcn_taken`: `cond[4] acc_zero cy test -> taken`.
    pub jcn: FlatNetlist,
    /// `ingot4_pc_w8`: `load_val[8] load en clk rst -> q[8] next[8]`.
    pub pc8: FlatNetlist,
    /// `ingot4_pc_w12`: the same at the architectural width.
    pub pc12: FlatNetlist,
    /// `ingot4_acc_cy`: `d[4] acc_we cy_d cy_we clk rst -> acc[4] cy`.
    pub acc: FlatNetlist,
    /// `stack_d3_w8`: the return stack at the Tiny Tapeout width.
    pub stack8: FlatNetlist,
    /// `stack_d3_w12`: the return stack at the architectural width.
    pub stack12: FlatNetlist,
    /// `stack_d3_w3`: the same generator at a scaled width, so it can be enumerated.
    pub stack3: FlatNetlist,
    /// `regfile_16x4_r1w2`: the real register file.
    pub regs: FlatNetlist,
    /// `regfile_4x1_r1w2`: the same generator at a scaled size, so it can be enumerated.
    pub regs4x1: FlatNetlist,
}

fn fail<E: std::fmt::Debug>(what: &str) -> impl FnOnce(E) -> String + '_ {
    move |e| format!("{what}: {e:?}")
}

/// Define a block's module with `define` and make **that module the top** of the hierarchical
/// netlist, so the flat netlist has exactly the module's own ports (no wrapper that lists them
/// again, which a new port could silently drift from) and the receipt's `module` field is the
/// module's name.  This is the **hierarchical source** of the block: [`module_as_top`] converts
/// it, and `check-flatten` (`flatcheck.rs`) holds the conversion against it.
fn module_netlist(
    what: &str,
    define: impl FnOnce(&mut NetlistBuilder) -> String,
) -> Result<Netlist, String> {
    let mut b = NetlistBuilder::new("ingot4_unused_root");
    let name = define(&mut b);
    let mut nl = b.finish().map_err(fail(what))?;
    nl.top = name;
    Ok(nl)
}

/// [`module_netlist`], converted to the flat form the engine reads.
fn module_as_top(
    what: &str,
    define: impl FnOnce(&mut NetlistBuilder) -> String,
) -> Result<FlatNetlist, String> {
    from_netlist(&module_netlist(what, define)?).map_err(fail(what))
}

/// The ALU module as a flat netlist.
pub fn alu_net() -> Result<FlatNetlist, String> {
    module_as_top("alu netlist", alu_module)
}

/// The decoder module as a flat netlist.
pub fn decoder_net() -> Result<FlatNetlist, String> {
    module_as_top("decoder netlist", decode_module)
}

/// The JCN condition module as a flat netlist.
pub fn jcn_net() -> Result<FlatNetlist, String> {
    module_as_top("jcn netlist", jcn_taken_module)
}

/// The program counter module at width `w` as a flat netlist.
pub fn pc_net(w: usize) -> Result<FlatNetlist, String> {
    module_as_top("pc netlist", |b| pc_module(b, w))
}

/// The accumulator and carry module as a flat netlist.
pub fn acc_net() -> Result<FlatNetlist, String> {
    module_as_top("acc netlist", acc_cy_module)
}

/// The return stack module (3 deep) at entry width `w` as a flat netlist.
pub fn stack_net(w: usize) -> Result<FlatNetlist, String> {
    module_as_top("stack netlist", |b| return_stack_module(b, w))
}

/// The register-file module (16 x 4, one read port, two write ports) as a flat netlist.
pub fn regs_net() -> Result<FlatNetlist, String> {
    module_as_top("regfile netlist", regfile_module)
}

/// The register-file configuration of the scaled sibling: 4 registers of 1 bit.
fn scaled_regs(b: &mut NetlistBuilder) -> String {
    regfile_module_cfg(
        b,
        RegFileCfg {
            regs: 4,
            width: 1,
            read_ports: 1,
            write_ports: 2,
        },
    )
}

/// The same register-file generator at 4 registers of 1 bit (`regfile_4x1_r1w2`).
pub fn regs_scaled_net() -> Result<FlatNetlist, String> {
    module_as_top("scaled regfile netlist", scaled_regs)
}

/// The hierarchical source of every block of [`Blocks`], each with the field name it has there.
/// The flat netlists of [`Blocks::build`] are `from_netlist` of exactly these (same generator,
/// same arguments), which `check-flatten` verifies rather than assumes.
pub fn sources() -> Result<Vec<(&'static str, Netlist)>, String> {
    Ok(vec![
        ("alu", module_netlist("alu netlist", alu_module)?),
        ("decoder", module_netlist("decoder netlist", decode_module)?),
        ("jcn", module_netlist("jcn netlist", jcn_taken_module)?),
        ("pc8", module_netlist("pc netlist", |b| pc_module(b, 8))?),
        ("pc12", module_netlist("pc netlist", |b| pc_module(b, 12))?),
        ("acc", module_netlist("acc netlist", acc_cy_module)?),
        (
            "stack8",
            module_netlist("stack netlist", |b| return_stack_module(b, 8))?,
        ),
        (
            "stack12",
            module_netlist("stack netlist", |b| return_stack_module(b, 12))?,
        ),
        (
            "stack3",
            module_netlist("stack netlist", |b| return_stack_module(b, 3))?,
        ),
        ("regs", module_netlist("regfile netlist", regfile_module)?),
        (
            "regs4x1",
            module_netlist("scaled regfile netlist", scaled_regs)?,
        ),
    ])
}

impl Blocks {
    /// The eleven flat netlists in field order, with the field names [`sources`] uses.
    pub fn named(&self) -> [(&'static str, &FlatNetlist); 11] {
        [
            ("alu", &self.alu),
            ("decoder", &self.decoder),
            ("jcn", &self.jcn),
            ("pc8", &self.pc8),
            ("pc12", &self.pc12),
            ("acc", &self.acc),
            ("stack8", &self.stack8),
            ("stack12", &self.stack12),
            ("stack3", &self.stack3),
            ("regs", &self.regs),
            ("regs4x1", &self.regs4x1),
        ]
    }

    /// Build all eleven netlists.
    pub fn build() -> Result<Blocks, String> {
        Ok(Blocks {
            alu: alu_net()?,
            decoder: decoder_net()?,
            jcn: jcn_net()?,
            pc8: pc_net(8)?,
            pc12: pc_net(12)?,
            acc: acc_net()?,
            stack8: stack_net(8)?,
            stack12: stack_net(12)?,
            stack3: stack_net(3)?,
            regs: regs_net()?,
            regs4x1: regs_scaled_net()?,
        })
    }
}
