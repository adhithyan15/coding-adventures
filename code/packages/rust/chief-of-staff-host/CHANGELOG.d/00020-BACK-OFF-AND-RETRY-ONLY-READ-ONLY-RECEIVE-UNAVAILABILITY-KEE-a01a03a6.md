- Back off and retry only read-only receive unavailability; keep failures after
  input delivery terminal to avoid unsafe completion or publication retries.
