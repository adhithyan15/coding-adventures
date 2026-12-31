- **CWE-208 "not applicable" for a document with no secret operand** (first adopter
  `rust/wasm-leb128`; VER04h section 9 item 20). The matrix knew a live constant-time
  proof (gate-level exemption) and a `not-live` one ("applicable and unaddressed");
  a document labelling every operand `public` has neither and got an open row. New
  derived attestation `warrant-spec::all-operands-public` (`Evidence::attestation_ids`,
  reserved in `ATTESTATION_IDS`), present only while the spec on disk declares an
  operation and every parameter of every operation has a `labels` row and none is
  `secret` (`OpFacts::labelled_public`; an unlabelled parameter does not count as
  public). With it and no constant-time entry at all, CWE-208 is the unapproved
  exemption `EXEMPT-CWE-208-NO-SECRET-OPERANDS` (kind `not-applicable`, empty derived
  assumption list). An exemption, not an exclusion: the registry has no safe subset
  for CWE-208. It is a separate branch keyed on a new `AuditEvidence::
  no_secret_operand_ids` field whose default (empty) keeps the row open, so nothing
  that was fail-closed became permissive. `verify_evidence` refuses the exemption
  id unless both facts hold (`EvidenceMismatch`), and citing the attestation where
  it does not hold is `UnknownEvidence`. Tests: `tests/test_no_secret_operands.rs`
  (matrix branches, default fail-closed, forged gf256 reports).
