//! # The display select, as a function (part of obligation P5s (c))
//!
//! The display shows lane `h[3:2]` of the four: each colour flop is `AND(shown, active)`, and
//! `shown[b]` is a four-way mux of the lanes' `d[b]` selected by `h[3:2]`. P5s (c) in
//! [`crate::noninterference`] reads the *graph* of that: `shown` reads exactly the four `d[b]` and
//! the counter bits `h[2]`, `h[3]`, and nothing else. A graph cannot say that the select is
//! `h[3:2]` and not `{h[2], h[3]}` (the right bits in the wrong order, which swaps lanes 1 and
//! 2 on the screen), and the first version of this program, which had no claim on the display at
//! all, accepted both that and a select that reads `h[1:0]`.
//!
//! ```text
//!   free (any value):  lane0.d[b] lane1.d[b] lane2.d[b] lane3.d[b]   h[2]  h[3]      6 bits
//!                         |          |          |          |            \  /
//!                         +----------+---mux tree (the chip's own cells)---+
//!                                              |
//!   claim, once per colour bit b:             shown[b]  ==  d[ 2*h[3] + h[2] ][b]
//! ```
//!
//! The cut is taken from the **real chip** ([`display_cut`]), so a select wired to other bits is
//! not a netlist the cut can be made of: the cone of `shown` would reach a counter flop that is
//! neither kept nor freed, and `cutnet::cut` refuses it (the finding is `HW10`). A select in
//! the wrong order *is* cut, and the claim is then SAT with a counterexample (`tests/display.rs`).
//!
//! `active` (the other input of the `AND2`, a function of the counters) is outside the cut: it
//! is the brick's decode (P6c, a brick proof), and P5s (c) checks that it reads no lane.

use crate::blocks::free_port;
use crate::cutnet::{cut, port_index, Cut, CutSpec};
use crate::noninterference::{display_split, Cones, Role, Roles};
use hnl_flat::FlatNetlist;
use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The claim id of colour bit `b`'s display select.
pub fn display_id(b: usize) -> String {
    format!("gate/ingotg1/top/display-b{b}")
}

/// The port name of lane `k`'s `d[b]` in the cut.
fn lane_port(k: usize) -> String {
    format!("lane{k}_d")
}

/// The cut of the chip that holds the display mux of colour bit `bit`.
pub fn display_cut(top: &FlatNetlist, bit: usize) -> Result<Cut, String> {
    let roles = Roles::of(top)?;
    let cones = Cones::of(top)?;
    let k = (0..top.flops.len())
        .find(|&k| roles.of[k] == Role::Colour(bit))
        .ok_or_else(|| format!("no colour flop for bit {bit}"))?;
    let (shown, _) =
        display_split(top, &roles, &cones, k).map_err(|e| format!("colour bit {bit}: {e}"))?;
    let q0 = top.first_flop_id() as u32;
    let mut free = Vec::new();
    for lane in 0..crate::blocks::LANES {
        let j = crate::blocks::symbol_flop(top, &format!("u_lane{lane}_d_0"), bit as u32)?;
        free.push((q0 + j as u32, lane_port(lane)));
    }
    for hb in [2u32, 3] {
        let j = crate::blocks::symbol_flop(top, "u_vga_h_0", hb)?;
        free.push((q0 + j as u32, free_port("vga_h", hb as usize)));
    }
    cut(
        top,
        &CutSpec {
            top: format!("tt_um_ingot_g1_display{bit}"),
            free_nets: free,
            outputs: vec![("shown".into(), vec![shown])],
            ..CutSpec::default()
        },
    )
    .map_err(|e| format!("display cut of colour bit {bit}: {e}"))
}

/// `shown = d[h[3:2]]`: the four lane bits and the two counter bits are one-bit ports.
#[derive(Clone, Debug)]
pub struct DisplaySpec {
    lanes: [usize; 4],
    h2: usize,
    h3: usize,
}

impl DisplaySpec {
    /// Resolve the ports of a display cut.
    pub fn new(net: &FlatNetlist) -> Result<DisplaySpec, String> {
        Ok(DisplaySpec {
            lanes: [
                port_index(net, &lane_port(0))?,
                port_index(net, &lane_port(1))?,
                port_index(net, &lane_port(2))?,
                port_index(net, &lane_port(3))?,
            ],
            h2: port_index(net, &free_port("vga_h", 2))?,
            h3: port_index(net, &free_port("vga_h", 3))?,
        })
    }
}

impl Spec for DisplaySpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        // The select is a 2-bit number `h[3:2]`; each lane is chosen when it equals its index.
        let sel = d.concat(&io.inputs[self.h3], &io.inputs[self.h2]);
        let mut shown = d.constant(1, 0);
        for (k, &p) in self.lanes.iter().enumerate() {
            let want = d.constant(2, k as u128);
            let hit = d.eq(&sel, &want);
            let pick = d.and(&hit, &io.inputs[p]);
            shown = d.or(&shown, &pick);
        }
        SpecOut {
            outputs: vec![shown],
            next: None,
        }
    }
}

/// The native-integer form: plain indexing of an array.
pub fn display_native(spec: &DisplaySpec) -> impl Fn(&NativeIo) -> NativeOut + '_ {
    move |io| {
        let d = [
            io.inputs[spec.lanes[0]] & 1,
            io.inputs[spec.lanes[1]] & 1,
            io.inputs[spec.lanes[2]] & 1,
            io.inputs[spec.lanes[3]] & 1,
        ];
        let sel = ((io.inputs[spec.h3] & 1) << 1) | (io.inputs[spec.h2] & 1);
        NativeOut {
            outputs: vec![d[sel as usize]],
            next: 0,
        }
    }
}
