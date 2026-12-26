### Fixed

- Toy: under a status model without reported completion, "page done" and "job
  done" replies still meant that. They now mean `Continue` (PRN03 contract 6).

### Changed

- Breaking: the conformance `Fixture` has `completion_replies`, which the kit
  sends in every phase.
