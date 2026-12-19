//! # F12 — the stack is a rotating shift register, not a ring
//!
//! **Spec text pinned** (ING07 section 3.4, F12): "`stack[0]` is the PC; `CAL` shifts every entry
//! deeper and loses `stack[7]`; `RET` shifts up and **writes `0` into `stack[7]`**; `stack_depth`
//! saturates at 7 and stops at 0, but the shifts happen regardless. ... They [the oracles and the
//! kit `stack` brick] agree on return addresses up to 7 deep and differ on overflow history and
//! on underflow. Both oracles expose all eight words in `Intel8008State`."
//!
//! **Bytes and state.**  Nine nested calls and then eight returns (the eighth at depth 0), laid out as a
//! chain:
//!
//! ```text
//! 0x00, 0x10, 0x20 ... 0x80 :  CAL (this + 0x10)     call k sits at (k-1)*0x10, returns to +3
//! 0x90                       :  RET (0x3F)
//! 0x83 0x73 ... 0x23        :  RET (0x3F)            the return addresses of calls 9 down to 3
//! ```
//!
//! Return addresses are `0x03 0x13 0x23 ... 0x83` for calls 1..9.  The CALs shift `stack` down,
//! so after call `k` the live words are `[target_k, r_k, r_{k-1}, ...]` and the oldest fall off
//! the end: after nine calls `r1` and `r2` are **lost**, `depth = 7`.  Each `RET` shifts up and
//! puts `0` in word 7.  After seven returns `depth = 0` with `PC = r3 = 0x23`; the eighth `RET`
//! executes at depth 0 and *still* shifts (PC becomes the old `stack[1]`, which is `0`).
//!
//! **What each oracle does.**  Identical on every word after every step; each test runs on both.
//! The expected words are written by an independent model, `Rot`, restated in this file, and a
//! few are also pinned as hand-written literals.

use ingot8_oracle_ledger::{boot, for_each_oracle, step_n, Oracle};

/// The rotating register restated from the finding (not copied from either oracle).
struct Rot {
    stack: [u16; 8],
    depth: usize,
}

impl Rot {
    fn new() -> Self {
        Rot {
            stack: [0; 8],
            depth: 0,
        }
    }
    /// `stack[0]` is the PC; a CAL has already advanced it past the instruction.
    fn call(&mut self, pc_after: u16, target: u16) {
        self.stack[0] = pc_after;
        for i in (1..8).rev() {
            self.stack[i] = self.stack[i - 1];
        }
        self.stack[0] = target;
        self.depth = (self.depth + 1).min(7);
    }
    fn ret(&mut self) {
        for i in 0..7 {
            self.stack[i] = self.stack[i + 1];
        }
        self.stack[7] = 0;
        self.depth = self.depth.saturating_sub(1);
    }
}

fn program(o: &mut dyn Oracle) {
    boot(o, &[]);
    for k in 0..9u16 {
        let at = k * 0x10;
        let target = at + 0x10;
        o.load_program(&[0x7E, target as u8, (target >> 8) as u8], at as usize)
            .unwrap();
    }
    o.load_program(&[0x3F], 0x90).unwrap();
    for k in 3..=9u16 {
        o.load_program(&[0x3F], ((k - 1) * 0x10 + 3) as usize)
            .unwrap();
    }
}

fn assert_matches(o: &dyn Oracle, m: &Rot, what: &str) {
    let s = o.snapshot();
    assert_eq!(s.stack, m.stack, "{}: {what}: stack words", o.label());
    assert_eq!(s.stack_depth, m.depth, "{}: {what}: depth", o.label());
}

/// OBSERVED: nine calls: the stack words shift down, the two oldest return addresses are lost
/// and the depth saturates at 7.  Pinned literally after call 9.
#[test]
fn observed_f12_cal_shifts_every_entry_deeper_and_loses_stack_7() {
    for_each_oracle(|o| {
        program(o);
        let mut m = Rot::new();
        for k in 0..9u16 {
            step_n(o, 1);
            m.call(k * 0x10 + 3, (k + 1) * 0x10);
            assert_matches(o, &m, &format!("after call {}", k + 1));
        }
        assert_eq!(
            o.snapshot().stack,
            [0x90, 0x83, 0x73, 0x63, 0x53, 0x43, 0x33, 0x23],
            "{}: r1 = 0x03 and r2 = 0x13 are lost",
            o.label()
        );
        assert_eq!(o.snapshot().stack_depth, 7, "{}", o.label());
    });
}

