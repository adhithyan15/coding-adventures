# Finite official Pomsky compile-only observations

The helper `oracle.py` is a host-only research program, outside the repository.
It verifies the pinned official executable SHA256 before every invocation and
uses exact absolute argv `pomsky --flavor rust --json`; `--version` is separate.
No upstream matching/test command is invoked. Independent expected values are
constructed from known literal values, without calling the shipping parser.

Each child receives at most 64 KiB UTF-8 source through a controlled temporary
regular stdin file. Nonblocking selector drains bound stdout to 256 KiB and stderr
to 64 KiB. A 3-second wall deadline and RLIMIT CPU 2s, address space 512 MiB,
stack 8 MiB, open descriptors 32, regular file size 1 MiB, and core size zero apply.
The caller uses no shell, replaces the environment with explicit locale entries,
closes unrelated descriptors, and kills/reaps the process group after each call.
Any deadline, output limit, protocol violation or non-compilation status is a
failed/incomplete observation, never a no-match or successful compatibility case.
Schema version `"1"`, status/success/output consistency and exact top-level fields
are checked; duplicate JSON keys are rejected. Compiler refusal is retained as a
separate observation. Volatile timings remain in raw responses, not comparisons.

These are resource limits, not a filesystem/network sandbox. The official GNU
binary dynamically links installed host libraries; retained library paths/hashes
identify selected resolved dependencies, not an exhaustive loader audit. This is
not a reproducible local build or proof of executable authenticity. Release and
source identities come from the separately retained acquisition metadata.

The 148 authored sources comprise ASCII U+0001–U+007F, eight Unicode examples,
four raw literals and nine sequence/comment/trivia examples. Every literal is
nonempty; U+0000 is excluded. Output regexes are observation fixtures only and
must never become the shipping frontend's translation. Matching comparisons,
resource-policy parity and any wider syntax remain separate qualification work.
