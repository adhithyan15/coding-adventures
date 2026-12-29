# Chief of Staff Channel Epoch Activation (Python)

Portable Python implementation of the normative D18T durable epoch-activation
profile. Public plans and grants live in the D18P backend; originator CMKs remain
behind an injected atomic custody boundary. `InMemoryKeyCustody` is deliberately
non-durable and accepted only by `open_for_testing`.

The package consumes the canonical Rust-authored fixture manifest directly and
provides crash-safe preparation replay, revision-CAS activation, active-epoch
publish reservation, prospective revocation, and retained public destruction
history.

## Recovering a publish

Publishing is two-phase: `reserve_publish_using_active_epoch`, then
`commit_reserved`. Retrying a failed commit with the same arguments is always
safe, and completes the publish unless another writer has since reserved. In
that case it raises `invalid_plan`, even though the message may already be
stored. To give the publish up instead, release exactly your own reservation:

```python
reservation = store.reserve_publish_using_active_epoch(definition, request, body)
try:
    store.commit_reserved(definition, reservation, body, signing_key)
except EpochActivationError:
    # False means your reservation is no longer the pending one.
    store.abandon_pending_at(reservation.header.sequence)
    raise
```

Neither that `invalid_plan` nor `abandon_pending_at` returning `False` means
"not published". Check the message slot at your sequence before publishing
again.

The unconditional `abandon_pending` is unsafe for recovery: it can clear
another writer's newer reservation.
