# BVMS-53 — macOS CoreBluetooth callback state ownership and Objective-C ABI

## Status and scope

This spec defines the implementation in the macOS CoreBluetooth adapter in
`board-vm-bluetooth`. It closes the callback-state lifetime, thread ownership,
and selector ABI gaps around the notification queue added by BVMS-50. It does
not change BVMS-50's selected-link checks, queue limits, FIFO policy, sticky
overflow behavior, or error precedence. BLE deadlines remain a separate BVMS
work item. The implementation currently passes the package's Linux tests and
compile checks for both Apple architectures; the no-radio selector runner
still requires execution on a macOS CI host. Miri is unavailable on the pinned
Rust toolchain installed in this workspace.

The scope is the Rust/CoreBluetooth boundary, not physical BLE behavior. Linux
tests and Miri can validate the platform-independent owner and queue helpers;
only an actual macOS run can exercise the Objective-C runtime. Neither form of
test proves CoreBluetooth's internal buffering, delivery timing, cancellation
completion, or radio behavior.

## Source path and hazards addressed

`MacosCoreBluetoothBleLink::open` constructs a `CBCentralManager` with a nil
dispatch queue, then its wait methods pump `NSRunLoop.currentRunLoop()`. A nil
CoreBluetooth callback queue selects the main queue, while the run-loop helper
pumps the calling thread. Opening from a background thread can therefore wait
on a run loop that does not service the manager's callbacks.

Before this implementation, the state was a `Box<CoreBluetoothState>` whose
pointer was placed in the delegate's `_state` ivar. `state_from_delegate` reconstructed an
`&'static mut CoreBluetoothState` from that pointer. The actual allocation
lives only as long as the link, so `'static` overstates its lifetime. More
directly, `wait_until` and `wait_until_io` retain `&mut CoreBluetoothState`
while the run loop dispatches delegate callbacks, and those callbacks create a
second mutable reference to the same state. Several callbacks also send
Objective-C messages while mutating state.

The adapter registers delegate methods with Objective-C `void` encodings, but
its general `msg!` macro casts `objc_msgSend` to return `Id`; it currently uses
that shape for void selectors. The shared `objc_bridge::release` helper has the
same return mismatch. `class_addIvar` is also passed `align_of::<T>()` in bytes,
although the Objective-C runtime API takes the base-2 logarithm of alignment.
Finally, `ensure_delegate_class` trusts any pre-existing class with its fixed
global name, without checking its ivar layout or method implementations.

These are source-level hazards. This proposal does not claim an observed
use-after-free, race, crash, or ABI failure on a particular macOS release.

## Public thread behavior

The adapter is main-thread-only because its manager uses CoreBluetooth's main
callback queue and its wait methods pump the current thread's run loop.

- `open_ble_gatt` checks that it is running on the process main thread before
  allocating the callback state or creating CoreBluetooth objects. A
  background-thread call returns the existing
  `BluetoothOpenError::Backend { message }` variant with a stable message that
  CoreBluetooth BLE requires the main thread. It does not add an error variant
  or change the public trait signatures.
- The returned link remains `!Send` and `!Sync`; its `Rc` owner enforces that
  safe Rust cannot move the link or its `RefCell` state to another thread. Do
  not add `unsafe impl Send` or `Sync`. Open, read, write, callback delivery,
  and Drop all occur on the main thread in safe use.
- Every registered callback checks the process-main-thread predicate before
  reading `_state` or touching the `Rc`, `RefCell`, or other non-atomic state.
  An unexpected off-main callback returns without accessing state. The
  existing open/IO deadline path then reports its existing typed error; this
  proposal does not change deadline values or promise a new timeout bound.

This is a deliberate fail-fast behavior for background-thread opens that
previously could time out. The Rust error type and its variant set remain
source-compatible; the package README and changelog must document the
main-thread requirement before implementation is published.

## Callback-state ownership and borrow rules

1. The link owns a stable `Rc<CallbackState>` containing the mutable CoreBluetooth
   state behind `RefCell`. A link-owned RAII registration guard holds a second
   strong count created with `Rc::into_raw(Rc::clone(&owner))`; the delegate
   stores that exact non-owning raw pointer. Do not use `Rc::as_ptr` as input
   to `Rc::from_raw` or `Rc::increment_strong_count`: those APIs require the
   pointer to originate from `Rc::into_raw`.
