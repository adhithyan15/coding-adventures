## [Unreleased]

### Added

- PIF-002b: add the `ProofSide` reader class. It keeps library name freedom, refuses every axiom even when a gate registry would accept it, protects goal constants named by the gate including derived inductive constructors and recursors, and rejects claim `goal` records. Definitions and theorems still pass through the kernel checker. This is reader-level coverage; proof-side role selection and end-to-end chain wiring remain with PIF-003e.
- Add adversarial reader tests for a non-ASCII proof-side definition, registered-axiom rejection, direct and inductive-derived goal constants, ordinary checked declarations, and proof-side goal-record rejection.
