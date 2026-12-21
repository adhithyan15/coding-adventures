# board-vm-loopback

In-memory Board VM endpoint for exercising host/protocol/runtime behavior.

This crate is not a simulator for a real MCU. It is a deterministic fake board
that accepts BVM01 raw frames, stores uploaded BVM02 modules, executes them
through `board-vm-runtime`, and records GPIO/time effects for tests and future
SDK conformance fixtures. It applies board request-envelope admission before
dispatch: request IDs must be nonzero, response-direction flags and board-only
message tags are refused, and rejected frames cause no state change or response
frame.

The endpoint implements `RESET_VM` and STOP using the runtime's fallible cleanup
contract, so tests can observe error responses when a HAL resource cannot yet
be released.

## FakeHal event observer

`FakeHal` retains at most 128 events, in the order they were observed. When the buffer fills, it keeps the existing prefix and drops each newer event. Check `observer_overflowed()` and `dropped_event_count()` before treating `events()` as a complete trace.

`clear_events()` clears only the retained event slice; overflow and drop count remain until `reset_event_observer()` is called. Calls through `LoopbackBoard::fake_hal_mut()` use the same bounded observer. Recording limits do not change HAL results, token allocation, time advancement, or cleanup. This is a deterministic host test double, not a hardware simulator.

## PING endpoint behavior

The loopback endpoint supports legacy empty PING/PONG and exactly four nonce
bytes echoed unchanged. Other admitted PING payload lengths return InvalidFrame
without changing program, runtime, or fake-HAL state. This behavior describes
the Loopback test endpoint and does not establish support on other hardware.