2. After the owner-thread check, take a callback-local +1 retain of the
   Objective-C `this` receiver before any reentrant foreign call. The call
   machinery does not itself retain the receiver; nested teardown may release
   the link's owning delegate reference while the outer selector is still
   running. Pair this retain with one typed `release` on every callback exit.
3. Fetch `_state` on the owner thread and acquire a local strong `Rc` by
   incrementing the count represented by the registered `into_raw` pointer,
   then reconstructing that one count with `Rc::from_raw`. The registration
   guard must still own its strong count at this point. Keep both the local
   callback `Rc` and delegate retain across foreign calls that may reenter, so
   nested teardown cannot free the state or receiver underneath the outer
   callback. Do not keep a `&CoreBluetoothState`, `&mut CoreBluetoothState`,
   `Ref`, or `RefMut` live across `objc_msgSend`, Objective-C retain/release,
   CoreFoundation calls, or `runMode:beforeDate:`. Borrowed closures return
   owned scalars, strings, or explicitly retained object handles only.
3. A borrow conflict in an `extern "C"` callback must not panic or unwind
   across the foreign boundary. Record it in a separate non-borrowed reentry
   latch and return. The owner checks that latch after callbacks/run-loop
   dispatch and fails through the existing typed `Backend` or `Link` error
   path. Tests must prove the normal path never sets it.
4. Callback handlers first inspect or snapshot state in a short borrow, drop
   that borrow, perform any Objective-C work, then reacquire state and recheck
   the relevant identity and terminal-error predicates before committing.
   After every foreign call that can reenter, freshly read `_state` on the
   owner thread and compare it with the local `Rc` pointer before any further
   state access. Never dereference the earlier raw ivar value to decide if it
   is still registered. Do not hold a borrow while calling `retain`, `release`,
   a Foundation property, or a CoreBluetooth method.
5. Off-main callbacks return before fetching the ivar. Callbacks and link
   methods run on the same main thread, so they do not access state in
   parallel; foreign calls may reenter them synchronously, which is why the
   local `Rc` and fresh-registration checks are required. The design does not
   claim arbitrary-thread callback safety.

### Notification copy without a live state borrow

The callback must preserve BVMS-50's no-copy-before-admission rule while also
dropping every Rust state borrow before reading `NSData.bytes`:

1. Check the callback's selected peripheral/characteristic identity before
   looking at its error or value. Preserve BVMS-50's rule that a foreign
   callback error cannot poison the selected link. Acquire both the callback's
   strong `Rc` and retained delegate receiver at entry; after any reentrant
   foreign call, verify the delegate still registers that exact state before
   continuing.
2. Read and retain the characteristic's `NSData` value, then read its length,
   with no state borrow live. Because these foreign calls may reenter, recheck
   the selected identities, registration, and terminal state before reserving
   queue capacity.
3. Reserve an ordered queue slot under a short state borrow. The reservation
   checks per-item, aggregate-byte, and item-count limits before any `.bytes`
   access. Reserved and committed slots both consume their byte and item
   credits. An overflow remains terminal, clears committed and pending slots,
   and invalidates outstanding reservation tokens.
4. Drop the state borrow before reading `.bytes`. If the data is nonempty,
   retain its owner until the bounded Rust copy completes. Recheck that the
   reservation remains valid after any reentrant Objective-C call and before
   copying; if a nested callback has latched overflow, do not copy. A null byte
   pointer cancels the reservation and preserves the existing ignore behavior.
5. Reacquire state only to commit the completed vector into its reserved slot
   or cancel that slot. A later reservation may finish copying first, but it
   cannot pass an earlier pending slot. Thus FIFO means reservation order,
   after identity and length are known; a callback reentered while an earlier
   callback is still retrieving its value can reserve first.
6. A zero-length notification reserves and commits an empty FIFO slot without
   calling `.bytes`; it consumes item credit and zero byte credit, as in
   BVMS-50.

The checks after `.bytes` and `localizedDescription` must revalidate the
selected peripheral and characteristic as well as the registration pointer.
A reentrant foreign getter may replace the selected link while leaving the
delegate registration intact. In that case, cancel the still-live reservation
and do not copy, enqueue, or latch an error for the replacement link.

