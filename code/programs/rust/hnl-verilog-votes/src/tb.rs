//! # The testbench (spec section 11, item 5)
//!
//! One generated Verilog testbench per design, run by Icarus (event
//! simulation) and, for the time-zero designs, by Verilator.  It instantiates
//! the **writer's module**, applies the trace event by event, and compares its
//! outputs with what the reference (`hnl_flat::Machine`) predicted.  (The gold
//! model is a *cycle* model: it has no memory of an asynchronous pulse that
//! starts and ends between two clock edges, which the event reference has, so
//! it is not driven here; it is voted on by Yosys.)
//!
//! ```text
//!   in0[3] = 1'b1;  #1;  check(<expected bits>, step);     // a Set event
//!   in0[2] = 1'b1;  #1;  check(...);  in0[2] = 1'b0;  #1;  // a Clock event
//! ```
//!
//! A counter `dut_mismatches` and a `SUMMARY` line the script reads.  Comparison uses `!==`, so an `x` where a
//! 0 or 1 is expected is a mismatch (a flop nobody initialised cannot pass).
//!
//! ## Initial state
//!
//! The writer emits no power-up value, so by default the testbench **pokes
//! every flop register to 0** (`dut.\q#0 = 1'b0;`), the `Machine` convention,
//! exactly as the slice-1 evaluator did.  The time-zero designs (spec 2.3) are
//! run **without** the poke: there the point is what the simulator does on its
//! own, and the testbench prints the outputs before the first clock with
//! `OBS` lines instead of comparing them.

use hnl_flat::FlatNetlist;

use crate::gold::{esc, flop_name};
use crate::trace::{clock_site, Event, Step};

/// Options of one testbench.
#[derive(Clone, Copy, Debug)]
pub struct TbOptions {
    /// Poke every flop register to 0 at time zero.
    pub poke: bool,
}

/// How many comparisons the testbench makes (the script checks the count in
/// the `SUMMARY` line, so a testbench that silently compared nothing fails).
pub fn check_count(steps: &[Step]) -> usize {
    steps.iter().filter(|s| s.expect.is_some()).count()
}

fn bits_literal(bits: &[bool]) -> String {
    let s: String = bits
        .iter()
        .rev()
        .map(|&b| if b { '1' } else { '0' })
        .collect();
    format!("{}'b{s}", bits.len())
}

/// The testbench text.
pub fn testbench(net: &FlatNetlist, steps: &[Step], opts: TbOptions) -> String {
    let ob = net.output_bits() as usize;
    let mut v = String::new();
    v.push_str("// generated testbench: DUT (the writer's module)\n");
    v.push_str("// driven event by event, compared with hnl_flat::Machine\n");
    v.push_str("module tb;\n");
    for (p, port) in net.inputs.iter().enumerate() {
        let w = port.width as usize;
        v.push_str(&format!(
            "  reg [{}:0] in{p} = {w}'b{};\n",
            w - 1,
            "0".repeat(w)
        ));
    }
    for (p, port) in net.outputs.iter().enumerate() {
        let w = port.bits.len();
        v.push_str(&format!("  wire [{}:0] dout{p};\n", w - 1));
    }
    let cat = |prefix: &str| -> String {
        let parts: Vec<String> = (0..net.outputs.len())
            .rev()
            .map(|p| format!("{prefix}{p}"))
            .collect();
        parts.join(", ")
    };
    v.push_str(&format!(
        "  wire [{}:0] dbits = {{{}}};\n",
        ob - 1,
        cat("dout")
    ));
    // instances: named connections with escaped names
    for (inst, module, prefix) in [("dut", esc(&net.top), "dout")] {
        v.push_str(&format!("  {module}{inst} (\n"));
        let mut conns: Vec<String> = Vec::new();
        for (p, port) in net.inputs.iter().enumerate() {
            conns.push(format!("    .{}(in{p})", esc(&port.name)));
        }
        for (p, port) in net.outputs.iter().enumerate() {
            conns.push(format!("    .{}({prefix}{p})", esc(&port.name)));
        }
        v.push_str(&conns.join(",\n"));
        v.push_str("\n  );\n");
    }
    v.push_str("  integer checks = 0;\n  integer dut_mismatches = 0;\n \n");
    v.push_str(&format!(
        "  task check;\n    input [{}:0] expected;\n    input integer step;\n    begin\n      checks = checks + 1;\n      if (dbits !== expected) begin\n        dut_mismatches = dut_mismatches + 1;\n        $display(\"MISMATCH dut step=%0d got=%b expected=%b\", step, dbits, expected);\n      end\n    end\n  endtask\n",
        ob - 1
    ));
    v.push_str("  initial begin\n");
    if opts.poke {
        for k in 0..net.flops.len() {
            v.push_str(&format!("    dut.{}= 1'b0;\n", flop_name(net, k)));
        }
    }
    // Let time zero settle: pokes land, continuous assignments evaluate.
    v.push_str("    #1;\n");
    let clk = clock_site(net);
    for (i, st) in steps.iter().enumerate() {
        match st.event {
            Event::Set { port, bit, value } => {
                v.push_str(&format!(
                    "    in{port}[{bit}] = 1'b{}; #1;\n",
                    u8::from(value)
                ));
            }
            Event::Clock => {
                let (p, b) = clk.expect("a Clock event needs a design with a clock");
                v.push_str(&format!("    in{p}[{b}] = 1'b1; #1;\n"));
            }
            Event::Observe => {
                v.push_str(&format!("    $display(\"OBS step={i} dut=%b\", dbits);\n"));
            }
        }
        if let Some(e) = &st.expect {
            v.push_str(&format!("    check({}, {i});\n", bits_literal(e)));
        }
        if st.event == Event::Clock {
            let (p, b) = clk.expect("a Clock event needs a design with a clock");
            v.push_str(&format!("    in{p}[{b}] = 1'b0; #1;\n"));
        }
    }
    v.push_str(
        "    $display(\"SUMMARY checks=%0d dut_mismatches=%0d\", checks, dut_mismatches);\n",
    );
    v.push_str("    $finish;\n  end\nendmodule\n");
    v
}

