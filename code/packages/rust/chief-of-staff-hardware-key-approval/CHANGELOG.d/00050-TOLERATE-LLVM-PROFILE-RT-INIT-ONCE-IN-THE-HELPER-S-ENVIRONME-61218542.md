- Tolerate `__LLVM_PROFILE_RT_INIT_ONCE` in the helper's environment assertion,
  matched on name AND value. compiler-rt's profile runtime sets it on the child
  itself after `exec`, so `env_clear()` on the parent cannot suppress it and its
  presence is not evidence of a leak. The value is pinned to its fixed sentinel
  because compiler-rt uses `setenv(..., overwrite=0)`: a variable of that name
  that was genuinely inherited would reach the child with the parent's value
  intact, so a name-only allowlist would be a one-variable smuggling channel.
  Every genuinely inherited variable still fails the check, confirmed by
  re-running the suite with `env_clear()` removed.
