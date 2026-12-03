//! One-at-a-time write completion custody for the CoreBluetooth adapter.
//!
//! The CoreBluetooth completion selector has no operation token. This small
//! ledger therefore permits only one native write at a time and keeps its
//! state outside `RefCell<CoreBluetoothState>`, so a waiter can abandon a
//! flight even after a callback borrow conflict.

use crate::BluetoothTransportError;
use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WriteFlightId(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WriteOutcome {
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FlightState {
    Idle,
    Waiting(WriteFlightId),
    Abandoned(WriteFlightId),
    Completed(WriteFlightId, WriteOutcome),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartFlightError {
    Busy,
    Exhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompleteFlight {
    Waiting(WriteFlightId),
    Drained(WriteFlightId),
    Ignored,
}

/// The slot is deliberately independent of CoreBluetoothState's RefCell.
/// CoreBluetooth callbacks and link methods share the same `Rc` owner thread;
/// this `Cell` is not a cross-thread synchronization primitive.
pub(crate) struct WriteFlightLedger {
    next_id: Cell<u64>,
    state: Cell<FlightState>,
}

impl WriteFlightLedger {
    pub(crate) const fn new() -> Self {
        Self {
            next_id: Cell::new(1),
            state: Cell::new(FlightState::Idle),
        }
    }

    pub(crate) fn is_idle(&self) -> bool {
        self.state.get() == FlightState::Idle
    }

    pub(crate) fn begin(&self) -> Result<WriteFlightId, StartFlightError> {
        if !self.is_idle() {
            return Err(StartFlightError::Busy);
        }
        let id_value = self.next_id.get();
        let Some(next_id) = id_value.checked_add(1) else {
            return Err(StartFlightError::Exhausted);
        };
        let id = WriteFlightId(id_value);
        self.next_id.set(next_id);
        self.state.set(FlightState::Waiting(id));
        Ok(id)
    }

    /// The selector has no ID argument, so it captures only the single active
    /// flight. A completed flight cannot be claimed a second time.
    pub(crate) fn callback_id(&self) -> Option<WriteFlightId> {
        match self.state.get() {
            FlightState::Waiting(id) | FlightState::Abandoned(id) => Some(id),
            FlightState::Idle | FlightState::Completed(_, _) => None,
        }
    }

    pub(crate) fn complete(&self, id: WriteFlightId, outcome: WriteOutcome) -> CompleteFlight {
        match self.state.get() {
            FlightState::Waiting(active) if active == id => {
                self.state.set(FlightState::Completed(id, outcome));
                CompleteFlight::Waiting(id)
            }
            FlightState::Abandoned(active) if active == id => {
                self.state.set(FlightState::Idle);
                CompleteFlight::Drained(id)
            }
            _ => CompleteFlight::Ignored,
        }
    }

    pub(crate) fn take_completed(&self, id: WriteFlightId) -> Option<WriteOutcome> {
        match self.state.get() {
            FlightState::Completed(active, outcome) if active == id => {
                self.state.set(FlightState::Idle);
                Some(outcome)
            }
            _ => None,
        }
    }

    /// Retain the slot after an early waiter exit, or discard a completion
    /// when a higher-priority error won. No `RefCell` borrow is needed.
    pub(crate) fn abandon_or_discard(&self, id: WriteFlightId) -> bool {
        match self.state.get() {
            FlightState::Waiting(active) if active == id => {
                self.state.set(FlightState::Abandoned(id));
                true
            }
            FlightState::Abandoned(active) if active == id => true,
            FlightState::Completed(active, _) if active == id => {
                self.state.set(FlightState::Idle);
                true
            }
            _ => false,
        }
    }

    /// Undo a reservation when validation fails before the native send.
    pub(crate) fn cancel_unsent(&self, id: WriteFlightId) -> bool {
        if self.state.get() == FlightState::Waiting(id) {
            self.state.set(FlightState::Idle);
            true
        } else {
            false
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn invalidate(&self) {
        self.state.set(FlightState::Idle);
    }

    #[cfg(test)]
    fn set_next_id_for_test(&self, next_id: u64) {
        self.next_id.set(next_id);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IoWaitDecision {
    BorrowConflict,
    Terminal(BluetoothTransportError),
    CallbackError,
    WriteSucceeded,
    WriteFailed,
    Ready,
    Pending,
}

/// Shared production ordering for I/O waits. Notification overflow and
/// callback errors remain ahead of readiness, and a write result belongs to
/// its waiting writer rather than to a later operation.
pub(crate) fn classify_io_wait(
    borrow_conflict: bool,
    terminal: Option<BluetoothTransportError>,
    callback_error: bool,
    write_result: Option<WriteOutcome>,
    ready: bool,
) -> IoWaitDecision {
    if borrow_conflict {
        IoWaitDecision::BorrowConflict
    } else if let Some(error) = terminal {
        IoWaitDecision::Terminal(error)
    } else if callback_error {
        IoWaitDecision::CallbackError
    } else if let Some(result) = write_result {
        match result {
            WriteOutcome::Succeeded => IoWaitDecision::WriteSucceeded,
            WriteOutcome::Failed => IoWaitDecision::WriteFailed,
        }
    } else if ready {
        IoWaitDecision::Ready
    } else {
        IoWaitDecision::Pending
    }
}

/// Select an I/O outcome before consuming a one-shot callback error. A sticky
/// terminal queue error wins and leaves the lower-priority callback error in
/// custody for later inspection/consumption.
pub(crate) fn classify_io_wait_with_error(
    borrow_conflict: bool,
    terminal: Option<BluetoothTransportError>,
    callback_error: &mut Option<String>,
    write_result: Option<WriteOutcome>,
    ready: bool,
) -> IoWaitDecision {
    let decision = classify_io_wait(
        borrow_conflict,
        terminal,
        callback_error.is_some(),
        write_result,
        ready,
    );
    if decision == IoWaitDecision::CallbackError {
        callback_error.take();
    }
    decision
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn ledger_refuses_overlap_and_allocates_checked_unique_ids() {
        let ledger = WriteFlightLedger::new();
        let first = ledger.begin().unwrap();
        assert_eq!(first.0, 1);
        assert_eq!(ledger.begin(), Err(StartFlightError::Busy));
        ledger.complete(first, WriteOutcome::Succeeded);
        assert_eq!(ledger.take_completed(first), Some(WriteOutcome::Succeeded));
        let second = ledger.begin().unwrap();
        assert_eq!(second.0, 2);

        let exhausted = WriteFlightLedger::new();
        exhausted.set_next_id_for_test(u64::MAX);
        assert_eq!(exhausted.begin(), Err(StartFlightError::Exhausted));
        assert!(exhausted.is_idle());
    }

    #[test]
    fn only_the_waiting_flight_consumes_its_success_or_failure_once() {
        for outcome in [WriteOutcome::Succeeded, WriteOutcome::Failed] {
            let ledger = WriteFlightLedger::new();
            let id = ledger.begin().unwrap();
            assert_eq!(ledger.complete(id, outcome), CompleteFlight::Waiting(id));
            assert_eq!(ledger.callback_id(), None);
            assert_eq!(ledger.take_completed(id), Some(outcome));
            assert_eq!(ledger.take_completed(id), None);
            assert!(ledger.is_idle());
        }
    }

    #[test]
    fn stale_id_and_duplicate_completion_cannot_settle_a_different_flight() {
        let ledger = WriteFlightLedger::new();
        let old = ledger.begin().unwrap();
        ledger.abandon_or_discard(old);
        assert_eq!(
            ledger.complete(old, WriteOutcome::Succeeded),
            CompleteFlight::Drained(old)
        );

        let current = ledger.begin().unwrap();
        assert_eq!(
            ledger.complete(old, WriteOutcome::Failed),
            CompleteFlight::Ignored
        );
        assert_eq!(
            ledger.complete(current, WriteOutcome::Succeeded),
            CompleteFlight::Waiting(current)
        );
        assert_eq!(
            ledger.complete(current, WriteOutcome::Failed),
            CompleteFlight::Ignored
        );
        assert_eq!(
            ledger.take_completed(current),
            Some(WriteOutcome::Succeeded)
        );
        assert!(ledger.is_idle());

        // Reopening creates a new ledger, independent of any old callback.
        let reopened = WriteFlightLedger::new();
        assert!(reopened.is_idle());
        assert_eq!(reopened.callback_id(), None);
    }

    #[test]
    fn abandoned_flight_blocks_new_send_until_late_result_is_discarded() {
        for outcome in [WriteOutcome::Succeeded, WriteOutcome::Failed] {
            let ledger = WriteFlightLedger::new();
            let old = ledger.begin().unwrap();
            assert!(ledger.abandon_or_discard(old));
            assert_eq!(ledger.callback_id(), Some(old));
            assert_eq!(ledger.begin(), Err(StartFlightError::Busy));
            assert_eq!(ledger.complete(old, outcome), CompleteFlight::Drained(old));
            assert!(ledger.is_idle());
            let new = ledger.begin().unwrap();
            assert_ne!(new, old);
        }
    }

    #[test]
    fn higher_priority_exit_discards_a_completed_result_without_refcell_access() {
        let ledger = WriteFlightLedger::new();
        let id = ledger.begin().unwrap();
        assert_eq!(
            ledger.complete(id, WriteOutcome::Failed),
            CompleteFlight::Waiting(id)
        );
        assert!(ledger.abandon_or_discard(id));
        assert!(ledger.is_idle());
        assert_eq!(ledger.take_completed(id), None);
    }

    #[test]
    fn waiter_can_abandon_during_state_borrow_and_late_callback_drains_slot() {
        let ledger = WriteFlightLedger::new();
        let state = RefCell::new(());
        let id = ledger.begin().unwrap();
        let held = state.borrow_mut();

        // This is the operation performed on a callback-state borrow conflict:
        // the flight ledger is outside that RefCell and remains accessible.
        assert!(ledger.abandon_or_discard(id));
        drop(held);

        assert_eq!(
            ledger.complete(id, WriteOutcome::Failed),
            CompleteFlight::Drained(id)
        );
        assert!(ledger.is_idle());
    }

    #[test]
    fn unsent_reservation_cancellation_does_not_leave_an_abandoned_flight() {
        let ledger = WriteFlightLedger::new();
        let id = ledger.begin().unwrap();
        assert!(ledger.cancel_unsent(id));
        assert!(ledger.is_idle());
        let next = ledger.begin().unwrap();
        assert_ne!(next, id);
    }

    #[test]
    fn io_wait_order_preserves_conflict_and_terminal_priority_then_errors_before_ready() {
        let overflow = BluetoothTransportError::FrameTooLarge;
        assert_eq!(
            classify_io_wait(true, Some(overflow), true, Some(WriteOutcome::Failed), true),
            IoWaitDecision::BorrowConflict,
        );
        assert_eq!(
            classify_io_wait(
                false,
                Some(overflow),
                true,
                Some(WriteOutcome::Failed),
                true
            ),
            IoWaitDecision::Terminal(overflow),
        );
        assert_eq!(
            classify_io_wait(false, None, true, Some(WriteOutcome::Succeeded), true),
            IoWaitDecision::CallbackError,
        );
        assert_eq!(
            classify_io_wait(false, None, false, Some(WriteOutcome::Failed), true),
            IoWaitDecision::WriteFailed,
        );
        assert_eq!(
            classify_io_wait(false, None, false, Some(WriteOutcome::Succeeded), false),
            IoWaitDecision::WriteSucceeded,
        );
        assert_eq!(
            classify_io_wait(false, None, false, None, true),
            IoWaitDecision::Ready,
        );
        assert_eq!(
            classify_io_wait(false, None, false, None, false),
            IoWaitDecision::Pending,
        );
    }

    #[test]
    fn sticky_terminal_error_does_not_consume_lower_priority_callback_error() {
        let mut callback_error = Some("disconnect detail".to_string());
        assert_eq!(
            classify_io_wait_with_error(
                false,
                Some(BluetoothTransportError::FrameTooLarge),
                &mut callback_error,
                Some(WriteOutcome::Failed),
                true,
            ),
            IoWaitDecision::Terminal(BluetoothTransportError::FrameTooLarge),
        );
        assert_eq!(callback_error.as_deref(), Some("disconnect detail"));

        assert_eq!(
            classify_io_wait_with_error(false, None, &mut callback_error, None, true),
            IoWaitDecision::CallbackError,
        );
        assert_eq!(callback_error, None);
    }
}
