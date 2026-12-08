//! # The three netlists under check
//!
//! Each block is built by `ingot4-netlist`'s **module** generator (`alu_module`,
//! `decode_module`, `jcn_taken_module`, through the instance form), wrapped in a top module
//! whose ports are exactly the block's ports, and converted to the flat form the engine reads
//! (`hnl_flat::from_netlist`, which flattens the hierarchy). So what is checked is the module
//! the CPU top level instantiates, not a copy.

use hnl_builder::NetlistBuilder;
use hnl_flat::{from_netlist, FlatNetlist};
use ingot4_netlist::{alu_inst, decode_inst, jcn_taken_module};

/// The ALU, the decoder and the JCN condition, as flat netlists.
#[derive(Clone, Debug)]
pub struct Blocks {
    /// `ingot4_alu`: `op[4] a[4] b[4] cy -> result[4] cy_out`.
    pub alu: FlatNetlist,
    /// `ingot4_decoder`: `op[8] phase -> alu_op[4] b_imm .. next_phase`.
    pub decoder: FlatNetlist,
    /// `ingot4_jcn_taken`: `cond[4] acc_zero cy test -> taken`.
    pub jcn: FlatNetlist,
}

fn fail<E: std::fmt::Debug>(what: &str) -> impl FnOnce(E) -> String + '_ {
    move |e| format!("{what}: {e:?}")
}

/// The ALU block as a flat netlist.
pub fn alu_net() -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ingot4_alu_top");
    let op = b.input("op", 4);
    let a = b.input("a", 4);
    let x = b.input("b", 4);
    let cy = b.input_bit("cy");
    let o = alu_inst(&mut b, "u_alu", &op, &a, &x, cy);
    b.output_bus("result", &o.result);
    b.output_sig("cy_out", o.cy_out);
    let nl = b.finish().map_err(fail("alu netlist"))?;
    from_netlist(&nl).map_err(fail("alu conversion"))
}

/// The decoder block as a flat netlist.
pub fn decoder_net() -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ingot4_decoder_top");
    let op = b.input("op", 8);
    let phase = b.input_bit("phase");
    let d = decode_inst(&mut b, "u_dec", &op, phase);
    b.output_bus("alu_op", &d.alu_op);
    for (name, sig) in [
        ("b_imm", d.b_imm),
        ("acc_we", d.acc_we),
        ("cy_we", d.cy_we),
        ("xch_we", d.xch_we),
        ("fim_we", d.fim_we),
        ("push", d.push),
        ("ret", d.ret),
        ("jump", d.jump),
        ("jcn", d.jcn),
        ("halt", d.halt),
        ("next_phase", d.next_phase),
    ] {
        b.output_sig(name, sig);
    }
    let nl = b.finish().map_err(fail("decoder netlist"))?;
    from_netlist(&nl).map_err(fail("decoder conversion"))
}

/// The JCN condition block as a flat netlist.
pub fn jcn_net() -> Result<FlatNetlist, String> {
    let mut b = NetlistBuilder::new("ingot4_jcn_top");
    let cond = b.input("cond", 4);
    let acc_zero = b.input_bit("acc_zero");
    let cy = b.input_bit("cy");
    let test = b.input_bit("test");
    let module = jcn_taken_module(&mut b);
    let o = b.instance(
        "u_jcn",
        &module,
        &[
            ("cond", &cond),
            ("acc_zero", &vec![acc_zero]),
            ("cy", &vec![cy]),
            ("test", &vec![test]),
        ],
    );
    let taken = b.out_sig(&o, "taken");
    b.output_sig("taken", taken);
    let nl = b.finish().map_err(fail("jcn netlist"))?;
    from_netlist(&nl).map_err(fail("jcn conversion"))
}

impl Blocks {
    /// Build all three blocks.
    pub fn build() -> Result<Blocks, String> {
        Ok(Blocks {
            alu: alu_net()?,
            decoder: decoder_net()?,
            jcn: jcn_net()?,
        })
    }
}
