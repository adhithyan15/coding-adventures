# Full capture output and cache lifetime

Adds a separate capture-profile diagnostic with exact full-output checks,
PikeVM reused/fresh cache timings and optional reversed engine order. Uses a
span-only control in the same run to expose group-output costs. Uses a
single scratch capture object per call before collecting owned group vectors.
Tests cover optional captures, repeated contents, empty matches and Unicode
byte offsets. Historical H1 output and its span-only baseline remain unchanged.
