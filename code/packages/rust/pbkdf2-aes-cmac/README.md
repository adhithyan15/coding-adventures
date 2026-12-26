# coding_adventures_pbkdf2_aes_cmac

PBKDF2 (RFC 8018) with AES-CMAC-PRF-128 (RFC 4615) as its pseudo-random
function: a passphrase becomes a key, slowly on purpose. The best known use is
the commissioning key (PSKc) of a low-power mesh network.

`no_std`, no allocation, no I/O.

## Where it fits

This is brick C2's PBKDF2 use in the radio stacks spec (RAD00). The CMAC and the
PRF come from [`aes-cmac`](../aes-cmac).

It is a crate of its own, and not a fourth function of
[`pbkdf2`](../pbkdf2), because that crate's loop is private, allocates, needs
`std`, wipes nothing and accepts a single iteration; and adding AES there would
pull it into `pbkdf2`'s dependents.

## Use

```rust
use coding_adventures_pbkdf2_aes_cmac::derive;

// The salt of a PSKc: "Thread" || extended PAN id || network name.
let salt = [&b"Thread"[..], &[0, 1, 2, 3, 4, 5, 6, 7], b"Test Network"].concat();
let mut pskc = [0u8; 16];
derive(b"12SECRETPASSWORD34", &salt, 16_384, &mut pskc).unwrap();
assert_eq!(pskc[..4], [0xc3, 0xf5, 0x93, 0x68]);
```

The output goes into the caller's array; the caller wipes it. A protocol's own
rules about the passphrase (its length range, its encoding) are the caller's to
check.

## Limits

| | accepted |
|---|---|
| password | 1 to 1024 bytes |
| salt | 8 to 1024 bytes |
| iterations | 1,000 to 10,000,000 |
| output | 1 to 64 bytes |

Anything else is a typed `Pbkdf2Error`, and the output is not written. The error
holds no input. The crate has no type that holds a password or a key, so there
is nothing of either to print.

A password that is not 16 bytes long is first turned into 16 bytes by the PRF,
so it derives the same key as that 16-byte value would (RFC 4615).

## Vectors

Neither RFC 8018 nor RFC 4615 gives a vector for the combination. The published
ones used are the three PSKc answers in the OpenThread unit test
`tests/unit/test_pskc.cpp` (16384 iterations, 16 bytes of output), one of which
it calls the example in the specification; they are second-hand. Other lengths
and counts are cross-checked against `tests/reference/pbkdf2_openssl.py`, a
loop written separately over OpenSSL's CMAC.

## Properties

Each has a deliberate defect that its test must catch.

| | property |
|---|---|
| PB-P1 | every step of the chain is XORed into the block |
| PB-P2 | blocks are numbered from 1 |
| PB-P3 | exactly the asked number of iterations is done |
| PB-P4 | a 16-byte password is the PRF key; any other is derived |
| PB-P5 | every output byte is written, a short last block included |
| PB-P6 | fewer than 1,000 iterations are refused |
| PB-P7 | each ceiling is enforced |
| PB-P8 | a refused call writes nothing |

## Constant-time statement

**Unreviewed**, and nothing about timing was measured for this crate.

By reading the source: the branches and loop counts here depend on the lengths
of the password, salt and output and on the iteration count, all taken as
public (a password of exactly 16 bytes takes a shorter path, so whether it is
16 bytes long shows). No branch or index here depends on password, key or
chain bytes. The block cipher work is `aes-cmac` on the fixed-work AES block;
see its README for what was and was not checked there.

The PRF key and the chain values held by this crate are wiped. Copies the
compiler makes, including values returned by `aes-cmac`, are not.

## Testing

```sh
cargo test -p coding_adventures_pbkdf2_aes_cmac
```
