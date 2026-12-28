# Board VM qualification fixtures

These host-only fixtures use the production client, codecs, server and runtime with injected transport and HAL behavior. The [board catalog](boards.tsv) maps board names to synthetic profiles. A profile verifies modeled limits, pin roles, link fragmentation and capability behavior. Exact pin mapping, electrical behavior and flash support require separate evidence for the named hardware revision.

From this directory, run `cargo +1.100.0 test --locked --test board_profiles`.

The Rust suite covers profile-independent GPIO effects, bounded framing schedules, fake Wi-Fi, and RUN/STOP recovery with scripted lost replies and failed cleanup. The same fixtures can run on hosts without attached boards. See the [board-port qualification contract](../../../specs/BVM14-board-port-contract-and-qualification.md) for physical evidence requirements.
