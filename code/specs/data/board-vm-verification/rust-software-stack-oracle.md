# Rust client software-stack literal oracle

This test specification does not adopt a BVM10 package verification profile.

## Purpose and boundary

This document defines one deterministic integration oracle for the public Rust client, a narrow raw-frame adapter, `LoopbackBoard`, `Runtime<FakeHal>`, and public FakeHal observations. It is pinned to upstream commit `a914ebfd062cad3afe6c13f8131bf59fa88a2857`. It describes only the isolated ten-package Rust component graph exercised on native Linux. It does not qualify physical hardware, electrical behavior, serial reliability, the full Rust workspace or upstream lockfile, BUILD/Warrant, Go/provider export, coverage, CVE status, or a release tier.

## Literal program and expected lifecycle

The fixed BVM1 module is:

```text
42 56 4D 31 01 01 04 00 1A 12 0D 12 01 40 01 20
11 40 02 13 FA 00 40 10 20 10 40 02 13 FA 00 40
10 30 EC 00
```

It is 36 bytes (26 code bytes) with independent IEEE CRC-32 `0xBAD6949E`. It opens output pin 13, writes HIGH, sleeps 250 ms, writes LOW, sleeps 250 ms, then jumps. The expected upload report is program 1, length 36, CRC `0xBAD6949E`; one PROGRAM_CHUNK carries offset zero and every literal byte.

HELLO with host nonce `0x01020304` returns version 1, board `loopback-uno-r4`, runtime `board-vm-loopback`, echoed nonce `0x01020304`, board nonce `0xB04D1001`, and maximum payload 256. CAPS reports program capacity 256, stack 8, handles 8, no store support, and ordered descriptors: (1,v1,flags1,`gpio.open`), (2,v1,flags1,`gpio.write`), (3,v1,flags1,`gpio.read`), (4,v1,flags1,`gpio.close`), (16,v1,flags1,`time.sleep_ms`), and (0x7001,v1,flags2,`program.ram_exec`).

A background run with flags `0x05`, instruction budget 14, and time budget 0 reports Running, 14 instructions, 500 ms, stack 1, one open handle, no returns. Its exact FakeHal events are Open(13,Output,token 1), Write(1,High), Sleep(250), Write(1,Low), Sleep(250). Empty legacy PING/PONG succeeds without changing the ledger or time; this does not establish the separate strict-four nonce profile. STOP reports Stopped, zero instructions, 500 ms, stack and handles zero, and appends only Close(1). A second run reports 1000 ms and repeats the trace with token 2. RESET_VM appends only Close(2); fresh idle reset and subsequent idle reset succeed without closing another handle.

## Finite protocol and runtime domains

The client is exercised against valid framed responses for all 256 selected-version bytes: only version 1 succeeds. HELLO nonce boundaries 0, 1, and u32::MAX succeed when echoed; all 32 one-bit mismatches against `0xA5C39E71` produce `HelloNonceMismatch`.

All 256 RUN status bytes are substituted into a fixed valid RUN_REPORT payload and passed through public `BoardVmClient::run`: bytes 0..=4 map to Halted, Running, Stopped, BudgetExceeded, and Faulted; 5..=255 produce typed UnsupportedValue errors.

All 256 GPIO mode bytes are exercised through public `Runtime::run_code`, because LoopbackBoard normalizes runtime failures. Modes 0..=1 open Input and Output. Modes 2..=3 are valid BVM02 modes that this FakeHal refuses with UnsupportedMode at instruction pointer 4. Bytes 4..=255 produce TypeMismatch at instruction pointer 4. Both refusal classes leave the HAL ledger empty. These observations characterize the selected runtime/FakeHal contract, not a physical board.

## Single-guard negative controls

Each control is a separate source copy with one production guard removed; the same seven-test integration target remains unchanged. A meaningful control requires exactly six tests to pass and the named test to fail at its stated assertion. A compile failure, timeout, unrelated failed test, or generic nonzero exit does not count.

- **CRC guard:** Delete the CRC comparison in `LoopbackBoard::handle_program_end` at `code/packages/rust/board-vm-loopback/src/lib.rs:421`. The valid literal upload remains a positive baseline. The changed-chunk test flips only module byte 10 after PROGRAM_BEGIN, retains the literal begin CRC, and lets the board acknowledge the changed chunk. The adapter records that actual board ACK in `board_responses`, then relays a separately encoded original ACK and records it in `responses` so the client's PROGRAM_END reaches the board's CRC guard. After the exchange returns, the top-level test `crc_guard_rejects_changed_chunk_at_program_end` asserts both recorded payloads, envelope preservation, the exact changed outgoing request, and the board's InvalidProgram error. The named test must fail at a panic diagnostic beginning `PROGRAM_END CRC guard rejects changed chunk: Ok(UploadReport`.
- **Legacy PONG length guard:** Delete the successful-payload length check in public `BoardVmClient::ping`. Empty legacy PING/PONG remains the positive witness. A transport shim injects one payload byte and recomputes the frame CRC. The named test `ping_rejects_nonempty_legacy_pong` expects Protocol(PayloadLengthMismatch); the mutant returns Ok(()) and fails that assertion. This covers only the legacy empty profile.
- **RESET_VM cleanup:** Delete the runtime cleanup call in the RESET_VM handler. The lifecycle includes a fresh idle reset, an active token-2 reset, and a subsequent idle reset. The named lifecycle test `literal_blink_stack_trace_ping_stop_and_reset` fails the exact ledger assertion `RESET_VM appends only Close(2)` because the active handle remains open.

From the Rust workspace root, the focused repository commands are:

```sh
cd code/packages/rust
cargo test --locked -p board-vm-client --test software_stack_oracle -- --nocapture
cargo test --locked --release -p board-vm-client --test software_stack_oracle -- --nocapture
```

These baseline commands do not execute the source mutants. Each mutant copy runs the same target in the isolated native Linux environment and retains raw outputs and exact assertion diagnostics.