Reservations are tokens, not guards or references to the queue. Token creation,
commit, cancellation, and overflow invalidation must use checked generation
accounting so a stale completion cannot restore bytes after terminal overflow
or teardown.

## Delegate lifetime and teardown

The raw pointer in `_state` is valid only while the link-owned registration
guard still owns its `into_raw` strong count and the delegate remains
registered. The implementation must:

- clear `_state` before every detach, cancellation, delegate release, or error
  cleanup path that can relinquish the owner;
- after any reentrant foreign call, require a fresh `_state` lookup to match the
  callback's held `Rc` before the callback touches state again; the held `Rc`
  preserves allocation lifetime but does not authorize post-detach mutation;
- after clearing the pointer, move any retained Objective-C handles out of
  Rust state under a short borrow, drop that borrow, then detach and release
  them using the correct foreign ABI;
- retain the delegate receiver for the duration of each callback and release
  that callback-local +1 after its last registration lookup; do not assume
  `objc_msgSend` or CoreBluetooth keeps the receiver alive across nested Drop;
- prove on macOS that a zeroing weak observer still sees the synthetic delegate
  during nested Drop because the callback-local +1 owns it, and sees it
  deallocated after the selector returns; the outer-drop case must not retain
  the delegate in test code across dispatch;
- clear `_state` in partial-construction cleanup whenever a delegate was
  created but manager setup failed; and
- reclaim the registration count exactly once, using `Rc::from_raw` only after
  `_state` is null and delegate teardown has completed; then drop the link's
  owner `Rc`. Partial setup failures follow the same order. Do not rely on
  cancellation completion to protect the Rust allocation.

On the main thread, serialized callback delivery plus pointer clearing before
foreign teardown calls means any reentrant callback during teardown sees a
null pointer. The same-thread reentry case still needs a direct regression:
an outer callback holds its local `Rc` and delegate retain, a nested foreign
call detaches/drops the link, and the outer callback resumes. It must observe
the now-null registration, return without touching cleared state, then release
the receiver and local `Rc`. The test must not keep a separate test-owned
delegate retain in this case; otherwise it would hide whether the callback's
own +1 protects the receiver. A separate no-radio test may retain the
synthetic delegate, clear its pointer, dispatch the real registered selector,
and prove it returns without touching the state.

## Objective-C ABI and class registration

- Keep each registered delegate IMP's `extern "C"` signature and Objective-C
  type encoding in exact agreement. The existing selectors are void-returning
  and use these encodings: `centralManagerDidUpdateState:` (`v@:@`),
  `centralManager:didDiscoverPeripheral:advertisementData:RSSI:` (`v@:@@@@`),
  `centralManager:didConnectPeripheral:` (`v@:@@`), the two central-manager
  error callbacks (`v@:@@@`), `peripheral:didDiscoverServices:` (`v@:@@`), and
  the peripheral characteristic discovery/value/write callbacks
  (`v@:@@@`).
- Route every void Objective-C selector in this adapter, including `release`,
  through a typed `objc_msgSend` wrapper whose function pointer returns `()`.
  Do not change the shared `msg!` contract or rely on a discarded `Id` return
  value. Retain object-returning sends as `Id`.
- Use target-correct Objective-C `BOOL` types (signed 8-bit on x86_64 and
  `bool` on arm64), `NSInteger` as `isize`, and `NSUInteger` as `usize` in
  typed call signatures and for Objective-C runtime functions such as
  `class_addIvar` and `class_addMethod`. Decode Objective-C `BOOL` to Rust
  `bool` only after using the target-correct ABI type, including for the
  run-loop return.
- Pass `class_addIvar` the base-2 logarithm of the pointer alignment and test
  the resulting ivar offset and type/size metadata.
- Use a private versioned delegate class name with a per-image registration
  guard. If that name already exists, verify the `_state` ivar layout and each
  required method's encoding and IMP before reuse; reject an incompatible
  collision through `BluetoothOpenError::Backend`. Never trust a global class
  name alone to imply that its Rust callback state layout matches this image.

## Required tests and validation

### Platform-independent ownership and queue tests

Reuse the production callback-state and reservation helpers, not a parallel
test-only model. Run bounded tests on Linux for:

- a wait/pump callback sequence where the callback can borrow state only after
  the outer owner borrow has ended;
