# Chief of Staff Channel Store (Elixir)

This package implements the normative D18P durable-channel profile for Elixir. It provides exact D18C definitions, D18H reservations, D18S sequence state, D18A receiver cursors, deterministic storage keys, an injected atomic CAS backend, crash recovery, permanent append gaps, independent acknowledgements, opaque receiver grants, irreversible destruction, and structurally separate originator and receiver endpoints.

D18M encryption and signature handling are delegated to `chief-of-staff-channel-crypto`. Sealed-grant generation, opening, and rotation remain owned by D18G/#141; this package only persists and supplies opaque grant bodies to an injected receiver key provider.

## Failed appends

`ChannelStore.append!/5` (and so `DurableOriginator.publish!/3`) reserves a
sequence and then commits it. The caller never sees the reserved header, so if
the commit fails the call settles its own reservation before raising:

- nothing stored at the sequence: the reservation is abandoned and the original
  `ProfileError` is raised. The sequence stays consumed;
- exactly this message stored: the pending mark is cleared and the call succeeds;
- anything else, an unreadable slot, or a failed abandon or clear: the raised
  `ProfileError` also carries `sequence`, `cause` and `release` (reservation not
  released). Its `code` is the commit failure's. Read that sequence, then call
  `ChannelStore.abandon_pending!/1` once storage recovers.

Run the conformance suite with:

```sh
mix deps.get
mix test --cover
```
