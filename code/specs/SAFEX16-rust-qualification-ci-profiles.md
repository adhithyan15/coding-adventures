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

This specification records no Git blob or content digest for any profile
input other than the two Cargo config files. How inputs are identified is
defined in [Input identity](#input-identity).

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
commits. That historical comparison is not a claim about today's mainline.

## Input identity

The profile source keeps the **list** of its inputs (`PROFILE_INPUTS`) and no
hand-maintained fingerprint of them. Identities are computed from the checkout
on every run:

1. Preflight reads every listed input and records its Git blob ID and content
   SHA-256 in `preflight.json`. A listed input that is missing fails preflight.
2. Preflight requires each observed blob ID to equal the blob that the recorded
   source commit's tree holds for that path (`git ls-tree`), as a regular file.
   An input that is untracked or edited after checkout fails. So does one that
   is a symlink, or is reached through a symlinked directory, even when the
   target holds identical bytes: both preflight and verification require each
   input to resolve to its own path under the checkout root. Git objects are
   read with `--no-replace-objects`, so a local replace ref cannot change the
   recorded tree or the comparison. The recorded commit therefore really does
   name the bytes that were qualified.
3. Verification recomputes the same record after Cargo has run and requires it
   to equal the one preflight wrote, field by field. An input, or the source
   commit, that changed during the run fails. `summary.json` carries the
   identities.
4. Lockfile integrity is Cargo's job: all three fixed commands pass `--locked`,
   so a `Cargo.lock` that does not satisfy the workspace manifests makes the
   command, and therefore the profile, fail.

**What changed and why.** Earlier revisions also hard-coded the expected blob
(and sometimes SHA-256) of 14 inputs, among them the shared workspace
`Cargo.toml` and `Cargo.lock`, in both the helper and this document. Every
change to the lockfile by any package had to edit that constant, and two open
pull requests doing so conflicted with each other each time one merged (pull
request #21966 needed three extra merges of main for that hunk alone). Those
constants, their tables and the per-candidate refresh records are removed. Git
history holds them.

**What this gives up.** A changed input no longer needs a matching edit to the
helper before the profile will run. Reviewing a change to a source, fixture or
SAFEX05 model authority is the job of ordinary pull-request review, as for any
other file. The fixed test-name inventories and domain counts below still fail
a change that alters what is tested.

In particular the workspace `Cargo.toml` is no longer pinned. A committed
`[patch.crates-io]` or `[profile]` change there is accepted by preflight. The
fixed `--config` overrides counter only the profile settings they name. Nor is
the lockfile's content reviewed by the profile: `--locked` accepts any lock
that satisfies the manifests, including one that resolves to different
dependency versions or sources. Pull-request review is what covers those.

**What stays pinned.** The two Cargo config files keep exact reviewed SHA-256
values. Cargo config can name a compiler wrapper, a linker, a target runner or
extra compiler flags, so it decides *what runs* rather than *what is
qualified*, and `--locked` does not constrain it. These files are small and
rarely change. The reviewed values, which `EXPECTED_CONFIG_SHA256` in the
helper must equal, are:

| Cargo config | Content SHA-256 |
| --- | --- |
| `.cargo/config.toml` | `81dad96badab5e1bfa86cf4961fd8236f03c5d0659621e6d3d4d7a0b62743e5a` |
| `code/packages/rust/.cargo/config.toml` | `335950d0f4365ccbedb8ed0b6ebd9f6166f127bf5bec2bf09196d163deba4684` |

The Rust and Cargo version pin is likewise unchanged.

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
workspace-level `config.toml` files; their reviewed SHA-256 values are listed
under [Input identity](#input-identity). `code/.cargo/**`, `code/packages/.cargo/**`, all four
no-extension `config` files, and both `$CARGO_HOME` config forms are absent.
For every present file, record presence, Git blob when tracked, and SHA-256;
for every absent path, record explicit absence. Any changed digest, unexpected
file, or unexpected absence fails preflight. The existing root and workspace
config files are inputs even though their only current setting is a Windows
linker selection which is inactive on this Linux lane.

The workspace lock, workspace manifest, and regex-engine package manifest are
the graph inputs to each `cargo test --locked` profile. They are identified per
run as described in [Input identity](#input-identity); the profile runs against
the checkout's complete Cargo graph, including unrelated workspace members and
dependencies.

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
environment, profile input identities, pinned
toolchain output, and fixed command registry against the current checkout and
job environment. A syntactically valid empty object or `{"errors": []}` is
never a successful preflight. Every input record must match the current
preflight recomputation.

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
explicit input entry before the qualification job can run.

This is a narrow check of Git-tracked Rust source paths under that prefix; it
is not a general worktree-cleanliness check. Local invocations do not reject
untracked files or unrelated dirty files. The Actions job relies on its fresh
checkout for that separate condition, and the profile does not claim a
clean-worktree certificate.

The SAFEX05 model/evidence spec is the source of the bounded API miter's AST
and count obligations, and the source-token fixture is an input to the
independent source oracle. Both are identity-bearing profile inputs: their
observed identities are recorded and checked as described in
[Input identity](#input-identity).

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
   it maps to no package. Mutating it in the checkout without committing, or
   between preflight and verification, fails the profile.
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
   pinned absent, a config under `CARGO_HOME`, or a set Rust/Cargo
   flag/wrapper environment variable or a `RUST_TEST_THREADS` value other than
   `1` fails preflight.
11. A wrong profile ID, config hash, toolchain version, duplicate summary, or
   malformed/incomplete run record fails closed.
12. A listed input that is missing, untracked, or differs from the source
   commit fails preflight; one that changes between preflight and verification
   fails verification. A lockfile that does not satisfy the manifests is
   refused by `--locked`.
13. A committed change to `Cargo.lock` needs no edit to the helper.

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


## Run-receipt profile closure

The receipt closure adds two paths to the 43 earlier profile inputs:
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
45-path closure and the complete source/API names. Do not relax the CI-path
preflight for local runs.

### Reviewed diagnostic compatibility profile extension

The next diagnostic compatibility change is additive to the current combined
profile. Its tracked integration fixture is the 46th explicit profile input.
The existing profile inputs, 13-name source-test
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

The one `checked.rs` change in that revision was to the existing
`#[cfg(test)]` assertion `diagnostics_pin_stable_ids_and_utf8_byte_spans`: the
expected span for `r"\k<name>"` is the independent normative constant
`SourceSpan { start_byte: 0, end_byte: 3 }`. SAFEX13 defines the
named-backreference discriminator as exactly the three ASCII bytes backslash,
`k`, and `<`; the expected span must remain a literal contract value and must
not be calculated from the production result.

### Scalar source-frame receipt input closure

The 46-input count and 46th-input wording in the preceding diagnostic-only
extension describe the prior profile revision and are superseded here.
The current profile input closure additionally includes
`code/specs/SAFEX09-source-bound-helper-receipts.md` and
`code/packages/rust/regex-engine/tests/safex_scalar_receipt.rs`, bringing the
explicit identity-bearing input count to 48. Source/API/curated diagnostic
inventories remain 13/13/1 and the fixed command count remains 3. These two added files bind the source-frame
contract and its native receipt test as profile inputs, but do not add a
command or selector. The 16 `safex_scalar_receipt` tests are package-BUILD
evidence and must be reported separately from selected command-1/2/3 profile
results.

The existing SafeX CI gate's `code/packages/rust/regex-engine/**` package path
already covers the scalar receipt test. Add SAFEX09 to the gate's explicit
external path list so a change to that normative spec alone also selects the
existing gate. No workflow or gate-ID change is required.

### regex-engine 0.7.0 legacy-parser reconciliation

Issue #22557 fixes negated escapes inside bracket classes and refuses unknown
escapes in the legacy `Regex` profile. It changes `ast.rs` (the parser shared
with the checked profile; checked parsing still rejects every class escape it
rejected before), one call in `lib.rs`, one unit test in `checked.rs`, the
engine manifest version and the workspace lock's `regex-engine` version. The
profile's targets and inventory are unchanged.

### regex-engine 0.8.0 legacy-parser reconciliation

regex-engine 0.8.0 adds `\A`, `\z` and the `\x`, `\u`, `\U` code-point escapes to
the legacy `Regex` profile. It changes `ast.rs` (the parser shared with the
checked profile; checked parsing refuses all of the new forms, as before), the
engine manifest version and the workspace lock's `regex-engine` version. The
profile's targets and inventory are unchanged.

### regex-engine 0.9.0 legacy-parser reconciliation

regex-engine 0.9.0 implements multi-line `^`/`$` under `(?m)` and scoped flag
groups in the legacy `Regex` profile (#22595). It changes `ast.rs` (the parser
shared with the checked profile; checked parsing refuses every flag group, as
before), `program.rs` (the compiler and VM, where the case-folding flag moved
from the program onto each instruction, which checked-program validation still
requires to be off), `lib.rs`, the engine manifest version and the workspace
lock's `regex-engine` version.
Within the same unreleased version, #22626 bounded legacy compile memory:
instructions share class range tables (checked-program validation and the
checked VM read the same ranges, and checked limits are unchanged), and the
legacy profile gained pattern-length and class-range limits. It also stopped
recompiling repeated bodies, which leaves the compiled program identical.
#22639 then added match budgets and single-pass iteration to the legacy profile
(the checked VM is untouched), and `program_size` and `class_range_count`
accessors so that engram can limit what one query compiles. The byte offsets
that SAFEX09 pins in `lib.rs` and `program.rs` moved with these changes. The
profile's targets and inventory are unchanged.
