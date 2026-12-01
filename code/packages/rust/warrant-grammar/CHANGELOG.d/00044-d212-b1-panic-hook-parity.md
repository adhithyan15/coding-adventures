# Add B1 panic-hook parity controls

The B1 tuple-native filtered diagnostic compares the production no-op panic
hook with a deliberately allocating hook around the same registered panic
example. The test verifies one native call in each isolated child and restores
the previous hook before checking the outcome. The full-writer test also pins
the normalized panic row to one heap measurement, one bound check, and zero
bound violations.

This branch retains its existing raw `heap <= 128` Warrant bound and generated
harness; this test-only change does not regenerate either. On Linux, the
production hook passed and the deliberate 256-byte allocation exceeded the
same 128-byte bound. That A/B does not establish whether the default hook
caused the full macOS excess; native macOS validation remains necessary.
