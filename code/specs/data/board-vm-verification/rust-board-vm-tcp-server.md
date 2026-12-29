# BVM10 Rust review profile: `board-vm-tcp-server`

Status: source-review map only. This profile has no test result, coverage
result, proof, CWE discharge, release tier, or qualification claim. The
Sources are `code/packages/rust/board-vm-tcp-server/src/lib.rs`, `code/packages/rust/board-vm-tcp-server/tests/owned_lifecycle.rs`, and `code/packages/rust/board-vm-device/src/lib.rs`. Bind each path to selected commit/tree and exact content digest before applying this review map.
The profile accounts for all 29 registry classes and all 15 Rust-local rows
present in the canonical lane inventory below (44 rows total), including
supply-chain/build rows.

## Reviewed production surface

Server symbols: `OwnedBoardVmTcpServer::bind_owned`,
`OwnedBoardVmTcpServer::local_addr`, `OwnedBoardVmTcpServer::has_active_peer`,
`OwnedBoardVmTcpServer::retry_cleanup`, `OwnedBoardVmTcpServer::poll`,
`OwnedBoardVmTcpServer::shutdown`, `OwnedBoardVmTcpServer::finish_peer`,
`OwnedBoardVmTcpServer::drop`, `TcpDeviceByteStream::new`,
`TcpDeviceByteStream::expired_error`, `TcpDeviceByteStream::track_byte`,
`TcpDeviceByteStream::remaining_until_expiry`,
`TcpDeviceByteStream::try_read_one`, `TcpDeviceByteStream::write_bounded`,
`read_one_from`, `write_with_deadline`, and the `DeviceByteStream` impl for
`TcpDeviceByteStream`. Device helper surface is the caller-supplied HAL
adapter in `board-vm-device/src/lib.rs`; its direct capability declaration is
empty. Rust safe-code and dependency closure are review assumptions, not
formal exclusions.

## Exact test inventory

Unit tests (14): `final_write_at_inclusive_deadline_is_rejected`,
`would_block_is_a_no_byte_result_for_the_endpoint_layer`,
`short_writes_preserve_exact_unsent_suffix_without_redispatch`,
`would_block_and_interrupted_preserve_suffix_until_completion`,
`expiry_before_first_write_makes_zero_calls`,
`retryable_error_then_deadline_makes_no_extra_attempt`,
`write_failures_and_bounds_are_typed_errors_without_panic`,
`read_one_maps_retry_eof_partial_eof_and_hard_io_exactly`,
`tcp_config_accepts_only_finite_caps_and_positive_budget`,
`blocking_adapter_reads_complete_and_truncated_frames`,
`blocking_adapter_write_enforces_response_bound_and_exact_bytes`,
`blocking_adapter_reports_idle_and_partial_frame_deadlines`,
`close_reason_preserves_typed_adapter_failures`,
`retry_cleanup_is_idempotent_without_pending_device`.

Public tests (26): `accepted_poll_never_schedules_background_and_second_peer_waits`,
`literal_ping_is_served_without_background_dispatch`,
`eof_resets_before_fresh_factory_accept`,
`clean_eof_with_live_handle_runs_cleanup_before_next_accept`,
`zero_configured_background_budget_is_rejected_before_bind`,
`scheduled_background_failure_retains_preceding_served_and_cleanup_custody`,
`scheduled_background_failure_with_successful_cleanup_allows_fresh_factory_peer`,
`queued_peer_waits_for_explicit_retry_before_accept`,
`pending_drop_does_not_implicitly_retry_cleanup`,
`active_shutdown_quarantines_live_token_until_explicit_retry`,
`active_drop_attempts_at_most_one_reset`,
`admission_boundaries_have_literal_refusal_and_error_oracles`,
`foreground_and_background_budget_admission_edges_are_typed`,
`framing_envelope_and_capacity_rows_keep_exact_causes`,
`valid_constrained_pong_and_bad_crc_have_literal_responses`,
`constrained_capacity_rows_report_exact_causes`,
`zero_and_max_plus_one_capacities_fail_before_factory`,
`bounded_idle_and_frame_deadlines_close_exact_peer`,
`truncated_live_handle_quarantines_then_retries_for_queued_peer`,
`the_device_and_the_server_default_to_the_models_budget`,
`direct_slice_clamp_rows_are_finite_and_hal_observable`,
`max_budget_uses_independent_finite_fixture`,
`server_scheduled_slice_is_one_bounded_step_per_poll`,
`idle_background_failure_retains_exact_custody_without_extra_traffic`,
`tcp_server_error_display_has_literal_public_contracts`,
`public_state_tracks_accept_close_pending_and_listener_retirement`.

