//! # The lane specifications on a cut of the real chip (obligations P3 and P4, as receipt rows)
//!
//! [`crate::pipe_spec::LaneStepSpec`] and [`crate::mask_spec::MaskSpec`] are written for the
//! ports of a small harness: `rom_data`, the slot number `t`, the three counters' decodes
//! `x y f`, the lane number and `rst`. The chip has none of those ports. It has `ui_in`,
//! `rst_n`, and (inside) the brick's counters `h`, `v` and the frame counter `f`; the lane's
//! `x`, `y`, `start` and `dload` are *computed from them* by the chip's own glue. This wrapper
//! says how the two meet, and so what the receipt row claims of the real wiring:
//!
//! ```text
//!   chip cut (blocks::lane_cut)                    harness ports of the inner specification
//!   ----------------------------------------       ---------------------------------------
//!   ui_in[8]                                  -->  rom_data
//!   h[3:0]                                    -->  t                 (the slot of the group)
//!   h[9:0], v[9:0]  --LeadDecodeSpec-->       -->  x = x_k, y        (lane k's X; Y)
//!   lead_f[8]                                 -->  f
//!   the constant k                            -->  lane_id
//!   NOT rst_n                                 -->  rst
//! ```
//!
//! `x`, `y` are the outputs of the decode function that the P6b claim `gate/ingotg1/lead/decode`
//! checks against `ig1_lead`; here the same function is checked against what the **real chip's
//! lane receives**. A chip whose instance wiring gave lane `k` the `x` of another lane, or `mset`
//! where it means `mnot`, or `lane_id = k + 1`, is therefore not equal to this specification, and
//! the miter is SAT (`tests/wiring.rs` plants each of those faults in a rebuild of `build_top`).
//!
//! The wrapper adds no behaviour: it fills the inner specification's inputs and calls it, so the
//! P3 statement (`lane_step`) and the P4 statement (mask rules M1 to M4) are the ones of
//! [`crate::pipe_spec`] and [`crate::mask_spec`], word for word.

use crate::cutnet::port_index;
use crate::lead_spec::LeadDecodeSpec;
use crate::pipe_spec::port;
use hnl_flat::FlatNetlist;
use hw_proof::{BvDomain, Spec, SpecIo, SpecOut};

/// An inner lane specification, run on the ports of a lane cut of the chip for lane `k`.
#[derive(Clone, Debug)]
pub struct LaneOnTop<S> {
    inner: S,
    k: u128,
    rom: usize,
    rst_n: usize,
    clk: usize,
    h: Vec<usize>,
    v: Vec<usize>,
    f: Vec<usize>,
}

impl<S> LaneOnTop<S> {
    /// Resolve the ports of lane `k`'s cut (`net`, from [`crate::blocks::lane_cut`]).
    pub fn new(inner: S, k: usize, net: &FlatNetlist) -> Result<LaneOnTop<S>, String> {
        let bits = |name: &str, n: usize| -> Result<Vec<usize>, String> {
            (0..n)
                .map(|b| port_index(net, &crate::blocks::free_port(name, b)))
                .collect()
        };
        Ok(LaneOnTop {
            inner,
            k: k as u128,
            rom: port_index(net, "ui_in")?,
            rst_n: port_index(net, "rst_n")?,
            clk: port_index(net, "clk")?,
            h: bits("vga_h", 10)?,
            v: bits("vga_v", 10)?,
            f: bits("lead_f", 8)?,
        })
    }
}

/// The one-bit ports `idx` (LSB first) as one value.
fn join<D: BvDomain>(d: &mut D, inputs: &[D::V], idx: &[usize]) -> D::V {
    let mut out = inputs[idx[0]].clone();
    for &i in &idx[1..] {
        out = d.concat(&inputs[i], &out);
    }
    out
}

impl<S: Spec> Spec for LaneOnTop<S> {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let h = join(d, &io.inputs, &self.h);
        let v = join(d, &io.inputs, &self.v);
        let f = join(d, &io.inputs, &self.f);
        let t = d.slice(&h, 3, 0);
        // Outputs, in order: nstart start dload x0 x1 x2 x3 y tick_raw.
        let dec = LeadDecodeSpec.eval(
            d,
            &SpecIo {
                inputs: vec![h, v],
                state: io.state.clone(),
            },
        );
        let rst = d.not(&io.inputs[self.rst_n]);
        let mut inputs = vec![io.inputs[self.rom].clone(); 8];
        inputs[port::ROM] = io.inputs[self.rom].clone();
        inputs[port::T] = t;
        inputs[port::X] = dec.outputs[3 + self.k as usize].clone();
        inputs[port::Y] = dec.outputs[7].clone();
        inputs[port::F] = f;
        inputs[port::LANE_ID] = d.constant(crate::blocks::WIDTH, self.k);
        inputs[port::CLK] = io.inputs[self.clk].clone();
        inputs[port::RST] = rst;
        self.inner.eval(
            d,
            &SpecIo {
                inputs,
                state: io.state.clone(),
            },
        )
    }
}
