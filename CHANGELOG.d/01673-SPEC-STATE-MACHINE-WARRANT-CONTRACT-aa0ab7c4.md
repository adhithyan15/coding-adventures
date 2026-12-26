### Spec: state-machine Warrant contract

- Add `code/specs/contracts/state-machine/`: a language-neutral Warrant contract for DFA, NFA, PDA, minimisation and modal machines, with typed bare errors, ceilings on every unbounded input, examples and claims.
- Its README records where `typescript/state-machine` differs today, including language changes in `toDfa` and `minimize`, a PDA loop that never ends, the VER gap analysis, a CWE matrix and open questions. No package source changes and no rung is reported as passed.
