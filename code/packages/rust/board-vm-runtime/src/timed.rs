//! Timed slices: a run cut into pieces that each give the caller back control
//! within a bounded time (BVM27 2.2, work item W5).
//!
//! An untimed run (`run_module`, `run_module_slice`) is bounded only in
//! instructions. `time.sleep_ms(65535)` is one instruction and 65 seconds, so
//! a firmware loop that must keep reading its transport needs more: a slice
//! that also ends on the clock, and a long sleep that is paid out a little at
//! a time.
//!
//! ```text
//!   caller                                 runtime
//!   ------                                 -------
//!   loop {
//!     run_module_timed_slice(limits) --->  continue an owed sleep, then run
//!     <--- BudgetExceeded (a pause)        until a check point reaches a limit
//!     look at the transport
//!   }
//! ```
//!
//! ## Where a timed slice ends
//!
//! | Where | Ends when |
//! |-------|-----------|
//! | slice entry | an owed sleep is still not over, or the instruction limit is 0 |
//! | after a taken backward jump | instructions in the slice >= the limit |
//! | after a call that may wait | that, or `now - slice_start >= wall_ms` |
//! | at a long sleep | always, after one quantum, unless the clock says it is over |
//!
//! Every end but a halt or a fault is reported as `BudgetExceeded` and keeps
//! everything: the cursor resumes it. **Deciding that the run's own budget is
//! used up is the caller's job** (compare `instructions_executed` with it,
//! once [`RunCursor::sleep_owed`] is false), and so is releasing it then.
//!
//! ## A clock that has stopped
//!
//! An owed sleep ends only when the clock says so, so a stopped clock would
//! hold a run for ever. Two counts, kept since the clock last moved, fault it
//! with `ClockStuck`: milliseconds of sleep asked of the HAL (more than
//! `2 * poll_interval_ms`), and instructions executed (more than
//! `stuck_clock_instructions`, a number of instructions no working board
//! could run between two ticks).
//!
//! ```text
//!   sleep 10 ms, clock unmoved   sum 10
//!   sleep 10 ms, clock unmoved   sum 20
//!   sleep 10 ms, clock unmoved   sum 30 > 20  ->  ClockStuck
//!   (any tick in between sets the sum back to 0)
//! ```

use crate::{
    call_is_check_point, entry_depth, hal_error_kind, is_fresh, module_end, returns_at_once,
    BoardHal, BudgetMeter, Module, RunCursor, RunEnd, RunReport, RunStatus, Runtime, RuntimeError,
    RuntimeErrorKind, Slot, CAP_TIME_NOW_MS, CAP_TIME_SLEEP_MS,
};
use board_vm_ir::validate;

/// Which interpreter a measured peak rate belongs to (BVM27 2.2).
///
/// A port's `PORT_LIMITS` will record the instructions a second its board can
/// execute at most, and the stuck-clock limit is computed from it. That figure
/// is true of one dispatch loop built one way, so it is stored with this tag,
/// and a port whose tag differs from [`DISPATCH_FORM`] is not to compile
/// (BVM27 W1 adds that assertion).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DispatchForm {
    pub dispatch: Dispatch,
    pub meter_in_memory: bool,
    pub hot_path_in_ram: bool,
}

/// How instructions are dispatched and metered. A change that can change
/// timing adds a variant, and every port measures again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dispatch {
    /// BVM03's loop with W5's slice limits.
    Interpreter1,
    /// BVM25's fast loop, in a build that can also fall back to
    /// `Interpreter1`: a port's peak must cover both.
    FastLoop1,
    /// Paired dispatch and a checked zero-depth retained exit. Ports need
    /// a new peak measurement for this form before using timed fast slices.
    FastPairedRetained1,
    /// Stack interpreter with the current compact-runtime dispatch layout.
    Interpreter2,
    /// Paired retained dispatch with the current compact fallback layout.
    FastPairedRetained2,
}

