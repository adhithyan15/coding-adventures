# cas-addresses-v1

Shared address vectors proving every CAS02 lane hashes identically: each
case pins an input to its SHA-256 address. Ground truth is Python hashlib
via `generate.py`, independent of all lanes. Consumers (Dart so far, more
lanes to follow) hash each input with their own SHA-256 and store through
their own `VerifiedCAS`, asserting the same hex.

`input_utf8` carries printable inputs verbatim; `input_base64` carries raw
bytes. Vectors are frozen: new cases mean a new family version, never edits
here.
