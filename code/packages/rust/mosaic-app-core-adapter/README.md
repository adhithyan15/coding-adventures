# mosaic-app-core-adapter

Runs a Serde-free [`mosaic-app-core`](../mosaic-app-core) `AppCore` inside
[`mosaic-app-runtime`](../mosaic-app-runtime), so the existing C and
WebAssembly bridges work unchanged.

It is a separate crate, and not a module of the runtime, so that the runtime
and the apps already on it do not change, and the core never depends on Serde.

## Use

In the crate that builds the host library (not in the core's crate):

```rust,ignore
use mosaic_app_core_adapter::CoreAdapter;

mosaic_app_wasm::export_mosaic_wasm!(
    CoreAdapter<MyCore>,
    CoreAdapter::new(MyCore::default())
);
```

## Behaviour

| Runtime asks for | The adapter answers |
|---|---|
| start | the core's first slots as `props`; any restored snapshot is ignored |
| dispatch | the payload copied under the event caps, then the core's step |
| snapshot | none |
| restore | `SeamError::Unsupported` |
| environment change | ignored (the runtime's default) |

A refusal is `RuntimeError::Application(SeamError)`; it consumes no event
sequence and leaves the core unchanged. No effects or announcements are sent.

Duplicate member names in a payload cannot be refused here: the bridge's Serde
parser keeps the last one before the adapter sees it. `dispatch_bytes` in the
core crate refuses them.

## Verification

```bash
bash BUILD
```