/// The form this build of the runtime has.
pub const DISPATCH_FORM: DispatchForm = DispatchForm {
    dispatch: if cfg!(feature = "fast-form") {
        Dispatch::FastPairedRetained2
    } else {
        Dispatch::Interpreter2
    },
    meter_in_memory: cfg!(feature = "meter-in-memory"),
    hot_path_in_ram: cfg!(feature = "hot-path-in-ram"),
};

/// The hash of the source of the dispatch loop, the meter and the check point
/// after a call: the code between the `dispatch-form` marker comments in
/// `lib.rs` and here. Comments, blank lines and indentation are left out, so
/// it changes only when the code does. If the edit can change timing, add a
/// [`Dispatch`] variant; if it cannot, update this in a commit that says why.
///
/// `after_timed_call`, `read_clock` and `hal_sleep` sit outside the markers.
/// That is acceptable because they never run per instruction: only on waiting
/// calls, and (the clock read) once a slice. So do the fast form's
/// `finish_fast` and the `rebuild` it calls (`fast/run.rs`): they run once per
/// kept halt, after the loop has stopped counting.
#[cfg(test)]
const DISPATCH_SOURCE_HASH: u64 = 0x601f_3fd5_05c8_04b5;

/// The same for what a `fast-form` build adds: the fast loop with its test
/// after a waiting call (`fast/run.rs`), the operations it applies and the
/// charge table (`fast/op.rs`), and the translator's rule that enforces the
/// table (`fast/translate.rs`).
#[cfg(test)]
const FAST_SOURCE_HASH: u64 = 0x84be_0c37_ad5c_a8e6;

/// The limits of one timed slice, chosen by the caller. A port's values come
/// from its `PORT_LIMITS` (BVM27 W1, not built yet); the runtime has no
/// defaults of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SliceLimits {
    /// The slice's instruction limit: the port's quantum, or what is left of
    /// the run's budget if that is less.
    pub instructions: u32,
    /// Check point 3 also ends the slice once this long has passed.
    pub wall_ms: u32,
    /// The longest one HAL sleep of a timed run. A longer `time.sleep_ms` is
    /// owed and paid in quanta of this size. 0 is read as 1.
    pub poll_interval_ms: u16,
    /// More instructions than this without the clock moving means the clock
    /// has stopped. `u32::MAX` switches the test off. 0 faults any run that
    /// is still going at its second slice with no tick between: the first
    /// slice is cut to one check point.
    pub stuck_clock_instructions: u32,
}

/// What the run has seen of the clock, for the stuck-clock test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StuckWords {
    /// The last reading that differed from the one before it.
    at_ms: u32,
    /// Milliseconds of sleep asked of the HAL since then.
    slept_ms: u32,
    /// The runtime's instruction counter at that reading.
    count_at: u32,
}

/// A `time.sleep_ms` longer than the poll interval, not yet over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct OwedSleep {
    start_ms: u32,
    duration_ms: u16,
    /// Offset of the `CALL`, for the error a later quantum may raise.
    ip: usize,
}

/// The part of a run's clock state that lives in its cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RunClock {
    /// `None` until the run's first timed slice.
    stuck: Option<StuckWords>,
    owed: Option<OwedSleep>,
}

impl RunClock {
    pub(crate) const NEW: Self = Self {
        stuck: None,
        owed: None,
    };
}

/// The state of the timed slice that is running now.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ActiveSlice {
    limits: SliceLimits,
    start_ms: u32,
    stuck: StuckWords,
    owed: Option<OwedSleep>,
    /// The duration the last `time.sleep_ms` call popped.
    pub(crate) asked_sleep_ms: u16,
}

impl ActiveSlice {
    fn poll_ms(&self) -> u16 {
        self.limits.poll_interval_ms.max(1)
    }

    /// Note a clock reading. A new one starts both stuck-clock counts again.
    pub(crate) fn saw(&mut self, now: u32, count: u32) {
        if now != self.stuck.at_ms {
            self.stuck = StuckWords {
                at_ms: now,
                slept_ms: 0,
                count_at: count,
            };
        }
    }
}

