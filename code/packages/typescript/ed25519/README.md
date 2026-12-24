# @coding-adventures/ed25519

Ed25519 digital signature algorithm (RFC 8032) implemented from scratch using JavaScript's native BigInt arithmetic.

## What is Ed25519?

Ed25519 is a high-speed, high-security digital signature scheme built on the twisted Edwards curve `-x^2 + y^2 = 1 + d*x^2*y^2` over the prime field GF(2^255 - 19). It provides:

- **128-bit security** (equivalent to ~3072-bit RSA)
- **Deterministic signatures** (no random nonce needed)
- **32-byte public keys** and **64-byte signatures**
- **Complete addition formula** (no special cases; this does not by itself make an implementation constant-time)

## Not constant-time: do not sign with real private keys on a server

The time `generateKeypair` and `sign` take depends on the secret key and nonce
(CWE-208, CWE-385). `scalarMul` adds a point only for the 1 bits of the secret,
and JavaScript `BigInt` arithmetic itself takes time that depends on the values,
so this cannot be fully fixed while the code uses `BigInt`.

Use this package for learning, tests and verification (which handles only
public data). Where an attacker could time signing with a private key that
matters, sign with a constant-time implementation instead, for example
`node:crypto` (`crypto.sign(null, message, privateKey)` with an Ed25519 key).

## How It Fits in the Stack

This package depends on `@coding-adventures/sha512` for:
- Key derivation (SHA-512 of seed)
- Deterministic nonce generation
- Challenge hash computation

## Usage

```typescript
import { generateKeypair, sign, verify } from "@coding-adventures/ed25519";

// Generate a keypair from a 32-byte seed
const seed = crypto.getRandomValues(new Uint8Array(32));
const { publicKey, secretKey } = generateKeypair(seed);

// Sign a message
const message = new TextEncoder().encode("Hello, world!");
const signature = sign(message, secretKey);

// Verify the signature
const valid = verify(message, signature, publicKey);
console.log(valid); // true
```

## API

### `generateKeypair(seed: Uint8Array): { publicKey: Uint8Array, secretKey: Uint8Array }`

Generate a keypair from a 32-byte seed. Returns a 32-byte public key and 64-byte secret key.

### `sign(message: Uint8Array, secretKey: Uint8Array): Uint8Array`

Sign a message with the secret key. Returns a 64-byte deterministic signature.

**Warning:** `sign` trusts the public key stored in `secretKey[32..64]` and does
not check it against the seed. Anyone who can substitute that half and obtain
signatures over the same message can recover the private scalar. Pass the
`secretKey` exactly as `generateKeypair` returned it, and never build one from a
public key supplied by someone else.

### `verify(message: Uint8Array, signature: Uint8Array, publicKey: Uint8Array): boolean`

Verify a signature against a message and public key. Returns true if valid.

## Test Vectors

Tested against all RFC 8032 Section 7.1 test vectors.
