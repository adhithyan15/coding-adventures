---
category: BUILD files & dependency management
---

# A digest copied into many files needs one command that owns every copy, and --check must cover all of them

The language source-input registry
(`code/specs/fixtures/build-tool-v1/language-source-input-registry.json`) has a
digest, `runner.source_input_registry_digest`, that was copied by hand into
about 25 places: twelve test and source pins, eleven case fixtures, the boundary
fixture and its C#/Swift projections, and generated data files. `sync-boundary`
owned only the *boundary* digest. A PR that added a registry entry re-pinned the
registry digest by hand; later, merging `origin/main` and resolving the
conflicts by "take main's side, re-run sync-boundary" silently reverted the hand
pins to main's digest. `sync-boundary --check` still passed, and the Swift and
C# tests failed only on the Windows full build (#20600, #20623).

The fix is that `sync-boundary` now owns this digest too, in three tiers:

- Hand pins (`REGISTRY_DIGEST_PINS`), case-fixture `registry_sha256` keys, the
  boundary's `language_source_input_registry_sha256` field and the byte copies
  of the registry JSON (`REGISTRY_BYTE_COPIES`) are rewritten.
- Generated data embeds (`GENERATED_EMBEDS`: Go, Haskell, Swift, C#, Elixir,
  Lua) are only checked. Rewriting a digest beside stale data would hide the
  drift, so a mismatch is an error that names the generator to run.
- The safety net and the repo-wide scan cover stale registry digests, so an
  unregistered copy is an error naming the file.

What to do differently: when a value is copied into more than one file, give
one command ownership of every copy and make `--check` fail for any single
stale copy (the test for this is the one-stale-Swift-pin case). After changing
the registry, run the generators listed in the error, then `sync-boundary`.
Never resolve a pin conflict by taking either side; re-run the tool.

