# OCAML03 — Cross-platform CI toolchain and solver evidence

Status: complete in PR #9354

## Purpose

This contract provisions and verifies the first real OCaml execution lane on
Ubuntu, macOS, and Windows. It pins the direct toolchain and opam repository,
preserves one transitive solver lock and installed-package receipt per runner
family, verifies those files before use, and executes both OCaml scaffold
fixtures through their real formatting, test, and coverage commands.

This contract does not add OCaml to canonical build-tool discovery, implement a
representative package, analyze OCaml capabilities, implement the OCaml build
tool, or promote OCaml into the established-language denominator. Hosted-runner
image metadata is diagnostic evidence only; it is not a runner-image TCB
attestation.

## Exact reviewed identities

The CI workflow MUST use:

- OCaml `5.2.1`;
- opam `2.5.2`;
- Dune `3.17.2`, with generated projects using Dune language `3.16`;
- Alcotest `1.9.0`;
- `bisect_ppx` `2.8.3`;
- `ocamlformat` `0.27.0`;
- the reviewed full 40-hex `ocaml/setup-ocaml` action commit;
- the reviewed full 40-hex `actions/checkout` action commit; and
- one reviewed full 40-hex `ocaml/opam-repository` commit.

The workflow MUST fail if a direct installed version differs from the contract.
Machine-read version probes MUST disable color so runner-level color variables
cannot decorate an otherwise exact value.
It MUST pass the full `ocaml-base-compiler.5.2.1` package identity to the setup
action rather than a bare semver value or range that requires live compiler
resolution.
It MUST configure opam with checksum verification and MUST NOT use a moving
repository branch, tag, unpinned action version, `depext`, package pin, network
fallback, cache that can substitute project dependencies, or skip-success path.
Windows uses the setup action's MinGW compiler mode.

Both the dedicated OCAML03/OCAML07 workflows and generic CI on Windows 2025
MUST use the same pinned setup action with `windows-compiler: mingw` and
`windows-environment: cygwin`. Cygwin's `mingw64-x86_64-gcc-core` (GCC 14)
compiles `ocaml-base-compiler.5.2.1` cleanly, whereas MSYS2's rolling GCC 15
defaults to C23 and rejects OCaml 5.2.1's `CAMLnoret` runtime declarations.
Before installing generic Windows build dependencies, CI MUST prepend opam's
internal Cygwin `bin` directory onto a deduplicated `PATH` (and append it to
`GITHUB_PATH` for subsequent steps so `cmd.exe` stays under its 8,191-character
limit), then verify through `opam exec` that `x86_64-w64-mingw32-gcc` and
`x86_64-w64-mingw32-ar` are available to both POSIX shells and `cmd.exe`,
check the compiler target triple, and compile/archive a small C probe. This
proves both tools are usable inside the environment that builds `ppxlib`,
`menhir`, and package C shims.

The setup action's cache prefix MUST bind the exact source commit, workflow run,
run attempt, target, and phase. Fresh-solve and locked-fixture phases MUST NOT
share or restore a cache from any prior run or rerun, and each phase MUST fail
before dependency installation if Dune, Alcotest, `bisect_ppx`, or
`ocamlformat` is already installed. This prevents a pre-seeded project
dependency solution from influencing either solve.

Before dependency installation, the workflow MUST use opam's color-disabled
repository report to prove that `default` is the only configured repository and
that its source URL contains the reviewed commit. This remains valid when the
setup action removes a materialized repository mirror after populating opam's
repository cache.

The setup action currently resolves the newest stable opam below 2.6 rather
than accepting an exact opam version input. The workflow therefore treats the
action commit as reviewed bootstrap code and immediately fails closed unless
`opam --version` is exactly `2.5.2`.

*Revision 2026-10-20.* setup-ocaml v3.9.0 raised its hard-coded opam bound
from below 2.6 to below 2.7, so it installs opam 2.6.1, and it still has no
exact opam version input. The lock therefore keeps the reviewed v3.7.0 commit.
A later setup-ocaml bump is an opam upgrade and must go through a reviewed
change to this contract. Dependabot cannot refresh it as a pin. The same
review re-pinned `actions/upload-artifact` from v7.0.1 to v7.0.2. That
release only bumps the `@actions/artifact` dependency and adds no inputs.

