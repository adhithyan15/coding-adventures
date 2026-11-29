# Changelog

## 0.1.0

- Add a pure read adapter that checks the current physical owner against a
  separately modeled in-service read-fault profile.
- Report typed unavailable-owner values while preserving absent mappings,
  logical address refusals and healthy detached reads.
- Add `ReportBlock` to list detached current owners for an unavailable block,
  including the unavailable-with-no-owners case. Preserve profile/device/block
  refusal order and compare every reported identity with typed `Read` errors.
- Add process-local `LossClaim` preparation and revalidation, binding an
  unavailable owner to its exact publication identity across replacement,
  erase, and same-coordinate reuse.
- Add `ApplyLoss` to revalidate a sealed claim and settle exactly that mapping
  in a successor device while preserving media and all caller-owned inputs.
