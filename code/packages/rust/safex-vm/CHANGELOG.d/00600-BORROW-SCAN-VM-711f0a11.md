### Changed - borrow the reference VM during a scan

The scan now uses the VM in its constructor result directly. Each call
still creates its own VM after admission, with the same fallible reservations,
metering and cleanup. No workspace cache or public API was added.
