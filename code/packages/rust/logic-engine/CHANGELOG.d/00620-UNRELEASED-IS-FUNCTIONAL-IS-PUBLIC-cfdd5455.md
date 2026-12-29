## [Unreleased] - is_functional is public

- `KnowledgeBase::is_functional` is public, so `adj-verify` can skip the
  precedence search for predicates that cannot have rival answers.
- `enumerate_governing` works out the context order once per call instead of
  once per comparison, and resolves each conflict group once. A group of n
  answers with contexts cost on the order of n-cubed rebuilds of the order; it
  now costs n-squared lookups. Verdicts are unchanged.


- Security: the verifier now re-checks the quotes and proofs of the evidence
  under a contribution (observed facts, and the rules and facts that derive
  them), not only the contribution's own quote. New failures
  `EvidenceDiffers` and `EvidenceProofFailed`. A missing quote is no longer
  downgraded to "unverified" by another span that could not be checked.
- `SearchBudget`, `enumerate_within` and `enumerate_governing_within` bound a
  search's work, stored results and term size, and report giving up (including
  on a derived context order). `evidence_search_truncated` and
  `lr_evidence_terms` let a caller see evidence searches that gave up.

- `enumerate_governing` no longer crowns an answer when the derived context
  order was cut short: rivals are reported as conflict peers, the result as
  truncated, and `conflict_status` as `Unknown`.
- `ContextOrder` caches the derived context order; `SnapshotStore::get_text` shares validated snapshot text.

- Repeated context edges are walked once, and a goal nothing matches is still
  charged for its bindings.

- A search budget charges the goals its results own, and stays spent once
  exhausted.

- Budgeted searches charge the goal on every clause attempt and count long text
  by its length; one oversized result no longer spends the whole work budget.

- Security: the differential's support gate searches under a budget. A search
  that gives up leaves the decision `indeterminate` with
  `search_limit_exceeded`; it no longer runs without a work bound.
- `enumerate_governing_within` also charges for each proof step's goal written
  out under the proof's bindings, and gives up if one is too large.
