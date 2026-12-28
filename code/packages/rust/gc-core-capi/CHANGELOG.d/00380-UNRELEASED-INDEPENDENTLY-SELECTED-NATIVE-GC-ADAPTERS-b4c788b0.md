## Unreleased — independently selected native GC adapters

- Inject target-selected OS stack bounds and ABI frame decoding. Test deferred collection and conservative fallback with a development-only fault plan.
- Keep both adjacent stack intervals visible when a frame has no map, including roots above an AArch64 frame pointer.
