//! # The reference models of `timer`
//!
//! A timer counts clock ticks so that a program can wait without counting instructions.  Think
//! of a kitchen timer with a slowed-down hand: a **prescaler** lets through only one clock in
//! `2^pre_w`, the **counter** advances on those, and a **flag** stays up once something happened,
//! until the program clears it.
//!
//! ```text
//!   en & ctl.enable ──► prescaler (pre_w bits) ──tick──► counter cnt (cnt_w bits)
//!                                                            │ overflow (cnt = all ones)
//!                                                            │ match    (cnt = cmp)
//!                                                            ▼
//!                                         flag' = event | (flag & !clear_flag)     set wins
//! ```
//!
//! ## The rules, one line each
//!
//! | rule | statement |
//! |---|---|
//! | tick | the timer is running and the prescaler is all ones |
//! | overflow | tick, no write, and `cnt` is all ones |
//! | match | tick, no write, and `cnt == cmp` |
//! | count | a write takes `wdata`; else reload mode at a match gives 0; else `cnt + tick` (mod `2^cnt_w`) |
//! | flag | `overflow or match or (flag and not clear_flag)` |
//! | reset | asynchronous: control, prescaler, counter and flag are 0 at once |
//!
//! ## Three views, three styles
//!
//! | name | form | style |
//! |---|---|---|
//! | [`TimerModel`] | `Spec` over `BvDomain` | vectors, adders and muxes |
//! | [`native`] | plain `u64` | `if` chain |
//! | [`TimerOracle`] | an object with a clock method | a **countdown** to the next tick, not a prescaler register |
//!
//! [`closed_count`] is a fourth: arithmetic over the number of running clocks, no state at all.
//!
//! Ports, in order.  Inputs: `clk`, `rst`, `en`, `wr_ctl`, `ctl_d` (1 bit, or 2 with reload),
//! `wr_cnt`, `wdata`, `cmp` (only with compare), `clear_flag`.  Outputs: `cnt`, `overflow`,
//! `match` (only with compare), `flag`.  State, bit 0 first: the control bits, the prescaler, the
//! counter, the flag.

use hw_proof::{BvDomain, NativeIo, NativeOut, Pred, Spec, SpecIo, SpecOut};

/// This model file and every other model file it imports, as `(name, text)`.
pub const FILES: &[(&str, &str)] = &[("timer.rs", include_str!("timer.rs"))];

/// The widest counter: the brick's limit (above 10 bits a flat netlist would rank the counter's
/// unpadded flop names out of bit order).
pub const MAX_CNT_W: u64 = 10;

/// The widest prescaler, for the same reason.
pub const MAX_PRE_W: u64 = 10;

/// The parameters of a `timer`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Params {
    /// Bits of the counter.
    pub cnt_w: u64,
    /// Bits of the prescaler: one tick per `2^pre_w` running clocks.
    pub pre_w: u64,
    /// Whether there is a `cmp` input and a `match` output.
    pub compare: bool,
    /// Whether the control register has a reload-mode bit (needs `compare`).
    pub reload: bool,
}

impl Params {
    /// Whether the parameters are in range, or why not.
    pub fn check(&self) -> Result<(), String> {
        if !(1..=MAX_CNT_W).contains(&self.cnt_w) {
            return Err(format!("cnt_w is 1 to {MAX_CNT_W}"));
        }
        if self.pre_w > MAX_PRE_W {
            return Err(format!("pre_w is 0 to {MAX_PRE_W}"));
        }
        if self.reload && !self.compare {
            return Err("reload needs compare".to_string());
        }
        Ok(())
    }

    fn assert_valid(&self) {
        assert!(self.check().is_ok(), "timer: parameters out of range");
    }

    /// Bits of the control register.
    pub fn ctl_bits(&self) -> usize {
        self.assert_valid();
        1 + usize::from(self.reload)
    }

