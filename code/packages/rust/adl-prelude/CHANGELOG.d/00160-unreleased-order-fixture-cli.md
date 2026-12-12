Commit the exact six-input `adl-order.pif` candidate and add the bounded
`--order` CLI mode. The CLI output is checked against both `generate_order` and
the 5,239-byte fixture. Route that exact fixture to `rust/adl-prelude` as an
external reader/printer-test input. No pin, signature, or new order law is
added.
