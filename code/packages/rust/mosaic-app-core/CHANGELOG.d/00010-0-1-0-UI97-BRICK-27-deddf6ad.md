## 0.1.0 (UI97 brick 27)

The Serde-free seam for Mosaic app cores.

- `AppCore`: events in, slots out, as `bounded-json` values.
- `Event` and `Slots`, with strict decode and encode under explicit caps
  (`Limits::EVENT`, `Limits::SLOTS`); the closed, input-free `SeamError`.
- `start`, `dispatch` and the byte forms. A step runs on a clone of the core,
  so a refusal leaves it unchanged.
- A test scans the manifests and fails if Serde, or any dependency without a
  path, enters the closure.
- Byte caps hold on the byte forms; `start` and `dispatch` judge depth, values
  and text. Encoding and checking walk by reference, so a very deep value built
  in memory is `TooDeep` and is not copied first. Panics are not caught.
