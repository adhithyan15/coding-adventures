# ADJ14 — Rulebook Acquisition Warrant Rows (slice 5)

Executable evidence:
`code/packages/rust/adjudication-rulebook/tests/rulebook_evidence.rs`
(9 twins, `cargo test -p adjudication-rulebook --test rulebook_evidence`)
plus 4 decoder-cap unit tests in `src/lib.rs` (`cargo test -p
adjudication-rulebook --lib decoder_`).

Each row is a claim about the **implemented** `acquire_rulebook`
orchestrator (elicit → decompose → validate), driven end-to-end
through a scripted gateway. The scripted client mirrors the crate's
own `ScriptedDual` helper (same response shapes) and additionally
captures every request, so prompt-shape and decoder-cap claims are
observed, not assumed. Fixtures reuse the crate's documented
valid-IR recipe (facts tiling the source text plus a synthesized
`Query`).

Spec anchor: [ADJ14-rule-elicitation.md](ADJ14-rule-elicitation.md)
§ "Stage 0 — Orchestrator" (namespaced `domain_hint`,
concatenated audit trail, `Tentative` trust).

## Claim rows

| Row | Twin test | Claim |
|-----|-----------|-------|
| R1 | `twin_happy_path_records_full_audit_trail` | Valid IR yields `trust == Tentative`, `validation_passed`, `validation_error == None`, `document_id`/`domain`/`scope`/`as_of` passthrough, `model_identity` equal to the elicit-side provider identity, both prompt-version constants, and a 2-record audit trail (`elicit_rules`, then `decompose_text`) with both providers recorded. |
| R2 | `twin_decompose_call_is_namespaced_to_rulebook` | The decompose call's user prompt carries `DOMAIN: <domain>/rulebook` (exactly one `complete_json` call), so audit consumers can distinguish rulebook decompositions from facts decompositions. |
| R3 | `twin_decoder_caps_pinned_end_to_end` | Both primitives fire exactly once with `max_tokens == Some(8192)`. |
| R4 | `twin_elicit_failure_names_primitive` | Elicit transport failure yields `AcquireRulebookError::ElicitFailed`, and its `Display` contains `elicit_rules failed`. |
| R5 | `twin_decompose_failure_names_primitive` | Decompose transport failure yields `AcquireRulebookError::DecomposeFailed`, and its `Display` contains `decompose_text failed`. |
| R6 | `twin_non_object_json_is_decompose_failed` | Non-object model JSON yields `DecomposeFailed` (via `ValidationExhausted`) — never a panic, never a silently empty rulebook. |
| R7 | `twin_ir_shape_mismatch_fails_closed` | Object JSON missing the v3 IR shape (no `nodes` array) is returned — not fatal — with `validation_passed == false` and a diagnostic containing `did not match the v3 IR shape`. |
| R8 | `twin_duplicate_node_ids_fail_validation` | Duplicate node ids decode but fail `adjudication_ir::validate`: returned with `validation_passed == false` and the validator's first error recorded. |
| R9 | `twin_over_deep_term_is_truncated_not_fatal` | A term nested past `MAX_TERM_DEPTH` is truncated by the decoder without failing acquisition: the over-deep argument is dropped but every ancestor survives, so the node is kept with a mutated term and `validate()` checks the truncated term (exact shape pinned by the `decoder_truncates_over_deep_term_arg_only` unit test). The raw JSON is preserved verbatim in `ir_document`. |

## Decoder-cap pins

End-to-end through `acquire_rulebook` (see R3, R7, R9):

* `max_tokens == 8192` on both the elicit and decompose requests.
* Missing `nodes` array → `ir_from_json` is `None` → shape
  diagnostic (fail closed).
* Term depth past 64 → over-deep argument dropped, ancestors kept
  (truncation, not removal; fail closed, acquisition proceeds).
* `MAX_NODES` / `MAX_EDGES` / `MAX_TERM_ARGS` are unit-level pins in
  the decoder (`decoder_rejects_node_flood`,
  `decoder_rejects_edge_flood`,
  `decoder_filters_over_wide_term_and_keeps_boundary`), not
  re-driven here — the flood fixtures are nulls (the length gates
  fire before parsing), so the scale is cheap.

## Stated gaps (recorded, not faked)

* **G1 — VER04 DSL form.** These rows are markdown bound to
  executable twins, not `.warrant` op-table claims: the DSL pins
  byte-exact `Nat -> Bytes` projections, while slice-5's claims are
  string-heavy gateway behaviors (prompt text, provider identity,
  diagnostics) that would survive projection only as lossy
  predicate flags. DSL-ification via outcome-projection shims is a
  follow-up slice if the paper needs it.
* **G2 — Spec steps 3–5.** The ADJ14 spec's orchestrator runs
  ADJ02–05 checks with ADJ06 retry plus a persistence cache; the
  implemented `acquire_rulebook` runs elicit → decompose →
  `adjudication_ir::validate` only. Checks, retry, and cache are
  future slices with their own rows.
* **G3 — Adversarial merge.** `acquire_rulebook_adversarial` (v0.2)
  is covered by the crate's unit tests, not by these twins.
* **G4 — Live-model behavior.** All rows use scripted gateways.
  Empirical live-model results live in
  [ADJ15](ADJ15-recursive-rulebook-empirical-results.md) and
  [ADJ17](ADJ17-adversarial-rulebook-empirical-results.md).
