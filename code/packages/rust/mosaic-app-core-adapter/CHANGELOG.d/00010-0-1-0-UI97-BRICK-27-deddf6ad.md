## 0.1.0 (UI97 brick 27)

- `CoreAdapter` runs a `mosaic-app-core` `AppCore` as a `MosaicApp`, so the C
  and WebAssembly bridges carry it unchanged. Payloads are copied under the
  event caps. No snapshot, effects or announcements.
- Byte caps: outgoing slots are judged as `dispatch_bytes` would and as
  `serde_json` writes them; incoming events only by their compact re-encoding,
  since the raw request is parsed before the adapter sees it.