impl RunCursor {
    /// Whether the run is inside a sleep that a later slice must finish.
    pub const fn sleep_owed(&self) -> bool {
        self.clock.owed.is_some()
    }
}

impl<H, const MAX_STACK: usize, const MAX_HANDLES: usize> Runtime<H, MAX_STACK, MAX_HANDLES>
where
    H: BoardHal,
{
    /// Run or resume `module` for one timed slice.
    ///
    /// `keep` is as in [`RunEnd`]: what a halt leaves. A pause never releases
    /// anything, and a fault releases everything.
    pub fn run_module_timed_slice(
        &mut self,
        module: &Module<'_>,
        cursor: &mut RunCursor,
        limits: &SliceLimits,
        keep: bool,
    ) -> Result<RunReport, RuntimeError> {
        self.forget_ran_in();
        self.ensure_cleanup_complete()?;
        let end = module_end(
            module,
            RunEnd {
                background: true,
                keep,
            },
        );
        if validate(module, H::FEATURES, MAX_STACK as u8).is_err() {
            let refused = RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::ValidationFailed,
            };
            if is_fresh(cursor) {
                return Err(refused);
            }
            return self.finish(Err(refused), cursor, end);
        }
        self.start_timed(
            module.code,
            module.const_pool,
            entry_depth(module),
            cursor,
            limits,
            end,
        )
    }

    /// [`Self::run_module_timed_slice`] for bare `code`.
    pub fn run_code_timed_slice(
        &mut self,
        code: &[u8],
        cursor: &mut RunCursor,
        limits: &SliceLimits,
        keep: bool,
    ) -> Result<RunReport, RuntimeError> {
        self.forget_ran_in();
        self.ensure_cleanup_complete()?;
        let end = RunEnd {
            background: true,
            keep,
        };
        self.start_timed(code, &[], 0, cursor, limits, end)
    }

    fn start_timed(
        &mut self,
        code: &[u8],
        const_pool: &[u8],
        entry_depth: usize,
        cursor: &mut RunCursor,
        limits: &SliceLimits,
        end: RunEnd,
    ) -> Result<RunReport, RuntimeError> {
        #[cfg(feature = "fast-form")]
        self.leave_fast(code.len(), cursor)?;
        if is_fresh(cursor) && self.stack_len != entry_depth {
            return Err(RuntimeError {
                ip: 0,
                kind: RuntimeErrorKind::EntryDepthMismatch,
            });
        }
        #[cfg(feature = "fast-form")]
        {
            self.ran_in = Some(crate::fast::RanIn::Stack(None));
        }
        let outcome = self.timed_slice(code, const_pool, cursor, limits);
        self.end_timed(cursor);
        self.finish(outcome, cursor, end)
    }

    /// BVM27 2.2's slice entry, then the interpreter.
    fn timed_slice(
        &mut self,
        code: &[u8],
        const_pool: &[u8],
        cursor: &mut RunCursor,
        limits: &SliceLimits,
    ) -> Result<RunReport, RuntimeError> {
        match self.enter_timed(cursor.clock, limits, cursor.ip)? {
            TimedEntry::Asleep => Ok(self.paused(cursor)),
            // A sleep that just ended is a call that just returned: check
            // point 3. Its instruction half is the interpreter's own
            // slice-entry check, which stops a zero budget, so only the wall
            // half is made here. (`ip < len` only saves a slice: a run that
            // ended pauses once more and then halts.)
            TimedEntry::Run {
                woke_late: true, ..
            } if cursor.ip < code.len() => Ok(self.paused(cursor)),
            TimedEntry::Run { budget, .. } => {
                self.run_code_slice_with_const_pool(code, const_pool, cursor, budget)
            }
        }
    }

    /// BVM27 2.2's slice entry, for either loop: read the clock, start the
    /// slice, pay what an owed sleep still owes, and test for a stopped
    /// clock. `next_ip` is where the run's next instruction is, for that
    /// last fault. The caller ends the slice with [`Self::end_timed`].
    pub(crate) fn enter_timed(
        &mut self,
        clock: RunClock,
        limits: &SliceLimits,
        next_ip: usize,
    ) -> Result<TimedEntry, RuntimeError> {
        let count = self.counter;
        let now = self.hal.now_ms();
        let mut slice = ActiveSlice {
            limits: *limits,
            start_ms: now,
            stuck: clock.stuck.unwrap_or(StuckWords {
                at_ms: now,
                slept_ms: 0,
                count_at: count,
            }),
            owed: clock.owed,
            asked_sleep_ms: 0,
        };
        slice.saw(now, count);
        self.active = Some(slice);

        let mut woke_at = None;
        if let Some(owed) = slice.owed {
            let mut t = now;
            let elapsed = t.wrapping_sub(owed.start_ms);
            if elapsed < u32::from(owed.duration_ms) {
                let left = u32::from(owed.duration_ms) - elapsed;
                let quantum = u32::from(slice.poll_ms()).min(left) as u16;
                t = self.hal_sleep(quantum, count, owed.ip)?;
            }
            if t.wrapping_sub(owed.start_ms) < u32::from(owed.duration_ms) {
                // Still asleep. The instruction test is not made: nothing
                // can run until the sleep ends.
                return Ok(TimedEntry::Asleep);
            }
            if let Some(slice) = self.active.as_mut() {
                slice.owed = None;
            }
            woke_at = Some(t);
        }

        // Instructions since the clock last moved.
        let since = match self.active {
            Some(slice) => count.wrapping_sub(slice.stuck.count_at),
            None => 0,
        };
        if since > limits.stuck_clock_instructions {
            return Err(RuntimeError {
                ip: next_ip,
                kind: RuntimeErrorKind::ClockStuck,
            });
        }
        // Never run more than one past the point at which the next entry
        // would call the clock stuck. (Without the `+ 1` a run could end its
        // slices exactly at the limit and still fault one check point later:
        // the same answer. Kept so that every slice makes progress.)
        let budget = limits
            .instructions
            .min((limits.stuck_clock_instructions - since).saturating_add(1));
        Ok(TimedEntry::Run {
            budget,
            woke_late: woke_at.is_some_and(|t| t.wrapping_sub(now) >= limits.wall_ms),
        })
    }

    /// Put what the slice saw of the clock back in the cursor. Cleared on
    /// every path, so an untimed run that follows is untimed.
    pub(crate) fn end_timed(&mut self, cursor: &mut RunCursor) {
        if let Some(slice) = self.active.take() {
            cursor.clock = RunClock {
                stuck: Some(slice.stuck),
                owed: slice.owed,
            };
        }
    }

    fn paused(&self, cursor: &RunCursor) -> RunReport {
        self.report(
            RunStatus::BudgetExceeded,
            cursor.instructions_executed,
            cursor.return_value,
        )
    }

    /// The one path to the clock for a timed run's own reads. `count` is the
    /// exact number of instructions the runtime has executed so far.
    fn read_clock(&mut self, count: u32) -> u32 {
        let now = self.hal.now_ms();
        if let Some(slice) = self.active.as_mut() {
            slice.saw(now, count);
        }
        now
    }

    /// Every HAL sleep of a timed run, with the stuck-clock accounting.
    /// Returns the clock afterwards.
    fn hal_sleep(&mut self, quantum_ms: u16, count: u32, ip: usize) -> Result<u32, RuntimeError> {
        self.hal
            .sleep_ms(quantum_ms)
            .map_err(|error| RuntimeError {
                ip,
                kind: hal_error_kind(error),
            })?;
        let before = self.active.map(|slice| slice.stuck.at_ms);
        let now = self.read_clock(count);
        if before == Some(now) {
            if let Some(slice) = self.active.as_mut() {
                // It cannot saturate: the test below faults long before.
                slice.stuck.slept_ms = slice.stuck.slept_ms.saturating_add(quantum_ms.into());
                if slice.stuck.slept_ms > 2 * u32::from(slice.poll_ms()) {
                    return Err(RuntimeError {
                        ip,
                        kind: RuntimeErrorKind::ClockStuck,
                    });
                }
            }
        }
        Ok(now)
    }

    // dispatch-form: begin (hashed, see `DISPATCH_FORM`)
    /// The check point after a capability call: whether the slice ends here.
    /// An untimed run pays one test over [`call_is_check_point`].
    #[inline(always)]
    pub(crate) fn call_ends_slice(
        &mut self,
        capability_id: u16,
        ip: usize,
        next_ip: usize,
        code_len: usize,
        meter: &mut BudgetMeter,
    ) -> Result<bool, RuntimeError> {
        if self.active.is_none() {
            return Ok(call_is_check_point(capability_id, next_ip, code_len, meter));
        }
        // The count is passed by value: a reference to the meter would force
        // it out of its registers for the whole dispatch loop.
        let executed = meter.add_executed_to(0);
        let code_remains = next_ip < code_len;
        Ok(
            match self.after_timed_call(capability_id, ip, code_remains, executed)? {
                AfterCall::SleepOwed => true,
                AfterCall::Returned { wall_passed } => {
                    !returns_at_once(capability_id)
                        && code_remains
                        && (meter.budget_is_spent() || wall_passed)
                }
            },
        )
    }

    // dispatch-form: end

    /// What a timed run does about the clock when a call returns.
    #[inline(never)]
    pub(crate) fn after_timed_call(
        &mut self,
        capability_id: u16,
        ip: usize,
        code_remains: bool,
        executed: u32,
    ) -> Result<AfterCall, RuntimeError> {
        let count = self.counter.wrapping_add(executed);
        let Some(slice) = self.active else {
            return Ok(AfterCall::Returned { wall_passed: false });
        };
        let now = match capability_id {
            CAP_TIME_SLEEP_MS => {
                // `call` popped the duration; the sleeping happens here.
                let duration_ms = slice.asked_sleep_ms;
                if duration_ms <= slice.poll_ms() {
                    self.hal_sleep(duration_ms, count, ip)?
                } else {
                    let start_ms = self.read_clock(count);
                    let now = self.hal_sleep(slice.poll_ms(), count, ip)?;
                    if now.wrapping_sub(start_ms) < u32::from(duration_ms) {
                        if let Some(slice) = self.active.as_mut() {
                            slice.owed = Some(OwedSleep {
                                start_ms,
                                duration_ms,
                                ip,
                            });
                        }
                        return Ok(AfterCall::SleepOwed);
                    }
                    now
                }
            }
            // The program's own reading counts as one the runtime saw.
            CAP_TIME_NOW_MS => {
                if let Some(Slot::U32(now)) = self.stack_len.checked_sub(1).map(|i| self.stack[i]) {
                    if let Some(slice) = self.active.as_mut() {
                        slice.saw(now, count);
                    }
                }
                return Ok(AfterCall::Returned { wall_passed: false });
            }
            id if returns_at_once(id) || !code_remains => {
                return Ok(AfterCall::Returned { wall_passed: false })
            }
            _ => self.read_clock(count),
        };
        Ok(AfterCall::Returned {
            wall_passed: now.wrapping_sub(slice.start_ms) >= slice.limits.wall_ms,
        })
    }

    /// What an untimed entry does with a cursor that timed slices have used.
    ///
    /// The stuck-clock counts are forgotten: an untimed run does not keep
    /// them, so a later timed slice starts them again. A run left inside a
    /// sleep sleeps the rest of it at once, so that no sleep is cut short.
    pub(crate) fn leave_timing(&mut self, cursor: &mut RunCursor) -> Result<(), RuntimeError> {
        // Removing this changes nothing a test can see: the next timed slice
        // entry reads the clock, and a clock that moved during the untimed
        // run restarts the counts anyway.
        cursor.clock.stuck = None;
        let Some(owed) = cursor.clock.owed.take() else {
            return Ok(());
        };
        let elapsed = self.hal.now_ms().wrapping_sub(owed.start_ms);
        let left = u32::from(owed.duration_ms).saturating_sub(elapsed) as u16;
        if left == 0 {
            return Ok(());
        }
        self.hal.sleep_ms(left).map_err(|error| RuntimeError {
            ip: owed.ip,
            kind: hal_error_kind(error),
        })
    }
}

