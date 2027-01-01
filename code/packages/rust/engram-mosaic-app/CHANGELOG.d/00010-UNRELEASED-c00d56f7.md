## Unreleased

### Added — the v0.4.0 release fixture survives the upgrade

`the_v0_4_0_release_fixture_survives_the_upgrade` restores
`code/programs/mosaic/engram-app/fixtures/release-upgrade-v0.4.0.json` -- state
captured from the v0.4.0 adapter itself -- as a version-1 snapshot, checks its
deck and card, re-snapshots at version 3, and evaluates every one of the
fixture's JSON-pointer expectations against both payloads. That last step is
what lets the shared release gate (`mosaic-release-state-gate-v1`) trust the
fixture's pointers: they are checked against the bytes this adapter really
writes, not against a guess at them.

### Added — the device UI tests' round trip, pinned (UI89 §4.4)

`a_fresh_collection_exports_a_zip_whose_import_lists_the_default_deck` pins
what Engram's phone UI tests rely on:
- a fresh collection lists no decks, and no prop says `Default`;
- its export is a zip;
- importing that package back lists the `Default` deck;
- a snapshot restored into a new app still lists it.

If the engine changes any of this, this test fails and names the cause,
rather than a test on an emulator.

### Fixed — `snapshot()` no longer materialises the whole collection (#14523)

**The problem.** The adapter has one field of its own to persist — which deck
the reader was looking at — and version 2 of the payload merged it *into* the
facade's document. To do that it parsed the facade's reply into a
`serde_json::Value`, inserted one string, and serialised it again. That
materialised the entire collection (decks, notes, cards, the review log and
media blobs) as a tree of `Value` nodes, on the success path of an ordinary
save. The same amplification cost ~300 MB of peak RSS on a 41.6 MB collection
when `ok_with` had it (#13671).

**The fix: payload version 3.** The two halves are stored side by side instead
of merged, so the facade's document is never parsed:

```json
{ "session": { ...the facade's document... }, "adapterSelectedDeckId": "deck-1" }
```

`serde_json`'s `RawValue` is the "do not parse this" primitive: the reply is
deserialised into a borrowed `&RawValue` (a slice of the reply, not a tree) and
serialised back out verbatim. Restore borrows the fragment the same way and
hands it to the facade.

Restore borrows the fragment too: the facade is handed the slice in place
rather than a second copy of the collection.

**Compatibility.** Versions 1 and 2 still restore, and both are covered by
tests: version 1 is a bare collection, version 2 the merged document.

**Measured, not asserted** (`tests/snapshot_peak.rs`), because the failure mode
is a regression that still passes every functional test — which is how it came
back the first time. A counting global allocator records peak live heap during
`snapshot()` on an inflated demo collection:

| payload | peak heap growth | |
| --- | --- | --- |
| 1.44 MB | **7.2 MB (5.0x)** | version 3 |
| 1.44 MB | 27.1 MB (18.8x) | version 2's `Value` round trip, put back to check the test bites |

The test bounds it at 8x, so restoring the old path fails it.

