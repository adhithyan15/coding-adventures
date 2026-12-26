//! # The reference models of the `cbus4` protocol monitor
//!
//! The monitor watches one clock of the bus between the Ingot-4X core and its memory and port
//! slaves (ING04 section 5.2) and says which rules were broken.  Read the clock as a question:
//! **was a slave allowed to answer?**
//!
//! ```text
//!   opa        0  1  2  3  4  5  6  7  8  9  A  B  C  D  E  F
//!   RAM read                           •  •     •  •  •  •  •     (cm_ram != 0)
//!   ROM read                                 •                    (cm_rom, RDR)
//!   ROM write        •                                            (cm_rom, WRR)
//! ```
//!
//! A read also needs `exec = 1` and `src_strobe = 0`.  Outside a read, `rdata` must be 0.
//!
//! ## The rules, bit 0 first
//!
//! | bit | broken when (`rst` = 0) |
//! |---:|---|
//! | 0 | `rdata != 0` in a clock that is not a read |
//! | 1 | `src_strobe` with `cm_rom` |
//! | 2 | `src_strobe` with `cm_ram = 0` |
//! | 3 | `src_strobe`, `cm_rom` or `cm_ram != 0` while `exec = 0` |
//! | 4 | `cm_rom` with `cm_ram != 0` |
//! | 5 | not `src_strobe`, and `cm_rom` with `opa` not 2 or A, or `cm_ram != 0` with `opa` 2, 3 or A |
//!
//! ## Two views, two styles
//!
//! | name | form | style | used for |
//! |---|---|---|---|
//! | [`MonitorModel`] | `Spec` over `BvDomain` | comparisons (`eq`, `ult`) on whole fields | the SAT miter and replay |
//! | [`native`] | plain `u64` | `matches!` on the opcode | enumeration |
//!
//! Ports, in order.  Inputs: `clk` (reads 0), `rst`, `src_strobe`, `src[2*data_w]`, `cm_rom`,
//! `cm_ram[banks]`, `opa[4]`, `wdata[data_w]`, `rdata[data_w]`, `exec`.  Outputs: `bad[6]` (this
//! clock), `seen[6]` (sticky).  State: the six sticky flops, rule 0 first.
//!
//! [`Fault`] names deliberately wrong models; each must be rejected against the netlist.

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("cbus4.rs", include_str!("cbus4.rs"))];

/// The number of rules.
pub const RULES: usize = 6;

/// The parameters of a monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Width of `cm_ram`.
    pub banks: u64,
    /// Width of `wdata` and `rdata`; `src` is twice it.
    pub data_w: u64,
}

