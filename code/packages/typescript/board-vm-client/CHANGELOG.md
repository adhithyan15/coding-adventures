# Changelog

## Unreleased

- Add an allocation-observed regression for oversized PROGRAM_CHUNK pre-copy rejection.
- Add a deterministic loopback TCP peer-reset regression for pending-read failure.
- Add deterministic TCP regressions for pending-read exclusion, invalid Uint16 writes, idempotent close, and clean EOF.
- Add standalone typed PROGRAM_BEGIN, PROGRAM_CHUNK, and PROGRAM_END payload
  codecs plus bounded chunk-size calculation. These payload codecs do not
  validate BVM1 modules or implement a session upload operation. The sizing
  helper returns no fit below the seven-byte empty-chunk overhead.
- Consume all eleven existing BVM09 ProgramBegin/ProgramChunk/ProgramEnd rows
  and add literal u16/u32, ULEB, size-boundary, and owned-byte tests.
- Add a correlated `queryCapabilities()` operation with strict CAPS_REPORT
  decoding, an owned immutable descriptor snapshot, and recoverable typed
  CAPS ERROR replies. Other malformed or failed exchanges remain fatal; HELLO
  and PING handling is unchanged.
- Consume all existing BVM09 capability, CAPS header, and ERROR rows without
  changing the shared corpus. Non-empty report cases compose those vectors with
  literal descriptors in tests.

## 0.1.0

- Add native TypeScript BVM01 frame codecs, typed HELLO/PING payloads, and a
  bounded single-flight session over injected transports or explicit TCP.
- Add deterministic BVM09 corpus, malformed-input, fragmentation, timeout,
  EOF, and cleanup tests. Program upload, execution, and hardware facade remain
  deferred to slice 03b.
- Pin COBS capacity behavior at pre-copy lower bounds, exact canonical output
  size, and decode ceilings; test every fifth-byte ULEB spelling against an
  independent BigInt expectation.
- Reject zero bytes inside COBS blocks and reject resizable, growable, or
  detached input backing stores before parsing or copying.
- Consume the shared BVM09 embedded-zero rejection vector in the TypeScript
  frame consumer.
- Keep the session single-flight guard active through typed response validation
  and synchronous closure after a malformed or mismatched PONG.
- Snapshot byte views using intrinsic offset/length bounds and a species-free
  copy; reject Proxy option records before reflection. The injected transport
  session applies the same intrinsic bounds before parsing received chunks.
- Write COBS code slots through one captured DataView setter and copy validated
  fields with captured `Object.defineProperty`, preserving exact wire bytes and
  ordinary own-property descriptors while clearing the current strict
  analyzer's four lexical CWE-1321 findings.