- raw-handle ownership counts proving registration, callback-local acquisition,
  nested clearing, and final reclamation each transfer exactly one strong
  count with no double `Rc::from_raw` or stale-pointer dereference;
- callback-local delegate +1 accounting, including nested Drop that releases
  the link's delegate ownership and proves the receiver stays alive until the
  outer selector's paired release;
- borrow-conflict handling that latches a typed failure without panicking;
- an outer callback whose nested foreign call clears registration and drops
  the link, then resumes using only its still-live local `Rc` and exits without
  touching detached state;
- nested A/B reservations that commit B before A but dequeue A before B;
- an inner overflow that invalidates an earlier reservation and prevents the
  outer callback from copying or committing afterward;
- null-pointer cancellation restoring byte/item credits, empty items avoiding
  `.bytes`, and stale tokens failing after overflow/teardown; and
- the unchanged BVMS-50 terminal-error precedence over ready state and buffered
  data.

Factor raw callback-handle management into a small platform-independent helper
used by the adapter. Miri must exercise the actual `Rc::into_raw` registration,
callback-local `increment_strong_count` plus matching `from_raw`, nested
registration clear/reclamation, and owner/callback drop order. The callback
helper must also exercise its registration recheck while a local owner remains
live. Objective-C receiver retain/release is outside this Rust-only Miri
model and is tested separately on macOS. Use the repository's reviewed Miri
toolchain; if it is unavailable, report that tool gap explicitly instead of
calling ordinary Rust tests a Miri pass. This establishes the helper's Rust
ownership behavior only; it does not run CoreBluetooth, `objc_msgSend`, or the
Objective-C delegate.

### macOS no-radio runtime tests

Run the actual Objective-C tests on a macOS CI host without constructing a
`CBCentralManager`, scanning, connecting, or requiring a radio. Native Rust
`#[test]` functions normally execute on libtest worker threads, so the
process-main-thread check and registered selector sequence must use a
`harness = false` test binary or an equivalent runner whose `main` owns the
process main thread. Do not use `dispatch_sync` to a blocked main thread or
label a libtest worker as the process main thread.

The no-radio runtime suite must exercise:

- owner-thread preflight acceptance on process main and worker-thread open
  rejection before any manager or delegate setup;
- the real registered delegate methods, including a worker-thread synthetic
  selector that is ignored before `_state` is read;
- reentrant selector delivery while the actual owner wait method pumps the
  process main run loop (for example, via a synthetic Foundation timer), with
  no borrow conflict and no callback unwinding through Objective-C;
- nested teardown/drop during an outer selector followed by outer resumption,
  with no extra test-owned delegate retain in that case, plus the later
  cleared-pointer selector path that may have a separate test retain;
- method type encodings, IMP identities, ivar type/size/alignment, and
  incompatible pre-existing delegate-class rejection; and
- every void dispatch wrapper using synthetic receivers that record selector
  arguments without constructing a central manager or sending radio commands,
  including their architecture-correct argument/return signatures.

Any test-only access needed by this `harness = false` runner is behind the
opt-in `macos-no-radio-tests` feature, which is disabled in ordinary library
builds; callback-state internals are not part of the default production API.

Compile-check all targets for `x86_64-apple-darwin` and
`aarch64-apple-darwin` when those targets are available, and run the package's
full affected test gate. Cross-compilation is not runtime ABI evidence. The
actual macOS no-radio selector run is required before considering the adapter
qualified; no physical hardware test is required or implied.

Use isolated source copies for any mutation controls. A restored mutation in
the candidate tree is not accepted as evidence.

## Compatibility and evidence limits

The public behavior change is explicit: a background-thread CoreBluetooth
open returns the existing `BluetoothOpenError::Backend` category immediately,
with no new enum variant or trait/API signature. The runtime link remains
main-thread-only and non-sendable. README and package changelog must describe
this before source publication.

Linux ownership-model tests and Miri do not establish Objective-C runtime
behavior. Apple-target compilation does not establish selector execution. A
macOS no-radio test proves only the tested host/runtime path and synthetic
objects; it says nothing about physical BLE delivery, CoreBluetooth's
pre-callback buffers, scheduling latency, cancellation completion, or other
macOS releases. BLE deadline behavior remains governed by its separate spec.
