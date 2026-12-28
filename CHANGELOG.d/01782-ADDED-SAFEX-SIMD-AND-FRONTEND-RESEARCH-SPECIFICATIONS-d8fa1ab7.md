### Added - SafeX SIMD and frontend research specifications

Specified checked execution plans and staged SIMD/AOT compilation (SAFEX26),
grammar-driven Pomsky and semantics-preserving Rosie subsets (SAFEX27/28),
and the paper evidence and corpus protocol with a small-PR implementation
sequence (SAFEX29/30). These are proposed contracts, not implemented frontends,
native backends, or new safety/performance results.

Recorded the verified FSE18 corpus counts and the historical extraction
exclusions. The study distinguishes real/synthetic data, project-grouped
confirmation data, and pattern coverage from task correctness; GitHub code
search is explicitly a discovery tool rather than an exhaustive census.

- [Execution plans and SIMD](../code/specs/SAFEX26-execution-plans-and-simd-compilation.md)
- [Pomsky frontend](../code/specs/SAFEX27-pomsky-frontend.md)
- [Rosie frontend](../code/specs/SAFEX28-rosie-frontend.md)
- [Paper evidence and corpus study](../code/specs/SAFEX29-paper-evidence-and-corpus-study.md)
- [Implementation sequence](../code/specs/SAFEX30-simd-frontends-implementation-plan.md)
