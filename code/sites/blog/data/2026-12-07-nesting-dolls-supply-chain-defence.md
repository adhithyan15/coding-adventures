---
title: "Nesting dolls: supply-chain defence since day two"
date: 2026-12-07
excerpt: We wrote the threat model before we had a CPU. Seven layers later, here is what each one stops, what it does not, and which parts are still only a plan.
---

# Nesting dolls: supply-chain defence since day two

> **How this post was written.** AI coding agents drafted this post from the repository's own history: its commits, pull requests, specs and lessons. Its figures cite pull requests or reproducible commands. Adhithya Rajasekaran reviewed and approved it for publication.

A repository that intends to publish packages to registries in eighteen language lanes is an attractive target. The repo itself began on 2026-03-18. The next day, PR #21 landed the security spec (`code/specs/13-capability-security.md`) with one question at the top: if a maintainer's credentials are compromised, what prevents an attacker from publishing malicious code?

The spec's answer is deliberately modest. It says the system is not a runtime sandbox; it is "friction engineering". Every layer can be bypassed on its own, but each bypass is a separate, visible action that leaves evidence. The spec draws the layers as concentric boxes, numbered 0 through 6 with a 0b inside 0. That picture is the nesting doll, and this post walks it from the outside in. Each doll assumes the one inside it has already failed.

We have also tried to be strict about what we claim. Every number below comes from a pull request or a command you can run, and the last section lists what is not done.

## Doll 1: fewer strangers

The cheapest attack to defend against is the one that has no entry point. Layer 0 in the original spec was "zero external dependencies", and the repo's habit of building its own bricks started before the spec did.

- Kiln, our build tool, has a test, `TestNoThirdPartyDependencies` (`code/programs/go/kiln/deps_test.go`), that fails if any `require` names a module outside the repo or any `replace` points outside it.
- Hand-written replacements keep showing up in the history: #464 (2026-04-01) swapped the `png` crate for an in-repo deflate and PNG codec, and #7578 (2026-07-04) dropped `prost` from the Engram crate by hand-coding the protobuf.
- Where we do depend on something, we pin it. The pinning campaign ran through CI in September: #14199 (tarpaulin pinned with `--locked`), #14216 (the PyPI OIDC publisher action moved from a branch ref to a SHA), #14220 (apt sources become an allowlist instead of a denylist), #14221 (the remaining branch-ref actions, plus the generator that would have un-pinned them), and #14452 (the actions that build what the pinned publisher publishes).
- In November, #19221 (2026-11-12) put every third-party Python dependency behind hashed constraints, with a CI check that fails when they go stale, and #19215 pinned every toolchain to an exact version through `mise.toml`.

The original Layer 0 also promised vendoring source at publish time. As far as we can find, that exact mechanism did not ship; the idea that did is the next doll.

## Doll 2: declared capabilities

Layer 1 says a package must declare what it may touch, in a `required_capabilities.json`, and no manifest means default deny. The tree now holds 4,033 of them at `43904daec3` (`git ls-tree -r --name-only origin/main | grep -c required_capabilities.json`).

#339 (2026-03-26) made the generated code self-contained. Its commit message says each published package becomes a frozen snapshot "with no supply-chain fan-out risk": no shared capability library is imported at runtime, so there is nothing shared to poison. The same PR's review found a log-injection bug and a path-comparison bypass in the new code, which is the review loop doing its job on the security tooling itself. #344 added the first static analyzer, for Go, that fails when code uses a capability its manifest does not declare.

## Doll 3: runtime enforcement

