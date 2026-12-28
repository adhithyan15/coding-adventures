# `@coding-adventures/board-vm-client`

Native TypeScript BVM01 protocol and host session client for Node.js. This is
the first slice of the SDK, not the full hardware development experience: it
provides bounded frame codecs, HELLO negotiation, PING/PONG, a correlated
CAPS_QUERY snapshot, an injected byte-transport seam, and an explicit TCP
adapter. It does not build or validate BVM1 modules, upload programs, run the VM, or
expose GPIO/peripheral builders; those remain outside this bounded prerequisite.
Standalone PROGRAM_BEGIN/CHUNK/END payload codecs are available for wire
construction and parsing, but they do not send requests or establish upload
semantics. They accept the complete u16/u32 payload field ranges, enforce
format 1, reject trailing bytes, and bound chunk copies against the encoded
ULEB length and selected frame payload limit.

```ts
import { BoardVmSession } from "@coding-adventures/board-vm-client";

const board = await BoardVmSession.connectTcp({
  host: "127.0.0.1",
  port: 9000,
  hostName: "my-typescript-tool",
  hostNonce: 0x12345678,
});
console.log(board.descriptor.boardName);
console.log(await board.queryCapabilities());
console.log(await board.ping(7));
await board.close();
```

TCP opens only for the explicit caller-supplied host and port. There is no board
discovery or implicit target selection. The adapter is plain TCP without TLS;
use it only on a trusted network. Production code requires no Rust bridge or
third-party runtime dependency.

`queryCapabilities()` sends one empty, correlated CAPS_QUERY and returns a
frozen snapshot that preserves descriptor order, duplicate IDs, and all flag
bits. The CAPS_REPORT encoder accepts only a primitive boolean for `supportsStoreProgram` and checks the declared descriptor count against the six-byte minimum before inspecting descriptor entries. At the default 4096-byte bound, 683 entries are rejected before traversal; the 682-entry boundary is then subject to dense-own-element checks.

A new query invalidates the prior snapshot before dispatch. A valid,
correlated CAPS ERROR becomes a typed `BoardVmRemoteError` and leaves the
session open; malformed responses, timeout, EOF, or transport failure close
the session. Requests are single-flight and have no automatic retries.

The session defaults to a 4096-byte maximum payload, validates IDs/types/
directions and field ranges, and closes the transport after timeout, EOF,
malformed response, or transport failure.
Standalone codecs accept a caller-selected bound through the BVM01 u16 payload
limit, including the shared corpus's 16,384-byte ULEB boundary vectors.
Frame, payload, and COBS decode paths snapshot byte inputs at their validated
size. Views backed by a resizable `ArrayBuffer`, growable `SharedArrayBuffer`,
or detached backing store are rejected with a typed error; fixed-size shared
views are accepted. COBS decoders reject literal zero bytes inside the encoded
block; the wire delimiter is handled separately.
Byte input is accepted only when the Node runtime exposes the backing-store
state getters needed to distinguish fixed and live storage; package validation
uses the repository-pinned Node 22.23.5 runtime.
Byte snapshots use intrinsic view bounds and do not consult caller-owned
typed-array subclass properties or `Symbol.species`; option records backed by
Proxies are rejected before reflective enumeration.

## Validation

Run `npm test` for package tests or `npm run test:coverage` for Node's built-in
V8 coverage scoped to emitted `dist/*.js` sources. The test suite consumes the
supported CRC/raw/frame/HELLO/PING/PONG rows from the language-neutral BVM09
fixture, including all capability, CAPS header, and ERROR rows. CAPS tests cover exact payload round trips, malformed lengths/UTF-8/booleans, correlated remote errors, refresh invalidation, overlap, and late responses, alongside bounded parser matrices and local TCP lifecycle tests.
The suite also consumes the eleven BVM09 PROGRAM_BEGIN/CHUNK/END payload rows.
Those codec tests do not imply a module parser, upload session operation, or
CRC verification.

The suite is deterministic; fuzzing is deferred. Coverage is a measurement, not
a proof or release-tier claim.
