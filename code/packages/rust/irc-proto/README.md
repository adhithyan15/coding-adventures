# irc-proto

Pure IRC message parsing and serialization (RFC 1459). No I/O, no dependencies.

## Usage

```rust
use irc_proto::{parse, serialize, Message};

let msg = parse("NICK alice").unwrap();
assert_eq!(msg.command, "NICK");
let bytes = serialize(&msg).unwrap();
assert_eq!(bytes, b"NICK alice\r\n");
```

## Outbound safety

`serialize` returns an error, and never repairs, when a `Message` cannot be
written faithfully: CR, LF or NUL anywhere, a middle param that is empty, has a
space or starts with `:`, or a line over 512 bytes with its CRLF. U+2028 and
U+0085 are allowed; IRC does not split on them. See the amendment in
[irc-proto.md](../../../specs/irc-proto.md).

## Running tests

```bash
cargo test -p irc-proto
```
