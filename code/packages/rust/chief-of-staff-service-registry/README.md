# chief-of-staff-service-registry

`chief-of-staff-service-registry` is the durable discovery cache for the D18
Chief orchestrator. Each record keeps the immutable signed-package identity and
restart intent needed after a crash together with the orchestrator's last
observation of one host process.

The registry deliberately is not a process supervisor and is not a second
channel database. The supervisor remains authoritative for live process state;
`chief-of-staff-channel-endpoints` remains authoritative for channel membership.
The cached process ID, lifecycle, heartbeat, and control-channel ID are evidence
that reconciliation must verify after restart.

Records use a bounded, versioned binary codec and live behind the repository's
`StorageBackend`. Registration uses atomic create-if-absent. Every update and
deregistration is revision-CAS guarded, preventing a stale reconciler from
overwriting or deleting a newer observation. Package replacement is a separate
CAS operation limited to stopped durable intent; it resets cached observation,
and its caller must first prove the old process is absent or exited.

`list` is strict: one undecodable record fails the whole call. `list_entries`
returns one outcome per record instead, so a caller that must keep running past
bit rot (the reconciler) sees the corrupt record as data -- its host name when
the key is a valid one, and a bounded diagnostic that never contains the record
body or the raw key. Store-wide failures still fail the call.

A corrupt record is repaired only through `load_corrupt`, `deregister_corrupt`
and `replace_corrupt`, each of which takes the `revision()` the listing showed.
They refuse a record that changed or that decodes, so none of them can remove or
overwrite a valid one (D18R R2d).

## Validation

```sh
cargo test -p chief-of-staff-service-registry -- --nocapture
cargo clippy -p chief-of-staff-service-registry --all-targets -- -D warnings
cargo doc -p chief-of-staff-service-registry --no-deps
```
