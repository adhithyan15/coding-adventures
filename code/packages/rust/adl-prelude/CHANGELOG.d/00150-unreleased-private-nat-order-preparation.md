Add `generate_order` for the complete in-memory Nat/Int order candidate over
the exact six-file B6 prefix. A known-answer test checks its 18 declarations,
reader acceptance, and printer round trip. The existing test-only
`adl-order-preparation 0.1` candidate now shares its Nat builders and pins its
private bytes; it emits no Nat-only file, CLI mode, repository-input route, or
release evidence. Independent tests also check all eighteen public candidate
types, 27 Nat and signed Int grounds, empty footprints, ordered prefix errors,
and three false universal equations rejected as kernel type mismatches. No
stable B7 fixture, CLI mode, or repository-input route is added.
