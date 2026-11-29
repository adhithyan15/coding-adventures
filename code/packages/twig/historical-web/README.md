# Historical Web HTTP/0.9 for Twig

`http09.tw` implements the bounded `http-0.9-twig-bounded` profile from
[HWEB24](../../../specs/HWEB24-http09-twig.md). It is Twig source executed by
the Rust `TwigVM`; it has no host parser, CLI, sockets, or external runtime
dependencies.

The three functions accept proper lists of integer octets:

- `http09-encode-request(address)` emits `GET SP address CRLF`.
- `http09-parse-request(wire)` accepts the exact `GET` request with LF or CRLF.
- `http09-decode-response(body)` returns the bounded ASCII body unchanged.

Each returns `[0]` on a profile failure or `[1, ...payload]` on success. The
address and body caps are 256 bytes; a complete request is capped at 262 bytes.
See HWEB24 for the precise byte ranges and input boundary.

To evaluate the source through the Rust VM from a Rust package, load
`http09.tw`, append a call expression to that source, and pass the combined
Twig source to `twig_vm::TwigVM::run`. For example, an address is represented
as an integer list such as `(cons 47 (cons 120 nil))`; the returned value is
the tagged integer list described above.
