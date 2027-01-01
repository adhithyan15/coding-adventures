# Chief of Staff Channel Store (Python)

This package is the Python implementation of the
[D18P portable durable-channel profile](../../../specs/D18P-chief-of-staff-durable-channel-profile.md).
It consumes the repository's single shared fixture corpus at
`code/fixtures/chief-of-staff-channel/v1/manifest.json`.

It provides exact `D18C`, `D18H`, `D18S`, and `D18A` codecs; deterministic
`chief-channels` keys; an injected atomic storage protocol; reserve-before-
encrypt recovery; immutable messages and grants; ordered paging; independent
receiver cursors; irreversible destruction; and structurally separate
`DurableOriginator` and `DurableReceiver` APIs.

The package delegates `D18M` encryption and verification to the Python
`chief-of-staff-channel-crypto` package. Backend durability, clocks, UUID
generation, entropy, and key custody are injected. `D18G` grant creation,
opening, and rotation remain owned by issue #141: D18P persists opaque grant
bytes only after enforcing membership, then invokes the receiver key provider
only after the exact grant record is found.

## A failed one-call append

`ChannelStore.append` (and so `DurableOriginator.publish`) reserves a sequence
and then commits it. Its caller never sees the reservation, so when the commit
fails it settles the reservation itself before returning, as D18P "One-call
append" specifies:

- nothing stored: the reservation is abandoned (the sequence is consumed) and
  the original error is raised;
- the message is stored: the append succeeds;
- otherwise, or if settling fails: `ReservationNotReleasedError` carries the
  `sequence`, the `cause` and the `release` failure, with the cause's portable
  `code`. Once storage recovers, call
  `abandon_pending_at(error.sequence)`. It returns `True` if that reservation
  was still pending and is now abandoned, and `False` otherwise, leaving any
  other reservation alone. Never recover with the unconditional
  `abandon_pending`: it can consume another writer's newer reservation. Read
  that sequence before publishing the same payload again.

A reservation made directly with `reserve_append` is not settled for you.

## Development

```bash
uv venv
uv pip install -e ../md5 -e ../sha1 -e ../sha256 -e ../sha512 \
  -e ../uuid -e ../ed25519 -e ../chacha20-poly1305 \
  -e ../chief-of-staff-channel-crypto -e ".[dev]"
.venv/bin/python -m pytest tests/ -v
```

The shared fixture's private keys and channel master keys are public test-only
material. Errors, records, and APIs must never log or serialize plaintext,
channel master keys, private keys, or opened grant contents.
