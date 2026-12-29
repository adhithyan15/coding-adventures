# chief-of-staff-daemon-runtime

`chief-of-staff-daemon-runtime` turns the authenticated D18 Chief WebSocket API
into a continuously converging daemon. It runs one mandatory reconciliation
tick before serving, schedules bounded ticks through the API's serialized
control plane, and stops the listener if convergence fails.

The package intentionally does not parse configuration, load identities or
trusted keys, choose listener addresses, install OS services, or own secrets.
Those remain outer composition adapters.

## Reconcile reporting

The scheduler reads every reconcile report and tells an injected
`ReconcileObserver` what changed (D18R R2c): a host that starts failing, fails
differently or recovers; a registry record that cannot be read; and, in place of
per-host events, one `StorageUnhealthy` when nothing has succeeded for three
ticks. Repeats are silent apart from a summary every 720 ticks, and one host may
cause at most six events per window, plus the first of each failure class. The daemon's sink writes a line per event to standard error.

```rust,ignore
let runtime = ChiefDaemonRuntime::bind(platform, address, options, api, schedule, observer)?;
```

## Validation

```sh
cargo test -p chief-of-staff-daemon-runtime -- --nocapture
cargo clippy -p chief-of-staff-daemon-runtime --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc -p chief-of-staff-daemon-runtime --no-deps
```