## Closed evidence manifest

`code/specs/fixtures/ocaml-toolchain/toolchain-lock.json` is the authority for
checked-in solver evidence. It is a closed JSON object with:

- `schema_version`, which MUST equal `1`;
- `direct_versions`, a closed map for the six exact versions above;
- `actions`, a closed map of full action commit identities;
- `opam_repository_commit`, a full commit identity;
- `fixture_input_sha256`, the digest shared by the byte-identical library and
  program opam inputs; and
- `targets`, exactly `linux-x64`, `macos-arm64`, and `windows-x64`.

Each target is a closed object containing its GitHub runner label, expected
`RUNNER_OS`, expected `RUNNER_ARCH`, nullable Windows compiler mode, relative
lock and receipt paths, their SHA-256 digests, and diagnostic runner-image
metadata captured when the evidence was generated. Evidence paths MUST be
normalized repository-relative paths inside the fixture directory, MUST name
regular non-symlink files, and MUST NOT traverse outside that directory.

The target evidence lives at:

```text
code/specs/fixtures/ocaml-toolchain/
  README.md
  toolchain-lock.json
  linux-x64/
    coding-adventures-my-pkg.opam.locked
    installed-packages.txt
  macos-arm64/
    coding-adventures-my-pkg.opam.locked
    installed-packages.txt
  windows-x64/
    coding-adventures-my-pkg.opam.locked
    installed-packages.txt
```

The existing scaffold-generator golden trees remain unchanged. Lock evidence is
kept separately because those golden trees are byte-for-byte generator
contracts, while solver output is intentionally platform-specific.

## Evidence generation and verification

The library and program fixture opam files MUST be byte-identical and match the
manifest input digest. Per target, CI performs these phases in isolated copies:

1. create a clean switch from the pinned compiler and repository commit;
2. install the fixture's exact direct dependencies with test and development
   flags, then generate a fresh transitive `.opam.locked` file;
3. write a stable, sorted installed-package receipt;
4. compare the generated lock and receipt byte-for-byte with the checked-in
   evidence whose digests were already verified;
5. create a second clean switch, install from the checked lock, and reassert all
   exact direct versions; and
6. execute both fixture kinds against that locked switch.

Generating a lock from dependencies already installed from that same lock is
circular and MUST NOT count as fresh-solve evidence. The checked receipt is
evidence of the fresh solve, not a claim that packages are portable across
runner families.

## Triggers

`.github/workflows/build-ocaml.yml` runs on pushes to `main` and on pull
requests into `main`, and only when a path it owns changes: OCaml packages and
programs, this spec family, the toolchain lock and its tests and fixtures, the
scaffold fixtures, or the workflow itself. It also runs once a day on a
`schedule` (`37 7 * * *`, UTC) and on manual `workflow_dispatch`.

Which targets run depends on the event:

| Event | Targets |
|---|---|
| `pull_request`, `push` | `linux-x64`, `windows-x64` |
| `schedule`, `workflow_dispatch` | `linux-x64`, `macos-arm64`, `windows-x64` |

The `macos-arm64` row runs only on the daily and manual runs because hosted
macOS runners are scarce: when every OCaml pull request queued one, those rows
waited hours and were usually cancelled before a runner picked them up, and
they took runners from the required macOS legs of other workflows. A
macOS-only OCaml regression is therefore caught by the next daily run, up to a
day after it merges. The matrix's `include` is one expression; the lock
contract builds it from the reviewed targets
(`scheduled_matrix_include_expression`) and requires the workflow to carry it
exactly in both matrix jobs, and it pins the daily `schedule`. It does **not** watch
`.github/workflows/ci.yml`. The generic workflow's OCaml wiring is validated by
`ci.yml` itself: its unconditional `contracts` job runs
`test_ocaml_toolchain_lock.py`, which checks that wiring, on every change. The
lock contract requires the job and its "Verify repo-wide metadata contracts"
step to stay unconditional and to keep running that test, so a `ci.yml` edit
cannot drop the check it is now the only trigger for.

### D204: Scope bootstrap mutation fixtures to `jobs.build`

