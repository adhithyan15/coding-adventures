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

## Which caps hold on which path

| Cap | `dispatch_bytes` | This adapter |
|---|---|---|
| depth, values, text | yes | yes |
| slot bytes | the encoded slots | the encoded slots, and the props as `serde_json` writes them; not the runtime's envelope |
| event bytes | the bytes received | only the compact re-encoding of name and payload |
| duplicate member names | refused | not seen: the bridge's parser keeps the last |
| integer past 64 bits | `Malformed` | arrives as a float |

The adapter cannot measure the request the host sent: the bridge parsed it
before the runtime called. A request padded with a megabyte of whitespace is
accepted if what it says is small. The bridge's own input limit is what bounds
it.

## Panics

A panicking core is left unchanged, but the adapter does not catch the panic.
The C bridge catches it; on `wasm32` it is an abort.

## Names

The name rule covers event and slot names only. Keys nested inside a value,
`__proto__` included, are accepted, so a web host that copies objects by
assignment must guard against them.

## Verification

```bash
bash BUILD
```
