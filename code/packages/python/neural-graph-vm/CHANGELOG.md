# Changelog

## Unreleased

### Added

- Add the NN58 scalar affine training step to the Python VM with explicit parameter bindings, tape/backward instructions, finite atomic SGD updates, and strict owned JSON continuation state.
- Add independent gradient oracles, seeded property vectors, malformed-state and overflow controls, and a bounded integer Warrant model with explicit source-binding limits.

### Changed

- Port the test suite to the zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner.

### Fixed

- Validate stored training-state sequence/cursor metadata independently of caller equality before VM writes, rejecting forged boolean/float cursors while preserving valid continuation and terminal boundaries.
- Declare test-bootstrap as a direct build dependency and invoke the migrated TAP suites for multi-directed-graph and neural-network with their required source paths.

## NN61 model admission and CI

The shared-job observer now dispatches by required payload names rather than
counting every model command as NN58. It preserves the canonical NN60 helper
binding and rejects altered own names, commands, working directories and
compiler environments. Additional independent model steps remain compatible.

The development runner pins twelve identities/kinds and seed58/128, and requires
two actual arithmetic mutants to fail their named semantic checks. NN61 batches
its admission tests and model with Torch validation under one existing required
Node job/compiler build. Ordinary Python changes do not imply source-bound proof.
Development host bindings, dependency effect analysis and confinement remain
manual/incomplete. Integer model checks are not Python/binary64/SAT/CWE proofs.

- Composed CI input selectors retain every distinct predecessor path once, matching the production Go registry loader.
- Independently require the direct portfolio-assurance test invocation so deleting, masking, or redirecting it cannot leave NN58 catalogue registration checks self-activated only.
- Pin metadata-consumer activation reciprocally through the direct portfolio suite, bounded to one-suite omission, masking, or valid redirect in this existing pair.