/// What a slice's entry found.
pub(crate) enum TimedEntry {
    /// An owed sleep is still not over: nothing may run.
    Asleep,
    /// Run for at most `budget` instructions, unless an owed sleep that just
    /// ended used up the wall time (`woke_late`) and code remains.
    Run { budget: u32, woke_late: bool },
}

pub(crate) enum AfterCall {
    /// A long sleep was started and is not over.
    SleepOwed,
    Returned {
        wall_passed: bool,
    },
}

#[cfg(test)]
mod tests {
    extern crate std;

    #[cfg(not(feature = "fast-form"))]
    use super::{Dispatch, DISPATCH_FORM};
    use super::{DISPATCH_SOURCE_HASH, FAST_SOURCE_HASH};
    use std::vec::Vec;

    /// The code between each pair of markers, hashed with 64-bit FNV-1a:
    /// lines that are only a comment or blank are skipped, and runs of white
    /// space count as one space. Returns the hash and the number of marked
    /// regions.
    fn hash_marked(sources: &[&str]) -> (u64, usize) {
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut inside = false;
        let mut regions = 0;
        for line in sources.iter().flat_map(|source| source.lines()) {
            match line.trim_start() {
                l if l.starts_with("// dispatch-form: begin") => {
                    assert!(!inside, "nested marker");
                    inside = true;
                    regions += 1;
                }
                "// dispatch-form: end" => {
                    assert!(inside, "end without begin");
                    inside = false;
                }
                l if inside && !l.is_empty() && !l.starts_with("//") => {
                    let words = l.split_whitespace().collect::<Vec<_>>().join(" ");
                    // The newline is hashed too, whatever the checkout wrote.
                    for byte in words.bytes().chain(*b"\n") {
                        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
                    }
                }
                _ => {}
            }
        }
        assert!(!inside, "unclosed marker");
        (hash, regions)
    }

