# `@coding-adventures/board-vm-client`

Native TypeScript BVM01 protocol and host session client for Node.js. This is
the first slice of the SDK, not the full hardware development experience: it
provides bounded frame codecs, HELLO negotiation, PING/PONG, an injected
byte-transport seam, and an explicit TCP adapter. It does not build bytecode,
upload programs, run the VM, or expose GPIO/peripheral builders; those belong to
the planned 03b slice.

```ts
import { BoardVmSession } from "@coding-adventures/board-vm-client";

const board = await BoardVmSession.connectTcp({
  host: "127.0.0.1",
  port: 9000,
  hostName: "my-typescript-tool",
  hostNonce: 0x12345678,
});
console.log(board.descriptor.boardName);
console.log(await board.ping(7));
await board.close();
```

TCP opens only for the explicit caller-supplied host and port. There is no board
discovery or implicit target selection. The adapter is plain TCP without TLS;
use it only on a trusted network. Production code requires no Rust bridge or
third-party runtime dependency.

The session defaults to a 4096-byte maximum payload, allows one in-flight
request, validates IDs/types/directions and field ranges, and closes the
transport after timeout, EOF, malformed response, or transport failure.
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
fixture and includes bounded parser matrices plus local TCP lifecycle tests.
The suite is deterministic; fuzzing is deferred. Coverage is a measurement, not
a proof or release-tier claim.
