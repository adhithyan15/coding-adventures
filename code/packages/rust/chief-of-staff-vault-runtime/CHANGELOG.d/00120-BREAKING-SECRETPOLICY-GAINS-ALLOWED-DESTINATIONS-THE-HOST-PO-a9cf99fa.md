- **Breaking**: `SecretPolicy` gains `allowed_destinations`, the `host:port`
  pairs a host-mediated network operation may send the secret to (VLT06 P9).
  Empty means none. `SecretPolicy::unrestricted` leaves it empty, because
  "unrestricted" is about who may ask, not where the secret may be sent.
