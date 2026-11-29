# B+ root catalog page

This package stores the root page ID in a fixed-width catalog page. An all-zero page means uninitialized; an encoded ID of zero remains a present root. The first 32 bytes hold a DBRF frame with a DBRT payload, followed by zero-filled padding.

The codec validates the portable wire ID before narrowing it to `int64`, and delegates frame encoding, decoding, and checksums to the admitted pure record-frame package.

Run `sh BUILD` from this directory.
