---
category: BUILD files & dependency management
---

# Taking main's side of a registry-pin merge conflict reverts the branch's own digest in hand-pinned lanes

**What went wrong.** PR #20600 added a language source-input registry entry, so the registry digest changed from main's `4b695e89…` to `e94e06a7…`. A later `git merge origin/main` conflicted on the pinned digests. Resolving with "take main's side, then run `sync-boundary`" was correct for the generated fixtures and projections, which `sync-boundary` rewrites. It was wrong for the four places that pin the digest **by hand**:

- `swift/build-tool/Sources/BuildToolCore/Hasher.swift`
- `swift/build-tool/Tests/BuildToolCoreTests/HasherTests.swift`
- `dotnet/build-tool-csharp/SourceHashing.cs`
- `dotnet/build-tool-csharp/tests/.../HasherConformanceTests.cs`

Those four kept main's old digest, and `sync-boundary --check` still passed because it does not read them. The Swift build-tool tests failed only on the Windows full build, every case reporting `registrySHA256 == Hasher.languageSourceInputRegistryDigest`.

**Fix.** Re-pin the branch's digest in those files.

**Do differently.** After resolving any registry-pin conflict, `git grep` for main's old digest. If the branch changed the registry, there must be zero hits:

```
git grep -l <main-digest> -- code
```

Then run `swift test --filter HasherTests` and the C# `HasherConformance` tests locally. The Go-built validator does not cover them.
