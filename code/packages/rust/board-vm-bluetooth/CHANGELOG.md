# Changelog

## Unreleased

- Configure the three disposable BLE test repositories to disable Git auto
  garbage collection and maintenance locally before their commits. The tests
  keep using real Git objects for byte, mode, and dependency checks; no global
  Git config or production controller behavior changes.
- Include a bounded, escaped Git status preview when the native waiter control
  refuses a dirty checkout.

- Give each with-response write one completion result owned by its waiting
  caller. A failed completion returns a link error before readiness can report
  success, and a timed-out write blocks a later native send until its late
  completion drains the flight. Existing callback errors are consumed before
  a new write is sent. The platform-independent flight ledger tests run on
  Linux; source-bound synthetic Objective-C controls cover the public write
  path, but actual macOS execution remains pending. Every reentrant retain or
  data-allocation boundary repeats typed admission checks, so terminal queue
  overflow still wins over a simultaneous selected-characteristic change.
  Separate identity-only and overflow-plus-replacement controls assert that
  stale characteristic retain, NSData allocation, and send do not occur.
  Reopen coverage starts from an actually pending timed-out write, confirms a
  new flight ID, and verifies its detached delegate cannot settle that flight.
  The selector has no write ID, so this guarantees one outstanding write per
  live registration and does not claim protection against duplicate or
  cross-registration callbacks. BUILD now runs a checked-in, bounded macOS
  controller that compares the resolved target/feature graph across isolated
  baseline and waiter-transition mutant copies, then executes the public
  `io_ms = 0` timeout/late-success sequence against both binaries. Linux emits
  an explicit skip; native Mac execution is still required for the runtime
  claim. The gate matches Cargo artifact IDs against the same copy's metadata,
  binds reachable registry identities to lockfile checksums, and durably saves
  source, command, and binary-hash receipts before its temporary copies are
  removed. Cargo metadata now runs only against source-bound workspace
  projections with a selected local lock projection, `--locked`, and
  `--offline`; Cargo's resolved graph remains authoritative for target
  conditions and active features. The canonical, unchanged baseline, and one
  deterministic waiter-transition mutant must resolve the same selected graph
  from a private empty Cargo home. This is resolver-only evidence on Linux;
  actual baseline and mutant execution on macOS is still required. The
  controller admits supervisor, manifest, lock, config, and package inputs
  from pinned Git blobs; checks exact file and directory membership; and
  audits exact Cargo configuration before every Cargo launch. It pins
  installed Rust and Git executables by path and hash, host/target, and the
  installed Apple SDK/linker context, then records
  the isolated build environment and retained executable hashes. Go package
  inputs include the controller's Cargo workspace, lock, configuration, BUILD
  selector, Python checks, and shared process supervisor.
- Bound queued CoreBluetooth notifications to 4,096 bytes per item, 4,096
  queued bytes, and 4,096 items per link. Notifications from an unselected
  peripheral or characteristic are ignored, and admission limits are checked
  before notification bytes are copied. Overflow becomes a terminal link
  error ahead of buffered data.
- Validate the package with 66 Linux debug tests, 66 Linux release tests, and
  strict all-target checks for both Apple architectures. Tarpaulin 0.37.2
  LLVM line coverage for Linux production files is 730/858 (85.08%), excluding
  inline tests; macOS-only callback code is not compiled into that denominator
  and still needs actual no-radio execution on a Mac CI host. Queue limits
  apply to the Rust queue, not CoreBluetooth's operating-system buffers or
  physical radio behavior.
- Require `MacosCoreBluetoothRuntimeBleConnector` to be opened and used on the
  process main thread. Keep callback state alive through a counted `Rc`
  registration, use short checked borrows across run-loop dispatch, and send
  Objective-C `void` selectors with target-correct ABI signatures. Keep a
  callback-local Objective-C retain while foreign calls can reenter, and
  revalidate the selected link before updating state after those calls. The
  no-radio test binary now covers worker-thread selector rejection, actual
  main-run-loop dispatch during the owner wait, stale identity changes during
  byte/error getters, refusal-path ownership, and every void dispatch wrapper.
  It also checks that nested link teardown leaves the delegate alive only until
  the callback returns. The Mac runtime suite has not yet executed in this
  environment; Apple-target checks and Linux tests do not substitute for that
  run. Miri has not been run; provisioning the reviewed nightly is pending.
- Make native test observers scope-owned so early exits cannot leave weak-slot
  registrations or callback TLS pointing to stack state. The wrapper probe
  records selector identity as well as arguments, teardown checks registration
  clearing before dispatch, and reentrant byte replacement must release its
  pending queue credit for the next valid notification. Missing-characteristic
  errors are latched before releasing retained objects that can reenter.
