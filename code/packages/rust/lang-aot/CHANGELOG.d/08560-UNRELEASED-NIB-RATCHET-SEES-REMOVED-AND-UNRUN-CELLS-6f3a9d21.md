## Unreleased — the Nib ledger ratchet sees cells that vanish or stop running

`gen`'s regression check walked the new ledger, so a removed cell or program was never visited, and it skipped `not-run`. Both are now regressions: a committed cell that is absent, and a good cell that becomes `not-run`.