    /// State bits: control, prescaler, counter and flag.  Refuses (panics) bad parameters.
    pub fn state_bits(&self) -> usize {
        self.assert_valid();
        self.ctl_bits() + self.pre_w as usize + self.cnt_w as usize + 1
    }

    /// The `n` low bits set, total for every `n`.
    fn ones(n: u64) -> u64 {
        u32::try_from(n)
            .ok()
            .and_then(|n| 1u64.checked_shl(n))
            .map_or(u64::MAX, |v| v - 1)
    }
}

/// How one wrong model differs from the right one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The right model.
    None,
    /// The counter wraps and reports overflow one count early (at all ones minus one).
    TerminalOffByOne,
    /// The flag shows only the latest event.
    FlagNotSticky,
    /// The prescaler ticks and restarts one clock early.
    PrescalerEarly,
    /// `clear_flag` beats a set event in the same clock.
    ClearBeatsSet,
    /// A write in the same clock as a tick also counts.
    WriteAndIncrement,
    /// `en` and the enable bit are ignored: the timer always runs.
    EnableIgnored,
    /// Reload mode is ignored at a match.
    ReloadMissing,
    /// The counter stops at all ones instead of wrapping.
    Saturates,
    /// Reset leaves the counter at 1.
    ResetNotZero,
}

/// The `BvDomain` model.
#[derive(Clone, Copy, Debug)]
pub struct TimerModel {
    /// The parameters.
    pub p: Params,
    /// [`Fault::None`] for the real model.
    pub fault: Fault,
}

impl TimerModel {
    /// The right model.
    pub fn new(p: Params) -> TimerModel {
        TimerModel::wrong(p, Fault::None)
    }

    /// A deliberately wrong model.
    pub fn wrong(p: Params, fault: Fault) -> TimerModel {
        p.assert_valid();
        TimerModel { p, fault }
    }
}

impl Spec for TimerModel {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        self.p.assert_valid();
        let (nc, pw, w) = (
            self.p.ctl_bits(),
            self.p.pre_w as usize,
            self.p.cnt_w as usize,
        );
        let rst = io.inputs[1].clone();
        let en = io.inputs[2].clone();
        let wr_ctl = io.inputs[3].clone();
        let ctl_d = io.inputs[4].clone();
        let wr_cnt = io.inputs[5].clone();
        let wdata = io.inputs[6].clone();
        let clear = io.inputs[if self.p.compare { 8 } else { 7 }].clone();

        // What reset leaves behind.
        let zero_ctl = d.constant(nc, 0);
        let zero_cnt = d.constant(w, 0);
        let zero_bit = d.constant(1, 0);
        let reset_cnt = d.constant(w, u128::from(self.fault == Fault::ResetNotZero));

        // The registers as they read during this clock: cleared while `rst` is high.
        let held_ctl = d.slice(&io.state, nc - 1, 0);
        let held_cnt = d.slice(&io.state, nc + pw + w - 1, nc + pw);
        let held_flag = d.slice(&io.state, nc + pw + w, nc + pw + w);
        let ctl = d.mux(&rst, &zero_ctl, &held_ctl);
        let cnt = d.mux(&rst, &reset_cnt, &held_cnt);
        let flag = d.mux(&rst, &zero_bit, &held_flag);

        let enable = d.slice(&ctl, 0, 0);
        let mut run = d.and(&enable, &en);
        if self.fault == Fault::EnableIgnored {
            run = d.constant(1, 1);
        }

        // The prescaler, absent when `pre_w` is 0.
        let mut tick = run.clone();
        let mut pre_next = None;
        if pw > 0 {
            let held = d.slice(&io.state, nc + pw - 1, nc);
            let zero_pre = d.constant(pw, 0);
            let pre = d.mux(&rst, &zero_pre, &held);
            let early = u64::from(self.fault == Fault::PrescalerEarly);
            let top = d.constant(pw, u128::from(Params::ones(self.p.pre_w) - early));
            let full = d.eq(&pre, &top);
            tick = d.and(&run, &full);
            let one = d.constant(pw, 1);
            let inc = d.add(&pre, &one);
            let restarted = d.mux(&tick, &zero_pre, &inc);
            let counting = d.mux(&run, &restarted, &pre);
            pre_next = Some(d.mux(&rst, &zero_pre, &counting));
        }

