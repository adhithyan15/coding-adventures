- A bounded, total codec, plus `write_frame` and `read_frame` (4-byte
  big-endian length, 1 byte to 1 MiB). Nested records use their owning
  crates' codecs: D18B bindings, D18C definitions, D18M messages, D18H
  headers, D18G grants and data-plane records.
