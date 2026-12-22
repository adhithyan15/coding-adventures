- `LeaseManager::consume_many` and an atomic in-memory implementation that
  validate every distinct lease before removing any payload, then return
  ordered one-shot payloads or leave the complete batch untouched.