A static analyzer reads source, so macros, FFI, `build.rs` and dependencies can hide from it. VER08b (`code/specs/VER08b-runtime-capability-conformance.md`, first landed in #19079) asks the kernel instead. It derives a sandbox plan mechanically from the manifest and runs a package's tests under two independent mechanisms that must agree: `no_new_privs` with Landlock and a deny-by-default seccomp filter for enforcement, and an `strace -f` observer that classifies every syscall after the sandbox is armed. A container arm adds `--network none --read-only --cap-drop ALL`. The gate is Linux-only today.

## Doll 4: isolated builds

Kiln's sandbox runs builds under a hand-written seccomp filter with mount isolation and an environment scrub (`internal/envscrub` drops credentials before a build sees them). Only a run the host has marked trusted may write to the shared cache; anything else, including any error in detection, is untrusted (`code/programs/go/kiln/README.md`). A skipped sandbox counts as a failure when `KILN_REQUIRE_SANDBOX=1`.

## Doll 5: CI posture

These are checks you can repeat against the repository:

- All 52 workflows declare a top-level `permissions:` block.
- No workflow is triggered by `pull_request_target`; the string appears once, in a comment that says why it is avoided.
- Every action not authored by GitHub is pinned to a 40-character commit SHA. GitHub's own `actions/*` are still pinned by tag, and we list that as a gap below.
- #18356 (2026-10-26) removed a shell injection from `publish.yml`: the release tag name was spliced straight into a script. It now arrives through an environment variable and is validated against a regex.

## Doll 6: release

`.github/workflows/publish.yml` is built so that no single job both runs package code and holds a publishing credential. A `verify-tag` job requires an annotated, hardware-key-signed tag whose signer appears in `.github/release-signers` on main. A `gate` job runs the package code with no token. A separate `attest` job installs nothing and checks nothing out; it re-hashes the gated artifact and attests its provenance with `actions/attest-build-provenance`. Publishing uses OIDC trusted publishing rather than stored tokens.

The honest part: nothing has been published to a registry yet. The signer file is a placeholder with no keys in it, and the workflow's own error text says the first crates.io upload has to be done by hand because that registry has no pending publishers. This doll is built and dry-run, not exercised.

## Doll 7: the agents themselves

Our own tooling is part of the supply chain. #2246 (2026-05-06) wrote Read/Write Separation: no agent may both ingest untrusted input and take externally visible actions. It is enforced where manifests load, where children register, and where pipelines are wired, so a violating agent fails to start rather than being trusted to behave. And before any push, a sub-agent security review is mandatory; the next post is about what that review caught.

## The innermost doll

The long-term direction is to keep replacing dependencies until the smallest components need nothing outside themselves, not even the standard library, so they can run on bare metal. VOS00 (#19485, 2026-11-16) is the umbrella spec for that: replaceable components behind explicit contracts, booted on an emulator we own.

We measured where we stand on 2026-11-30, and re-ran the count against `origin/main` at `43904daec3` for this post. The method: list every `Cargo.toml` under `code/packages/rust`, parse it, and count packages whose `dependencies`, `dev-dependencies` or `build-dependencies` (including target-specific tables) contain anything that is not a `path` dependency. A dependency written as `workspace = true` counts as non-path, which is the conservative choice. For `no_std` we ran `git grep -l -E '^#!\[(cfg_attr\([^)]*\), *)?no_std' origin/main -- 'code/packages/rust/*/src/lib.rs'`, which also catches the conditional `cfg_attr(..., no_std)` form.

| Measure (Rust packages under `code/packages/rust`) | Count |
|---|---|
| Rust packages | 1,571 |
| Declaring no non-path dependency | 1,277 (81%) |
| Declaring at least one non-path dependency (dev and build included) | 294 |
| Declaring `no_std` (plain or conditional) in `lib.rs` | 34 |

Our own first measurement, a day earlier, counted 1,298 and 273 for the two dependency rows and a single `no_std` crate. The dependency rows differ because that count did not treat `workspace = true` entries as non-path, and the `no_std` figure was simply too low: it missed the firmware family and the conditional form. We would rather publish the corrected numbers than the tidier ones.

So the first half of the ladder is mostly built: four packages in five need only other packages in this repo. The rungs after that are the thin part: 34 of 1,571 packages declare `no_std`, and we do not yet claim bare-metal proof for any of them. That rung is mostly ahead of us.

## Honest gaps

- No runner yet executes a third-party install script inside the sandboxes above, so layer 0b is a policy and a lint, not a demonstrated containment.
- Kiln observes undeclared reads but does not fail on them yet.
- CI's `npm ci` runs without `--ignore-scripts`.
- There is no advisory scanning (no cargo-deny or OSV step) and no SBOM.
- CodeQL does not scan Rust, which is most of the code.
- GitHub's own actions are tag-pinned, and the release signer list is empty.

Those are in our backlog as named items, which is the point of the exercise: a layered defence is only useful if you can say which layers are real today.
