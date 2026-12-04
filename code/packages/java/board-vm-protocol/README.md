# board-vm-protocol (Java)

Hardware-free BVM01 v1 wire codec for Java. It implements bounded frame,
CRC-16/CCITT-FALSE, COBS, ULEB128, string, and payload primitives described by
[BVM01](../../../specs/BVM01-board-vm-protocol.md) and consumes the shared
[BVM09 v1 frame corpus](../../../fixtures/board-vm/protocol/v1/README.md).

The package does not provide a transport, session, request scheduler, device
access, or high-level version negotiation. The frame message-type byte remains
opaque; unsupported frame protocol versions are rejected after CRC validation.

## Development

```bash
bash BUILD
```

The `runTests` JavaExec task runs the repository's TAP L0 test-bootstrap suite.
JaCoCo attaches to that exact task, records its execution data, and measures the
production package classes against the 95% line coverage threshold. Build output
uses `gradle-build/` to avoid collision with the repository's `BUILD` file.
