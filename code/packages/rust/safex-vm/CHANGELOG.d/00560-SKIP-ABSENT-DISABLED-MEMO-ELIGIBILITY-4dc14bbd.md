### Changed - absent disabled memo setup

Skip the program eligibility walk when memoization is Off and there is no memo
to clear. Existing memo state and enabled rules retain their original gate and
reset behavior. No query early return, cached eligibility, allocation path,
budget check, resource accounting, result admission or public API changes.

Added owned logical-probe controls, a forced old-path option and fixed-program
search comparisons for results, captures, every Usage field, typed failures,
executor entry and trace. The search comparison does not exercise the outer
input/output admission layers or inject allocator failure. Timing and complete
qualification are separate from these focused controls. The complete
[functional qualification](../DISABLED-MEMO-QUALIFICATION.md) records passing
checks and their limits; no native speed improvement is claimed.
