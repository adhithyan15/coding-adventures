# BT03 — Bluetooth debugging: traces, captures, decoding, replay

Parent: [BT00](BT00-bluetooth-overview.md). Status: **specified only**.

The question at a site is "what did the printer get and what did it say?". One
decoder answers it for our own traces and for captures made by other tools.

```text
 our code ── Tracing wrapper ──> trace file ──┐
 btmon (Linux)        ──> btsnoop ────────────┼──> bt-decode ──> one event list ──> text, filter
 phone HCI snoop log  ──> btsnoop ────────────┘                        └──> replay peer (fake)
```

> References to PRN15, PRN16, PRN25, PRN28 to PRN31 and DIO08, DIO11, DIO12 are
> to application-level specs that are not part of this set.

## Recorder at the trait boundary

`TracingCentral`, `TracingGatt`, `TracingServer`, `TracingByteLink` each wrap an
injected implementation of the same trait and write to an injected `TraceSink`.
Nothing is patched; turning tracing on is choosing the wrapper in `main`.

One record: sequence, `mono-clock` ticks, epoch, operation, phase (begin or
end), peer alias, characteristic, length, value (if captured), outcome. A
binary, length-prefixed format with a magic and version; bounded ring in memory
(default 1 MiB) or a capped file; a full sink drops the oldest and counts the
drops. A sink failure never changes the operation's result.

### Redaction

* **Default: no values.** Operations, lengths, timing and errors only.
* Values are captured per characteristic, switched on by a person for a session.
* Characteristics a protocol marks secret are never captured; the DIO12 bridge
  records types and lengths only.
* Peer addresses and names are replaced by per-file aliases.
* HCI captures contain **link keys and pairing keys** in certain commands and
  events. Import and export blank them by default, and a capture file is treated
  as a secret.

## `bt-decode`

Built on the table-driven `command-stream` engine (BIN00)
(records, bit fields, TLV trees; bounded, total). BIN00 is on its own branch
until merged. Layers, each a separate table set:

| Layer | Content |
|---|---|
| btsnoop | file header, record header (lengths, direction flags, drops, 64-bit timestamp), datalink type: unencapsulated HCI, UART (H4), Linux monitor |
| HCI | ACL data, and the few commands and events needed: connect, disconnect, MTU-relevant and encryption changes |
| L2CAP | reassembly from ACL fragments (bounded per connection); fixed channels for ATT, signalling, pairing; dynamic channels learned from signalling |
| ATT / GATT | every opcode; a handle-to-UUID map built from discovery traffic, or "handle 0x00NN" if the capture started late |
| RFCOMM | frames, multiplexer control, credit flow; the payload handed to a printer language decoder (`*-lang`, PRN26) |
| ours | `bt-msg` fragments and message types |

Numeric formats and opcodes come from the Bluetooth Core Specification and the
btsnoop format description; **each is verified against a real capture before it
is called supported**. Unknown items are shown as opaque bytes (lengths only if
redacted), never guessed. A truncated or lying capture yields errors and partial
output, not a panic or unbounded memory.

Sources: `btmon -w` on Linux; the developer-option HCI snoop log on Android;
other platforms' tools only if they export btsnoop (unverified).

## Replay

A `ReplayPeer` implements the fake peer from a trace or capture: it serves the
recorded GATT table and, on each write, emits the notifications that followed,
with recorded gaps on `SimClock`. A write that differs from the recording is
reported with its offset. This turns a field failure into a regression test.
Fault plans apply on top. Replay needs values, so it needs a value capture;
committed fixtures are synthetic or reviewed for secrets.

## `bt-tool`

| Command | Does |
|---|---|
| `scan [--service UUID]` | advertisements, with signal |
| `gatt <peer>` | services, characteristics, properties, MTU |
| `tail <peer> <characteristic>` | subscribe and print notifications, optionally decoded by a dialect |
| `write <peer> <characteristic> <hex>` | one write; asks for confirmation, since it acts on a device |
| `rfcomm <peer>` | open a channel and show bytes |
| `decode <file>` | a trace or btsnoop file |
| `replay <file>` | run a recorded peer |

Peers and addresses are shown only on the operator's terminal and not logged.

## Tests

Round trip of the trace format; fuzz on every decoder layer (E4, 100,000 cases);
hostile captures (lying lengths, endless L2CAP continuation, handle floods);
secret-absence on redacted output, including a capture with link keys (mutant:
redaction skipped); decode of the same session from our trace and from a capture
gives the same GATT operations.
