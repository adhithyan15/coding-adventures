# DT00C — Bounded C++ concurrent graph verification

## Checks

Test both graph representations with direct primitive and exception-safety
checks, copied-handle sharing, detached snapshots and lazy range independence.
An independent sequential model stores a node set and canonical undirected
edge map without calling `Graph` for expected results. For small histories,
launch actual `std::thread` workers behind a shared start barrier, stamp
invocation and response events using a separate atomic counter, and compare
operation results plus final snapshot against every legal sequential order.
One staggered two-thread history must create a response-before-invocation
precedence edge; an impossible response mutant must be rejected.

Use fixed seeds and a replayable byte-sized corpus to choose bounded four-call
histories for both representations. Bound thread counts and waits. Include a
negative control that throws from a mutation after it has changed a *temporary*
graph, proving the owner preserves its previous snapshot. A narrowly scoped
friend test probe invokes the same private clone-and-swap transaction helper,
adds a node to its candidate graph, then throws before the pointer swap. The
friend is defined only in the dedicated test executable; production offers no
public closure or injection method under the lock. An external `-pthread`
consumer compiles against only public headers. Run the package's complete
C++17 BUILD and optional ThreadSanitizer test if the host compiler/runtime
can execute it; report unsupported TSan rather than claiming a pass.

## Evidence limit

The finite history checker enumerates at most 4! orders. A SAT/SMT encoding of
that small scheduling constraint is possible but adds no coverage over direct
enumeration here. Bounded tests, sanitizer runs, and compile checks are not a
global linearizability, race-freedom, starvation, or deadlock proof. Distinguish
Linux BUILD execution from Windows script inspection.
