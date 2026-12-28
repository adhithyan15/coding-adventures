# 0.1.0 — Scoped identifier streams

Add the pure PartStreamReader adapter for explicit identifier-only resource
contexts. Enforce exact immutable descriptor grants before provider calls,
partition bounded1MiB chunks into64KiB transport pieces, and reject suppressed
consumer/source failures. Preserve existing fetch/hash/length/EOF semantics,
core module bytes, native-provider obligations and all six original controls.
Add seven owned stream/lifetime controls; no model/data/numerical dependency.
