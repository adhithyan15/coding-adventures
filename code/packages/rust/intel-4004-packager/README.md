# intel-4004-packager

Rust Intel HEX packager for Intel 4004 binaries. It has no dependencies.

## Usage

```rust
use intel_4004_packager::{decode_hex, encode_hex};

let text = encode_hex(&[0xD5, 0xB2], 0)?;
assert_eq!(decode_hex(&text)?.binary, vec![0xD5, 0xB2]);
# Ok::<(), String>(())
```