Identity mutation fixtures for generic CI MUST select the named owning job and
step structurally. Build-bootstrap mutations target `jobs.build`; capability
setup mutations target `jobs.ocaml-capability-gate`. They MUST NOT use a global
first/last textual match: an unrelated later job may legitimately contain the
same pinned checkout action or `persist-credentials` value. Each negative
fixture MUST prove that it changed the intended job/step, left unrelated job
text unchanged, and still causes `validate_generic_ci_workflow_text` to reject
the mutation. The order-independence regression MUST place a later unrelated
job containing the same checkout/credential literals after `jobs.build` and
exercise all three build-bootstrap attacks that were previously redirected.
Retain existing attacks against both OCaml setup jobs and all production
validator checks; this requirement corrects test fixture targeting, not the
accepted workflow contract or unrelated explicit contract/detect tests.

This requirement follows a D199 PR run in which the newly-added Go native
resolver job appeared after `jobs.build`. Three build-bootstrap mutations in
`test_rejects_mutable_or_weakened_bootstrap_identity` used `rfind`, changed the
Go job's checkout instead of the OCaml bootstrap, and consequently failed to
exercise the OCaml validator. The validator correctly accepted the unchanged
`jobs.build` value. A separate existing attack deliberately targets
`ocaml-capability-gate`; that coverage remains required.

*Revision 2026-09-25.* The first version pushed on every branch and watched
`ci.yml`. Every pull request therefore ran the three-target matrix twice (push
and pull request), and every unrelated edit to `ci.yml` ran it too, competing
with other work for runners. The lock contract pins the narrower triggers.

## Workflow behavior and security

`.github/workflows/build-ocaml.yml` runs a fail-fast-disabled target matrix:
all three targets on the daily and manual runs, Linux and Windows on each
change (see "Triggers"). It has read-only repository permissions, uses no repository- or
user-supplied secrets, and uses only commit-pinned actions. The automatic
read-only GitHub token may appear only as the setup action's exact
`github-token` input because the action requires authentication; checkout MUST
NOT persist credentials in Git configuration. The workflow records
`RUNNER_OS`, `RUNNER_ARCH`, `ImageOS`, and `ImageVersion` for diagnostics
without treating those mutable labels as an attested host identity.

Both fixture kinds run sequentially on every target. Every nonblank line in the
selected `BUILD` or `BUILD_windows` file is one independent command, matching
the repository build tool's line-oriented behavior. Unix lines execute through
a fresh POSIX shell; Windows lines execute through a fresh `cmd.exe` process
while the active switch's Cygwin/MinGW toolchain remains on `PATH`.
CI MUST NOT
use `continue-on-error`, conditional success, `|| true`, or an absent-tool
skip. The run fails unless formatting, Alcotest, and measured `bisect_ppx`
coverage all execute and produce a nonempty coverage artifact.

Before either BUILD file executes, the target's reviewed lock MUST be copied
into that fixture. The line-oriented executor MUST export opam's locked and
checksum-required modes so the BUILD file's dependency-install line cannot
perform an unlocked solve or accept an unchecksummed source.

Pull-request validation may verify this public toolchain and public scaffold
code because it receives no secrets and grants no protected build-tool
execution authority. It MUST NOT be confused with the separately blocked
immutable-runner attestation needed by trusted build-tool invariant probes.

## Static conformance

Repository tests MUST reject:

- missing or unknown manifest keys or targets;
- malformed versions, action commits, repository commits, or SHA-256 digests;
- a workflow identity that differs from the manifest;
- path traversal, symlinks, missing evidence, or digest mismatches;
- non-identical library/program opam inputs;
- lock evidence that omits an exact direct dependency;
- a matrix that is not the reviewed scheduled expression (macOS dropped from
  the daily run, or added back to every change), a missing or altered daily
  schedule, weak permissions, mutable action reference,
  cache substitution, secret use, automatic-token use outside the two reviewed
  setup inputs, or skip-success construct; and
- any fixture BUILD file that omits formatting, tests, coverage, or contains a
  blank-success fallback.

The validator is deterministic and offline by default. A separate runtime mode
checks the current target's tool versions and evidence selection without
changing repository files.
