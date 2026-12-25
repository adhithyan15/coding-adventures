# SAFEX16 — Explicit Rust CI qualification profile

## Status and scope

This is the design for issue #21210. It defines one fixed, change-selected
qualification profile for the checked Rust regex compiler and boolean runtime.
It does not add engine syntax, prove all SafeX sources or all runtime inputs,
expand the source-receipt registry, or authenticate the CI host. Its CI wiring
uses the existing workflow, gate registry, runner, and test harness; the
ordinary package `BUILD` and receipt system remain separate.

The profile reuses the bounded source-language oracle in
[`SAFEX10-independent-source-language-oracle.md`](SAFEX10-independent-source-language-oracle.md),
the checked API miter, the finite VM model checks in
[`SAFEX15-rust-bounded-vm-model-checks.md`](SAFEX15-rust-bounded-vm-model-checks.md),
and the opt-in Unicode scalar qualifier in
[`SAFEX14-rust-unicode-scalar-qualification.md`](SAFEX14-rust-unicode-scalar-qualification.md).
These targets remain the test authorities; the CI profile only chooses and
executes them with a fixed invocation and checks that their required domains
completed.

## Existing repository selection and build contract

The first identity table below records the historical design-time audit. Its
main snapshot and candidate comparison are not the refresh baseline; the
current private refresh identities and dependency union are recorded in the
later refresh-candidate section.

The CI design was initially based on a read of `origin/main` at
`6acb5bb99f6479827db540c04ce48f13a6c6bc29`, not on a workflow copied from the
qualification branch. At that main snapshot:

| Object | Git blob |
| --- | --- |
| `.github/workflows/ci.yml` | `6ee3f041ee8b3a470bfcc556bf764e1fe9336248` |
| `code/specs/data/ci-gates.json` | `34710da39262e6634ef7d762d25cc54cbe46f98e` |
| `code/specs/ci-gate-registry.md` | `1b2496bece579e32623105f9ac0e4a8ad9a91fcf` |
| `code/packages/rust/regex-engine/BUILD` | `d812477577eaf7d73562df8386dc2d0df46ba922` |
| `mise.toml` | `b73baf2f475dbe21cc2b9ccd2d31929be4aaad5e` |
| `code/packages/rust/Cargo.toml` | `fbfda68f3836fb79f83e88b1d8cd3260172c605b` |
| `code/packages/rust/Cargo.lock` | `45f1c961963efbd6387a889915eae664b2f4ca42` |
| `code/packages/rust/regex-engine/Cargo.toml` | `ad30219ba33f83603832d12c307f4e9094852a97` |
| root `.cargo/config.toml` | `57747f7c96efdc16c93495218cbea10a14ed3a24` |
| `code/packages/rust/.cargo/config.toml` | `6d298af820eaedd3d513b7b6998e0c9e87f393dc` |
| root `.cargo/config.toml` SHA-256 | `81dad96badab5e1bfa86cf4961fd8236f03c5d0659621e6d3d4d7a0b62743e5a` |
| `code/packages/rust/.cargo/config.toml` SHA-256 | `335950d0f4365ccbedb8ed0b6ebd9f6166f127bf5bec2bf09196d163deba4684` |
| `code/specs/SAFEX05-rust-language-evidence.md` SHA-256 | `2dbafa350ebeadde90c835031540ab3f40b84dc406558645f2973d67e83e4711` |
| `code/specs/SAFEX05-rust-language-evidence.md` Git blob | `000f8f85bf34eb53ec89c51dc386970316c61ec3` |
| `code/specs/fixtures/safex-v0/source_tokens.json` SHA-256 | `32e017999518633362f68b030ffff7321d31e960290c9b543ba18c2604831145` |
| `code/specs/fixtures/safex-v0/source_tokens.json` Git blob | `30d80969aa55d3957604f66989e8efe598fc135b` |

Historically, the reviewed qualification candidate
`a30f79a55f4dcbb49e18e688a231913cd73c49cf` used `code/packages/rust/Cargo.lock` blob
`3904bf2d0f94644dad83ea3e6bd523448b37a68c` and
`code/packages/rust/regex-engine/Cargo.toml` blob
`aa9dc2ed2cfe82dc328a887b81ab402db00c3500`. Main instead has the lock and
engine-manifest blobs listed in the table above. The candidate adds reviewed
regex-engine test dependencies and their lock entries. At that historical integration point it shared main's workspace `Cargo.toml`
blob `fbfda68f3836fb79f83e88b1d8cd3260172c605b`, root Cargo config blob `57747f7c96efdc16c93495218cbea10a14ed3a24`, and Rust workspace
config blob `6d298af820eaedd3d513b7b6998e0c9e87f393dc`. The full profile runs
against the candidate checkout's exact package manifest and lock; it MUST NOT
replace them with main's different engine manifest or lock.

Those a30 candidate identities describe the historical design branch only.
For an integrated candidate, the workspace lock and engine-manifest identities
MUST be checked against that exact combined tree. If the merged dependency
union changes either blob, update the expected identities and rerun the profile
on the combined tree; a future adopter stage is not a substitute for this
publication check.

The earlier private refresh candidate based on main `270a073790b73404b7c93518df48e0ad2c4e1d80` is historical evidence only. Its selected input identities are not the basis for the modern-parent profile.

The actual-main reconstruction for this specification starts at the verified
actual main commit `9d7a21be55f0de8dfc21f2acf704d62ce23f672b` (tree
`ece28b85812cc17e6771daae6f231a5dd7a83ef1`). This is the current fetched main
base for this reconstruction. The prior private parent at d241 and its Cargo graph are history only;
none of that private ancestry or its lockfile identity is publishable or a
requirement. Before implementation, recompute every input pin below directly
from the verified main Git objects. These identities are the values observed
at this main snapshot and are refreshed when the actual-main candidate is
frozen.

The seven guarded source files and current-main Git blobs are:

