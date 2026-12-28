# mosaic-app-core

The Serde-free seam for Mosaic app cores (UI97 brick 27). An app core takes
events in and gives slots out as bounded JSON values from
[`bounded-json`](../bounded-json), and depends on nothing else.

Contract:
[`code/specs/contracts/mosaic-app-seam`](../../../specs/contracts/mosaic-app-seam).

## Where it fits

```text
  host ──> mosaic-app-wasm / mosaic-app-capi        (Serde, today's JSON wire)
             └─> mosaic-app-runtime                  (protocol, sequence, revision)
                   └─> mosaic-app-core-adapter       (the only converter)
                         └─> mosaic-app-core         (this crate: no Serde)
                               └─> your app core
```

A core crate depends on this one only. The adapter is added by whatever builds
the final host library, so the core never sees Serde.

## Use

```rust
use mosaic_app_core::{AppCore, Event, SeamError, Slots};

#[derive(Clone, Default)]
struct Counter {
    count: i64,
}

impl AppCore for Counter {
    fn start(&mut self) -> Result<Slots, SeamError> {
        let mut slots = Slots::new();
        slots.set("count", self.count)?;
        Ok(slots)
    }

    fn dispatch(&mut self, event: &Event) -> Result<Slots, SeamError> {
        match event.name() {
            "onIncrement" => {
                event.expect_no_payload()?;
                self.count = self.count.saturating_add(1);
            }
            "onReset" => {
                event.expect_no_payload()?;
                self.count = 0;
            }
            _ => return Err(SeamError::UnknownEvent),
        }
        self.start()
    }
}
```

| You have | Call |
|---|---|
| event bytes, want slot bytes | `start_bytes`, `dispatch_bytes` |
| an `Event`, want `Slots` | `start`, `dispatch` |
| only the wire format | `decode_event`, `encode_event`, `decode_slots`, `encode_slots` |

## Rules

- **Strict shapes.** An event is exactly `{"name": ..., "payload": ...}`.
  Duplicate member names are refused at every depth.
- **Caps.** `Limits::EVENT` (16 KiB, depth 8) and `Limits::SLOTS` (256 KiB,
  depth 16), with value and text budgets. The application boundary may pass
  others; depth never exceeds 64.
- **Byte caps.** `start_bytes`, `dispatch_bytes` and the `decode_`/`encode_`
  functions judge `max_bytes`. `start` and `dispatch` take values and do not.
- **Atomic steps.** A step runs on a clone of the core, kept only if the step
  succeeds and its slots are within the caps. `clone` must copy all state:
  `Rc` or `Arc` cells shared between clones defeat the rollback.
- **Panics are not caught.** A panicking step leaves the original core
  unchanged, but the panic reaches the caller, and on `wasm32` it is an abort.
  Answer with a `SeamError` instead.
- **Names.** The name rule covers event and slot names only. Keys nested
  inside a value, `__proto__` included, are accepted, so a web host that
  copies objects by assignment must guard against them.
- **Errors quote nothing.** `SeamError` is a closed list; a core's own refusal
  is a `&'static str`.

## Not offered

Snapshots and restore, effects, announcements, the start context (locale,
platform) and environment changes. An app that needs one of these implements
`MosaicApp` directly, or this trait grows a defaulted method.

## Verification

```bash
bash BUILD
```

Unit and fault tests, round-trip properties and fuzzing on the repository's
`test-bootstrap` engine, and a scan proving no Serde is in the dependency
closure.
