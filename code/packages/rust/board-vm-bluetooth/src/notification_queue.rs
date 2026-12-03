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

pub(crate) struct NotificationQueue {
    items: VecDeque<Vec<u8>>,
    queued_bytes: usize,
    limits: NotificationQueueLimits,
    terminal_overflow: bool,
}

impl NotificationQueue {
    pub(crate) fn new(limits: NotificationQueueLimits) -> Self {
        Self {
            items: VecDeque::new(),
            queued_bytes: 0,
            limits,
            terminal_overflow: false,
        }
    }

    pub(crate) fn admit_with(
        &mut self,
        length: usize,
        copy: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Result<(), BluetoothTransportError> {
        if self.terminal_overflow {
            return Err(BluetoothTransportError::FrameTooLarge);
        }

        let queued_bytes = self.queued_bytes.checked_add(length);
        if length > self.limits.item_bytes
            || self.items.len() >= self.limits.items
            || queued_bytes.is_none_or(|total| total > self.limits.queued_bytes)
        {
            self.terminal_overflow = true;
            self.items.clear();
            self.queued_bytes = 0;
            return Err(BluetoothTransportError::FrameTooLarge);
        }

        // Empty notifications are ordered queue entries, but Foundation may
        // return a null NSData.bytes pointer for them, so never ask for bytes.
        let notification = if length == 0 {
            Some(Vec::new())
        } else {
            copy()
        };
        if let Some(notification) = notification {
            if notification.len() != length {
                return Ok(());
            }
            self.items.push_back(notification);
            self.queued_bytes = queued_bytes.expect("checked above");
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn has_items(&self) -> bool {
        !self.items.is_empty()
    }

    pub(crate) fn pop_front(&mut self) -> Option<Vec<u8>> {
        let item = self.items.pop_front()?;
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
