---
category: Testing & coverage
---

# Git-invoking repository tests must own private metadata and scrub inherited Git overrides

A canonical source capsule had a complete private index but shared repository Git
metadata. Go test helpers intended to create fixture repositories ran Git
initialization, configuration and commit commands under inherited overrides.
Those commands reached shared refs/configuration; a temporary current directory
and a separate index did not isolate their authority. Source hashes remained
unchanged while Git context and sparse stat/skip metadata became misleading.

Every mutable fixture must own its private `.git` metadata. Scrub inherited
`GIT_*` overrides before launching Git-invoking tests, including `GIT_DIR`,
`GIT_COMMON_DIR`, `GIT_WORK_TREE`, `GIT_INDEX_FILE` and configuration overrides.
Then bind only explicitly needed fixture settings. A complete indexed capsule
or command-local private index is not a sandbox when `GIT_DIR` remains shared.

If a fixture needs existing objects, use a separately owned repository with
explicitly read-only alternate-object access; keep refs, configuration, index,
locks and reflogs private. A read-only fixed-object collector context must not
be inherited by child helpers that can initialize, configure or commit.
Object visibility and mutation authority are separate contracts.

On an incident, stop workers and preserve refs, index bytes, diagnostics and
physical source/artifact identities before recovery. Retain unexpected commits
under create-only refs and use expected-value compare-and-swap for any ref
restoration. Do not reset, check out or delete files merely to make status clean.

For sparse metadata repair, derive the expected selection with Git's actual
matcher and the original rules, and verify all path/blob/mode/stage entries.
Hold only the owned index lock, validate skip/stat changes on a private copy,
check the actual preimage under that lock and atomically install the validated
metadata. Never remove another writer's lock or change source/blob contents.

Bare index byte changes need not mean semantic content changes: private probing
reproduced a stat/cache byte update during an unstaged diff while stages and
skip flags stayed equal. This observation does not prove the original drift's
actor or claim that every root cause is fixed. The exact prior local identity
configuration preimage was unavailable, so functional recovery must not be
reported as byte-identical configuration restoration.

Git-sensitive observations made during the contaminated context are invalid or
provisional, not passes. Resume independent checks only after source/artifact
proof, correct default worktree context, clean status and a stopped-owner
handoff. Keep private configuration values and secrets out of incident lessons.

A later Keras fixture still set only Cmd.Dir at both the helper and final diff
launch sites. A private temporary directory did not attenuate inherited Git
variables. Extract one narrow constructor with an explicit ambient-data seam;
first retain a pure command-environment failure, without starting redirected
commands, then filter every inherited GIT_* key and bind only fixed local Git
policy on the returned command. Exercise both routes through that constructor,
preserve non-Git PATH/proxy/CA/TLS data, and keep global environment untouched.
