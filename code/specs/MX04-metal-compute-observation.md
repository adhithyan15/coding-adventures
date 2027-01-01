# MX04 observe Metal Compute dispatch boundaries

`MetalExecutor::with_compute_observer` opts an executor into ordinary Compute
lifecycle events. The observer receives the submitted job ID, the zero-based
index into the packet's placed-operation list, and either `Start` or
`Finish { succeeded }`. This shape mirrors the CPU observer.

The dispatcher emits `Start` after its existing route check and just before
calling the executor's Compute handler. If the handler returns, the dispatcher
emits its matching `Finish` with the handler's result. An unsupported or
otherwise refused operation that reaches the handler gives a failed pair. A
route refusal or a preflight failure before the handler produces no pair for
that operation. Operators after a failed Compute are never reached. Earlier
completed pairs already delivered to the observer remain observable.

Alloc, Free, Transfer, ingress, and specialized dispatch produce no events.
Their positions still count in the placed index. Both host operations such as
a Reshape copy and operations which invoke eager Metal commands use the same
Compute boundary. The event reports the host call's lifecycle and success
status. It provides no command submission classification, device callback,
device timestamps, or Metal command-status check. An application can record
its own host intervals outside the executor.

The callback runs synchronously under the executor state lock. It must return
promptly, must not panic, and must not call back into the same executor. A
handler that unwinds rather than returns has no Finish guarantee. An
unconfigured executor uses the existing unobserved behavior. The direct
unobserved dispatch entry, protocol responses, legacy timing values and
non-Apple device refusal retain their existing contracts. The builder and
event types are available on non-Apple builds so callers can compile the
same setup.

Acceptance requires real Metal arithmetic with observable placed indices, a
host copy at the same boundary, ordinary reply and byte parity, a failed
Compute with no later events, a silent preflight and route refusal, and a
non-Apple compile check.
