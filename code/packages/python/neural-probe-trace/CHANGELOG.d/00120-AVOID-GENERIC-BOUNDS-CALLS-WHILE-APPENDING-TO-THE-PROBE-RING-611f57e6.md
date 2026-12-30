Avoid generic bounds calls while appending to the probe ring

Advance the valid append head once and conditionally wrap at capacity. Saturate valid count with a single comparison, avoiding generic modulo and minimum operations while preserving canonical wire bytes.
