# Board VM qualification fixtures

These host-only fixtures use the production client, codecs, server and runtime with injected transport and HAL behavior. The [board catalog](boards.tsv) maps board names to synthetic profiles. A profile verifies modeled limits, pin roles, link fragmentation and capability behavior. Exact pin mapping, electrical behavior and flash support require separate evidence for the named hardware revision.

From this directory with Rust 1.100.0 and Python 3.11 or later:

```sh
cargo +1.100.0 test --locked --tests
cargo +1.100.0 build --locked --bin fake_receive
python3 -m unittest discover -s tests -p 'test_delivery_queue.py' -v
```

Set `BVM_FAKE_RECEIVER` to the executable path if you select a different Cargo target directory. The outbox is a SQLite bench adapter behind the injected delivery contract. The tests cover process exit after the receiver accepted an upload, queued retry, replacement transports with different framing, wrong units, duplicate job IDs, held deliveries and distinct states for upload and execution. The fake GATT fixture uses the production Bluetooth adapter with an injected characteristic backend.

The Rust suite covers profile-independent GPIO effects, bounded framing schedules, fake Wi-Fi failures, and RUN/STOP recovery with scripted lost replies and failed cleanup. The same fixtures can run on hosts without attached boards.
