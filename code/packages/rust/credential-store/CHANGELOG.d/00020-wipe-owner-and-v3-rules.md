## Unreleased - forced-reset owner and floor rules (RAD02 6.4, v3)

- Add `wipe::wipe`: the owner of a wipe request, with bounded attempts; done
  only on a write that returns `Committed { sealed: true }`, else `NotWiped`.
- Add properties RS-P41 (only the reset's own seal ends a wipe) and RS-P42
  (only a sealed answer sets a floor), and fault cases RS-F33 (a cut pairless
  reset answers sealed) and RS-F34 (a kept fallback that stops reading), each
  with a `cfg(test)` defect it catches. No change to the store's behaviour.
