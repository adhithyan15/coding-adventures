- The trusted delivery adapter receives a `VaultDirectRequest` carrying the
  requesting agent, session, and secret name alongside the destination. Given
  only `(consumer, payload)` an adapter can express nothing stronger than a
  global destination allowlist, under which a caller cleared to send one secret
  to a consumer is equally cleared to send every secret to it — a confused
  deputy holding the authority but not the facts.
