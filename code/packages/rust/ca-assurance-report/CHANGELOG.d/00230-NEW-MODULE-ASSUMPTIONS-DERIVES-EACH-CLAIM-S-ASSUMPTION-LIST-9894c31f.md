- New module `assumptions`: derives each claim's assumption list (every entry whose
  `applies_to` matches the label, claim kinds and package, closed over
  `depends_on`/`refines`/`refined_by`), the new report-level `assumptions` list, and
  each exemption's list (VER13 section 3.9); and checks AC-1..AC-14 with the spec's
  diagnostic names (`UnknownAssumption`, `EmptyAssumptions`, `UnevidencedDischarge`,
  `SilentlyDroppedAssumption`, `LabelOutranksAssumptions`, `PartialUmbrella`,
  `StackMismatch`, `FloorDischarged`, `PinMismatch`, `UnusedAssumption`,
  `StaleAttestation`, `NonClaimReported`, `ExemptionAssumptionMismatch`,
  `CatalogueDrift`). `verify_evidence` runs them before the field comparison
  (`EvidenceCheckError::Assumption`).
