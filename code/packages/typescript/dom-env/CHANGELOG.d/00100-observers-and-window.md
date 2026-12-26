### Added

- `MutationObserver` (BR05 §9, slice 7), with bounded record queues.
- An injected `scheduler` for observer callbacks and animation frames; there is
  no default.
- `requestAnimationFrame`, `cancelAnimationFrame`, `matchMedia`,
  `devicePixelRatio`, `navigator`, `location`, `clientWidth`, and canvas
  `getContext`, `width` and `height`, all inert.
- Budgets `maxMutationObservers`, `maxMutationRecords`,
  `maxMutationOldValueBytes`, `maxMutationDeliveryChain` and
  `maxAnimationFrames`.

### Removed

- `DomNotImplementedError` and the reservations for later slices: nothing is
  reserved any more.
