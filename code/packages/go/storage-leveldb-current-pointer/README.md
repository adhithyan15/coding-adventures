# Storage LevelDB Current Pointer

This package encodes and decodes the bounded contents of a LevelDB 1.23
`CURRENT` file. `Encode` writes the canonical descriptor basename followed by
one newline. `Decode` accepts at most 64 bytes and preserves the exact accepted
descriptor spelling, including leading zeroes. It performs no file access.