        // Events.
        let off = u64::from(self.fault == Fault::TerminalOffByOne);
        let top = d.constant(w, u128::from(Params::ones(self.p.cnt_w) - off));
        let at_top = d.eq(&cnt, &top);
        let not_wr = d.not(&wr_cnt);
        let real_tick = d.and(&tick, &not_wr);
        let overflow = d.and(&real_tick, &at_top);
        let matched = if self.p.compare {
            let same = d.eq(&cnt, &io.inputs[7]);
            d.and(&real_tick, &same)
        } else {
            zero_bit.clone()
        };

        // The counter.
        let one = d.constant(w, 1);
        let inc = d.add(&cnt, &one);
        let mut counted = d.mux(&tick, &inc, &cnt);
        if matches!(self.fault, Fault::Saturates | Fault::TerminalOffByOne) {
            let last = d.and(&tick, &at_top);
            let instead = if self.fault == Fault::Saturates {
                cnt.clone()
            } else {
                zero_cnt.clone()
            };
            counted = d.mux(&last, &instead, &counted);
        }
        if self.p.reload && self.fault != Fault::ReloadMissing {
            let mode = d.slice(&ctl, 1, 1);
            let back = d.and(&matched, &mode);
            counted = d.mux(&back, &zero_cnt, &counted);
        }
        let written = if self.fault == Fault::WriteAndIncrement {
            let extra = d.mux(&tick, &one, &zero_cnt);
            d.add(&wdata, &extra)
        } else {
            wdata
        };
        let cnt_new = d.mux(&wr_cnt, &written, &counted);
        let cnt_next = d.mux(&rst, &reset_cnt, &cnt_new);

        // The flag: set wins over clear.
        let set = d.or(&overflow, &matched);
        let not_clear = d.not(&clear);
        let kept = d.and(&flag, &not_clear);
        let flag_new = match self.fault {
            Fault::FlagNotSticky => set.clone(),
            Fault::ClearBeatsSet => {
                let any = d.or(&set, &flag);
                d.and(&any, &not_clear)
            }
            _ => d.or(&set, &kept),
        };
        let flag_next = d.mux(&rst, &zero_bit, &flag_new);

        let written_ctl = d.mux(&wr_ctl, &ctl_d, &ctl);
        let ctl_next = d.mux(&rst, &zero_ctl, &written_ctl);

        let mut next = ctl_next;
        if let Some(p) = pre_next {
            next = d.concat(&p, &next);
        }
        next = d.concat(&cnt_next, &next);
        next = d.concat(&flag_next, &next);

        let mut outputs = vec![cnt, overflow];
        if self.p.compare {
            outputs.push(matched);
        }
        outputs.push(flag);
        SpecOut {
            outputs,
            next: Some(next),
        }
    }
}

/// `Rst(i) = rst`: input port 1.
#[derive(Clone, Copy, Debug)]
pub struct TimerRst;

impl Pred for TimerRst {
    fn eval<D: BvDomain>(&self, _d: &mut D, io: &SpecIo<D::V>) -> D::V {
        io.inputs[1].clone()
    }
}

