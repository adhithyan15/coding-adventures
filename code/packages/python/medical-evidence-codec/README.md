# Medical evidence codec

Lossless source-referenced serialization for paired byte-reader audit records.
The frame stores exact typed traces and asks an explicitly supplied CPU service
to reconstruct the complete original canonical JSONL. Encoding compares every
original byte before returning a frame. A matching metric cannot hide a missing
diagnostic field.

## Consumer-owned ports

```python
from medical_evidence_codec import Codec

codec = Codec(
    binding=approved_source_and_replay_binding,
    experts=("reader_a", "reader_b"),
    vocabularies=frozen_vocabularies,
    note_pins=ordered_raw_and_annotation_hashes,
    index_note=ordinal_lookup,
    read_note=scoped_source_reader,
    rebuild=qualified_cpu_replay,
)
stored = codec.encode(original_jsonl, source_note)
assert codec.decode(stored) == original_jsonl
```

The consumer supplies those named bindings. `read_note` can retrieve a scoped
immutable resource from memory or an object-storage grant; this package imports
no filesystem, network, SDK, clock, process or credential provider. `rebuild`
must perform deterministic CPU reconstruction, not model inference. Typed source,
window and replay protocols document the port shapes. Consumer-bound interface
generation is not claimed; the explicit protocols are the narrow bridge.

Artifacts are **not self-contained**. Preserve the original source resources,
ordered annotation/window manifest, vocabulary and qualified replay dependency
bundle. Ordinal/hash checks precede source acquisition; source and annotation
identity checks precede replay. An interface or matching digest cannot establish
provenance, immutable storage, host confinement or clinical correctness.

## Format and scope

Two explicit expert names and1–20000source pins; seven extraction attributes;
512windows/context128bytes;8MiB canonical record and128KiB frame ceilings.
Mixed-radix labels preserve exact vocabulary choices. Confidence preserves binary
float64 (including negative zero) and integer0/1 distinction. All five closed
withholding reasons, route probabilities, selected experts and cache counters
survive. Unexpected replay fields, changed dependencies, overlaps, invalid labels,
nonfinite values, truncation and trailing bytes fail without fallback. Decode
validates the joint accepted/withheld span population and both UTF-8 endpoints
in both arms before invoking any CPU replay callback.

Keep raw-wire and stored-frame receipts separate. This package provides no atomic
publisher, native source factory, model, dataset, clinical reasoning, resource
admission or model-quality claim. The CPU replay application and private numerical
research remain separately qualified. Logical format limits do not establish a
storage budget for another corpus or application.

## Validation

`BUILD` runs site-free stdlib tests; `BUILD_windows` is the cmd equivalent.
Run Ruff and branch coverage separately. Tests use owned in-memory engineering
sources and replay callbacks. They do not read clinical datasets or run a model.
