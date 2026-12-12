# text-native

Cross-platform facade over the device-dependent TXT03 backends. Selects
the right implementation at compile time:

| Target                    | Backend                                          |
|---------------------------|--------------------------------------------------|
| `target_vendor = "apple"` | `text-native-coretext` (TXT03a, CoreText)       |
| Windows                   | Not yet implemented (TXT03b, DirectWrite)        |
| Linux                     | `text-native-cairo` (TXT03e, Cairo ASCII/LTR)    |
| BSD                       | Not yet implemented (TXT03c, Pango)              |

Exports: `NativeResolver`, `NativeMetrics`, `NativeShaper`, `NativeHandle`
type aliases plus a re-export of the TXT00 trait vocabulary from
`text-interfaces`.

## Usage

```rust
use text_native::{text_interfaces::FontQuery, NativeMetrics, NativeResolver, NativeShaper};
use text_interfaces::{FontResolver, TextShaper, ShapeOptions};

let resolver = NativeResolver::new();
let metrics  = NativeMetrics::new();
let shaper   = NativeShaper::new();

let handle = resolver.resolve(&FontQuery::named("Helvetica"))?;
let run = shaper.shape("Hello, world!", &handle, 16.0, &ShapeOptions::default())?;
println!("{} glyphs, {} px wide", run.glyphs.len(), run.x_advance_total);
```

Spec: [code/specs/TXT03-native-shapers.md](../../../specs/TXT03-native-shapers.md).


## Non-Apple fallback

Linux uses `text-native-cairo` as a deliberate first stage: it supports only
printable ASCII and LTR shaping, with no kerning, ligatures, or complex
scripts. Other non-Apple targets still use an `UnimplementedNativeBackend`
stub whose resolver reports `LoadFailed`. Cross-platform binaries can compile
and detect the missing backend at runtime.