/// The plain-integer form (inputs and state in the port order of the module comment).
pub fn native(p: Params) -> impl Fn(&NativeIo) -> NativeOut {
    p.assert_valid();
    move |io: &NativeIo| {
        let at = |i: usize| io.inputs.get(i).copied().unwrap_or(0);
        let (nc, pw, w) = (p.ctl_bits() as u64, p.pre_w, p.cnt_w);
        let (cnt_max, pre_max) = (Params::ones(w), Params::ones(pw));
        let rst = at(1) & 1 == 1;
        let state = if rst { 0 } else { io.state };
        let ctl = state & Params::ones(nc);
        let pre = (state >> nc) & pre_max;
        let cnt = (state >> (nc + pw)) & cnt_max;
        let flag = (state >> (nc + pw + w)) & 1;

        let run = ctl & 1 == 1 && at(2) & 1 == 1;
        let tick = run && pre == pre_max;
        let wr_cnt = at(5) & 1 == 1;
        let overflow = tick && !wr_cnt && cnt == cnt_max;
        let matched = p.compare && tick && !wr_cnt && cnt == at(7) & cnt_max;
        let clear = at(if p.compare { 8 } else { 7 }) & 1 == 1;

        let cnt_new = if wr_cnt {
            at(6) & cnt_max
        } else if matched && p.reload && (ctl >> 1) & 1 == 1 {
            0
        } else if tick {
            (cnt + 1) & cnt_max
        } else {
            cnt
        };
        let pre_new = if !run {
            pre
        } else if pre == pre_max {
            0
        } else {
            pre + 1
        };
        let flag_new = u64::from(overflow || matched || (flag == 1 && !clear));
        let ctl_new = if at(3) & 1 == 1 {
            at(4) & Params::ones(nc)
        } else {
            ctl
        };
        let next = if rst {
            0
        } else {
            ctl_new | (pre_new << nc) | (cnt_new << (nc + pw)) | (flag_new << (nc + pw + w))
        };
        let mut outputs = vec![cnt, u64::from(overflow)];
        if p.compare {
            outputs.push(u64::from(matched));
        }
        outputs.push(flag);
        NativeOut { outputs, next }
    }
}

/// The inputs of one clock, for the behavioural oracle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TimerIn {
    /// Asynchronous reset.
    pub rst: bool,
    /// The external enable.
    pub en: bool,
    /// Write the control register.
    pub wr_ctl: bool,
    /// The control value: enable in bit 0, reload mode in bit 1.
    pub ctl_d: u64,
    /// Write the counter.
    pub wr_cnt: bool,
    /// The counter value to write.
    pub wdata: u64,
    /// The compare value.
    pub cmp: u64,
    /// Clear the flag.
    pub clear_flag: bool,
}

/// What the pins show during one clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimerPins {
    /// The counter.
    pub cnt: u64,
    /// The wrap strobe.
    pub overflow: bool,
    /// The compare strobe (`false` without compare).
    pub matched: bool,
    /// The sticky flag.
    pub flag: bool,
}

/// The behavioural oracle, written as a person would describe the part: a countdown until the
/// next count, a value and a flag.  It is not a function of the netlist's state vector.
#[derive(Clone, Copy, Debug)]
pub struct TimerOracle {
    p: Params,
    enabled: bool,
    reload_mode: bool,
    /// Running clocks left before the next count (1 to `2^pre_w`).
    countdown: u64,
    value: u64,
    flag: bool,
}

impl TimerOracle {
    /// A freshly reset timer.  Refuses (panics) bad parameters.
    pub fn new(p: Params) -> TimerOracle {
        p.assert_valid();
        TimerOracle {
            p,
            enabled: false,
            reload_mode: false,
            countdown: Params::ones(p.pre_w) + 1,
            value: 0,
            flag: false,
        }
    }

    /// The pins during a clock with these inputs.
    pub fn pins(&self, i: &TimerIn) -> TimerPins {
        let now = if i.rst {
            TimerOracle::new(self.p)
        } else {
            *self
        };
        let counting = now.enabled && i.en && now.countdown == 1 && !i.wr_cnt;
        let size = Params::ones(self.p.cnt_w) + 1;
        TimerPins {
            cnt: now.value,
            overflow: counting && now.value + 1 == size,
            matched: counting && self.p.compare && now.value == i.cmp % size,
            flag: now.flag,
        }
    }