/// OBSERVED: returns shift up and write 0 into word 7, depth stops at 0, and the eighth return
/// (at depth 0) still shifts.  Pinned literally at three points, and word by word against the
/// model after every step.
#[test]
fn observed_f12_ret_shifts_up_writes_zero_into_stack_7_and_underflow_still_shifts() {
    for_each_oracle(|o| {
        program(o);
        let mut m = Rot::new();
        for k in 0..9u16 {
            step_n(o, 1);
            m.call(k * 0x10 + 3, (k + 1) * 0x10);
        }
        // Return 1: RET at 0x90 -> 0x83; word 7 becomes 0.
        step_n(o, 1);
        m.ret();
        assert_matches(o, &m, "after return 1");
        assert_eq!(
            o.snapshot().stack,
            [0x83, 0x73, 0x63, 0x53, 0x43, 0x33, 0x23, 0x00],
            "{}",
            o.label()
        );
        assert_eq!(o.snapshot().stack_depth, 6, "{}", o.label());

        // Returns 2 to 7.
        for r in 2..=7 {
            step_n(o, 1);
            m.ret();
            assert_matches(o, &m, &format!("after return {r}"));
        }
        assert_eq!(
            o.snapshot().stack,
            [0x23, 0, 0, 0, 0, 0, 0, 0],
            "{}",
            o.label()
        );
        assert_eq!(o.snapshot().stack_depth, 0, "{}", o.label());

        // Return 8: the RET at 0x23 runs at depth 0.  Depth stays 0 but the shift happened, so
        // the PC is the old stack[1], which is 0.
        step_n(o, 1);
        m.ret();
        assert_matches(o, &m, "after the underflowing return 8");
        assert_eq!(o.snapshot().stack, [0; 8], "{}", o.label());
        assert_eq!(o.snapshot().stack_depth, 0, "{}", o.label());
        assert_eq!(
            o.pc(),
            0,
            "{}: underflow lands at the stale stack[1] = 0",
            o.label()
        );
    });
}

/// OBSERVED: up to 7 deep a call/return pair is a plain stack.  Seven nested calls fill the stack
/// with nothing lost; seven `RET`s then land on the seven return addresses in LIFO order
/// (`0x63 0x53 0x43 0x33 0x23 0x13 0x03`) and leave depth 0.  (The part the kit's pointer-ring
/// brick also gets right.)
#[test]
fn observed_f12_seven_deep_calls_then_seven_returns_in_lifo_order() {
    for_each_oracle(|o| {
        program(o);
        // Call 8 (at 0x70) is replaced by a RET so the chain returns from depth 7; the return
        // address of call 2 (0x13) also needs a RET to continue past 0x23.
        o.load_program(&[0x3F], 0x70).unwrap();
        o.load_program(&[0x3F], 0x13).unwrap();
        step_n(o, 7); // calls 1..7: depth 7, nothing lost yet
        assert_eq!(
            o.snapshot().stack,
            [0x70, 0x63, 0x53, 0x43, 0x33, 0x23, 0x13, 0x03],
            "{}",
            o.label()
        );
        assert_eq!(o.snapshot().stack_depth, 7, "{}", o.label());
        let mut pcs = vec![];
        for _ in 0..7 {
            step_n(o, 1);
            pcs.push(o.pc());
        }
        assert_eq!(
            pcs,
            vec![0x63, 0x53, 0x43, 0x33, 0x23, 0x13, 0x03],
            "{}",
            o.label()
        );
        assert_eq!(o.stack_depth(), 0, "{}", o.label());
        assert_eq!(
            o.snapshot().stack,
            [0x03, 0, 0, 0, 0, 0, 0, 0],
            "{}",
            o.label()
        );
    });
}

/// OBSERVED: `RST n` pushes like a call: `RST 3` (`0x1D`) at address 0 jumps to `0x18`, saves
/// return address 1 in `stack[1]` and raises the depth to 1; the `RET` there comes back to 1.
#[test]
fn observed_f12_rst_pushes_a_return_address_like_cal() {
    for_each_oracle(|o| {
        boot(o, &[0x1D]);
        o.load_program(&[0x3F], 0x18).unwrap();
        step_n(o, 1);
        assert_eq!(o.pc(), 0x18, "{}", o.label());
        assert_eq!(o.stack_depth(), 1, "{}: RST pushes", o.label());
        assert_eq!(o.snapshot().stack[..2], [0x18, 0x01], "{}", o.label());
        step_n(o, 1);
        assert_eq!(o.pc(), 1, "{}", o.label());
        assert_eq!(o.stack_depth(), 0, "{}", o.label());
    });
}