impl Params {
    /// Whether the parameters are in range, or why not.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=4).contains(&self.banks) {
            return Err("banks is 1 to 4".to_string());
        }
        if !(1..=4).contains(&self.data_w) {
            return Err("data_w is 1 to 4".to_string());
        }
        Ok(())
    }

    /// State bits: one sticky flag per rule.
    pub fn state_bits(&self) -> usize {
        RULES
    }
}

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// A read is allowed during `SRC` (`opa` is decoded under `src_strobe`).
    OpaDecodedDuringSrc,
    /// A read is allowed while `exec = 0`.
    ExecIgnored,
    /// `RDR` is not a read.
    RomReadDropped,
    /// `cm_rom` during `SRC` is allowed.
    RomDuringSrcAllowed,
    /// `rst` is ignored by the sticky flags.
    ResetMissing,
    /// The flags remember only the last clock.
    NotSticky,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct MonitorModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl MonitorModel {
    /// The right model.
    pub fn new(p: Params) -> MonitorModel {
        MonitorModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> MonitorModel {
        assert!(p.check().is_ok(), "MonitorModel: parameters out of range");
        MonitorModel { p, fault }
    }
}

impl Spec for MonitorModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let f = self.fault;
        let (rst, strobe, rom) = (&io.inputs[1], &io.inputs[2], &io.inputs[4]);
        let (ram, opa, rdata) = (&io.inputs[5], &io.inputs[6], &io.inputs[8]);
        let exec = &io.inputs[9];
        let zero_ram = d.constant(self.p.banks as usize, 0);
        let zero_data = d.constant(self.p.data_w as usize, 0);
        let no_ram = d.eq(ram, &zero_ram);
        let any_ram = d.not(&no_ram);
        let quiet = d.eq(rdata, &zero_data);
        let driven = d.not(&quiet);
        let code = |d: &mut D, v: u128| {
            let k = d.constant(4, v);
            d.eq(opa, &k)
        };
        let (wrr, wpm, rdr) = (code(d, 2), code(d, 3), code(d, 10));
        let seven = d.constant(4, 7);
        let high = d.ult(&seven, opa);
        let not_rdr = d.not(&rdr);
        let ram_code = d.and(&high, &not_rdr);
        let ram_read = d.and(&any_ram, &ram_code);
        let mut rom_read = d.and(rom, &rdr);
        if f == Fault::RomReadDropped {
            rom_read = d.constant(1, 0);
        }
        let asked = d.or(&ram_read, &rom_read);
        let not_strobe = d.not(strobe);
        let not_exec = d.not(exec);
        let mut read = asked;
        if f != Fault::OpaDecodedDuringSrc {
            read = d.and(&read, &not_strobe);
        }
        if f != Fault::ExecIgnored {
            read = d.and(&read, exec);
        }
        let not_read = d.not(&read);
        let r0 = d.and(&driven, &not_read);
        let mut r1 = d.and(strobe, rom);
        if f == Fault::RomDuringSrcAllowed {
            r1 = d.constant(1, 0);
        }
        let r2 = d.and(strobe, &no_ram);
        let some = d.or(strobe, rom);
        let some = d.or(&some, &any_ram);
        let r3 = d.and(&some, &not_exec);
        let r4 = d.and(rom, &any_ram);
        let rom_ok = d.or(&wrr, &rdr);
        let rom_no = d.not(&rom_ok);
        let rom_bad = d.and(rom, &rom_no);
        let ram_no = d.or(&wrr, &wpm);
        let ram_no = d.or(&ram_no, &rdr);
        let ram_bad = d.and(&any_ram, &ram_no);
        let bad_class = d.or(&rom_bad, &ram_bad);
        let r5 = d.and(&not_strobe, &bad_class);
        // Bit 0 is the lowest part of a concatenation.
        let mut bad = r0;
        for r in [r1, r2, r3, r4, r5] {
            bad = d.concat(&r, &bad);
        }
        let zero = d.constant(RULES, 0);
        let bad = d.mux(rst, &zero, &bad);
        let (shown, next) = if f == Fault::ResetMissing {
            (io.state.clone(), d.or(&io.state, &bad))
        } else {
            let held = d.mux(rst, &zero, &io.state);
            let sum = d.or(&held, &bad);
            let cleared = d.mux(rst, &zero, &sum);
            (held, cleared)
        };
        let next = if f == Fault::NotSticky {
            bad.clone()
        } else {
            next
        };
        SpecOut {
            outputs: vec![bad, shown],
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct MonitorRst;

impl Pred for MonitorRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The plain-integer form (ports as in the module documentation, `state` = the six flags).
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    assert!(p.check().is_ok(), "native: parameters out of range");
    let ram_mask = (1u64 << p.banks) - 1;
    let data_mask = (1u64 << p.data_w) - 1;
    move |io: &NativeIo| {
        let at = |i: usize| io.inputs.get(i).copied().unwrap_or(0);
        let (rst, strobe, rom) = (at(1) & 1 == 1, at(2) & 1 == 1, at(4) & 1 == 1);
        let ram = at(5) & ram_mask != 0;
        let opa = at(6) & 15;
        let rdata = at(8) & data_mask != 0;
        let exec = at(9) & 1 == 1;
        let read =
            exec && !strobe && ((ram && matches!(opa, 8 | 9 | 11..=15)) || (rom && opa == 10));
        let rules = [
            rdata && !read,
            strobe && rom,
            strobe && !ram,
            !exec && (strobe || rom || ram),
            rom && ram,
            !strobe && ((rom && !matches!(opa, 2 | 10)) || (ram && matches!(opa, 2 | 3 | 10))),
        ];
        let mut bad = 0u64;
        for (k, broken) in rules.iter().enumerate() {
            if *broken && !rst {
                bad |= 1 << k;
            }
        }
        let seen = if rst { 0 } else { io.state & 63 };
        let next = if rst { 0 } else { seen | bad };
        NativeOut {
            outputs: vec![bad, seen],
            next,
        }
    }
}