    /// The rising edge.
    pub fn clock(&mut self, i: &TimerIn) {
        if i.rst {
            *self = TimerOracle::new(self.p);
            return;
        }
        let pins = self.pins(i);
        let size = Params::ones(self.p.cnt_w) + 1;
        let mut counts = false;
        if self.enabled && i.en {
            self.countdown -= 1;
            if self.countdown == 0 {
                self.countdown = Params::ones(self.p.pre_w) + 1;
                counts = true;
            }
        }
        if i.wr_cnt {
            self.value = i.wdata % size;
        } else if pins.matched && self.reload_mode {
            self.value = 0;
        } else if counts {
            self.value = (self.value + 1) % size;
        }
        if pins.overflow || pins.matched {
            self.flag = true;
        } else if i.clear_flag {
            self.flag = false;
        }
        if i.wr_ctl {
            self.enabled = i.ctl_d & 1 == 1;
            self.reload_mode = self.p.reload && i.ctl_d & 2 == 2;
        }
    }
}

/// The counter after `clocks` running clocks from reset, with `cmp` held and no writes or
/// clears: `(cnt, flag)`.  Arithmetic only, no state.  Refuses (panics) bad parameters or a
/// `cmp` that does not fit the counter.
pub fn closed_count(p: Params, reload_mode: bool, cmp: u64, clocks: u64) -> (u64, bool) {
    p.assert_valid();
    assert!(cmp <= Params::ones(p.cnt_w), "closed_count: cmp too wide");
    let ticks = clocks / (Params::ones(p.pre_w) + 1);
    let size = Params::ones(p.cnt_w) + 1;
    let period = if p.reload && reload_mode {
        cmp + 1
    } else {
        size
    };
    let first_event = if p.compare { cmp + 1 } else { size };
    (ticks % period, ticks >= first_event)
}

/// Part 2 of the ING05 2.10 pattern for one configuration: for every `cmp`, both modes and
/// `clear_flag` low or high, run the plain-integer machine **alone** from the reset state with the
/// timer enabled, for two periods of the free counter, and compare each clock with arithmetic on
/// the clock number ([`closed_count`]).  With `clear_flag` high the flag shows exactly the event
/// of the clock before, which is the set-beats-clear rule.  Returns the number of runs and of
/// clocks, or the first disagreement.
pub fn check_free_running(p: Params) -> Result<(u64, u64), String> {
    let spec = native(p);
    let tick_every = Params::ones(p.pre_w) + 1;
    let size = Params::ones(p.cnt_w) + 1;
    let cmps = if p.compare { size } else { 1 };
    let modes: &[bool] = if p.reload { &[false, true] } else { &[false] };
    let (mut runs, mut clocks) = (0u64, 0u64);
    for &mode in modes {
        for cmp in 0..cmps {
            for clear in [false, true] {
                // the control register already holds: enabled, and the mode
                let mut state = 1 | (u64::from(mode) << 1);
                let mut event_before = false;
                for t in 0..2 * size * tick_every + 3 {
                    let mut inputs = vec![0, 0, 1, 0, 0, 0, 0];
                    if p.compare {
                        inputs.push(cmp);
                    }
                    inputs.push(u64::from(clear));
                    let out = spec(&NativeIo { inputs, state });
                    let (cnt, ever) = closed_count(p, mode, cmp, t);
                    let tick = (t + 1) % tick_every == 0;
                    let overflow = tick && cnt == size - 1;
                    let matched = p.compare && tick && cnt == cmp;
                    let flag = if clear { event_before } else { ever };
                    let mut want = vec![cnt, u64::from(overflow)];
                    if p.compare {
                        want.push(u64::from(matched));
                    }
                    want.push(u64::from(flag));
                    if out.outputs != want {
                        return Err(format!(
                            "{p:?} mode={mode} cmp={cmp} clear={clear} clock {t}: the machine shows {:?}, the closed form {want:?}",
                            out.outputs
                        ));
                    }
                    event_before = overflow || matched;
                    state = out.next;
                    clocks += 1;
                }
                runs += 1;
            }
        }
    }
    Ok((runs, clocks))
}
