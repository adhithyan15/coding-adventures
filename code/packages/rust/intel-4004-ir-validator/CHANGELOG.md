# Changelog

- Accept `AND`.

- Accept `SUB`, `CMP_EQ`, `CMP_NE`, `CMP_LT` and `CMP_GT`.

- Accept `AND_IMM` (the back end lowers full-nibble masks and rejects others).

- Initial Rust port of the Intel 4004 IR validator.
