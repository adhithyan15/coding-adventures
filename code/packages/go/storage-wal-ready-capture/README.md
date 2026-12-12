# Go storage WAL Ready capture

`Capture` validates the requested portable epoch, captures and selects the two
checkpoint slots, then refuses Resetting or a Ready epoch mismatch before it
reads the WAL. A matching Ready record admits one full physical-order capture
of the legacy WAL reservation. The scan is detached, and its ordinary redo
images are owned. Empty, full, and clean vacant-suffix scans are returned. A
damaged tail is reported as the existing `storagewalappend.DamagedTailError`
with its exact page and decoder cause. Other lower failures retain their
identities. All refusals return a zero snapshot; the operation performs no
writes or flushes.

The caller must hold one stable serialized interval across capture and the
subsequent planning or publication.

Run the commands in `BUILD` or `BUILD_windows`. A coverage-guided target is
available as
`go test -run '^$' -fuzz '^FuzzCaptureReadyWAL$' -fuzztime=100000x -parallel 1`.
