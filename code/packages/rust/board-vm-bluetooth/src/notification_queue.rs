use crate::BluetoothTransportError;
use std::collections::VecDeque;

#[cfg(any(target_os = "macos", test))]
pub(crate) const MAX_NOTIFICATION_BYTES: usize = 4096;
#[cfg(any(target_os = "macos", test))]
pub(crate) const MAX_QUEUED_NOTIFICATION_BYTES: usize = 4096;
#[cfg(any(target_os = "macos", test))]
pub(crate) const MAX_QUEUED_NOTIFICATION_ITEMS: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NotificationQueueLimits {
    pub(crate) item_bytes: usize,
    pub(crate) queued_bytes: usize,
    pub(crate) items: usize,
}

impl NotificationQueueLimits {
    #[cfg(any(target_os = "macos", test))]
    pub(crate) const PRODUCTION: Self = Self {
        item_bytes: MAX_NOTIFICATION_BYTES,
        queued_bytes: MAX_QUEUED_NOTIFICATION_BYTES,
        items: MAX_QUEUED_NOTIFICATION_ITEMS,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NotificationReservation {
    id: u64,
    generation: u64,
    length: usize,
}

enum NotificationSlot {
    Pending(NotificationReservation),
    Ready(Vec<u8>),
}

pub(crate) struct NotificationQueue {
    items: VecDeque<NotificationSlot>,
    queued_bytes: usize,
    limits: NotificationQueueLimits,
    terminal_overflow: bool,
    closed: bool,
    generation: u64,
    next_id: u64,
}

impl NotificationQueue {
    pub(crate) fn new(limits: NotificationQueueLimits) -> Self {
        Self {
            items: VecDeque::new(),
            queued_bytes: 0,
            limits,
            terminal_overflow: false,
            closed: false,
            generation: 0,
            next_id: 0,
        }
    }

    /// Reserve FIFO position and all queue credits before a caller performs
    /// any foreign byte access or copy.
    pub(crate) fn reserve(
        &mut self,
        length: usize,
    ) -> Result<NotificationReservation, BluetoothTransportError> {
        if self.terminal_overflow {
            return Err(BluetoothTransportError::FrameTooLarge);
        }
        if self.closed {
            return Err(BluetoothTransportError::Link);
        }

        let Some(queued_bytes) = self.queued_bytes.checked_add(length) else {
            return self.latch_overflow();
        };
        if length > self.limits.item_bytes
            || self.items.len() >= self.limits.items
            || queued_bytes > self.limits.queued_bytes
        {
            return self.latch_overflow();
        }

        let Some(id) = self.next_id.checked_add(1) else {
            return self.latch_overflow();
        };
        self.next_id = id;
        let reservation = NotificationReservation {
            id,
            generation: self.generation,
            length,
        };
        self.items.push_back(NotificationSlot::Pending(reservation));
        self.queued_bytes = queued_bytes;
        Ok(reservation)
    }

    /// Check that a reservation survived nested callback delivery.
    pub(crate) fn is_reserved(&self, reservation: NotificationReservation) -> bool {
        !self.terminal_overflow
            && !self.closed
            && reservation.generation == self.generation
            && self.items.iter().any(
                |slot| matches!(slot, NotificationSlot::Pending(active) if *active == reservation),
            )
    }

    /// Fill a reserved FIFO slot without changing its already-accounted
    /// credits. A stale reservation cannot restore data after overflow.
    pub(crate) fn commit(
        &mut self,
        reservation: NotificationReservation,
        notification: Vec<u8>,
    ) -> Result<(), BluetoothTransportError> {
        if self.terminal_overflow {
            return Err(BluetoothTransportError::FrameTooLarge);
        }
        if self.closed {
            return Err(BluetoothTransportError::Link);
        }
        if notification.len() != reservation.length {
            self.cancel(reservation);
            return Err(BluetoothTransportError::Link);
        }
        let Some(slot) = self.items.iter_mut().find(
            |slot| matches!(slot, NotificationSlot::Pending(active) if *active == reservation),
        ) else {
            return Err(BluetoothTransportError::Link);
        };
        *slot = NotificationSlot::Ready(notification);
        Ok(())
    }

    /// Release one reservation whose foreign data could not be copied.
    pub(crate) fn cancel(&mut self, reservation: NotificationReservation) -> bool {
        if reservation.generation != self.generation || self.terminal_overflow || self.closed {
            return false;
        }
        let Some(index) = self.items.iter().position(
            |slot| matches!(slot, NotificationSlot::Pending(active) if *active == reservation),
        ) else {
            return false;
        };
        self.items.remove(index);
        self.queued_bytes -= reservation.length;
        true
    }

    fn latch_overflow(&mut self) -> Result<NotificationReservation, BluetoothTransportError> {
        self.terminal_overflow = true;
        self.closed = true;
        self.items.clear();
        self.queued_bytes = 0;
        self.generation = self.generation.checked_add(1).unwrap_or(self.generation);
        Err(BluetoothTransportError::FrameTooLarge)
    }

    /// Invalidate pending tokens and release all credits during link teardown.
    /// The closed bit prevents a generation wrap from making an old token live.
    pub(crate) fn invalidate(&mut self) {
        self.closed = true;
        self.items.clear();
        self.queued_bytes = 0;
        self.generation = self.generation.checked_add(1).unwrap_or(self.generation);
    }

    #[cfg(test)]
    fn admit_with(
        &mut self,
        length: usize,
        copy: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Result<(), BluetoothTransportError> {
        let reservation = self.reserve(length)?;
        // Empty notifications are FIFO items but Foundation may return a null
        // NSData.bytes pointer for them, so they never call the copy provider.
        if length == 0 {
            return self.commit(reservation, Vec::new());
        }
        if let Some(bytes) = copy() {
            self.commit(reservation, bytes)
        } else {
            self.cancel(reservation);
            Ok(())
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn has_items(&self) -> bool {
        matches!(self.items.front(), Some(NotificationSlot::Ready(_)))
    }

    pub(crate) fn pop_front(&mut self) -> Option<Vec<u8>> {
        if !matches!(self.items.front(), Some(NotificationSlot::Ready(_))) {
            return None;
        }
        let item = match self.items.pop_front()? {
            NotificationSlot::Ready(item) => item,
            NotificationSlot::Pending(reservation) => {
                self.items
                    .push_front(NotificationSlot::Pending(reservation));
                return None;
            }
        };
        self.queued_bytes -= item.len();
        Some(item)
    }

    pub(crate) fn terminal_error(&self) -> Option<BluetoothTransportError> {
        self.terminal_overflow
            .then_some(BluetoothTransportError::FrameTooLarge)
    }

    #[cfg(test)]
    fn queued_bytes(&self) -> usize {
        self.queued_bytes
    }

    #[cfg(test)]
    fn queued_items(&self) -> usize {
        self.items.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn queue() -> NotificationQueue {
        NotificationQueue::new(NotificationQueueLimits {
            item_bytes: 4,
            queued_bytes: 6,
            items: 2,
        })
    }

    fn counted_copy<'a>(
        calls: &'a Cell<usize>,
        bytes: &'a [u8],
    ) -> impl FnOnce() -> Option<Vec<u8>> + 'a {
        move || {
            calls.set(calls.get() + 1);
            Some(bytes.to_vec())
        }
    }

    #[test]
    fn admits_exact_boundaries_and_preserves_fifo_while_releasing_credits() {
        let mut queue = queue();
        let calls = Cell::new(0);
        queue.admit_with(4, counted_copy(&calls, b"abcd")).unwrap();
        queue.admit_with(2, counted_copy(&calls, b"ef")).unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(queue.queued_bytes(), 6);
        assert_eq!(queue.queued_items(), 2);

        assert_eq!(queue.pop_front().as_deref(), Some(&b"abcd"[..]));
        assert_eq!(queue.queued_bytes(), 2);
        queue.admit_with(4, counted_copy(&calls, b"ghij")).unwrap();
        assert_eq!(queue.pop_front().as_deref(), Some(&b"ef"[..]));
        assert_eq!(queue.pop_front().as_deref(), Some(&b"ghij"[..]));
        assert_eq!(queue.pop_front(), None);
        assert_eq!(queue.queued_bytes(), 0);
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(calls.get(), 3);
    }

    #[test]
    fn per_item_overflow_is_terminal_and_precedes_copy() {
        let mut queue = queue();
        let calls = Cell::new(0);
        assert_eq!(
            queue.admit_with(5, counted_copy(&calls, b"12345")),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(calls.get(), 0);
        assert_eq!(
            queue.terminal_error(),
            Some(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(
            queue.admit_with(1, counted_copy(&calls, b"x")),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn aggregate_overflow_clears_queued_values_before_copy() {
        let mut queue = queue();
        let calls = Cell::new(0);
        queue.admit_with(4, counted_copy(&calls, b"abcd")).unwrap();
        assert_eq!(
            queue.admit_with(3, counted_copy(&calls, b"efg")),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(queue.queued_bytes(), 0);
        assert_eq!(queue.pop_front(), None);
    }

    #[test]
    fn item_count_overflow_counts_empty_notifications_without_copying() {
        let mut queue = queue();
        let calls = Cell::new(0);
        queue.admit_with(0, counted_copy(&calls, b"")).unwrap();
        queue.admit_with(0, counted_copy(&calls, b"")).unwrap();
        assert_eq!(calls.get(), 0);
        assert_eq!(queue.queued_items(), 2);
        assert_eq!(
            queue.admit_with(0, counted_copy(&calls, b"")),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(calls.get(), 0);
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(queue.queued_bytes(), 0);
    }

    #[test]
    fn empty_notification_is_fifo_and_consumes_only_item_credit() {
        let mut queue = queue();
        let calls = Cell::new(0);
        queue.admit_with(0, counted_copy(&calls, b"")).unwrap();
        queue.admit_with(3, counted_copy(&calls, b"xyz")).unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(queue.queued_bytes(), 3);
        assert_eq!(queue.pop_front(), Some(Vec::new()));
        assert_eq!(queue.pop_front(), Some(b"xyz".to_vec()));
        assert_eq!(queue.queued_bytes(), 0);
    }

    #[test]
    fn checked_aggregate_addition_rejects_overflow_before_copy() {
        let mut queue = NotificationQueue::new(NotificationQueueLimits {
            item_bytes: usize::MAX,
            queued_bytes: usize::MAX,
            items: 2,
        });
        let calls = Cell::new(0);
        queue.admit_with(1, counted_copy(&calls, b"x")).unwrap();
        assert_eq!(
            queue.admit_with(usize::MAX, counted_copy(&calls, &[])),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(calls.get(), 1);
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(queue.queued_bytes(), 0);
    }

    #[test]
    fn nested_reservations_preserve_reservation_fifo_when_commits_finish_out_of_order() {
        let mut queue = queue();
        let first = queue.reserve(2).unwrap();
        let second = queue.reserve(1).unwrap();

        queue.commit(second, b"B".to_vec()).unwrap();
        assert_eq!(queue.pop_front(), None);
        queue.commit(first, b"AA".to_vec()).unwrap();

        assert_eq!(queue.pop_front(), Some(b"AA".to_vec()));
        assert_eq!(queue.pop_front(), Some(b"B".to_vec()));
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(queue.queued_bytes(), 0);
    }

    #[test]
    fn nested_overflow_invalidates_outer_reservation_before_copy_or_commit() {
        let mut queue = queue();
        let copied = Cell::new(0);
        let outer = queue.reserve(4).unwrap();
        assert!(queue.is_reserved(outer));

        assert_eq!(
            queue.reserve(3),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert!(!queue.is_reserved(outer));
        if queue.is_reserved(outer) {
            copied.set(copied.get() + 1);
        }
        assert_eq!(copied.get(), 0);
        assert_eq!(
            queue.commit(outer, b"late".to_vec()),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(queue.queued_bytes(), 0);
    }

    #[test]
    fn teardown_invalidation_rejects_pending_tokens_and_new_admissions() {
        let mut queue = queue();
        let reservation = queue.reserve(2).unwrap();
        queue.invalidate();

        assert!(!queue.is_reserved(reservation));
        assert!(!queue.cancel(reservation));
        assert_eq!(
            queue.commit(reservation, b"late".to_vec()),
            Err(BluetoothTransportError::Link)
        );
        assert_eq!(queue.reserve(1), Err(BluetoothTransportError::Link));
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(queue.queued_bytes(), 0);
        assert_eq!(queue.terminal_error(), None);
    }

    #[test]
    fn cancelled_null_copy_reservation_restores_fifo_credits() {
        let mut queue = queue();
        let missing = queue.reserve(4).unwrap();
        let retained = queue.reserve(2).unwrap();

        assert!(queue.cancel(missing));
        assert!(queue.is_reserved(retained));
        queue.commit(retained, b"ok".to_vec()).unwrap();
        assert_eq!(queue.pop_front(), Some(b"ok".to_vec()));
        assert_eq!(queue.queued_items(), 0);
        assert_eq!(queue.queued_bytes(), 0);
        assert!(!queue.cancel(missing));
    }

    #[test]
    fn production_limits_preserve_one_frame_and_worst_case_fragmentation() {
        let mut whole_frame = NotificationQueue::new(NotificationQueueLimits::PRODUCTION);
        let calls = Cell::new(0);
        // The language-core native BLE wire-frame buffer is independently
        // fixed at 4096 bytes; keep this fixture literal so shrinking the
        // production limit cannot shrink the test input with it.
        let frame = vec![0x5a; 4096];
        whole_frame
            .admit_with(frame.len(), counted_copy(&calls, &frame))
            .unwrap();
        assert_eq!(calls.get(), 1);
        assert_eq!(whole_frame.pop_front(), Some(frame));

        let mut oversized = NotificationQueue::new(NotificationQueueLimits::PRODUCTION);
        let too_large = vec![0x5a; 4097];
        assert_eq!(
            oversized.admit_with(too_large.len(), counted_copy(&calls, &too_large)),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(calls.get(), 1);

        let mut one_byte_chunks = NotificationQueue::new(NotificationQueueLimits::PRODUCTION);
        for index in 0..4096 {
            let byte = index as u8;
            one_byte_chunks.admit_with(1, || Some(vec![byte])).unwrap();
        }
        assert_eq!(one_byte_chunks.queued_items(), 4096);
        assert_eq!(one_byte_chunks.queued_bytes(), 4096);
        for index in 0..4096 {
            assert_eq!(one_byte_chunks.pop_front(), Some(vec![index as u8]));
        }
        assert_eq!(one_byte_chunks.queued_items(), 0);

        let mut empty_flood = NotificationQueue::new(NotificationQueueLimits::PRODUCTION);
        for _ in 0..4096 {
            empty_flood
                .admit_with(0, || panic!("empty notification copied"))
                .unwrap();
        }
        assert_eq!(
            empty_flood.admit_with(0, || panic!("overflow copied")),
            Err(BluetoothTransportError::FrameTooLarge)
        );
        assert_eq!(empty_flood.queued_items(), 0);
    }
}
