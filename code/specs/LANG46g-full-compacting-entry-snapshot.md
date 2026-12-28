# LANG46g: early register snapshots for full compacting entries

## Problem and scope

The Linux x86_64 anchor trampoline snapshots the incoming SysV integer callee-saved registers before entering compiled Rust and passes the initialized six-word record to selected full-precise collector bodies. Full compacting collection still reaches a body that spills and scans its own Rust frame. Its trampoline snapshot is not currently used as the moving collector's explicit register input, so values in reused collector-frame storage can be mistaken for roots. Excluding that scratch safely requires preserving the incoming words before a compiled prologue can reuse their registers; this is not a claim that the old conservative scan already loses every such register.

This change is limited to Linux x86_64 full compacting collection through the direct GC and Twig exports and through the full/moving safepoint branch. Minor/young collection, incremental phases, allocation pacing, non-Linux entry implementations, and other entry families retain their present routing and behavior. Linux x86_64 has no SysV callee-saved floating-point registers; this contract makes no FP-register or other-platform claim.

## Required contract

The selected Linux x86_64 entries must pass the trampoline's six initialized words: RBX, the incoming caller RBP loaded from the anchor frame record, and R12–R15. The compacting root builder must reuse the existing entry-root construction for caller frames and registered global roots, then add the exact snapshot as an initialized root region before marking/relocating. It must not use `sp = anchor` alone or scan its own collector frame as a substitute for the early snapshot.

Before dereferencing the snapshot, the entry must fail closed unless the count is six, the pointer denotes the expected 48 bytes immediately below the entry anchor, alignment is valid, and the existing frame/stack-bound/MAX_STACK_SCAN checks succeed. Preserve the current compacting collector's object pinning, rewrite, and moving semantics. Preserve caller/global-root safety. Other-platform bodies and unrelated root families remain unchanged.

## Regression requirements

Tests must demonstrate an observable pre-fix failure, not only count a test-only builder hook. Cover both direct full compacting exports and the full-moving safepoint path. The moving case must keep one movable object live solely in an incoming callee-saved register across collection, establish another object as dead, and validate the live object only after proving its handle is still a heap member. Check its moved/pinned semantics through supported APIs, dead reclamation, collection count, and callee-saved register preservation. Include caller-frame and registered-global roots.

Use a safely owned, initialized fixture region if testing cold-prefix exclusion; never write arbitrary caller storage or clear an unknown live root. If ambient roots make a proposed cold-region scenario nondeterministic, do not use it as the red proof. A deterministic root-builder/collector-input test must separately prove the valid snapshot is included, colder prefix is excluded, and malformed bounds/count/pointer/alignment inputs are rejected before dereference. Keep old assertions intact.

## Evidence and limits

Record the exact source/profile and actual test outcome for the red, fixed, and restored production-mutant phases. Retain the whole executable before interpreting raw outcome logs and verify whole bytes after the child wait. These finite Linux x86_64 observations do not establish other-platform behavior, FP-register capture, general GC correctness, coverage, Miri status, or release qualification.