The per-slice expectations of the background tests (instructions executed,
stack depth, virtual time, open handles, ordered HAL records, the offset of
a scripted write fault, and the wire bytes of the `RUN_REPORT`) are not
literals. They are computed by `lap_model` in `tests/owned_lifecycle.rs`, an
interpreter of the fixture bytes that shares no code with the runtime and
applies three rules: a slice ends at the first taken backward jump at which
it has executed at least its budget, it also ends when a call that may wait
(`time.sleep_ms`, the only one the fixtures make) returns with the budget
reached and code left (BVM03, "Instruction Budget"), and every background
slice has a budget of 1. `the_device_and_the_server_default_to_the_models_budget`
ties the third rule to the two crates' constants. Negative controls: with
the model's budget set to 13, five of the public tests fail; with the
model's second rule removed, eight fail. When the runtime gained the second
rule, adding it to the model was enough to make six of those eight pass
again without touching them; the other two
(`max_budget_uses_independent_finite_fixture` and
`idle_background_failure_retains_exact_custody_without_extra_traffic`) had
assumed how many slices a program takes and now ask the model.

The command locator for a named unit is `cargo test -p board-vm-tcp-server
<exact-name>`; the public locator is the same command with the public test
name. Commands are evidence locators only and were not run for this artifact.

## Review rows

Each row has: ID; boundary/bad outcome; production symbol; invariant; exact
validation locator; finite domain/assumptions; open gap.