| Rust source | Current-main Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/regex-engine/src/ast.rs` | `8f0b83621ffe1cc259abaca69ca1f2d37515a764` | `defa660fd090dbce606efb2f04ad815c36ee10296bde13c062812f974eec2eb3` |
| `code/packages/rust/regex-engine/src/casefold.rs` | `c4e34c7977a53011dd6952a88c116988e45a5a31` | `cea5cea92cf3ec66cd5ee4241bc6f97099d273dcdb4258e7fc66612f590f7f7e` |
| `code/packages/rust/regex-engine/src/checked.rs` | `6b53cd6d9ef3528fd84858546ad4a6effdb797b3` | `7c84d33c2a00f238193f6b4b2ef2b328ece9cfc000e5c0ddf71b7f22ee74d080` |
| `code/packages/rust/regex-engine/src/checked/runtime.rs` | `c890fba1b6c980523da1169271ee027255b67485` | `753d526cafb40a53fcdf860ef510ce7c8c7245e6ee00a885edffaa2380057e29` |
| `code/packages/rust/regex-engine/src/lib.rs` | `6d06c369c1fbe3e26c6b9123dd038d7b0d7d40d0` | `da3d1e3d8de385edfffbe615d11e4b272678eeaecd7a338a6616a1afa655cb18` |
| `code/packages/rust/regex-engine/src/program.rs` | `b572611ec5db86cc0e119df53567087cee4c1698` | `c3ab3a10204317bd08a97a19ef9644a2fed8fafed671e9b2ea39c012689640ee` |
| `code/packages/rust/regex-engine/src/unicode_tables.rs` | `403b146de2e53a441117b62a317eadea0d474045` | `446973f7f740038a9c4be4e3460eaade43b85cd926865e9087ed078d2d91a69c` |

The workspace and profile-input identities at current main are:

| Input | Current-main Git blob or content SHA-256 |
| --- | --- |
| `code/packages/rust/Cargo.toml` | Git blob `ff2b8da3243bc3b5719d81480bee6d8e57e7d41c`; SHA-256 `79f73908e9de98c0502bb92a273a7353af27802ce25fd1be48e8180f974d4aa3` |
| `code/packages/rust/Cargo.lock` | Git blob `ea224db2a9d4fa84dd7d392cd2566a5a0ba91213`; SHA-256 `c97e5960140035e28581568c158eb73606320324ab9532da7b40fb37b325ffce` |
| `code/packages/rust/regex-engine/Cargo.toml` | Git blob `aa9dc2ed2cfe82dc328a887b81ab402db00c3500` |
| `mise.toml` | Git blob `b73baf2f475dbe21cc2b9ccd2d31929be4aaad5e` |
| `.cargo/config.toml` | SHA-256 `81dad96badab5e1bfa86cf4961fd8236f03c5d0659621e6d3d4d7a0b62743e5a` |
| `code/packages/rust/.cargo/config.toml` | SHA-256 `335950d0f4365ccbedb8ed0b6ebd9f6166f127bf5bec2bf09196d163deba4684` |
| `code/specs/SAFEX05-rust-language-evidence.md` | Git blob `000f8f85bf34eb53ec89c51dc386970316c61ec3`; SHA-256 `2dbafa350ebeadde90c835031540ab3f40b84dc406558645f2973d67e83e4711` |
| `code/specs/fixtures/safex-v0/source_tokens.json` | Git blob `30d80969aa55d3957604f66989e8efe598fc135b`; SHA-256 `32e017999518633362f68b030ffff7321d31e960290c9b543ba18c2604831145` |

The frozen public-main workspace graph and `Cargo.lock` are normative. This r6 refresh uses fetched public main commit `f8746e690b39e112a7fafb16cf73ce715c4a22a2` (tree `c958dda59f41bea6c46023ff1268231aa701274e`). Programmatic Git-object comparison found exactly two changed members of the 13 fixed helper identities: the workspace `Cargo.toml` and `Cargo.lock`. Their full Git blob IDs and content SHA-256 values are recorded above; the other 11 fixed identities and both Cargo config hashes remain unchanged. Preserve both Cargo files byte-for-byte from this public-main tree. This main advance adds the `game-entity-handles` workspace package; actual metadata remains authoritative. Old private Cargo identities are not candidate requirements unless the actual-main lock independently contains them. No Cargo metadata or build has been run in this reconstruction phase.
The profile must fail closed if a source, fixture, config, spec, helper, toolchain
pin or current lock identity differs from the exact frozen candidate. A changed
identity requires a reviewed spec update before implementation or execution.

The checked-in CI workflow already performs diff-based planning through the Go
build tool, publishes one boolean per `scope: job` entry in `ci-gates.json`,
and has an always-run `ci-gate` roll-up that rejects a selected job which is
failed, cancelled, or skipped. Registry selection considers both affected
packages and explicit raw paths; `code/specs/**` and workflow/config inputs do
not automatically map to a package. A null diff selects gates fail-open, and
`ci.yml` or the registry changing also selects the registered jobs. A new
qualification job MUST use this machinery and MUST be listed in the roll-up.
Do not add a standalone workflow, a second scheduler, or a generic profile
framework.

The current regex-engine `BUILD` runs the full ordinary package test command
with locked dependencies and explicit `opt-level=2`, debug assertions, and
overflow checks for the engine and its five test dependencies. It is not
changed by this design. The million-scalar Unicode target is ignored in ordinary
package runs, so a green `BUILD` cannot substitute for the explicit full
qualification command below.

The design-time candidate tests and
`SAFEX00`/`SAFEX05`/`SAFEX10`/`SAFEX13`–`SAFEX15`/`SAFEX18` sources were present
on reviewed branch `a30f79a55f4dcbb49e18e688a231913cd73c49cf`. At that time,
the audited main snapshot did not yet contain the checked API or its three
integration targets, so implementation was ordered after those source/test
commits. That historical comparison is not a claim about today's mainline;
the current private integrated candidate and its measured Cargo identities are
recorded above and must be rechecked at publication.

## Profile identity and selection

The single profile identifier is `safex-rust-full-v1`. It is a full profile:
every selected run includes the bounded source/API/VM targets and the full
Unicode target. There is no mode in which a bounded-only pass is labelled a
full qualification.

The CI job key is `safex-rust-qualification`, registered as
`scope: "job"` in `code/specs/data/ci-gates.json` with:

- package `rust/regex-engine`;
- path patterns for `code/packages/rust/regex-engine/**`,
  `code/packages/rust/Cargo.toml`, `code/packages/rust/Cargo.lock`,
  `.cargo/config`, `.cargo/config.toml`,
  `code/.cargo/config`, `code/.cargo/config.toml`,
  `code/packages/.cargo/config`, `code/packages/.cargo/config.toml`,
  `code/packages/rust/.cargo/config`, `code/packages/rust/.cargo/config.toml`,
  `code/.cargo/.gitkeep`, `code/packages/.cargo/.gitkeep`,
  `mise.toml`, `code/specs/data/toolchain-pins.json`,
  `code/specs/data/ci-gates.json`, `code/specs/ci-gate-registry.md`,
  `code/scripts/toolchain_pins.py`,
  `code/scripts/tests/test_toolchain_pins.py`,
  `code/programs/go/build-tool/**`, `.github/workflows/ci.yml`, and
  `code/specs/fixtures/safex-v0/source_tokens.json`,
  `code/specs/SAFEX18-rust-emitted-program-validation.md`,
  `code/scripts/safex_rust_qualification.py`, and
  `code/scripts/tests/test_safex_rust_qualification.py`. The fixture is compiled
  into `safex_source_language` by `include_str!`; the script implements the
  bounded profile runner/verifier and its tests pin selection and refusal
  behavior. Changes to either script path must select this gate.

The tracked zero-byte markers `code/.cargo/.gitkeep` and
`code/packages/.cargo/.gitkeep` keep the otherwise-empty ancestor directories
present in checkouts. Their paths are also selected and hashed as input
metadata. This lets the registry validate the parent prefixes while changes
that add either absent Cargo config still select the profile. The markers are
not Cargo config and do not affect effective Cargo settings.

The normative/test-input paths include
`code/specs/SAFEX00-checked-pattern-language.md`,
`code/specs/SAFEX03-rust-checked-compilation.md`,
`code/specs/SAFEX04-rust-boolean-execution.md`,
`code/specs/SAFEX05-rust-language-evidence.md`,
`code/specs/SAFEX10-independent-source-language-oracle.md`,
`code/specs/SAFEX13-rust-compile-diagnostics.md`,
`code/specs/SAFEX14-rust-unicode-scalar-qualification.md`,
`code/specs/SAFEX15-rust-bounded-vm-model-checks.md`,
`code/specs/SAFEX16-rust-qualification-ci-profiles.md`, and
`code/specs/SAFEX12-bounded-conformance-run-receipts.md`,
`code/specs/SAFEX18-rust-emitted-program-validation.md`, plus
`code/packages/rust/regex-engine/tests/support/safex_receipt.rs`,
`code/packages/rust/regex-engine/tests/support/safex_source.rs`,
`code/packages/rust/regex-engine/tests/support/safex_model.rs`,
`code/packages/rust/regex-engine/tests/safex_source_language.rs`,
`code/packages/rust/regex-engine/tests/safex_language_conformance.rs`, and
`code/packages/rust/regex-engine/tests/safex_unicode_qualification.rs`. The
implementation MUST list each external path explicitly; a package-only rule is
insufficient. The gate
is selected when one of its package or path inputs changes, when the existing
registry selects all jobs for main/full-build execution, or when the diff is
unavailable. Unrelated pull requests may skip this job, and the final roll-up
accepts that skip only when the validated gate boolean is false.

The existing registry also supports `scope: "step"` gates inside the
unconditional `contracts` job. SAFEX16 deliberately uses `scope: "job"`: the
current contracts job has a 40-minute outer timeout and documents 21–26 minute
full runs, while a newly selected Rust compile and full-domain run needs its
own finite cold-Cargo budget. A step would have no independent Actions timeout
and would share the remaining budget with unrelated repository contracts.
One selected job gives the profile a fixed 30-minute cold-run budget, including
Rust installation, compilation and the exhaustive target. This is below the
contracts job's 40-minute ceiling and leaves that job's unrelated steps out of
the qualification budget. A timeout is a failure and cannot yield a partial
pass; if measured CI runs do not fit the fixed budget, the timeout requires a
reviewed spec change. The job publishes an independent result consumed by the
already existing `ci-gate`. It adds one
runner only for listed SafeX/toolchain/config changes (and existing forced
all-gate runs); it does not create a scheduler or general profile framework.

The current `ci.yml` has push-to-main, pull-request, schedule, and
`workflow_dispatch` events. Its main/scheduled/full-build planning forces all
registered gates. This profile uses those existing paths: relevant source or
contract changes select it on pull requests; main, scheduled full builds, and
explicit full-build dispatches select it through the current force behavior.
There is no new release event. A release owner can dispatch the existing full
build before release; a workflow-dispatch run that does not select the profile
is not release qualification.

## Fixed target and command registry

The commands run from `code/packages/rust` with Rust `1.100.0` from `mise.toml`,
installed by the existing pinned Rust setup action in `ci.yml`. Rust and Cargo
must be reported by `rustc --version --verbose` and `cargo --version`; the
profile also records the target triple and runner OS/architecture. The toolchain
pin validator remains the authority that checks workflow inputs against
`mise.toml` and the toolchain-pin registry.

The job uses `ubuntu-latest` as the current CI Linux lane and sets
`CARGO_INCREMENTAL=0`, `CARGO_TERM_COLOR=never`, `RUST_TEST_THREADS=1`, and
the validated SafeX selector at job level. Cargo or its toolchain action can
force terminal color when the variable is unset, adding ANSI SGR bytes to
otherwise valid target headings. The helper requires and records `never`, so
captured target names retain their fixed raw grammar. The serial test-harness
setting and fixed `--show-output` argument keep test status records separate
from test-body diagnostics; the verifier retains its strict line grammar and
does not strip arbitrary ANSI sequences.

The first Bash step, before checkout and pinned Rust setup, writes these three
run-scoped paths to `$GITHUB_ENV`:

- `CARGO_HOME=$RUNNER_TEMP/safex-cargo-home/$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT`
- `CARGO_TARGET_DIR=$RUNNER_TEMP/safex-rust-target/$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT`
- `SAFEX_ARTIFACT_DIR=$RUNNER_TEMP/safex-rust-qualification/$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT`

These values match the helper's exact per-run path contract. The runner context
is not available in job-level `env`, so the path values are initialized in this
step rather than as job-level expressions. The step runs before checkout and
Rust setup so every later action and command receives the isolated paths.
The profile preflight requires both `$CARGO_HOME/config` and
`$CARGO_HOME/config.toml` to be absent. This avoids inheriting a developer or
runner home config while keeping Cargo's dependency cache scoped to this job.

Cargo loads config from the working directory and each parent through the
repository root, then from `$CARGO_HOME`. From `code/packages/rust`, record the
presence and content digest of each `.cargo/config` and
`.cargo/config.toml` at the repository root and at `code/`, `code/packages/`,
and `code/packages/rust/`. Current candidate/main state has only the root and
workspace-level `config.toml` files; their Git blobs and SHA-256 values are
listed above. `code/.cargo/**`, `code/packages/.cargo/**`, all four
no-extension `config` files, and both `$CARGO_HOME` config forms are absent.
For every present file, record presence, Git blob when tracked, and SHA-256;
for every absent path, record explicit absence. Any changed digest, unexpected
file, or unexpected absence fails preflight. The existing root and workspace
config files are inputs even though their only current setting is a Windows
linker selection which is inactive on this Linux lane.

The actual-main workspace lock, workspace manifest, and regex-engine package
manifest are identity-pinned above. They are the graph inputs to each
`cargo test --locked` profile and must remain byte-for-byte at those pinned
identities in the frozen candidate. The candidate retains the complete actual-main
Cargo graph, including unrelated workspace members and dependencies.

The preflight also requires `CARGO_TERM_COLOR=never` and
`RUST_TEST_THREADS=1`; any other color mode or thread count fails preflight.
It requires `RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS`,
`RUSTDOCFLAGS`, `CARGO_BUILD_TARGET`, `RUSTC`, `RUSTC_WRAPPER`,
`RUSTC_WORKSPACE_WRAPPER`, and every `CARGO_PROFILE_*` environment variable to
be absent. It records the absent status of each named variable, confirms the
`CARGO_PROFILE_*` namespace is empty, and records the exact effective Cargo
`--config` arguments below; any ambient Rust/Cargo override is a failure, not
silently accepted input. The exact test-name filters in `TARGET_ARGS_1` and
`TARGET_ARGS_3` are fixed parts of the profile and select nonempty registered
domains; any additional filter or a zero-test selection fails verification.
Record the runner image identity reported by Actions as context; it is not a
cryptographic host identity.

All three invocations use the same exact Cargo profile overrides as the current
regex-engine `BUILD`:

```text
--config profile.test.package.regex-engine.opt-level=2
--config profile.test.package.regex-engine.debug-assertions=true
--config profile.test.package.regex-engine.overflow-checks=true
--config profile.test.package.regex.opt-level=2
--config profile.test.package.regex.debug-assertions=true
--config profile.test.package.regex.overflow-checks=true
--config profile.test.package.regex-automata.opt-level=2
--config profile.test.package.regex-automata.debug-assertions=true
--config profile.test.package.regex-automata.overflow-checks=true
--config profile.test.package.regex-syntax.opt-level=2
--config profile.test.package.regex-syntax.debug-assertions=true
--config profile.test.package.regex-syntax.overflow-checks=true
--config profile.test.package.aho-corasick.opt-level=2
--config profile.test.package.aho-corasick.debug-assertions=true
--config profile.test.package.aho-corasick.overflow-checks=true
--config profile.test.package.memchr.opt-level=2
--config profile.test.package.memchr.debug-assertions=true
--config profile.test.package.memchr.overflow-checks=true
```

The profile consists of three fixed argv sequences. No caller-supplied filter,
environment override, alternate engine, or fallback command may alter them.
The ordered common argument vector is `CARGO_TEST_PREFIX` followed by
`PROFILE_ARGS`, where:

```text
CARGO_TEST_PREFIX = ["cargo", "test", "--locked", "-p", "regex-engine"]
PROFILE_ARGS = [
  "--config", "profile.test.package.regex-engine.opt-level=2",
  "--config", "profile.test.package.regex-engine.debug-assertions=true",
  "--config", "profile.test.package.regex-engine.overflow-checks=true",
  "--config", "profile.test.package.regex.opt-level=2",
  "--config", "profile.test.package.regex.debug-assertions=true",
  "--config", "profile.test.package.regex.overflow-checks=true",
  "--config", "profile.test.package.regex-automata.opt-level=2",
  "--config", "profile.test.package.regex-automata.debug-assertions=true",
  "--config", "profile.test.package.regex-automata.overflow-checks=true",
  "--config", "profile.test.package.regex-syntax.opt-level=2",
  "--config", "profile.test.package.regex-syntax.debug-assertions=true",
  "--config", "profile.test.package.regex-syntax.overflow-checks=true",
  "--config", "profile.test.package.aho-corasick.opt-level=2",
  "--config", "profile.test.package.aho-corasick.debug-assertions=true",
  "--config", "profile.test.package.aho-corasick.overflow-checks=true",
  "--config", "profile.test.package.memchr.opt-level=2",
  "--config", "profile.test.package.memchr.debug-assertions=true",
  "--config", "profile.test.package.memchr.overflow-checks=true",
]
```

Each command is exactly `CARGO_TEST_PREFIX ++ PROFILE_ARGS ++ TARGET_ARGS`:

```text
TARGET_ARGS_1 = ["--lib", "program::", "--", "--show-output"]

TARGET_ARGS_2 = [
  "--test", "safex_source_language",
  "--test", "safex_language_conformance",
  "--test", "safex_unicode_qualification",
  "--", "--show-output",
]

TARGET_ARGS_3 = [
  "--test", "safex_unicode_qualification",
  "--", "--ignored", "--exact",
  "full_unicode_scalar_primitive_and_utf8_offset_qualification",
  "--show-output",
]
```

`TARGET_ARGS_1` selects only the four bounded MicroVM model tests and eight
checked-program validation tests, avoiding a fragile total count of unrelated
regex-engine library tests. The exact `program::` filter must select the
pinned 12 tests and no additional test. `TARGET_ARGS_2`
runs the complete source oracle, complete API miter, and ordinary Unicode
control target without a test filter. `TARGET_ARGS_3` explicitly selects the
one ignored full-domain test. The `--ignored` argument is required. A passing
default package run, an ordinary Unicode control, or a command that selects
zero full-domain tests is not a qualification run. The expected names and
counts for every selected target are pinned below and must be deliberately
revised with SAFEX16 if those targets change.

## Pinned test-name inventory

The profile verifies the exact passed test-name set per selected target; it
does not pin or rely on a global library-test count. These are the complete
expected sets on the reviewed candidate:

* `TARGET_ARGS_1`: exactly 12 tests, consisting of four tests under
  `program::micro_nfa_model_tests`:
  `finite_checked_graphs_agree_with_product_state_fixed_point_oracle`,
  `epsilon_cycle_work_budget_has_exact_and_one_under_boundaries`,
  `converged_split_states_have_exact_and_one_under_live_state_limits`, and
  `workspace_bound_has_exact_and_one_under_boundaries`; and eight tests under
  `program::checked_program_validation_tests`:
  `validates_minimal_program_and_epsilon_cycles`,
  `rejects_program_framing_and_each_control_edge_kind`,
  `rejects_slot_and_class_payload_invariants`,
  `checks_unreachable_instructions_assertions_and_closed_flags`,
  `checks_group_slot_count_and_allows_valid_group_saves`,
  `count_guards_stop_before_scanning_unprecharged_output`,
  `checked_emitter_failure_maps_without_a_legacy_string`, and
  `public_group_limit_short_circuits_anchor_derivation`.
* `TARGET_ARGS_2` / `safex_source_language`: exactly 13 tests, consisting of
  `independent_grammar_agrees_on_every_token_sequence`,
  `escaped_literals_remain_atoms_before_every_greedy_quantifier`,
  `class_escapes_are_single_items_and_raw_bracket_carets_follow_grammar`,
  `directed_source_mutations_keep_independent_error_precedence`,
  `recognizer_resource_limits_are_independent_and_preallocation_bounded`, and
  the six `safex_model::tests` below and the two shared `safex_receipt::tests`.
* `TARGET_ARGS_2` / `safex_language_conformance`: exactly 13 tests, consisting
  of `checked_api_matches_the_pinned_bounded_domain`,
  `fixed_semantic_mutants_have_public_api_discriminators`,
  `checked_parser_corpus_pins_supported_and_rejected_constructs`,
  `comparison_control_rejects_a_mutated_candidate_and_lf_is_raw_source`,
  `checked_compile_limits_remain_typed_rejections`, the same six
  `safex_model::tests`, and the same two `safex_receipt::tests`.
* Six shared model tests: `denotation_covers_sequence_alternation_classes_anchors_and_dot`,
  `nullable_star_reaches_a_finite_fixed_point`,
  `reference_work_counter_rejects_overflow`,
  `source_rendering_escapes_the_finite_subset_without_losing_literals`,
  `finite_domain_is_pinned_and_includes_all_cost_three_ast_shapes`, and
  `negative_controls_are_killed_by_required_model_cases`.
* Two shared receipt tests: `safex_receipt::tests::bounded_json_rejects_duplicate_keys_and_limits` and
  `safex_receipt::tests::row_identity_and_outcome_digests_are_separate_domains`.
* `TARGET_ARGS_2` / `safex_unicode_qualification`: exactly one ordinary
  passing test, `unicode_scalar_negative_controls_and_boundary_witnesses`,
  plus exactly one ignored test,
  `full_unicode_scalar_primitive_and_utf8_offset_qualification`.
* `TARGET_ARGS_3`: exactly the one full Unicode test above passes. The one
  ordinary control is intentionally excluded by the exact ignored-test argv;
  its ordinary execution is already required in `TARGET_ARGS_2`.

An added, missing, duplicate, ignored, or filtered required test is a profile
inventory mismatch until this spec and its source-linked count obligations are
reviewed together. The verifier should consume test-result names and statuses
from the fixed invocations, not scan unrelated `--lib` tests.

## Completion conditions

Each selected command must exit zero before the job timeout and its exact test
inventory must pass. The domain totals below are checked using observed output
where the test emits a run summary, or using a named test's passing internal
assertions where it does not:

| Target | Required completed domain |
| --- | --- |
| `program::` | Exactly 12 named tests: 4 MicroVM tests and 8 checked-program validation tests; 3 checked-compiler graphs × 15 `{a,b}` inputs × 2 modes = **90 tuples**; exact/one-under work, active-state, and workspace controls pass, and all 8 validator tests pass by their pinned statuses |
| `safex_source_language` | **65,641** attempts and unique sources; **4,204** accepted, **42,563** unsupported, **18,874** invalid; 65,641 compiler comparisons and **479,256** semantic comparisons; zero resource outcomes/mismatches |
| `safex_language_conformance` | Exactly 13 named tests; **4,329** ASTs × **57** inputs × 2 modes = **493,506** production/model comparisons; all fixed constructor-ID counts pass |
| ordinary `safex_unicode_qualification` | Exactly 1 ordinary test passes and exactly 1 full test is ignored; boundary and negative-control witnesses pass |
| explicit full Unicode target | **1,112,064** scalars complete; UTF-8 widths `[128, 1920, 61440, 1048576]`; **4,448,257** compile attempts, **3,336,193** successes, **1,112,064** typed diagnostic errors, zero resource/unexpected compile errors; **14,456,832** boolean calls complete; **1,112,064** offset checks pass; zero mismatches; `EXHAUSTIVE PASS` marker |

The source-language target emits and asserts its observed sequence counters.
The MicroVM tests emit their tuple/work/state/workspace counters. The checked
program validation tests emit no numeric summary; their exact names and passing
statuses are the evidence, labelled `asserted_by_test_status`, not printed
metrics. The Unicode target emits the scalar totals and completion marker. The API miter currently emits
no counter summary; `checked_api_matches_the_pinned_bounded_domain` computes
and asserts `compile_attempts=4,329`, `model_evaluations=493,506`,
`comparisons=493,506`, and its per-ID AST counts. The profile report MUST label
these as `asserted_by_test` with that test's pass result, not as observed run
output. Adding summary instrumentation is a separate harness change and must
not be simulated by copying expected values into an `observed` field.

The explicit Unicode test is complete only when its own assertions confirm all
counts and it prints the completion marker. Its exact test name is part of the
argv registry, so the command must report one selected full test. A timed-out,
cancelled, killed, filtered-to-zero, skipped, or resource-refused run is
failure, even if earlier
tests passed or the job produced partial counters. A diagnostic/resource error
outside the Unicode test's expected typed offset case is a failure. The
bounded tests' expected resource-limit boundary errors are controls, not domain
refusals.

The implementation MUST check both process/job status and exact profile
completion. It must not treat arbitrary successful `cargo test` output as
completion. Any profile verifier must compare against fixed target names and
counts, reject missing/duplicate summaries, and preserve a nonzero command
status. The existing `ci-gate` job must add this job to `needs` and enforce the
same selection rule: selected means `success` only; skipped is accepted only
when selection is false. Cancellation, timeout, missing verdict, malformed
profile record, or missing completion marker fails the protected roll-up.

The verifier must reject a missing, malformed, stale, or extended
`preflight.json`. It must validate the exact required keys and types, reject
unknown or duplicate JSON fields, and compare the recorded profile ID, true
selector, current commit/tree, Cargo config presence/digests, enforced
environment, profile input identities, fixture and SAFEX05 pins, pinned
toolchain output, and fixed command registry against the current checkout and
job environment. A syntactically valid empty object or `{"errors": []}` is
never a successful preflight. Fixture and SAFEX05 digests are compared with
the fixed reviewed pins above; the other dynamic input records must match the
current preflight recomputation.

Cargo output capture is bounded while the process runs. The Actions shell
captures at most 16 MiB plus one sentinel byte using the existing `head`
utility, and records Cargo's pipeline status separately from the capture
utility's status. A capture status failure, Cargo failure, or log larger than
16 MiB fails verification. The one extra byte detects truncation without
allowing unbounded artifact growth. The Actions job timeout owns process
lifetime; the verifier reads no more than the bounded log size plus sentinel.

Numeric domain summaries are strict records. Each source and Unicode record
must contain exactly its documented set of numeric fields, with each field
occurring once; duplicate, missing, or unknown fields fail verification. The
Unicode width vector must occur exactly once and match all four expected
counts. This prevents repeated key names or extra counters from being silently
collapsed during parsing.

The parser must consume each entire summary line using the current exact
source-output grammar. Source counters use the fixed order
`attempts`, `unique_sources`, `accepted`, `unsupported`, `invalid`,
`valid_but_resource_limited`, `recognizer_limits`, `compiler_comparisons`,
`semantic_comparisons`, followed by the exact
`rejection_counts={UnsupportedConstruct: N, InvalidSyntax: N}` map. Unicode
counters use the fixed order and single-space separators printed by
`print_report`, with one four-value `utf8_widths=[N, N, N, N]` vector.
Numeric values are canonical unsigned ASCII decimals (`0` or a nonzero digit
followed by digits). A malformed value, unknown text, noncanonical separator,
duplicate occurrence, or unconsumed suffix fails; parsing must not skip a bad
token and accept a later valid occurrence.

## Evidence interface and limits of trust

The job produces a plain `safex-rust-qualification-v1` run summary and retains
the command output using the repository's existing pinned artifact mechanism.
The summary records: profile ID, source commit and tree, event/run/job
identity, selected gate boolean, exact argv arrays and working directory,
Rust/Cargo version output and target triple, runner OS/architecture,
hashes of the candidate `Cargo.toml`, `Cargo.lock`, `BUILD`, test/support
sources, the profile runner and its tests, the toolchain pin validator and its
tests, the Go gate selector and its selection tests, normative specs,
root/workspace Cargo configs, the two ancestor-directory marker files, and the fixture
`code/specs/fixtures/safex-v0/source_tokens.json`; each absent ancestor and
`CARGO_HOME` config path; effective Cargo argv/config; the enforced-absent
environment overrides; the preflight, log, and capture byte limits; each
command's separate Cargo and capture exit status/conclusion; and expected/observed
test and domain counts with observation provenance (`observed` versus
`asserted_by_test`). The raw logs remain
available alongside it. The summary is a CI run record only; it is not a
Warrant receipt, not signed evidence, and must not be added to or represented
as an entry in the receipt registry. Receipt profiles are a separate reviewed
change after #21188 stabilizes.

Every tracked Rust source file under
`code/packages/rust/regex-engine/src/`, including nested modules, is an
identity-bearing profile input and must appear individually in `PROFILE_INPUTS`.
The source parent before the Range source reconstruction had these seven files: `ast.rs`, `casefold.rs`, `checked.rs`, `checked/runtime.rs`, `lib.rs`, `program.rs`, and `unicode_tables.rs`. The Range source reconstruction adds `scalar.rs`, making the guarded source inventory eight files. Before Cargo runs, preflight uses the fixed Git query
`git ls-files -z -- code/packages/rust/regex-engine/src` and compares its
tracked `.rs` paths with the source-file entries in `PROFILE_INPUTS`. A failed
query, malformed path list, output over the fixed 64 KiB inventory cap, or
missing entry fails preflight. The same completeness check runs when verifying
the profile summary. A newly tracked Rust source therefore requires an
explicit input entry and reviewed identity before the qualification job can
run.

This is a narrow check of Git-tracked Rust source paths under that prefix; it
is not a general worktree-cleanliness check. Local invocations do not reject
untracked files or unrelated dirty files. The Actions job relies on its fresh
checkout for that separate condition, and the profile does not claim a
clean-worktree certificate.

The SAFEX05 model/evidence spec is the source of the bounded API miter's AST
and count obligations; its currently reviewed SHA-256 is
`2dbafa350ebeadde90c835031540ab3f40b84dc406558645f2973d67e83e4711` (Git blob
`000f8f85bf34eb53ec89c51dc386970316c61ec3`). The profile verifier must
compare this pinned digest as well, so a changed model/count authority requires
a reviewed spec/profile update.

The source-token fixture is an input to the independent source oracle and is
therefore an identity-bearing profile input. Its currently reviewed SHA-256 is
`32e017999518633362f68b030ffff7321d31e960290c9b543ba18c2604831145` (Git blob
`30d80969aa55d3957604f66989e8efe598fc135b`). The report must record the
observed digest; the profile verifier must compare it with this pin. An
intentional fixture change requires a reviewed SAFEX10/SAFEX16 update and a new
profile pin, not silent fixture drift.

The evidence means the recorded commands passed on the named GitHub-hosted
runner with the reported toolchain and checkout. It does not authenticate the
runner host, prove the CI action supply chain, prove that test source is
correct, or establish a universal SafeX theorem. Those limits must remain
visible in job output and any release reference. The tests separately cover a
bounded source grammar domain, a bounded AST/input product, three compiler
produced VM graphs, and a scalar primitive matrix; they do not jointly prove
all pattern/source combinations or arbitrary execution.

Use an explicit finite workflow timeout, provisionally 30 minutes for the
entire selected job including cold Cargo compilation. Timeout is always a
failed qualification, never a partial pass. The timed-out/cancelled process
must not leave a green job summary. This limit may be revised only with measured
CI data and a reviewed spec amendment.

## Required selector and execution negative controls

Before the CI job is made a required path, focused selector/verifier tests must
demonstrate all of these outcomes:

1. A change to any file under the regex-engine package selects the job.
2. A change only to
   `code/specs/SAFEX18-rust-emitted-program-validation.md` selects the job
   even though it maps to no package.
3. A change only to SAFEX14/SAFEX15 or another listed external specification
   selects the job even though it maps to no package.
4. A change only to
   `code/specs/fixtures/safex-v0/source_tokens.json` selects the job even though
   it maps to no package. Mutating its contents without updating the approved
   fixture digest fails the profile verifier.
5. A change only to an unrelated package does not select the job; a null
   changed-file/affected-package snapshot and a forced full build do select it.
6. Removing the explicit ignored Unicode invocation, changing its target or
   mode, filtering it to zero cases, or substituting a short control fails the
   profile verifier even if the default test command exits zero.
7. Wrong Unicode totals/widths, any nonzero mismatch/resource/unexpected error,
   or a missing exhaustive marker fails the full profile.
8. A missing or non-`never` `CARGO_TERM_COLOR` value fails preflight; ANSI
   escapes in a target heading are not normalized by the strict log verifier.
9. A failed, cancelled, timed-out, skipped-selected, or missing command result
   fails the final `CI gate`; a skipped-unselected run is accepted.
10. A modified root/workspace Cargo config, a config appearing at any path
   pinned absent, a config under `CARGO_HOME`, a candidate workspace lock or
   engine manifest differing from its pinned actual-main identity, or a set
   Rust/Cargo flag/wrapper environment variable or a `RUST_TEST_THREADS` value other than
   `1` fails preflight.
11. A wrong profile ID, source/config/fixture hash, toolchain version, duplicate
   summary, or malformed/incomplete run record fails closed.

These tests exercise profile selection and refusal propagation. They are not
additional engine semantics evidence and must not replace the actual full
Unicode run.

## Implementation boundary

The current implementation uses one registry entry, one job in the existing
`ci.yml`, exact result wiring into `ci-gate`, and a Rust-specific verifier for
the fixed profile. It uses the existing pinned checkout, Rust toolchain, and
artifact actions. The ordinary `regex-engine/BUILD` command remains unchanged.
It does not add a separate workflow or broad scheduler.

The refreshed CI change is a private candidate awaiting exact-head review and
release cutover. A local green run or ordinary `CI gate` that did not select and
complete `safex-rust-full-v1` on the reviewed publication head must not be
described as full SafeX qualification. The CI-only candidate is limited to the
reviewed actual-main qualification-CI delta; the registered profile input
closure remains the explicit path set above.


## r7 public-main reconciliation

The normative lock identity for public main `8d009a19adbf71a1e0239e16f0d8975a361c834f` is Git blob `ea224db2a9d4fa84dd7d392cd2566a5a0ba91213` and SHA-256 `c97e5960140035e28581568c158eb73606320324ab9532da7b40fb37b325ffce`. This advances the frozen workspace lock while preserving the previously reviewed profile graph.

## r8 public-main reconciliation

For the r8 integration, the normative workspace inputs are taken from public
main commit `c96cdb47946375573d258a94e68250fde6c3674e` (tree
`4ed895fa1215eeef1531c2ab6d0ff3f235155d4d`). The exact Git object identities
and content digests are:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `f4cfa3753387fc1ffa2b4a2c085c3bd07271c19d` | `7fdcce8af0a461e6b6d69ccd365792205b487e8a6bfc23abc519b861ba1b436b` |
| `code/packages/rust/Cargo.lock` | `f92bb652a1fdfb54d62f5ed123136db25833dcea` | `6ebb0445dde534e11b5571eafd138c18d6164bf0b03a33f603e3e1871cf7ebdf` |

The full public-main manifest and lock are normative. This advance adds the
local `game-grid-nav` workspace package and its lock entry; all 377 registry
package name/version/source/checksum tuples are unchanged from the preceding
public lock. Preserve the complete merged Cargo union when publishing this
profile. The refreshed helper pins for these two Cargo blobs are a separate
implementation commit that follows this specification update. A local static
comparison is inventory evidence only; actual Cargo metadata on the frozen
candidate remains the authority for resolved members, targets, and selected
closure.

## r9 public-main reconciliation

For the r9 integration, the normative workspace inputs are taken from public
main commit `4d1188726c019f8061818994ef806b8a6092252a` (tree
`68e5a8f0bc4d63dfae727e9885077c5e11a21fbe`). The exact Git object identities
and content digests are:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `f78e729db99268372d9b79fc8c9a6d1f76ced2d5` | `737493b20992f3db81bf687d4776fab07c97b4ff480f7526ca6986a07a049e67` |
| `code/packages/rust/Cargo.lock` | `c1765616c7aa513227e7e82c408267a88e70605a` | `af5a17b601cad67f895abf914250e991f2f5b6caa05c861e427c4542c37fd29c` |

The complete public-main manifest and lock are normative. This advance adds
`board-vm-tcp-server` and its lock entry while preserving the previously
integrated `game-grid-nav` package and the full Cargo union. The two refreshed
helper pins are a separate implementation commit that follows this
specification update. A local static comparison is inventory evidence only;
actual Cargo metadata on the frozen candidate remains authoritative for
resolved members, targets, and selected closure.

## r10 public-main reconciliation

For the r10 integration, the normative workspace inputs are taken from public
main commit `3d999d79cbc782db2d104aae7d5d05e32aa62228` (tree
`54c3c15dbe59b3d165107117a1420fde5c2a6539` after the reviewed PR delta is
merged). The complete public-main workspace manifest and lock are preserved,
including the full dependency union. The candidate identities are:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `dbfed4cc3d240f083f401ec456c69c6afcc7aa54` | `cae451fdaf909ca969c9dba14ebf92ae7794e2552a34a1544c8d3fbaf03f290a` |
| `code/packages/rust/Cargo.lock` | `56f2c0e1861e2635df6fe8fa435ced6356564047` | `1a0c2210d5a33071877e74c214b9520d9cbcfa7472674dbf2f1bf806b7173964` |

Main also advances the CI workflow and gate registry. Those upstream changes
are retained; the fixed SafeX selection and validation contract remains
unchanged. The helper identities are refreshed in the implementation that
follows this spec-first update. Actual locked metadata on the final candidate
remains authoritative for resolved workspace members, targets, and selected
closure; validation must run against this exact merged tree.

## r11 public-main reconciliation

For r11, the normative workspace inputs are from public main commit
`503285ac60789445dbf8c64e7ce5063c5f4dfe0a` (tree
`e7cea2390542e301f6bf953f89a8d2a8a52b32c9`), retained in the actual PR #21535
squash commit `d7703ea778575048c377026c975648eb8b4f63cf`. The complete
mainline workspace manifest and lock are normative. This input adds `audio-edit-core` and
`ingot8-oracle-ledger` and the lock entries for those packages, as well as the
two existing `logic-core` dependency edges. It preserves the previous full
Cargo dependency union. The candidate identities are:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `6616f4dabb7302a3a80ed028c63eab65c3dac0e2` | `33a636622de6255ad8d35131473d9f44ce7a5baabefdb49db2bd8c1a1433c038` |
| `code/packages/rust/Cargo.lock` | `78ac60afb9ea4067a976dab660ac2d74c756194b` | `f807f1bec406ed28ddc2da1dec6181fc7382cdfbbe26656c8375098b7cd29930` |

The helper implementation following this specification updates only these two
fixed identities. The seven profile Rust sources, two Cargo configs, and all
other approved PR payload identities remain unchanged. Actual full locked
metadata on the final candidate remains authoritative for workspace members,
targets, and selected closure. The synthetic prospective ref
`6fda83358972e02549d5ea21366843124ba08aa3` is comparison evidence only and is
not an input to source ancestry.

## r12 public-main reconciliation

r11 pinned the workspace Cargo files from #21896. Since then PR #21888
(squash commit `12f6d07a5a`) added the `game-render-list` workspace member and
its lock entry, so every pull request merged with main failed the profile
preflight on these two identities. For r12 the normative workspace inputs come
from public main commit `4788985ceebccd025b1c78513ea81f3d6d6d6c7c` (tree
`46d9560c07713a4b4feaad0629c8911f1cc7400e`). The manifest change is one added
member line. The lock change is one added package entry. No existing package,
version or dependency edge changes, so the previous full Cargo dependency
union is preserved. The candidate identities are:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `aa7efb08917b5b5c473da71eebc1ce89b5250267` | `75199c2b5c3629b36f18d37af8014ade85f42f1003e91a60f0337f964e4145e8` |
| `code/packages/rust/Cargo.lock` | `15c4613d7852ef50d966a6883bf536d9aaf9c240` | `14e833001a61e7ff118eb5ca4fa9094cf021c010dd31563c615d0202fb7ad3a6` |

The helper implementation following this specification updates only these two
fixed identities. The seven profile Rust sources, two Cargo configs, and all
other approved PR payload identities remain unchanged. Actual full locked
metadata on the final candidate remains authoritative for workspace members,
targets, and selected closure.

These two pins break whenever any Rust package is added to the workspace. A
narrower input set (the regex engine's own dependency closure) would stop that
churn; it is a profile design change and is left to a separate revision.

## r13 public-main reconciliation

r12 pinned the workspace Cargo files of public main `4788985ce`. Before r12
merged, PR #21894 (squash commit `f712718d5e`) added the
`ingot8-isa-table-check` workspace member and its lock entry, so main and every
pull request merged with it again failed the profile preflight on these two
identities. For r13 the normative workspace inputs come from public main commit
`5d44e7c5268924eb652c4f9d516339c7e089a14f` (tree
`416338fa2f045f4beecbf9277ca860316e89561c`). The manifest change is one added
member line. The lock change is one added package entry whose dependencies are
all workspace crates (no `source` or `checksum` lines). No existing package,
version or dependency edge changes, so the previous full Cargo dependency union
is preserved. The candidate identities are:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `6ee996e4c53a7d338a15b3bfdb9d64b8f8e9e55e` | `1ce199c00c303c3304e221c31325d5dd21a2a5144969108a359cf127b1ef6433` |
| `code/packages/rust/Cargo.lock` | `53c7e8b737ee3fe831ebb706f5ea8e9eac6cf552` | `1a3728572655c8a2ee631c5ee4e09268869c360fb846519b9f89ddbf1a67e9a3` |

As in r12, only these two fixed identities change; every other profile input
and approved payload identity is unchanged. r11, r12 and r13 landed within one
day, each because a new workspace member raced the previous refresh, which is
the churn r12 predicted.

### R14 actual-main Range source reconstruction

The source-only Range reconstruction is based on public main after PR #21943,
commit `bb5e4216fecde0809aed67dfd33b68fc06c1969e` (tree
`e3d4ce82e057cca90dff973d499493dbebd2220b`). It preserves the current R13 Cargo identities and all unaffected fixed-input
identities. The source commit `40cd20c662bd1740c673c332f4526eff56b25e1d` adds the reviewed checked scalar
range helper; its changed/added source identities are trusted Git blobs:

| Rust source | Git blob |
| --- | --- |
| `code/packages/rust/regex-engine/src/checked/runtime.rs` | `b37f8d4ed592248f7c9cae8d577d7f40134b0d97` |
| `code/packages/rust/regex-engine/src/lib.rs` | `ad976088b74a0c0f0168b2f1fa37f66712858f08` |
| `code/packages/rust/regex-engine/src/program.rs` | `2fd9c4dbe0e5674e6bf44dd3b2ca0f9d6a153680` |
| `code/packages/rust/regex-engine/src/scalar.rs` | `448cbc1408977511b1077ed573b1dd9eee160d32` |

The qualification helper must include all eight tracked Rust source paths and
these four source identities. Other Cargo, toolchain, configuration, fixture,
and fixed profile pins remain exactly those inherited from R13. Any subsequent
reconstruction must derive identities from its own trusted final Git tree.

### R15 public-main Cargo graph reconciliation

The R15 reconciliation starts from reviewed public PR #21954 head
`17e23c488a6b753ccc61a4a113e0501b2b51b65f` and public main
`11c8983409e570a3aa994fa5128fcdf8e2b5dff0`. Main's Rust workspace lock
blob is `263ba9a3e0b848d38197496de305089eeeb66595`, derived from that main
commit's Git tree. Compared with the reviewed R14 lock blob
`53c7e8b737ee3fe831ebb706f5ea8e9eac6cf552`, the change adds the
`coding_adventures_test_bootstrap` dependency edge to `logic-engine`; package
versions are unchanged. Preserve this complete mainline lock graph. The
normal merge also carries the mainline qualification-helper refresh, whose
prospective blob is `acb12ebd39c95676ed2b619dc7049eec8562c3ed`; it retains
R14's scalar source identity and all 43 guarded profile inputs while pinning
the current lock. Do not copy a lock identity from an incoming receipt or
manually replace the merged helper. Before qualification, derive all profile
and fixed-input identities from the reconciled candidate's trusted Git tree.

### Current source-adopter/native/post-Cargo reconciliation

The source-adopter follow-on is reconstructed parent-relatively on actual main
after the PR #21960 spec repair, from verified main commit
`66e6cbbbcd7b1dcf28f7c1b46101ec1773a3893d` (tree
`ae2b3b868416db004e84875c426ba4d8add65f3d`). It preserves the full current
Cargo graph, including `hw-proof` 0.3.0, `ingot4-isa` 0.1.0 and the mainline
`logic-engine` bootstrap edge. Only the regex-engine test package adds the four
reviewed path-only development dependencies `bit-blaster`,
`coding_adventures_sha256`, `coding_adventures_test_bootstrap`, and
`coding_adventures_warrant_ir`; no production Rust dependency or source changes.
The older adopter lockfile is not copied.

The source-adopter candidate Cargo identities, derived from its trusted Git
objects after adding those four development edges, are:

| Input | Candidate Git blob | Content SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `6ee996e4c53a7d338a15b3bfdb9d64b8f8e9e55e` | `1ce199c00c303c3304e221c31325d5dd21a2a5144969108a359cf127b1ef6433` |
| `code/packages/rust/Cargo.lock` | `264e7c8d7fe2b55fc3dd44fd70d7d60f243145d2` | `4483d9e5b73fd2857a144522a82453f9f1977377c1ef56d28818d7cd19408c1c` |
| `code/packages/rust/regex-engine/Cargo.toml` | `1a63365d36311fa7885ccc88be1c8962c5b34cc9` | `39693f591fc551119bc4b42f21ef3ba579bdb46d05b3047223756560cf18719e` |

The source-adopter stage itself added no profile targets. A later current-main
receipt integration adds `safex_receipt.rs` as a compiled support module and
SAFEX12 as its normative contract; see the current-main receipt reconciliation
at the end of this specification for the resulting 45-input profile closure
and exact test inventory. Do not treat those additions as part of the earlier
43-input snapshot.

### Current-main run-receipt profile reconciliation

The receipt reconstruction is parent-relative on verified public main
`3a03ee09945001c18d7d40cf9a39ab2ad4b64160` (tree
`83ea5e65c0597fd842a94bbb227a5cda107afc79`). It preserves that mainline
workspace Cargo union, source-adopter tests, scalar helpers, current SAFEX13
diagnostic contract, and the 14 fixed profile identities. The receipt runner
uses the already-present path-only `coding_adventures_sha256` development
dependency. Current public-main Cargo identities are: workspace manifest blob
`d0a37cff9406c14976840b036b6b02a7d851140e` / SHA-256
`c2beecccb22ce20270375bce9876a25b476e46ae0f692bc91464ebbdc5cf10df`, lock
blob `6d543e9ad380a191d4a5c01d6994a2eff044dc42` / SHA-256
`a4f6a8113d60ea16bbc0581d435aa34c4d8bc1383ce9f2ce15a14f68ebd5bc3c`, and
regex-engine manifest blob `1a63365d36311fa7885ccc88be1c8962c5b34cc9` /
SHA-256 `39693f591fc551119bc4b42f21ef3ba579bdb46d05b3047223756560cf18719e`.
Preserve these current-main Cargo files and the full dependency union. Refresh
helper pins from the exact final trusted Git tree before qualification; never
use private lock pins or older public-main Cargo identities.

The current public-main helper has 43 explicit profile inputs. The receipt
closure adds two paths:
`code/packages/rust/regex-engine/tests/support/safex_receipt.rs`, compiled into
the source and API integration tests, and
`code/specs/SAFEX12-bounded-conformance-run-receipts.md`, the normative receipt
contract. Thus this profile closure has 45 explicit paths. The receipt example
is not compiled by the three SAFEX16 commands and is not added to this list;
the runner separately includes and hashes its own source and all selected
current test/spec inputs.

The two helper tests are compiled into both integration-test binaries. The
exact source test inventory is 13 names and the exact API test inventory is 13
names. Each target includes
`safex_receipt::tests::bounded_json_rejects_duplicate_keys_and_limits` and
`safex_receipt::tests::row_identity_and_outcome_digests_are_separate_domains`.
These are counted profile tests, not unregistered helper executions. The
profile runner, this specification, and its tests must all carry the same
45-path closure and the complete source/API names. Keep all 14 existing fixed
identity pins; derive every input identity, including the two additions, from
the exact frozen candidate. Do not relax the CI-path preflight for local runs.

### Public-main profile snapshot before receipt closure

The following mainline snapshot and append-only Cargo records describe the main profile before the feature-branch receipt closure above. They remain historical inputs and do not remove the branch receipt tests or its 45-input profile. The two Twig/lighting append sections below are retained; the final combined candidate authority follows them.

The fixed-profile list remains 43 inputs and the native source inventory still
contains the same eight production Rust sources. These receipt tests are package
BUILD/native/export checks, not additions to the three fixed profile test-name
sets. The helper identity implementation must pin the exact two changed Cargo
input blobs above and preserve every other current profile/fixed identity. If
either Cargo input changes, derive a new pin from the final trusted Git tree
and update this specification before helper changes or qualification.

### Twig Warrant development-dependency input refresh

The bounded Twig return-contract candidate adds the existing local
`coding_adventures_warrant_grammar` development dependency to `twig-type-checker`.
Its workspace lock differs from the base only by that dependency edge; package
versions and all existing dependency edges are preserved. The exact candidate
`code/packages/rust/Cargo.lock` is Git blob `0993553ffd81e5de7a55f1dde66306d3eee7ab0b`
with content SHA-256 `aa5087e1e0c8f343ddd856a98067bbbccb8a6c9c33cc4958465bbff667a56aec`.

Refresh only that lock identity in the qualification helper. Keep the profile
ID, all three commands, target selectors, test-name sets, resource bounds,
configuration checks, workflow selection and completion verifier unchanged. A
matching preflight is not qualification: the full three-command profile and
its result verification must execute again against the combined candidate.

### Twig return candidate reconciliation with lighting workspace inputs

Reconcile the bounded Twig return candidate with public main
`b3317e71110d897b780d5bb0c677ede4fef01bb4`. Preserve main's complete workspace
manifest and dependency union, including `lighting2d-visibility`, and retain the
existing local Warrant grammar development-dependency edge in `twig-type-checker`.
The combined candidate has these exact input identities:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `ac011633f286a507a8473fbf5e98c776e907b68e` | `4c8bbe351f80c4a09d25c0eb704f458099be1de12d8a6eed500aedc4359c9a46` |
| `code/packages/rust/Cargo.lock` | `583707244f84be87e22db9aaf828d3878bb792c7` | `8e806a8e03951055cabdc4e26d383bc40d821e24e7b0735d60082417b62bef01` |

The following merge resolution must keep main's manifest pin and replace only
the conflicting lock pin with the combined lock identity above. Every other
profile input identity, all three fixed commands, selectors, counters, resource
bounds, workflow and completion verifier remain unchanged. Validate the exact
combined manifest and lock; neither parent lock is authoritative for the merged
candidate. An old-parent lock must still fail identity validation. A successful
identity check is distinct from execution of the full qualification profile.

### Combined candidate Cargo identity authority for PR #22086

The historical Cargo identities above describe their named source snapshots;
they remain valid historical records and are not rewritten. For the combined
PR #22086 candidate after reconciling public main
`61e22966b9cc8ae9f2e53e8b35050d49970ba398`, use these final workspace inputs:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `ac011633f286a507a8473fbf5e98c776e907b68e` | `4c8bbe351f80c4a09d25c0eb704f458099be1de12d8a6eed500aedc4359c9a46` |
| `code/packages/rust/Cargo.lock` | `583707244f84be87e22db9aaf828d3878bb792c7` | `8e806a8e03951055cabdc4e26d383bc40d821e24e7b0735d60082417b62bef01` |

These identities preserve the full merged workspace dependency union, including
the `lighting2d-visibility` member and the existing Twig Warrant grammar
development dependency. The Twig-only intermediate lock identity
`0993553ffd81e5de7a55f1dde66306d3eee7ab0b` is historical and superseded by
the combined lock above; it is not a pin for the combined candidate.

This Cargo refresh changes only the two workspace identity entries in the
qualification helper. Preserve the current receipt-expanded profile closure of
45 explicit inputs, all 14 fixed identities, the complete 13-name source and
13-name API inventories, the two compiled receipt helper tests, all three
commands and selectors, semantic counters, Unicode domain, configuration
checks, resource bounds, and completion verifier. The receipt module and SAFEX12
remain in the profile as recorded above. Derive and validate every final input
identity from the frozen combined Git tree before qualification.

### PR #22086 mainline Cargo identity refresh after merge commit 4987394

The historical identities above remain records of their named snapshots. For
the next combined PR #22086 candidate, after merging public main
`6ca5cbe7493cce7179d9d68642ee48e056a7d0e8` into feature head
`4987394857c0ddfc3f54ad82c493ff2aef614f7f`, use these workspace identities:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `6c5f239e0271d69331cc915329f6f25c2df90970` | `f09c3685274b688b939c7bb13c633693345d995dc71ae79c6042b9f9abbd1c93` |
| `code/packages/rust/Cargo.lock` | `89b77875559ff19a874c057ff6453fe2c3130a7b` | `90f59650713ff046ffeb797c09db35d3a5575c84b16d06a0d8295c04221ab5f0` |

These inputs include the mainline `brick-models` workspace additions and the
existing TensorFlow Warrant CI/registry wiring. Refresh only these two
qualification-helper identity entries. Preserve the receipt-expanded profile
closure of 45 inputs, all 14 fixed identities, the complete 13-name source and
13-name API inventories, the two receipt helper tests, and all commands,
selectors, counters, diagnostics, bounds, configuration checks and verifier
semantics. Derive and validate the final input identities from the frozen
combined Git tree before qualification.

The `chief-of-staff-net-fetch` change for #22146 adds three dependency lines to
the workspace lockfile and leaves every other profile input unchanged. Refresh
only the lockfile entry:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.lock` | `d57702b61df91dfde13ff816ce7b4b1a11e4ac06` | `5badb96c49af12e50c6475c895b447134136ad24101e20064ed88d449a342ad1` |

Any change to the workspace `Cargo.lock` must refresh this pin, both the helper
constant and a record here, in the same change; otherwise the SafeX profile
preflight fails with an identity mismatch.

The key and config file protection for #22132 makes
`chief-of-staff-daemon-keyring` depend on `chief-of-staff-daemon-secret-file`,
which adds one line to the workspace lockfile. Refresh only the lockfile entry
(the identity below is of the lockfile after merging the #21647 change):

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.lock` | `c32c8b6e5ae333e653833a459a5628192a1a33d0` | `7dd310519ffb3829bff7a580cefc4030bcc36c248267c6ac96234dec95802587` |

The vault anchor ownership fix (#22131) adds one workspace dependency line,
`vault-sealed-store` on `chief-of-staff-daemon-secret-file`, and again leaves
every other profile input unchanged. Refresh only the lockfile entry (the
identity below is of the lockfile after merging the #21647 and #22132 changes):

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.lock` | `cd98b9cf15d821b9b31fdda2aa1d6a6850570f0f` | `5a049bd740dd7396ba71ff65e7c5bdf56cb615ed8d55edaefaee45eb929b0b90` |

### Reviewed diagnostic compatibility profile extension

The next diagnostic compatibility change is additive to the current combined
profile. Its tracked integration fixture is the 46th explicit profile input.
The existing profile inputs, all 14 fixed identity slots, 13-name source-test
inventory, 13-name API-test inventory, two receipt helper tests, all semantic
counters, full Unicode domain, configuration checks, resource bounds, workflow
selection and completion verifier remain in force. The one curated diagnostic
test is registered separately as one compatibility test; it is not counted as
a source-language or API-domain test.

Keep the profile at three fixed commands. Command 2 adds the dedicated
`safex_diagnostic_compatibility` integration target to its existing set of
unfiltered integration targets. The target contains exactly one test function,
`curated_diagnostics_follow_the_public_safex13_discriminators`. Register its
Cargo heading and exact expected test event under command 2. The strict parser
must account for the target's test events and result summary independently,
require exactly that one passing event, and continue rejecting filtered tests
for command 2. Do not apply a global test-name filter to command 2 because that
would suppress tests in its other integration targets. Command 3 continues to
select the ignored full-Unicode qualification test separately.

The earlier `ast.rs` row in the seven-source current-main table above
(`8f0b83621ffe1cc259abaca69ca1f2d37515a764` / SHA-256
`defa660fd090dbce606efb2f04ad815c36ee10296bde13c062812f974eec2eb3`) is a
historical snapshot and is superseded for this current 46-input diagnostic
extension. The authoritative identities for this extension are:

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/regex-engine/src/ast.rs` | `1f3d7ddb1d7b02e57f6920823d480b1dcf7e5257` | `a1002d82fe3f8471aa5113dcb8672ece12fe0aef906bc6588e4fb7cf96bc823e` |
| `code/packages/rust/regex-engine/tests/safex_diagnostic_compatibility.rs` | `31177c8136059285a48a2c0ef23f0117f744069e` | `81aeb1020fb893d7bf48b8fa1816616ece2cd88d9365bc5bcabb6c04100b55af` |

The checked.rs row in the historical seven-source table above
(`6b53cd6d9ef3528fd84858546ad4a6effdb797b3` / SHA-256
`7c84d33c2a00f238193f6b4b2ef2b328ece9cfc000e5c0ddf71b7f22ee74d080`) is also
superseded for this repair revision. The only planned checked.rs change is the
existing `#[cfg(test)]` assertion in
`diagnostics_pin_stable_ids_and_utf8_byte_spans`: replace its expected
`SourceSpan { start_byte: 0, end_byte: 8 }` for `r"\k<name>"` with the
independent normative constant `SourceSpan { start_byte: 0, end_byte: 3 }`.
SAFEX13 defines the named-backreference discriminator as exactly the three
ASCII bytes backslash, `k`, and `<`; the expected span must remain a literal
contract value and must not be calculated from the production result. No
production code in checked.rs changes.

| Input | Git blob | SHA-256 | Fixed identity slot |
| --- | --- | --- | --- |
| `code/packages/rust/regex-engine/src/ast.rs` | `1f3d7ddb1d7b02e57f6920823d480b1dcf7e5257` | `a1002d82fe3f8471aa5113dcb8672ece12fe0aef906bc6588e4fb7cf96bc823e` | existing |
| `code/packages/rust/regex-engine/src/checked.rs` | `0cdcccd6c11975aa5744250516a6b2217e5f54a6` | `d98131e1d1eea70cf8570c71c161413cf845171cca5ba7c90b411201ac693a67` | existing |
| `code/packages/rust/regex-engine/tests/safex_diagnostic_compatibility.rs` | `31177c8136059285a48a2c0ef23f0117f744069e` | `81aeb1020fb893d7bf48b8fa1816616ece2cd88d9365bc5bcabb6c04100b55af` | none; profile input 46 |

The AST and test-only checked.rs changes replace two of the existing 14 fixed
identity records; preserve the remaining 12 unchanged. The fixture is the 46th
current profile input and does not add a fixed identity slot. Preserve command
count 3, source/API inventories 13/13, compatibility inventory 1, receipt
additions, all other profile semantics, and the partial-coverage limit. The
full 46-input identity reconciliation must succeed before running the profile;
earlier receipts do not qualify the changed source or test.

### Scalar source-frame receipt input closure

The 46-input count and 46th-input wording in the preceding diagnostic-only
extension describe the prior profile revision and are superseded here.
The current profile input closure additionally includes
`code/specs/SAFEX09-source-bound-helper-receipts.md` and
`code/packages/rust/regex-engine/tests/safex_scalar_receipt.rs`, bringing the
explicit identity-bearing input count to 48. The fixed identity slots remain
14, with current AST and test-only checked.rs source identities in their
existing slots; source/API/curated diagnostic inventories remain 13/13/1 and
the fixed command count remains 3. These two added files bind the source-frame
contract and its native receipt test as profile inputs, but do not add a
command or selector. The 16 `safex_scalar_receipt` tests are package-BUILD
evidence and must be reported separately from selected command-1/2/3 profile
results.

The existing SafeX CI gate's `code/packages/rust/regex-engine/**` package path
already covers the scalar receipt test. Add SAFEX09 to the gate's explicit
external path list so a change to that normative spec alone also selects the
existing gate. No workflow or gate-ID change is required.

### SafeX v1 workspace Cargo identity refresh (PR #22667)

SafeX v1 adds its crates to the Rust workspace, so both workspace Cargo
identities change. Only those two of the fixed identity records are replaced;
the profile's inputs, commands and inventories are unchanged.

| Input | Git blob | SHA-256 |
| --- | --- | --- |
| `code/packages/rust/Cargo.toml` | `5735923d12de539290dbba4b09cfa7c180c80d30` | `60a83c7411fba0c6d4ee07b48a14eb80ee70a2527172fb7e21ab214f58a2e57e` |
| `code/packages/rust/Cargo.lock` | `b5b720b11231069067101e3fa27bf91563bd4feb` | `52cafdc34b3df89e6e4cc0bc0da6dade4f15aeedf011ed5dc2263e352cd947b9` |

To re-pin after either file changes again (a later commit or a merge of main):
run `git hash-object code/packages/rust/Cargo.toml code/packages/rust/Cargo.lock`
and `shasum -a 256` on the same files, put the blobs in
`EXPECTED_INPUT_IDENTITIES` in `code/scripts/safex_rust_qualification.py`,
update this table, and run
`python3 code/scripts/safex_rust_qualification.py preflight`.
