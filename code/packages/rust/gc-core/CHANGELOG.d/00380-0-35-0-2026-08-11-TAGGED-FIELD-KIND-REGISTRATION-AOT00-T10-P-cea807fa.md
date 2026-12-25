## 0.35.0 — 2026-08-11 — tagged-field kind registration (AOT00-T10 PR-2)

- **New `KindLayout.tagged: bool` + `FlatHeap::register_tagged_kind()`** — a second
  field-encoding mode for registered kinds, alongside the original ("boxed") mode
  `register_kind`/`register_ref_array_kind` use. Boxed mode assumes every `fixed`/
  `tail` slot is *always* a reference-candidate word (raw or NaN-box-tagged with an
  arbitrary tag — both forms tried); tagged mode instead trusts the word's own low 3
  bits exactly: a slot is a reference *iff* its tag equals the new `NAN_BOX_REF_TAG`
  constant, and anything else is *provably* not a reference, not merely probably.
- **Why this exists** — see `code/specs/AOT00-T10-tagged-field-kinds.md` and
  lessons.md's "vm-core kind registration soundness note": boxed mode is unsound for
  an object whose fields can legitimately hold either a reference or a non-reference
  scalar in the *same* dynamically-typed slot (e.g. `vm-core`'s cons-cell car/cdr,
  where `Value::Int` and `Value::HeapRef` share the same ref-shaped slot,
  disambiguated only by a tag bit). Under boxed mode, compaction's `fixup_ref_fields`
  would rewrite a non-reference field's bits whenever they coincidentally match a
  moved object's old address — an actual, if astronomically unlikely, wrong-direction
  correctness bug (an int silently corrupted to a stale pointer), not a safe
  over-approximation.
- **The entire fix is filtering `for_each_ref_slot`** — the single choke point every
  consumer (`scan_payload`'s mark path, `precise_children`/`classify_mobility`,
  `fixup_ref_fields`, `points_to_live_young`) already goes through to enumerate a
  kind's ref slots. A tagged-mode slot whose current word doesn't carry
  `NAN_BOX_REF_TAG` is simply never yielded — none of the four consumers need their
  own tagged/boxed branch, and `forwarded()`'s existing raw-lookup-then-tag-stripped
  logic is already exactly right for a word it's genuinely asked to consider.
- **New constants** `NAN_BOX_TAG_BITS`/`NAN_BOX_TAG_MASK`/`NAN_BOX_REF_TAG` — the
  canonical definition of the tag scheme `vm-core`'s own field-store path (AOT00-T1v
  §2.4) already implements; a follow-up PR replaces `vm-core`'s duplicate
  `FIELD_TAG_*` literals with these.
- **Purely additive.** `register_kind`/`register_ref_array_kind`'s existing
  signatures, behavior, and every existing boxed-mode kind (native-AOT/LLVM's
  cons/record/ref-array kinds, and the C ABI `__gc_register_kind` that wraps
  `register_kind` for them) are untouched — `tagged: false` for all of them,
  byte-for-byte the pre-T10 code path. No `gc-core-capi` change in this PR (vm-core,
  this mode's only consumer so far, links `gc-core` directly as a Rust dependency).
- **2 new tests, the headline regression proof and its contrasting twin:**
  `tagged_kind_never_rewrites_a_non_reference_field_that_coincidentally_matches_a_moved_address`
  engineers a real collision (a tagged-mode object's non-reference field deliberately
  set to an independently-rooted, independently-moved object's old base address) and
  proves the field is untouched after compaction, while the genuine reference field
  in the same object IS correctly relocated.
  `boxed_mode_twin_shows_the_defect_tagged_mode_closes` runs the *identical* setup
  through `register_kind` instead and proves the corruption actually happens —
  concrete demonstration of the bug, not just its absence under the fix.
- Verification: `cargo test`/`clippy` clean (164 tests, up from 162); both new tests
  confirmed Miri-clean (`cargo +nightly miri test tagged_kind_never` /
  `boxed_mode_twin`).

