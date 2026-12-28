### 0.1.0: bounded, tagged run-time text (UI97 brick 6)

- `ingest`, `ingest_bytes` and `ingest_with` build an opaque `IngestedText`.
- `Limits`: input, byte and character caps; label, line and block shapes;
  refuse or replace bad UTF-8; refuse or truncate overflow.
- A fixed verdict for every character; errors hold no input.
- `Memory` injects the single allocation.
- Unit, property, fuzz, fault, exhaustive and SAT tests.
