category: Repo policy / workflow reminders
---

# Serialized format budgets must follow the exact schema

For NN59, an 18-instruction trace was assigned a 4,096-byte cap before measuring its exact compact serialization; the admitted template is 4,439 bytes, so every valid run would have failed. A later checkpoint estimate treated all six numeric fields in every prefix record as 24-byte tokens even though epoch and confusion-count integers have much tighter schema bounds. That produced an invalid 31,408-byte estimate; stale prose also still called the checkpoint 16 KiB after its cap had changed to 32 KiB.

Before freezing a serialized format, calculate size from its exact ordered keys, bounded token types and values, escaping rules, and state-dependent collection relationships. Use the exact maximum integer lengths where the schema bounds them, and account for whether arrays can coexist with optional fields at their maximum counts. Reconcile every prose reference and aggregate-file ceiling against the single per-format cap. Keep the arithmetic reproducible and label it as a size bound, not runtime evidence.

This was a specification correction only; no application training or VM execution was performed.
