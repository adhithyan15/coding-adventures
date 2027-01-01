# Papers index (living registry)

Every paper the march may ever read, by area, chronological inside each
area. Status marks: `[read]` full text read with a note; blank means
survey-listed (title, author, year from memory — verified by fetching
the full text when its dive comes up; corrections welcome). New finds go
here first; the march still takes one piece at a time, oldest first
within the active thread.

## Theory and computation

| Year | Paper | Why it matters here |
|------|-------|---------------------|
| 1931 | Gödel, On formally undecidable propositions | Incompleteness; the limit everything answers to |
| 1936 | Turing, On computable numbers [read] | Computation itself; universal machine; halting |
| 1936 | Church, An unsolvable problem of elementary number theory | Lambda calculus; effective calculability |
| 1948 | Shannon, A mathematical theory of communication | Information in bits; entropy; channel capacity |
| 1956 | Chomsky, Three models for the description of language | Grammars; hierarchy behind every parser |
| 1959 | Rabin and Scott, Finite automata and their decision problems | Automata theory; decision procedures |
| 1965 | Hartmanis and Stearns, On the computational complexity of algorithms | Time and space as subjects |
| 1970 | Savitch, Relationships between nondeterministic and deterministic space | Space complexity; reachability |
| 1971 | Cook, The complexity of theorem-proving procedures | NP-completeness begins |
| 1972 | Karp, Reducibility among combinatorial problems | 21 reductions; the NP map |
| 1975 | Baker, Gill, and Solovay, Relativizations of the P =? NP question | Barrier: why diagonalization stalls |
| 1982 | Yao, Protocols for secure computations | Garbled circuits; MPC origin |
| 1985 | Goldwasser, Micali, and Rackoff, The knowledge complexity of interactive proof-systems | Zero-knowledge; interactive proofs |
| 1986 | Goldreich, Micali, and Wigderson, How to prove all NP statements in zero-knowledge | ZK for all of NP |
| 1991 | Goldreich, Micali, and Wigderson (journal version) | ZK foundations, citable form |
| 1992 | Arora et al., Proof verification and the hardness of approximation | PCP theorem; inapproximability |
| 1994 | Shor, Algorithms for quantum computation | Factoring goes quantum |
| 1996 | Grover, A fast quantum mechanical algorithm for database search | Quadratic search speedup |
| 1997 | Razborov and Rudich, Natural proofs | Barrier: why lower bounds stall |
| 2002 | Agrawal, Kayal, and Saxena, PRIMES is in P (preprint) | Deterministic primality |
| 2004 | Agrawal, Kayal, and Saxena (Annals version) | Citable primality proof |
| 2009 | Gentry, Fully homomorphic encryption using ideal lattices | Computing on encrypted data |
| 2020 | Ji et al., MIP* = RE | Entanglement collapses complexity; Connes falls |

## Programming languages

| Year | Paper | Why it matters here |
|------|-------|---------------------|
| 1960 | McCarthy, Recursive functions of symbolic expressions | Lisp; eval/apply; GC |
| 1960 | Backus et al., ALGOL 60 report | BNF; structured syntax |
| 1966 | Landin, The next 700 programming languages (ISWIM) | FP ancestor; syntax/semantics split |
| 1967 | Dahl and Nygaard, Simula 67 | Objects; classes; coroutines |
| 1968 | Dijkstra, Go To statement considered harmful | Structured programming |
| 1969 | Hoare, An axiomatic basis for computer programming | Pre/postconditions; proof |
| 1972 | Parnas, On decomposing systems into modules | Information hiding |
| 1973 | Hewitt, Bishop, and Steiger, Actor formalism [read](./1973-01-actor.md) | Message-passing isolation and scheduler choice |
| 1974 | Liskov and Zilles, Programming with abstract data types (CLU) | ADTs; iterators |
| 1974 | Kowalski, Predicate logic as a programming language | Logic programming |
| 1977 | Dijkstra, A discipline of programming (notes EWD) | Weakest preconditions in practice |
| 1978 | Milner, A theory of type polymorphism in programming | Hindley-Milner inference |
| 1978 | Hoare, Communicating sequential processes | Channels; Go's ancestor |
| 1978 | Backus, Can programming be liberated from the von Neumann style? | FP critique; combinators |
| 1981 | Byte Smalltalk issue (Goldberg et al.) | Live objects; the image |
| 1983 | Goldberg and Robson, Smalltalk-80 (book) | Citable OO reference |
| 1984 | Birrell and Nelson, Implementing Remote Procedure Calls [read](./1984-01-rpc.md) | Lost replies, duplicate effects, and retained results |
| 1984 | Milner, A proposal for Standard ML | Typed FP standard |
| 1985 | Cardelli and Wegner, On understanding types | Types, ADTs, polymorphism survey |
| 1987 | Ungar and Smith, Self [1991-revision experiment; 1987 original not verified](./1987-self.md) | Prototype slots and delegation; pagination and original-text gap remain open |
| 1989 | Wadler and Blott, How to make ad-hoc polymorphism less ad hoc | Type classes |
| 1990 | Haskell 1.0 report | Lazy pure FP, standardized |
| 1992 | Milner et al., A calculus of mobile processes | Pi calculus; mobility |
| 1992 | Wadler, Comprehending monads | Effects as structure |
| 1994 | Gamma et al., Design patterns (book) | Shared OO vocabulary |
| 2002 | Jim et al., Cyclone: a safe dialect of C | Safe systems programming |
| 2002 | Necula et al., CCured: type-safe retrofitting of legacy C | Legacy safety |
| 2006 | Leroy, Formal verification of a realistic compiler (CompCert) | Verified compilation |
| 2014 | Ongaro and Ousterhout — see Distributed | (Raft listed once) |
| 2018 | Jung et al., RustBelt: securing the foundations of Rust | Unsafe, verified |

## Distributed systems

| Year | Paper | Why it matters here |
|------|-------|---------------------|
| 1988–1989 | Fidge and Mattern, vector time [read and synthetic experiment](./1988-01-fidge-mattern-vector-clocks.md) | Causal order, independent graph oracle, and a bounded comparator-probe study |

## Operating systems and IPC

| Year | Paper | Why it matters here |
|------|-------|---------------------|
| 1986 | Accetta et al., Mach [read and synthetic experiment](./1986-mach.md) | Send-time message snapshots, page-copy assumptions, and a bounded dense-write counterexample |
| 1987–89 | Sun Microsystems, XDR, ONC RPC v2, and NFSv2 [citation-limited note and synthetic experiment](./1987-89-sun-nfsv2.md) | Counted opaque padding, RPC envelope costs, and a bounded range-coalescing rule with an independent counterexample |