| ID | Boundary / bad outcome | Symbol | Invariant | Named validation locator | Finite domain / assumptions | Open gap |
|---|---|---|---|---|---|---|
| CWE-416 | peer cleanup handle could be used after reset | `finish_peer`, `retry_cleanup` | peer handle is detached before cleanup; the device remains in custody until `stop_and_reset` succeeds | `pending_drop_does_not_implicitly_retry_cleanup` | one live handle and one retry | dependency/unsafe closure review |
| CWE-787 | frame write could exceed caller buffer | `write_bounded` | writes stay within configured cap | `write_failures_and_bounds_are_typed_errors_without_panic` | cap 0, max, max+1 | allocator and platform behavior |
| CWE-125 | read could index past frame | `try_read_one`, `read_one_from` | reads honor available bytes | `read_one_maps_retry_eof_partial_eof_and_hard_io_exactly` | EOF, partial, retry, hard I/O | dependency closure |
| CWE-415 | cleanup could run twice | `retry_cleanup`, `drop` | ordinary poll and Drop do not retry pending cleanup; explicit retry may attempt cleanup more than once while custody remains | `retry_cleanup_is_idempotent_without_pending_device` | no pending/live and repeated retry | concurrent drop review |
| CWE-476 | absent peer/HAL could dereference | `poll`, `finish_peer` | optional state checked before use | `public_state_tracks_accept_close_pending_and_listener_retirement` | idle, accepted, closed states | panic-path audit |
| CWE-190 | length/budget arithmetic could wrap | `admit_payload`, `write_bounded` | checked finite caps precede arithmetic | `admission_boundaries_have_literal_refusal_and_error_oracles` | zero, max, max+1, configured budgets | wider platform integer audit |
| CWE-78 | input could reach OS command execution | server public API | no command dispatcher in reviewed server | `tcp_server_error_display_has_literal_public_contracts` | TCP frames only | transitive/build scripts not covered |
| CWE-89 | input could reach SQL sink | server public API | no SQL sink in reviewed source | `framing_envelope_and_capacity_rows_keep_exact_causes` | frame corpus slice | dependency closure |
| CWE-22 | peer data could select filesystem path | `poll`, `TcpDeviceByteStream` | no filesystem path sink in reviewed source | `tcp_server_error_display_has_literal_public_contracts` | network payloads | HAL/dependency sink review |
| CWE-79 | peer text could be rendered as HTML | error formatting | diagnostics remain protocol text | `tcp_server_error_display_has_literal_public_contracts` | bounded error strings | downstream renderer |
| CWE-94 | peer data could become executable code | `poll` | frames route only protocol/device operations | `literal_ping_is_served_without_background_dispatch` | PING and bounded frame cases | bytecode/device dependency review |
| CWE-116 | error text could lose escaping | `TcpServerError` display | formatting uses typed bounded diagnostics | `tcp_server_error_display_has_literal_public_contracts` | public error variants | consumer log policy |
| CWE-117 | peer text could forge logs | error display | diagnostics are bounded and typed | `tcp_server_error_display_has_literal_public_contracts` | long/typed errors | logger integration |
| CWE-400 | peer can exhaust work/budget | `admit_run`, `poll` | finite foreground/background budgets | `foreground_and_background_budget_admission_edges_are_typed` | configured budgets and one step/poll | sustained adversarial workload |
| CWE-409 | compressed/decompressed input could expand | protocol/device frame admission | no decompressor in reviewed server | `framing_envelope_and_capacity_rows_keep_exact_causes` | bounded raw frames | dependency/protocol future paths |
| CWE-674 | recursive input could exhaust stack | `poll`, device dispatch | server loop is bounded per poll | `server_scheduled_slice_is_one_bounded_step_per_poll` | one scheduled step | device recursion audit |
| CWE-1333 | regex input could consume unbounded CPU | server source | no regex engine in reviewed server | `tcp_server_error_display_has_literal_public_contracts` | no regex surface | dependency closure |
| CWE-407 | malformed peer could trigger poor complexity | `try_read_one`, `write_bounded` | bounded frame and retry loops | `bounded_idle_and_frame_deadlines_close_exact_peer` | finite caps/deadlines | benchmark under hostile streams |
| CWE-208 | timing reveals state or stalls | `expired_error`, `write_with_deadline` | finite deadlines and typed transitions | `blocking_adapter_reports_idle_and_partial_frame_deadlines` | idle/partial deadlines | side-channel analysis |
| CWE-330 | nonce/randomness could be predictable | server protocol adapter | server does not mint security randomness | `valid_constrained_pong_and_bad_crc_have_literal_responses` | protocol nonce fixtures | device/runtime randomness |
| CWE-327 | weak crypto could protect traffic | server source | no cryptographic transport in reviewed code | `framing_envelope_and_capacity_rows_keep_exact_causes` | raw protocol scope | deployment transport |
| CWE-326 | insufficient key strength | server source | no key establishment in package | `tcp_server_error_display_has_literal_public_contracts` | no key domain | TLS/operator boundary |
| CWE-362 | concurrent peer state could race | `poll`, `shutdown`, `retry_cleanup` | ownership transitions are serialized | `active_shutdown_quarantines_live_token_until_explicit_retry` | one active peer plus queued peer | race tooling/run evidence |
| CWE-367 | check/use peer state could diverge | `has_active_peer`, `poll` | state transition owns custody | `public_state_tracks_accept_close_pending_and_listener_retirement` | accept/close/pending states | scheduler interleavings |
| CWE-502 | untrusted frame could deserialize unsafe state | `poll`, protocol adapter | bounded typed decode before dispatch | `framing_envelope_and_capacity_rows_keep_exact_causes` | literal malformed frames | dependency decoder review |
| CWE-1321 | object keys could pollute prototypes | Rust server | no prototype object model | `tcp_server_error_display_has_literal_public_contracts` | Rust native types | foreign consumer boundary |
| CWE-20 | malformed input reaches device | `admit_payload`, `poll` | admission rejects invalid envelope/capacity | `admission_boundaries_have_literal_refusal_and_error_oracles` | literal boundary rows | full corpus integration |
| CWE-843 | incompatible typed resource accepted | `finish_peer`, device adapter | typed peer/device state is matched | `public_state_tracks_accept_close_pending_and_listener_retirement` | live/queued/retired handles | dependency/FFI review |
| CWE-704 | length/counter cast changes meaning | `write_with_deadline`, `admit_run` | conversions follow checked bounds | `zero_and_max_plus_one_capacities_fail_before_factory` | u16/u32 configured bounds | architecture-width review |
| rust.unsafe-not-forbidden | unsafe addition could bypass safe assumptions | crate/package source | source review must locate crate ban or record absence | `cargo test -p board-vm-tcp-server tcp_server_error_display_has_literal_public_contracts` | current source snapshot only | no formal unsafe analyzer result |
| rust.unsafe-in-dependency-closure | dependency unsafe could cross boundary | Cargo path dependencies | closure must be scanned, not assumed | `cargo test -p board-vm-tcp-server framing_envelope_and_capacity_rows_keep_exact_causes` | listed workspace path deps | no closure analyzer evidence |
| rust.panic-as-error-model | panic strategy changes rejection | `poll`, `TcpDeviceByteStream` | typed errors are returned where specified | `write_failures_and_bounds_are_typed_errors_without_panic` | bounded refusal cases | panic strategy and untested panic sites |
| rust.panic-reason-conflation | panic misread as invalid input | `read_one_from`, `poll` | typed I/O/decode causes remain distinct | `read_one_maps_retry_eof_partial_eof_and_hard_io_exactly` | retry/EOF/hard I/O | untested panic sites |
| rust.arithmetic-overflow-profile | debug/release arithmetic differs | `admit_run`, budget paths | finite checked arithmetic is profile-stable | `foreground_and_background_budget_admission_edges_are_typed` | budget edges | release evidence separate |
| rust.lossy-as-casts | caller length cast truncates | `write_bounded`, frame sizing | bounds precede casts | `zero_and_max_plus_one_capacities_fail_before_factory` | capacity boundaries | architecture matrix |
| rust.indexing-and-slicing-panics | wrong length panics | `try_read_one`, `read_one_from` | partial input maps to typed result | `read_one_maps_retry_eof_partial_eof_and_hard_io_exactly` | empty/partial/EOF | exhaustive malformed corpus |
| rust.allocation-size-and-failure-abort | peer size reaches allocator | `admit_payload` | configured cap precedes allocation | `framing_envelope_and_capacity_rows_keep_exact_causes` | max and over-cap payloads | allocator-failure injection |
| rust.counter-reset-not-validated | HAL counter reset misbehaves | device helper `counter` paths | reset domain must be explicit | `direct_slice_clamp_rows_are_finite_and_hal_observable` | finite helper fixture | source-specific counter audit |
| rust.public-state-fields | caller mutates non-bit state | `OwnedBoardVmTcpServer` public state methods | public transitions preserve invariants | `public_state_tracks_accept_close_pending_and_listener_retirement` | public state sequence | API mutability review |
| rust.build-script-and-proc-macro-supply-chain | build code executes unexpectedly | Cargo manifests/build metadata | build closure is explicitly reviewed | `cargo test -p board-vm-tcp-server tcp_server_error_display_has_literal_public_contracts` | current manifests | no build-script audit receipt |
| rust.dependency-lock-and-advisories | lock drift/advisory enters release | `Cargo.lock` | exact lock delta is preserved | `cargo test -p board-vm-tcp-server framing_envelope_and_capacity_rows_keep_exact_causes` | one lock block | advisory scan pending |
| rust.feature-flag-behaviour-change | cfg changes server behavior | Cargo features/source cfg | supported feature set is enumerated | `cargo test -p board-vm-tcp-server tcp_config_accepts_only_finite_caps_and_positive_budget` | manifest features | feature matrix absent |
| rust.toolchain-and-msrv-pin | compiler drift changes semantics | workspace/toolchain | pinned toolchain and MSRV are recorded | `cargo test -p board-vm-tcp-server tcp_config_accepts_only_finite_caps_and_positive_budget` | Rust 2021, pinned rustc evidence | final toolchain receipt |
| rust.profile-dependent-behaviour | debug/release diverge | `write_with_deadline`, budget paths | profile-sensitive arithmetic is checked | `cargo test -p board-vm-tcp-server foreground_and_background_budget_admission_edges_are_typed` | debug/release intended | release run not in profile |

## Boundaries and evidence limits

The source inspection covers the frozen server/device paths and named tests;
it does not inspect every transitive dependency, OS TCP implementation, build
script, release profile, allocator-failure behavior, or platform. This source-review map covers 14 private unit cases and 25 public lifecycle
cases. The selected ten-member workspace projects the local dependency graph.
Full workspace CI checks the canonical workspace with the server member and
lock block. This profile is not a test, coverage, or qualification result. It
does not claim dependency closure, advisory clearance, panic freedom, release
readiness, or platform-wide behavior.
