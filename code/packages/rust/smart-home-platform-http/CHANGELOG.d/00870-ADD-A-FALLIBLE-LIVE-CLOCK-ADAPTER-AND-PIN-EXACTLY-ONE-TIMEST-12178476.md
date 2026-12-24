- Add a fallible live-clock adapter and pin exactly one timestamp per HTTP
  request. Unavailable time now returns 503 before route handling, while
  authorization, audit, persistence, and response projections reuse the same
  request timestamp.
