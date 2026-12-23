### Specify host capabilities as Warrant contracts (VER38)

- Add VER38: a proposed `host port` construct with checker rules, scoping and attenuation, hand-written mirrors with a drift check, the transition from `required_capabilities.json`, and layered enforcement.
- Add five contracts under `code/specs/contracts/`: `host-report`, `host-tap-out`, `host-text-read`, `host-entry-list` and `host-test-run`. Their `v1` parts check today; their port declarations are proposed syntax in comments.
- Record the migration of `test-bootstrap`, the new `test-bootstrap-cli` on `cli-builder`, `cli-builder`'s own file read, and the move of lz77's gate checks into the Kiln Judge. No implementation code.
- Apply the owner's answers (P26): host ports have no factory port; `required_capabilities.json` stays until a base-built required check refuses wider grants; test files run by the test-bootstrap CLI get an empty environment.
- Add P24 and P25: the runner's closure takes in-package host mirrors, never a contracts dependency; `<pkg>-test-cli` programs test its dependencies; `cli-builder` leaves vitest and takes spec text from its composer.
- Apply P28: `cli-builder` takes an injected `pathKind`; adapters and `node:test`/`async_hooks` stay in host files. No open questions remain.