/// The Verilator time-zero testbench (no delays, so no `--timing`): instantiate
/// the design with every input 0, finish at time zero, and print the outputs
/// from a `final` block.  Nothing is clocked, so any difference between a run
/// with and without `--x-initial-edge` is the initial `x`-to-0 / `x`-to-1 edge
/// of the tied-off pins (spec 2.3) and nothing else.
///
/// (Verilator 5.020 aborts with "Missed a time slot" when `--x-initial-edge`
/// is combined with `--timing`, even on a six-line example, so the timed
/// testbench cannot be used for this run.)
pub fn xedge_testbench(net: &FlatNetlist) -> String {
    let ob = net.output_bits() as usize;
    let mut v = String::new();
    v.push_str("// generated time-zero testbench for Verilator (no delays, no clock)\n");
    v.push_str("module tb;\n");
    for (p, port) in net.inputs.iter().enumerate() {
        let w = port.width as usize;
        v.push_str(&format!(
            "  reg [{}:0] in{p} = {w}'b{};\n",
            w - 1,
            "0".repeat(w)
        ));
    }
    for (p, port) in net.outputs.iter().enumerate() {
        v.push_str(&format!("  wire [{}:0] dout{p};\n", port.bits.len() - 1));
    }
    let parts: Vec<String> = (0..net.outputs.len())
        .rev()
        .map(|p| format!("dout{p}"))
        .collect();
    v.push_str(&format!(
        "  wire [{}:0] dbits = {{{}}};\n",
        ob - 1,
        parts.join(", ")
    ));
    v.push_str(&format!("  {}dut (\n", esc(&net.top)));
    let mut conns: Vec<String> = Vec::new();
    for (p, port) in net.inputs.iter().enumerate() {
        conns.push(format!("    .{}(in{p})", esc(&port.name)));
    }
    for (p, port) in net.outputs.iter().enumerate() {
        conns.push(format!("    .{}(dout{p})", esc(&port.name)));
    }
    v.push_str(&conns.join(",\n"));
    v.push_str("\n  );\n  initial $finish;\n");
    v.push_str("  final $display(\"XEDGE final=%b\", dbits);\nendmodule\n");
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::build;
    use hnl_flat::{read, Limits};

    fn dff_r() -> FlatNetlist {
        read(
            b"hnlf 1 t 3 3 1 1 1 0 0\ni clk 1\ni rst 1\ni d 1\no q 1 5\nf DFF_R 4 2 3\nend\n",
            &Limits::default(),
        )
        .unwrap()
    }

    #[test]
    fn text_has_the_expected_pieces() {
        let n = dff_r();
        let steps = build(
            &n,
            &[
                Event::Clock,
                Event::Set {
                    port: 2,
                    bit: 0,
                    value: true,
                },
                Event::Observe,
            ],
        )
        .unwrap();
        let t = testbench(&n, &steps, TbOptions { poke: true });
        assert!(t.contains("\\t dut ("), "{t}");
        assert!(t.contains(".\\clk (in0)"), "{t}");
        assert!(t.contains("dut.\\#5 = 1'b0;"), "{t}");
        assert!(t.contains("in0[0] = 1'b1; #1;"), "{t}");
        assert!(t.contains("in2[0] = 1'b1; #1;"), "{t}");
        assert!(t.contains("$display(\"OBS step=2"), "{t}");
        assert_eq!(check_count(&steps), 2);
        assert_eq!(t.matches("check(1'b").count(), 2);
        let nopoke = testbench(&n, &steps, TbOptions { poke: false });
        assert!(!nopoke.contains("dut.\\#5"));
    }

    #[test]
    fn the_time_zero_testbench_has_no_delay_and_a_final_block() {
        let t = xedge_testbench(&dff_r());
        assert!(
            t.contains("initial $finish;") && t.contains("final $display"),
            "{t}"
        );
        assert!(!t.contains('#'), "no delays: {t}");
        assert!(t.contains(".\\clk (in0)"), "{t}");
    }

    #[test]
    fn literals_are_msb_first() {
        assert_eq!(bits_literal(&[true, false, false]), "3'b001");
    }
}
