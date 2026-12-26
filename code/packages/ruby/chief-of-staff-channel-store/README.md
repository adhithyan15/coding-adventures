# Chief of Staff Channel Store (Ruby)

This package implements the
[D18P portable durable-channel profile](../../../specs/D18P-chief-of-staff-durable-channel-profile.md)
for Ruby and consumes the single shared fixture at
`code/fixtures/chief-of-staff-channel/v1/manifest.json`.

It provides exact `D18C`, `D18H`, `D18S`, and `D18A` codecs, deterministic
storage keys, an injected atomic CAS backend, reserve-before-encrypt recovery,
ordered paging, independent receiver cursors, irreversible destruction, and
separate durable originator and receiver APIs. `D18M` cryptography is delegated
to the Ruby channel-crypto package. D18P stores D18G grants as opaque bytes and
keeps grant creation, opening, and rotation behind the issue #141 key-provider
boundary.

## A failed one-call append

`ChannelStore#append` (and so `DurableOriginator#publish`) reserves a sequence
and then commits it. Its caller never sees the reservation, so when the commit
fails it settles the reservation itself before returning, as D18P "One-call
append" specifies:

- nothing stored: the reservation is abandoned (the sequence is consumed) and
  the original error is raised;
- the message is stored: the append succeeds;
- otherwise, or if settling fails: `ReservationNotReleasedError` carries the
  `sequence`, the `cause` and the `release` failure, with the cause's portable
  `code`. Once storage recovers, call
  `abandon_pending_at(error.sequence)`. It returns `true` if that reservation
  was still pending and is now abandoned, and `false` otherwise, leaving any
  other reservation alone. Never recover with the unconditional
  `abandon_pending`: it can consume another writer's newer reservation. Read
  that sequence before publishing the same payload again.

A reservation made directly with `reserve_append` is not settled for you.

Run the package checks with `bundle exec rake test`.

Fixture secrets are public test-only material. Errors, records, and APIs must
never log or serialize plaintext, channel master keys, private keys, or opened
grant contents.