    #[test]
    fn the_dispatch_loop_is_the_one_its_form_names() {
        let (hash, regions) = hash_marked(&[include_str!("lib.rs"), include_str!("timed.rs")]);
        assert_eq!(regions, 3);
        assert_eq!(
            hash, DISPATCH_SOURCE_HASH,
            "{hash:#x}; see DISPATCH_SOURCE_HASH"
        );
    }

    #[test]
    fn the_fast_loop_is_the_one_its_form_names() {
        let (hash, regions) = hash_marked(&[
            include_str!("fast/run.rs"),
            include_str!("fast/op.rs"),
            include_str!("fast/translate.rs"),
        ]);
        assert_eq!(regions, 5);
        assert_eq!(hash, FAST_SOURCE_HASH, "{hash:#x}; see FAST_SOURCE_HASH");
    }

    /// The other half of the fast suite's check: a build without the fast form
    /// names the stack interpreter, written out rather than worked out.
    #[cfg(not(feature = "fast-form"))]
    #[test]
    fn a_build_without_the_fast_form_says_so() {
        assert_eq!(DISPATCH_FORM.dispatch, Dispatch::Interpreter2);
    }

    #[test]
    fn only_a_change_of_code_inside_the_markers_changes_the_hash() {
        let before = "a\n// dispatch-form: begin x\nb c\n// dispatch-form: end\nz\n";
        let hash = |text: &str| hash_marked(&[text]);
        assert_eq!(hash(before), hash(&before.replace('z', "w")));
        assert_eq!(hash(before), hash(&before.replace("b c", "  b   c")));
        assert_eq!(hash(before), hash(&before.replace("b c", "// why\n\nb c")));
        assert_ne!(hash(before), hash(&before.replace("b c", "b2 c")));
        assert_ne!(hash(before), hash(&before.replace("b c", "bc")));
    }
}
