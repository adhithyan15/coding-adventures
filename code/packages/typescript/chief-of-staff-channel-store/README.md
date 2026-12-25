# Chief of Staff Channel Store (TypeScript)

This package is the TypeScript implementation of the
[D18P portable durable-channel profile](../../../specs/D18P-chief-of-staff-durable-channel-profile.md).
It consumes the repository's single shared fixture corpus at
`code/fixtures/chief-of-staff-channel/v1/manifest.json`.

It provides:

- canonical, bounded `D18C`, `D18H`, `D18S`, and `D18A` codecs
- the exact `chief-channels` keys and content types
- an injected atomic storage interface plus a deterministic in-memory backend
- reserve-before-encrypt append, retry/recovery, permanent abandonment gaps,
  ordered paging, random access, and independent monotonic receiver cursors
- immutable definition creation and irreversible destruction
- separate `DurableOriginator` and `DurableReceiver` APIs, so a receiver has no
  publish method and an originator has no receive method
- the closed 30-code portable failure roster

The package delegates `D18M` encryption and verification to the TypeScript
`chief-of-staff-channel-crypto` implementation. Backend durability, clocks,
UUID generation, entropy, and key custody are injected. `D18G` grant creation,
opening, and rotation remain owned by issue #141: D18P persists opaque grant
bytes only after enforcing membership, then calls a receiver key provider only
after the exact grant record is found.

## A failed one-call append

`ChannelStore.append` (and so `DurableOriginator.publish`) reserves a sequence
and then commits it. Its caller never sees the reservation, so when the commit
fails it settles the reservation itself before returning, as D18P "One-call
append" specifies:

- nothing stored: the reservation is abandoned (the sequence is consumed) and
  the original error is thrown;
- the message is stored: the append succeeds;
- otherwise, or if settling fails: `ReservationNotReleasedError` carries the
  `sequence`, the `cause` and the `release` failure, with the cause's portable
  `code`. Once storage recovers, call `abandonPendingAt(error.sequence)`. It
  returns `true` if it abandoned that reservation and `false` if that sequence
  is no longer pending. Never recover with the unconditional `abandonPending()`:
  it can consume another writer's newer reservation. Read that sequence before
  publishing the same payload again.

A reservation made directly with `reserveAppend` is not settled for you.

## Validation

```sh
npm ci
npm run build
npm test
```

The conformance test reproduces every shared definition, state, cursor, key,
positive transition, negative transition, oversize recipe, and stable error
roster entry. The deterministic recovery scenario also reproduces the Rust
generator's first complete `D18M` record byte-for-byte.

## Security boundary

Fixture private keys and channel master keys are public test-only material.
Errors, records, and APIs must never log or serialize plaintext, channel master
keys, private keys, or opened grant contents.
