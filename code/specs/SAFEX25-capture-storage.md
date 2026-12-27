# SafeX single-capture storage experiment

The current VM stores capture offsets in `Option<Rc<Vec<usize>>>`. The first
Save and each copy on write need both a reference-counted allocation and a
separate offsets allocation, even for one group (two offsets).

Prototype a safe Rust storage enum behind the same thin `Rc` pointer: an
inline pair for exactly two slots, and a boxed slice for other sizes. The enum
must fit the current three-word Vec header so that every existing conservative
workspace charge still bounds storage, including Rc counters and all offsets.
No unsafe code, new dependency, global state or host authority is introduced.

Keep lazy allocation at the first Save, copy-on-write semantics, thread priority,
capture participation and all Save instructions/weights. This preserves all
result spans, group values, traces, result-memory charges and resource refusal
boundaries. Programs with zero groups remain allocation-free. This is storage
optimization only, independent of whether captures wrap the full match.

Before release, compare the complete package BUILD, fmt and all-target clippy,
and deterministic accounting outputs against the unchanged VM. Check the small
storage representation size and independent clone behavior at the two-slot
boundary. Time immutable binaries in both orders on one CPU, with builds
finished first. Retain zero-group controls and larger captures. Record actual
results, including regressions; do not release merely because tests pass or
set a ratio target. A mixed result may leave this as a held experiment.
